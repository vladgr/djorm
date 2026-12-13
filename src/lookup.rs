use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

use sea_orm::sea_query::{
    Alias, BinOper, Condition, Expr, ExprTrait, IntoCondition, JoinType, SelectStatement,
    SimpleExpr,
};
use sea_orm::{ColumnType, Value};

use crate::expression::ExpressionNode;
use crate::{
    BigDecimal, Date, DateTime, DateTimeLocal, DateTimeUtc, DateTimeWithTimeZone, Decimal,
    FieldExpression, Json, Model, Registry, Relation, RelationKind, Time, Uuid,
};

/// A scalar or field expression for comparisons, or a list for in and range.
/// Use Scalar(value.into()) for additional SeaORM value types.
#[derive(Clone, Debug)]
pub enum LookupValue {
    Scalar(Value),
    List(Vec<Value>),
    Expression(FieldExpression),
}

macro_rules! scalar_values {
    ($($ty:ty),* $(,)?) => {$(
        impl From<$ty> for LookupValue {
            fn from(value: $ty) -> Self { Self::Scalar(value.into()) }
        }
    )*};
}

scalar_values!(
    Value,
    bool,
    i8,
    i16,
    i32,
    i64,
    u8,
    u16,
    u32,
    u64,
    f32,
    f64,
    String,
    &str,
    char,
    Date,
    Time,
    DateTime,
    DateTimeUtc,
    DateTimeLocal,
    DateTimeWithTimeZone,
    Json,
    Uuid,
    Decimal,
    BigDecimal,
);

impl From<&String> for LookupValue {
    fn from(value: &String) -> Self {
        Self::Scalar(value.clone().into())
    }
}

impl<T> From<Option<T>> for LookupValue
where
    Option<T>: Into<Value>,
{
    fn from(value: Option<T>) -> Self {
        Self::Scalar(value.into())
    }
}

impl<T: Into<Value>> From<Vec<T>> for LookupValue {
    fn from(values: Vec<T>) -> Self {
        Self::List(values.into_iter().map(Into::into).collect())
    }
}

impl<T: Into<Value>, const N: usize> From<[T; N]> for LookupValue {
    fn from(values: [T; N]) -> Self {
        Self::List(values.into_iter().map(Into::into).collect())
    }
}

impl<T: Clone + Into<Value>> From<&[T]> for LookupValue {
    fn from(values: &[T]) -> Self {
        values.to_vec().into()
    }
}

impl<T: Clone + Into<Value>> From<&Vec<T>> for LookupValue {
    fn from(values: &Vec<T>) -> Self {
        values.as_slice().into()
    }
}

impl<T: Clone + Into<Value>, const N: usize> From<&[T; N]> for LookupValue {
    fn from(values: &[T; N]) -> Self {
        values.as_slice().into()
    }
}

impl<T: Into<Value>> From<(T, T)> for LookupValue {
    fn from((start, end): (T, T)) -> Self {
        Self::List(vec![start.into(), end.into()])
    }
}

impl<T: Clone + Into<Value>> From<std::ops::RangeInclusive<T>> for LookupValue {
    fn from(range: std::ops::RangeInclusive<T>) -> Self {
        Self::List(vec![
            range.start().clone().into(),
            range.end().clone().into(),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct Lookup {
    pub path: String,
    pub value: LookupValue,
}

/// Build one dynamic field lookup. For example, lookup("age__gte", 18).
/// Arrays and vectors of lookups let one filter group mix Rust value types.
pub fn lookup(path: impl Into<String>, value: impl Into<LookupValue>) -> Lookup {
    Lookup {
        path: path.into(),
        value: value.into(),
    }
}

impl<P: AsRef<str>, V: Into<LookupValue>> From<(P, V)> for Lookup {
    fn from((path, value): (P, V)) -> Self {
        lookup(path.as_ref(), value)
    }
}

/// Conditions in one lookup group share relationship joins. Separate filter()
/// calls may match different rows of a collection, as in Django.
#[derive(Clone, Debug)]
pub enum Filter {
    Condition(Condition),
    Lookups(Vec<Lookup>),
    Expression(FieldExpression),
    All(Vec<Filter>),
    Any(Vec<Filter>),
    Not(Box<Filter>),
}

pub trait IntoFilter {
    fn into_filter(self) -> Filter;
}

impl IntoFilter for Filter {
    fn into_filter(self) -> Filter {
        self
    }
}
impl IntoFilter for () {
    fn into_filter(self) -> Filter {
        Filter::Lookups(Vec::new())
    }
}
impl IntoFilter for Condition {
    fn into_filter(self) -> Filter {
        Filter::Condition(self)
    }
}
impl IntoFilter for SimpleExpr {
    fn into_filter(self) -> Filter {
        Filter::Condition(self.into_condition())
    }
}
impl IntoFilter for FieldExpression {
    fn into_filter(self) -> Filter {
        Filter::Expression(self)
    }
}
impl IntoFilter for &FieldExpression {
    fn into_filter(self) -> Filter {
        Filter::Expression(self.clone())
    }
}
impl IntoFilter for Lookup {
    fn into_filter(self) -> Filter {
        Filter::Lookups(vec![self])
    }
}
impl<P: AsRef<str>, V: Into<LookupValue>> IntoFilter for (P, V) {
    fn into_filter(self) -> Filter {
        Lookup::from(self).into_filter()
    }
}
impl<L: Into<Lookup>, const N: usize> IntoFilter for [L; N] {
    fn into_filter(self) -> Filter {
        Filter::Lookups(self.into_iter().map(Into::into).collect())
    }
}
impl<L: Into<Lookup>> IntoFilter for Vec<L> {
    fn into_filter(self) -> Filter {
        Filter::Lookups(self.into_iter().map(Into::into).collect())
    }
}

impl<L: Clone + Into<Lookup>> IntoFilter for &[L] {
    fn into_filter(self) -> Filter {
        self.to_vec().into_filter()
    }
}

impl<L: Clone + Into<Lookup>, const N: usize> IntoFilter for &[L; N] {
    fn into_filter(self) -> Filter {
        self.as_slice().into_filter()
    }
}

impl<L: Clone + Into<Lookup>> IntoFilter for &Vec<L> {
    fn into_filter(self) -> Filter {
        self.as_slice().into_filter()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterError {
    pub path: String,
    pub model: &'static str,
    pub reason: String,
}

impl fmt::Display for FilterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Invalid lookup '{}' on '{}': {}",
            self.path, self.model, self.reason
        )
    }
}
impl Error for FilterError {}

pub(crate) fn apply_filter(
    registry: &Registry,
    model: Model,
    statement: &mut SelectStatement,
    next_id: &mut usize,
    filter: impl IntoFilter,
) -> Result<(), FilterError> {
    let mut resolver = Resolver {
        registry,
        model,
        statement,
        next_id,
        joins: BTreeMap::new(),
    };
    if let Some(condition) = resolver.filter(filter.into_filter())? {
        resolver.statement.cond_where(condition);
    }
    Ok(())
}

/// A filter group resolves both sides of every comparison through one join map.
struct Resolver<'a> {
    registry: &'a Registry,
    model: Model,
    statement: &'a mut SelectStatement,
    next_id: &'a mut usize,
    joins: BTreeMap<Vec<String>, String>,
}

impl Resolver<'_> {
    fn filter(&mut self, filter: Filter) -> Result<Option<Condition>, FilterError> {
        match filter {
            Filter::Condition(condition) => Ok(Some(condition)),
            Filter::Expression(expression) => {
                let model = self.model;
                let error = |reason| FilterError {
                    path: "F()".into(),
                    model: model.label(),
                    reason,
                };
                let (expression, ty) = self.expression(&expression).map_err(&error)?;
                if ty != ColumnType::Boolean {
                    return Err(error(
                        "a standalone F() filter must produce a boolean".into(),
                    ));
                }
                Ok(Some(expression.into_condition()))
            }
            Filter::Lookups(lookups) => {
                let mut condition = Condition::all();
                for lookup in lookups {
                    condition = condition.add(self.lookup(lookup)?);
                }
                Ok((!condition.is_empty()).then_some(condition))
            }
            Filter::All(filters) => self.filter_group(filters, Condition::all()),
            Filter::Any(filters) => self.filter_group(filters, Condition::any()),
            Filter::Not(filter) => Ok(self.filter(*filter)?.map(Condition::not)),
        }
    }

    fn filter_group(
        &mut self,
        filters: Vec<Filter>,
        mut condition: Condition,
    ) -> Result<Option<Condition>, FilterError> {
        for filter in filters {
            condition = condition.add_option(self.filter(filter)?);
        }
        Ok((!condition.is_empty()).then_some(condition))
    }

    fn lookup(&mut self, lookup: Lookup) -> Result<SimpleExpr, FilterError> {
        let model = self.model;
        let error = |reason: String| FilterError {
            path: lookup.path.clone(),
            model: model.label(),
            reason,
        };
        let (expression, column_type, operator) = self.field(&lookup.path, true).map_err(&error)?;
        match lookup.value {
            LookupValue::Expression(reference) => {
                let (right, right_type) = self.expression(&reference).map_err(&error)?;
                compare_expression(expression, &column_type, &operator, right, &right_type)
            }
            value => compare(expression, &column_type, &operator, value),
        }
        .map_err(&error)
    }

    fn field(
        &mut self,
        path: &str,
        allow_operator: bool,
    ) -> Result<(SimpleExpr, ColumnType, String), String> {
        let parts: Vec<_> = path.split("__").collect();
        if parts
            .iter()
            .any(|part| part.is_empty() || part.contains('\0'))
        {
            return Err("path segments must be nonempty and contain no NUL characters".into());
        }
        let mut current = self.model;
        let mut table = self.model.table_name().to_owned();
        let mut path = Vec::new();
        let mut index = 0;
        let field = loop {
            let segment = parts[index];
            let relation = self
                .registry
                .relations(current)
                .iter()
                .find(|relation| relation.name == segment);
            // pk is an alias for the actual primary key, including string keys.
            if let Some(field) = current
                .fields()
                .iter()
                .find(|field| field.name == segment)
                .or_else(|| (segment == "pk").then(|| current.primary_key()))
            {
                // A stored FK can have the same name as its relation. Compare
                // that column directly, but follow the relation for traversal.
                if relation.is_none() || index + 1 == parts.len() || is_operator(parts[index + 1]) {
                    index += 1;
                    break field;
                }
            }
            let relation = relation.ok_or_else(|| {
                format!(
                    "unknown field or relation '{}.{}'; fields: [{}]; relations: [{}]",
                    current.label(),
                    segment,
                    current
                        .fields()
                        .iter()
                        .map(|field| field.name)
                        .collect::<Vec<_>>()
                        .join(", "),
                    self.registry
                        .relations(current)
                        .iter()
                        .map(|relation| relation.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })?;
            // F("author") is the stored FK value, including NULL, without a join.
            if !allow_operator
                && index + 1 == parts.len()
                && relation.kind == RelationKind::BelongsTo
            {
                index += 1;
                break current.get_field(relation.source_field);
            }
            path.push(segment.to_owned());
            table = if let Some(alias) = self.joins.get(&path) {
                alias.clone()
            } else {
                let alias = join_relation(
                    self.statement,
                    relation,
                    &table,
                    self.next_id,
                    self.model.table_name(),
                );
                self.joins.insert(path.clone(), alias.clone());
                alias
            };
            current = relation.target;
            index += 1;
            // Comparing a relation directly compares its target key.
            if index == parts.len()
                || (is_operator(parts[index])
                    && !current
                        .fields()
                        .iter()
                        .any(|field| field.name == parts[index])
                    && !self
                        .registry
                        .relations(current)
                        .iter()
                        .any(|relation| relation.name == parts[index]))
            {
                break current.get_field(relation.target_field);
            }
        };
        let mut column_type = field.column_type.clone();
        let mut expression: SimpleExpr =
            Expr::col((Alias::new(&table), Alias::new(&field.column_name))).into();
        if matches!(column_type, ColumnType::Enum { .. }) {
            expression = expression.cast_as(Alias::new("text"));
            column_type = ColumnType::Text;
        }
        let mut operator = "exact";
        while index < parts.len() {
            let segment = parts[index];
            if is_operator(segment) && index + 1 == parts.len() {
                if !allow_operator {
                    return Err(
                        "F() paths may contain field transforms, but not comparison suffixes"
                            .into(),
                    );
                }
                operator = segment;
                index += 1;
                break;
            }
            (expression, column_type) = transform(expression, &column_type, segment)?;
            index += 1;
        }
        if index != parts.len() {
            return Err("a comparison must be the last path segment".into());
        }
        Ok((expression, column_type, operator.into()))
    }

    fn expression(
        &mut self,
        expression: &FieldExpression,
    ) -> Result<(SimpleExpr, ColumnType), String> {
        match &expression.node {
            ExpressionNode::Field(path) => self
                .field(path, false)
                .map(|(expression, ty, _)| (expression, ty))
                .map_err(|error| format!("F({path:?}): {error}")),
            ExpressionNode::Binary {
                left,
                operator,
                right,
            } => {
                let (left, left_type) = self.operand(left)?;
                let (right, right_type) = self.operand(right)?;
                let bitwise = matches!(
                    operator,
                    BinOper::BitAnd
                        | BinOper::BitOr
                        | BinOper::LShift
                        | BinOper::RShift
                        | BinOper::Custom("#")
                );
                if bitwise {
                    if !is_integer(&left_type) || !is_integer(&right_type) {
                        return Err("F() bitwise operations require integer operands".into());
                    }
                } else if !is_numeric(&left_type) || !is_numeric(&right_type) {
                    return Err("F() arithmetic requires numeric operands".into());
                }
                if *operator == BinOper::Mod && (is_float(&left_type) || is_float(&right_type)) {
                    return Err("F() modulo requires integer or decimal operands".into());
                }
                let mut ty = numeric_result(&left_type, &right_type);
                // PostgreSQL POWER(integer, integer) returns numeric, so its
                // result must not be accepted by subsequent bitwise operators.
                if *operator == BinOper::Custom("^") && is_integer(&ty) {
                    ty = ColumnType::Decimal(None);
                }
                let expression = if *operator == BinOper::Custom("^") {
                    Expr::cust_with_exprs("POWER($1, $2)", [left, right])
                } else {
                    left.binary(*operator, right)
                };
                Ok((expression, ty))
            }
            ExpressionNode::Negate(inner) => {
                let (expression, ty) = self.expression(inner)?;
                if !is_numeric(&ty) {
                    return Err("F() negation requires a numeric field".into());
                }
                Ok((Expr::cust_with_expr("-($1)", expression), ty))
            }
            ExpressionNode::Not(inner) => {
                let (expression, ty) = self.expression(inner)?;
                if ty != ColumnType::Boolean {
                    return Err("!F() requires a boolean field".into());
                }
                Ok((expression.not(), ty))
            }
        }
    }

    fn operand(&mut self, value: &LookupValue) -> Result<(SimpleExpr, ColumnType), String> {
        match value {
            LookupValue::Expression(expression) => self.expression(expression),
            LookupValue::Scalar(value) => {
                let ty = match value {
                    Value::TinyInt(_)
                    | Value::SmallInt(_)
                    | Value::Int(_)
                    | Value::BigInt(_)
                    | Value::TinyUnsigned(_)
                    | Value::SmallUnsigned(_)
                    | Value::Unsigned(_)
                    | Value::BigUnsigned(_) => ColumnType::BigInteger,
                    Value::Float(_) | Value::Double(_) => ColumnType::Double,
                    Value::Decimal(_) | Value::BigDecimal(_) => ColumnType::Decimal(None),
                    _ => return Err("F() arithmetic requires numeric operands".into()),
                };
                if is_null(value) {
                    return Err("F() arithmetic constants cannot be NULL".into());
                }
                Ok((Expr::val(value.clone()).into(), ty))
            }
            LookupValue::List(_) => {
                Err("F() arithmetic requires scalar operands, not lists".into())
            }
        }
    }
}

fn alias(next_id: &mut usize, root_table: &str) -> String {
    loop {
        let name = format!("__djl{}", *next_id);
        *next_id += 1;
        if name != root_table {
            return name;
        }
    }
}

pub(crate) fn column(table: &str, model: Model, field: &str) -> SimpleExpr {
    Expr::col((
        Alias::new(table),
        Alias::new(&model.get_field(field).column_name),
    ))
    .into()
}

fn join_relation(
    statement: &mut SelectStatement,
    relation: &Relation,
    table: &str,
    next_id: &mut usize,
    root_table: &str,
) -> String {
    let mut source = column(table, relation.source, relation.source_field);
    if let Some(through) = &relation.through {
        let link = alias(next_id, root_table);
        statement.join_as(
            JoinType::LeftJoin,
            Alias::new(through.model.table_name()),
            Alias::new(&link),
            source.eq(column(&link, through.model, through.source_field)),
        );
        source = column(&link, through.model, through.target_field);
    }
    let target = alias(next_id, root_table);
    statement.join_as(
        JoinType::LeftJoin,
        Alias::new(relation.target.table_name()),
        Alias::new(&target),
        source.eq(column(&target, relation.target, relation.target_field)),
    );
    target
}

fn is_operator(name: &str) -> bool {
    matches!(
        name,
        "exact"
            | "iexact"
            | "contains"
            | "icontains"
            | "in"
            | "gt"
            | "gte"
            | "lt"
            | "lte"
            | "startswith"
            | "istartswith"
            | "endswith"
            | "iendswith"
            | "range"
            | "isnull"
            | "search"
            | "regex"
            | "iregex"
    )
}

fn is_text(ty: &ColumnType) -> bool {
    matches!(
        ty,
        ColumnType::Char(_) | ColumnType::String(_) | ColumnType::Text
    )
}

fn is_integer(ty: &ColumnType) -> bool {
    matches!(
        ty,
        ColumnType::TinyInteger
            | ColumnType::SmallInteger
            | ColumnType::Integer
            | ColumnType::BigInteger
            | ColumnType::TinyUnsigned
            | ColumnType::SmallUnsigned
            | ColumnType::Unsigned
            | ColumnType::BigUnsigned
    )
}

fn is_numeric(ty: &ColumnType) -> bool {
    is_integer(ty)
        || matches!(
            ty,
            ColumnType::Float | ColumnType::Double | ColumnType::Decimal(_) | ColumnType::Money(_)
        )
}

fn numeric_result(left: &ColumnType, right: &ColumnType) -> ColumnType {
    if is_float(left) || is_float(right) {
        ColumnType::Double
    } else if !is_integer(left) || !is_integer(right) {
        ColumnType::Decimal(None)
    } else {
        ColumnType::BigInteger
    }
}

fn is_float(ty: &ColumnType) -> bool {
    matches!(ty, ColumnType::Float | ColumnType::Double)
}

fn is_datetime(ty: &ColumnType) -> bool {
    matches!(
        ty,
        ColumnType::DateTime | ColumnType::Timestamp | ColumnType::TimestampWithTimeZone
    )
}

fn transform(
    expr: SimpleExpr,
    ty: &ColumnType,
    name: &str,
) -> Result<(SimpleExpr, ColumnType), String> {
    if name == "date" && is_datetime(ty) {
        return Ok((expr.cast_as(Alias::new("date")), ColumnType::Date));
    }
    if name == "time" && is_datetime(ty) {
        return Ok((expr.cast_as(Alias::new("time")), ColumnType::Time));
    }
    let part = match name {
        "year" | "month" | "day" | "week" | "week_day"
            if *ty == ColumnType::Date || is_datetime(ty) =>
        {
            if name == "week_day" {
                "DOW"
            } else {
                name
            }
        }
        "hour" | "minute" | "second" if *ty == ColumnType::Time || is_datetime(ty) => name,
        _ => {
            return Err(format!(
                "unknown or incompatible lookup/transform '{name}' for {ty:?}"
            ))
        }
    };
    // Interpolated tokens come from the whitelist above; field names remain
    // quoted identifiers and values remain bind parameters.
    let template = match name {
        "week_day" => "EXTRACT(DOW FROM $1) + 1".to_owned(),
        "second" => "FLOOR(EXTRACT(SECOND FROM $1))".to_owned(),
        _ => format!("EXTRACT({part} FROM $1)"),
    };
    Ok((Expr::cust_with_expr(template, expr), ColumnType::Integer))
}

fn is_null(value: &Value) -> bool {
    value == &value.as_null()
}

fn scalar(value: LookupValue) -> Result<Value, String> {
    match value {
        LookupValue::Scalar(value) => Ok(value),
        LookupValue::List(_) => {
            Err("expected a scalar value; lists are only valid for in and range".into())
        }
        LookupValue::Expression(_) => Err("expected a literal scalar value".into()),
    }
}

fn bind(value: Value, ty: &ColumnType) -> Result<SimpleExpr, String> {
    if is_null(&value) {
        return Err(
            "NULL is only valid for exact/iexact, isnull, or as an ignored in-list item".into(),
        );
    }
    let numeric = matches!(
        value,
        Value::TinyInt(_)
            | Value::SmallInt(_)
            | Value::Int(_)
            | Value::BigInt(_)
            | Value::TinyUnsigned(_)
            | Value::SmallUnsigned(_)
            | Value::Unsigned(_)
            | Value::BigUnsigned(_)
            | Value::Float(_)
            | Value::Double(_)
    );
    let valid = match ty {
        ColumnType::Char(_) | ColumnType::String(_) | ColumnType::Text => {
            matches!(value, Value::String(_) | Value::Char(_))
        }
        ColumnType::Boolean => matches!(value, Value::Bool(_)),
        ColumnType::TinyInteger
        | ColumnType::SmallInteger
        | ColumnType::Integer
        | ColumnType::BigInteger
        | ColumnType::TinyUnsigned
        | ColumnType::SmallUnsigned
        | ColumnType::Unsigned
        | ColumnType::BigUnsigned
        | ColumnType::Float
        | ColumnType::Double => numeric,
        ColumnType::Date => matches!(value, Value::String(_) | Value::ChronoDate(_)),
        ColumnType::Time => matches!(value, Value::String(_) | Value::ChronoTime(_)),
        ColumnType::DateTime | ColumnType::Timestamp | ColumnType::TimestampWithTimeZone => {
            matches!(
                value,
                Value::String(_)
                    | Value::ChronoDateTime(_)
                    | Value::ChronoDateTimeUtc(_)
                    | Value::ChronoDateTimeLocal(_)
                    | Value::ChronoDateTimeWithTimeZone(_)
            )
        }
        _ => true, // Additional SeaORM types can be supplied as an explicit Value.
    };
    if !valid {
        return Err(format!("value type is incompatible with {ty:?}"));
    }
    let temporal_cast = match ty {
        ColumnType::Date => Some("date"),
        ColumnType::Time => Some("time"),
        ColumnType::DateTime | ColumnType::Timestamp => Some("timestamp"),
        ColumnType::TimestampWithTimeZone => Some("timestamptz"),
        _ => None,
    };
    let value = match value {
        Value::Char(Some(value)) if is_text(ty) => Value::from(value.to_string()),
        other => other,
    };
    let is_string = matches!(value, Value::String(_));
    let expression: SimpleExpr = Expr::val(value).into();
    Ok(if let Some(cast) = temporal_cast.filter(|_| is_string) {
        expression.cast_as(Alias::new(cast))
    } else {
        expression
    })
}

fn compare(
    expr: SimpleExpr,
    ty: &ColumnType,
    op: &str,
    value: LookupValue,
) -> Result<SimpleExpr, String> {
    if op == "isnull" {
        return match scalar(value)? {
            Value::Bool(Some(true)) => Ok(expr.is_null()),
            Value::Bool(Some(false)) => Ok(expr.is_not_null()),
            _ => Err("isnull requires a boolean".into()),
        };
    }
    if op == "in" || op == "range" {
        let LookupValue::List(values) = value else {
            return Err(format!(
                "{op} requires a list (or a pair/inclusive range for range)"
            ));
        };
        if op == "range" {
            if values.len() != 2 {
                return Err("range requires exactly two inclusive bounds".into());
            }
            let mut values = values.into_iter();
            return Ok(expr.between(
                bind(values.next().unwrap(), ty)?,
                bind(values.next().unwrap(), ty)?,
            ));
        }
        let values = values
            .into_iter()
            .filter(|value| !is_null(value))
            .map(|value| bind(value, ty))
            .collect::<Result<Vec<_>, _>>()?;
        if values.is_empty() {
            return Ok(Expr::cust("FALSE"));
        }
        return Ok(expr.is_in(values));
    }
    let value = scalar(value)?;
    if (op == "exact" || op == "iexact") && is_null(&value) {
        return Ok(expr.is_null());
    }
    if matches!(
        op,
        "iexact"
            | "contains"
            | "icontains"
            | "startswith"
            | "istartswith"
            | "endswith"
            | "iendswith"
            | "search"
            | "regex"
            | "iregex"
    ) {
        if !is_text(ty) {
            return Err(format!("{op} requires a text field"));
        }
        let Value::String(Some(text)) = value else {
            return Err(format!("{op} requires a string value"));
        };
        if op == "search" {
            return Ok(Expr::cust_with_exprs(
                "to_tsvector(COALESCE($1, '')) @@ plainto_tsquery($2)",
                [expr, Expr::val(*text).into()],
            ));
        }
        if op == "regex" || op == "iregex" {
            return Ok(Expr::cust_with_exprs(
                if op == "regex" { "$1 ~ $2" } else { "$1 ~* $2" },
                [expr, Expr::val(*text).into()],
            ));
        }
        let escaped = text
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let pattern = match op {
            "contains" | "icontains" => format!("%{escaped}%"),
            "startswith" | "istartswith" => format!("{escaped}%"),
            "endswith" | "iendswith" => format!("%{escaped}"),
            _ => escaped,
        };
        return Ok(Expr::cust_with_exprs(
            if op.starts_with('i') {
                "$1 ILIKE $2 ESCAPE E'\\\\'"
            } else {
                "$1 LIKE $2 ESCAPE E'\\\\'"
            },
            [expr, Expr::val(pattern).into()],
        ));
    }
    let value = bind(value, ty)?;
    Ok(match op {
        "exact" => expr.eq(value),
        "gt" => expr.gt(value),
        "gte" => expr.gte(value),
        "lt" => expr.lt(value),
        "lte" => expr.lte(value),
        _ => return Err(format!("unknown lookup '{op}'")),
    })
}

fn compare_expression(
    left: SimpleExpr,
    left_type: &ColumnType,
    op: &str,
    right: SimpleExpr,
    right_type: &ColumnType,
) -> Result<SimpleExpr, String> {
    if matches!(op, "in" | "range" | "isnull") {
        return Err(format!(
            "{op} requires literal values, not an F() expression"
        ));
    }
    if matches!(
        op,
        "iexact"
            | "contains"
            | "icontains"
            | "startswith"
            | "istartswith"
            | "endswith"
            | "iendswith"
            | "regex"
            | "iregex"
            | "search"
    ) {
        if !is_text(left_type) || !is_text(right_type) {
            return Err(format!("{op} requires text fields on both sides"));
        }
        if op == "iexact" {
            return Ok(Expr::cust_with_exprs(
                "LOWER($1) = LOWER($2)",
                [left, right],
            ));
        }
        if op == "search" {
            return Ok(Expr::cust_with_exprs(
                "to_tsvector(COALESCE($1, '')) @@ plainto_tsquery($2)",
                [left, right],
            ));
        }
        if op == "regex" || op == "iregex" {
            return Ok(Expr::cust_with_exprs(
                if op == "regex" { "$1 ~ $2" } else { "$1 ~* $2" },
                [left, right],
            ));
        }
        // Escape the referenced value in SQL, before adding lookup wildcards.
        // CHR(92) avoids depending on PostgreSQL's string-literal escape setting.
        let escaped = Expr::cust_with_expr(
            "REPLACE(REPLACE(REPLACE($1, CHR(92), CHR(92) || CHR(92)), '%', CHR(92) || '%'), '_', CHR(92) || '_')",
            right,
        );
        let pattern = Expr::cust_with_expr(
            match op {
                "contains" | "icontains" => "('%' || $1 || '%')",
                "startswith" | "istartswith" => "($1 || '%')",
                "endswith" | "iendswith" => "('%' || $1)",
                _ => unreachable!("text lookups handled above"),
            },
            escaped,
        );
        return Ok(Expr::cust_with_exprs(
            if op.starts_with('i') {
                "$1 ILIKE $2 ESCAPE E'\\\\'"
            } else {
                "$1 LIKE $2 ESCAPE E'\\\\'"
            },
            [left, pattern],
        ));
    }
    let compatible = left_type == right_type
        || (is_numeric(left_type) && is_numeric(right_type))
        || (is_text(left_type) && is_text(right_type))
        || ((*left_type == ColumnType::Date || is_datetime(left_type))
            && (*right_type == ColumnType::Date || is_datetime(right_type)));
    if !compatible {
        return Err(format!(
            "incompatible field types: {left_type:?} and {right_type:?}"
        ));
    }
    Ok(match op {
        "exact" => left.eq(right),
        "gt" => left.gt(right),
        "gte" => left.gte(right),
        "lt" => left.lt(right),
        "lte" => left.lte(right),
        _ => return Err(format!("unknown lookup '{op}'")),
    })
}
