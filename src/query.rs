use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;

use sea_orm::sea_query::{Alias, Expr, ExprTrait, JoinType, Order, SelectStatement};
use sea_orm::{
    ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter, QueryOrder, QueryResult,
    QuerySelect, QueryTrait, Select, Statement, Value,
};

use crate::{
    Filter, FilterError, IntoFilter, Model, Record, RegisteredModel, Registry, Related, Relation,
};

/// Rust has no variadic methods: accept a single path, an array, a slice, or a
/// Vec<String>. Runtime-built paths and string literals use the same validator.
pub trait RelationPaths {
    fn into_paths(self) -> Vec<String>;
}

impl RelationPaths for &str {
    fn into_paths(self) -> Vec<String> {
        vec![self.to_owned()]
    }
}

impl RelationPaths for String {
    fn into_paths(self) -> Vec<String> {
        vec![self]
    }
}

impl RelationPaths for &String {
    fn into_paths(self) -> Vec<String> {
        vec![self.clone()]
    }
}

impl<S: AsRef<str>, const N: usize> RelationPaths for [S; N] {
    fn into_paths(self) -> Vec<String> {
        self.into_iter()
            .map(|path| path.as_ref().to_owned())
            .collect()
    }
}

impl<S: AsRef<str>> RelationPaths for Vec<S> {
    fn into_paths(self) -> Vec<String> {
        self.into_iter()
            .map(|path| path.as_ref().to_owned())
            .collect()
    }
}

impl<S: AsRef<str>> RelationPaths for &Vec<S> {
    fn into_paths(self) -> Vec<String> {
        self.as_slice().into_paths()
    }
}

impl<S: AsRef<str>> RelationPaths for &[S] {
    fn into_paths(self) -> Vec<String> {
        self.iter().map(|path| path.as_ref().to_owned()).collect()
    }
}

impl<S: AsRef<str>, const N: usize> RelationPaths for &[S; N] {
    fn into_paths(self) -> Vec<String> {
        self.as_slice().into_paths()
    }
}

/// Typed SeaORM queries stay typed until a dynamic eager-loading method is used.
#[derive(Clone, Debug)]
pub struct Manager<T: RegisteredModel> {
    select: Select<T::Entity>,
    next_lookup_id: usize,
}

impl<T: RegisteredModel> Manager<T> {
    pub fn new() -> Self {
        Self {
            select: T::Entity::find(),
            next_lookup_id: 0,
        }
    }

    pub fn sea_orm(self) -> Select<T::Entity> {
        self.select
    }

    pub fn dynamic(self) -> QuerySet<'static> {
        let mut query = crate::registry().objects(T::model());
        query.base = QueryTrait::into_query(self.select);
        query.next_lookup_id = self.next_lookup_id;
        query
    }

    /// Add a native condition, dynamic lookups, or a composed Q() expression.
    /// Invalid lookup paths and value shapes panic before database execution.
    #[track_caller]
    pub fn filter(self, filter: impl IntoFilter) -> Self {
        self.try_filter(filter)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    /// The fallible variant of filter(), preserving the typed row result.
    pub fn try_filter(mut self, filter: impl IntoFilter) -> Result<Self, FilterError> {
        match filter.into_filter() {
            Filter::Condition(condition) => {
                QueryTrait::query(&mut self.select).cond_where(condition);
            }
            lookups => crate::lookup::apply_filter(
                crate::registry(),
                T::model(),
                QueryTrait::query(&mut self.select),
                &mut self.next_lookup_id,
                lookups,
            )?,
        }
        Ok(self)
    }

    #[track_caller]
    pub fn select_related(self, paths: impl RelationPaths) -> QuerySet<'static> {
        self.dynamic().select_related(paths)
    }

    #[track_caller]
    pub fn prefetch_related(self, paths: impl RelationPaths) -> QuerySet<'static> {
        self.dynamic().prefetch_related(paths)
    }

    /// Evaluate using the application's shared PostgreSQL pool.
    pub async fn all(self) -> Result<Vec<T>, DbErr>
    where
        T::Entity: EntityTrait<Model = T>,
    {
        self.all_on(crate::db::get()?).await
    }

    /// Evaluate on an explicit connection or transaction, bypassing the default.
    pub async fn all_on<C: ConnectionTrait>(self, db: &C) -> Result<Vec<T>, DbErr>
    where
        T::Entity: EntityTrait<Model = T>,
    {
        ensure_postgres(db)?;
        self.select.all(db).await
    }

    /// Fetch at most one row using the application's shared PostgreSQL pool.
    pub async fn one(self) -> Result<Option<T>, DbErr>
    where
        T::Entity: EntityTrait<Model = T>,
    {
        self.one_on(crate::db::get()?).await
    }

    pub async fn one_on<C: ConnectionTrait>(self, db: &C) -> Result<Option<T>, DbErr>
    where
        T::Entity: EntityTrait<Model = T>,
    {
        ensure_postgres(db)?;
        self.select.one(db).await
    }
}

impl<T: RegisteredModel> Default for Manager<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: RegisteredModel> QueryTrait for Manager<T> {
    type QueryStatement = SelectStatement;
    fn query(&mut self) -> &mut SelectStatement {
        QueryTrait::query(&mut self.select)
    }
    fn as_query(&self) -> &SelectStatement {
        QueryTrait::as_query(&self.select)
    }
    fn into_query(self) -> SelectStatement {
        QueryTrait::into_query(self.select)
    }
}

impl<T: RegisteredModel> QueryFilter for Manager<T> {
    type QueryStatement = SelectStatement;
    fn query(&mut self) -> &mut SelectStatement {
        QueryTrait::query(&mut self.select)
    }
}

impl<T: RegisteredModel> QueryOrder for Manager<T> {
    type QueryStatement = SelectStatement;
    fn query(&mut self) -> &mut SelectStatement {
        QueryTrait::query(&mut self.select)
    }
}

impl<T: RegisteredModel> QuerySelect for Manager<T> {
    type QueryStatement = SelectStatement;
    fn query(&mut self) -> &mut SelectStatement {
        QueryTrait::query(&mut self.select)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Strategy {
    Join,
    Prefetch,
}

type LoadTree = BTreeMap<String, LoadNode>;

#[derive(Clone, Debug)]
struct LoadNode {
    relation: Relation,
    strategy: Strategy,
    children: LoadTree,
}

/// A lazy dynamic query. Relations are checked when requested; SQL is executed
/// only by all(), which returns rows with populated relation caches.
#[derive(Clone, Debug)]
pub struct QuerySet<'registry> {
    registry: &'registry Registry,
    model: Model,
    base: SelectStatement,
    loads: LoadTree,
    next_lookup_id: usize,
}

impl<'registry> QuerySet<'registry> {
    pub(crate) fn new(registry: &'registry Registry, model: Model) -> Self {
        Self {
            registry,
            model,
            base: model.select(),
            loads: LoadTree::new(),
            next_lookup_id: 0,
        }
    }

    #[track_caller]
    pub fn select_related(mut self, paths: impl RelationPaths) -> Self {
        self.add_paths(paths, Strategy::Join);
        self
    }

    #[track_caller]
    pub fn prefetch_related(mut self, paths: impl RelationPaths) -> Self {
        self.add_paths(paths, Strategy::Prefetch);
        self
    }

    #[track_caller]
    fn add_paths(&mut self, paths: impl RelationPaths, strategy: Strategy) {
        for path in paths.into_paths() {
            let resolved = self
                .registry
                .resolve_path(self.model, &path, strategy == Strategy::Join)
                .unwrap_or_else(|error| panic!("{error}"));
            insert_path(&mut self.loads, &resolved, strategy);
        }
    }

    /// Add native conditions, dynamic lookups, or Q() expressions, sharing joins
    /// within this filter call.
    /// This validates the lookups immediately and does not execute SQL.
    #[track_caller]
    pub fn filter(self, filter: impl IntoFilter) -> Self {
        self.try_filter(filter)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    /// Return path/type/shape errors instead of panicking during construction.
    pub fn try_filter(mut self, filter: impl IntoFilter) -> Result<Self, FilterError> {
        crate::lookup::apply_filter(
            self.registry,
            self.model,
            &mut self.base,
            &mut self.next_lookup_id,
            filter,
        )?;
        Ok(self)
    }

    /// Collection lookups can produce several rows for the same root model.
    pub fn distinct(mut self) -> Self {
        self.base.distinct();
        self
    }

    pub fn limit(mut self, limit: u64) -> Self {
        self.base.limit(limit);
        self
    }

    pub fn offset(mut self, offset: u64) -> Self {
        self.base.offset(offset);
        self
    }

    #[track_caller]
    pub fn order_by(mut self, field: &str, order: Order) -> Self {
        let field = self.model.get_field(field);
        self.base.order_by(
            (
                Alias::new(self.model.table_name()),
                Alias::new(&field.column_name),
            ),
            order,
        );
        self
    }

    /// Inspect the primary SQL query. Prefetch queries depend on fetched keys and
    /// are created later, in batches, when the queryset is evaluated.
    pub fn build(&self, backend: DbBackend) -> Statement {
        assert_eq!(
            backend,
            DbBackend::Postgres,
            "Djorm supports PostgreSQL only"
        );
        backend.build(&plan(self.model, self.base.clone(), &self.loads).statement)
    }

    /// Return the primary PostgreSQL SQL with parameter values rendered as SQL
    /// literals, without executing the query. Prefetch queries require fetched
    /// keys and are generated only during evaluation.
    pub fn query(&self) -> String {
        self.build(DbBackend::Postgres).to_string()
    }

    /// Evaluate the entire eager-loading plan on the shared PostgreSQL pool.
    pub async fn all(&self) -> Result<Vec<Record>, DbErr> {
        self.all_on(crate::db::get()?).await
    }

    /// Every statement, including nested prefetches, uses this connection. Pass
    /// a DatabaseTransaction to keep the whole loading plan in a transaction.
    pub async fn all_on<C: ConnectionTrait>(&self, db: &C) -> Result<Vec<Record>, DbErr> {
        ensure_postgres(db)?;
        fetch(self.model, self.base.clone(), &self.loads, db).await
    }
}

fn ensure_postgres<C: ConnectionTrait>(db: &C) -> Result<(), DbErr> {
    if db.get_database_backend() != DbBackend::Postgres {
        return Err(DbErr::Custom("Djorm supports PostgreSQL only".into()));
    }
    Ok(())
}

fn insert_path(tree: &mut LoadTree, path: &[Relation], strategy: Strategy) {
    if let Some((relation, rest)) = path.split_first() {
        let node = tree
            .entry(relation.name.clone())
            .or_insert_with(|| LoadNode {
                relation: relation.clone(),
                strategy,
                children: LoadTree::new(),
            });
        // A JOIN satisfies a prefetch request for the same edge.
        if strategy == Strategy::Join {
            node.strategy = Strategy::Join;
        }
        insert_path(&mut node.children, rest, strategy);
    }
}

struct Projection {
    model: Model,
    columns: Vec<String>,
    joined: Vec<(String, Projection)>,
}

struct Plan {
    statement: SelectStatement,
    projection: Projection,
}

fn plan(model: Model, mut statement: SelectStatement, loads: &LoadTree) -> Plan {
    statement.clear_selects();
    let mut next_id = 1;
    let projection = project(
        model,
        model.table_name(),
        0,
        &mut statement,
        loads,
        &mut next_id,
        model.table_name(),
    );
    Plan {
        statement,
        projection,
    }
}

fn project(
    model: Model,
    table: &str,
    id: usize,
    statement: &mut SelectStatement,
    loads: &LoadTree,
    next_id: &mut usize,
    root_table: &str,
) -> Projection {
    // Short numeric aliases also work with PostgreSQL's 63-byte identifier limit.
    let columns: Vec<_> = model
        .fields()
        .iter()
        .enumerate()
        .map(|(index, _)| format!("__dj{id}_{index}"))
        .collect();
    for (index, alias) in columns.iter().enumerate() {
        statement.expr_as(model.select_expression(index, table), Alias::new(alias));
    }
    let mut joined = Vec::new();
    for node in loads
        .values()
        .filter(|node| node.strategy == Strategy::Join)
    {
        let relation = &node.relation;
        let mut alias = format!("__dj{}", *next_id);
        while alias == root_table {
            *next_id += 1;
            alias = format!("__dj{}", *next_id);
        }
        let child_id = *next_id;
        *next_id += 1;
        statement.join_as(
            JoinType::LeftJoin,
            Alias::new(relation.target.table_name()),
            Alias::new(&alias),
            Expr::col((
                Alias::new(table),
                Alias::new(&relation.source.get_field(relation.source_field).column_name),
            ))
            .equals((
                Alias::new(&alias),
                Alias::new(&relation.target.get_field(relation.target_field).column_name),
            )),
        );
        let child = project(
            relation.target,
            &alias,
            child_id,
            statement,
            &node.children,
            next_id,
            root_table,
        );
        joined.push((relation.name.clone(), child));
    }
    Projection {
        model,
        columns,
        joined,
    }
}

fn hydrate(projection: &Projection, row: &QueryResult) -> Result<Option<Record>, DbErr> {
    let Some(mut record) = projection.model.decode(row, &projection.columns)? else {
        return Ok(None);
    };
    for (name, child) in &projection.joined {
        record.related.insert(
            name.clone(),
            Related::One(hydrate(child, row)?.map(Box::new)),
        );
    }
    Ok(Some(record))
}

async fn fetch<C: ConnectionTrait>(
    model: Model,
    base: SelectStatement,
    loads: &LoadTree,
    db: &C,
) -> Result<Vec<Record>, DbErr> {
    let plan = plan(model, base, loads);
    let rows = db
        .query_all(DbBackend::Postgres.build(&plan.statement))
        .await?;
    let mut records = Vec::with_capacity(rows.len());
    for row in rows {
        records.push(hydrate(&plan.projection, &row)?.ok_or_else(|| {
            DbErr::Custom(format!(
                "Root row '{}' has a NULL primary key",
                model.label()
            ))
        })?);
    }
    load_children(records.iter_mut().collect(), loads, db).await?;
    Ok(records)
}

type LoadFuture<'a> = Pin<Box<dyn Future<Output = Result<(), DbErr>> + Send + 'a>>;

fn load_children<'a, C: ConnectionTrait + 'a>(
    mut parents: Vec<&'a mut Record>,
    tree: &'a LoadTree,
    db: &'a C,
) -> LoadFuture<'a> {
    Box::pin(async move {
        for node in tree.values() {
            if node.strategy == Strategy::Join {
                let children = parents
                    .iter_mut()
                    .filter_map(|parent| match parent.related.get_mut(&node.relation.name) {
                        Some(Related::One(record)) => record.as_deref_mut(),
                        _ => None,
                    })
                    .collect();
                load_children(children, &node.children, db).await?;
                continue;
            }
            let relation = &node.relation;
            let mut seen = HashSet::new();
            let keys: Vec<_> = parents
                .iter()
                .filter_map(|parent| key(parent.value(relation.source_field)))
                .filter(|value| seen.insert(value.clone()))
                .collect();
            let mut groups: HashMap<Value, Vec<Record>> = HashMap::new();
            if relation.through.is_some() {
                groups = prefetch_many_to_many(relation, &keys, &node.children, db).await?;
            }
            // Bound the number of parameters well below PostgreSQL's limit.
            for batch in keys.chunks(1000).filter(|_| relation.through.is_none()) {
                let mut query = relation.target.select();
                query.and_where(
                    Expr::col((
                        Alias::new(relation.target.table_name()),
                        Alias::new(&relation.target.get_field(relation.target_field).column_name),
                    ))
                    .is_in(batch.iter().cloned()),
                );
                let records = fetch(relation.target, query, &node.children, db).await?;
                for record in records {
                    if let Some(value) = key(record.value(relation.target_field)) {
                        groups.entry(value).or_default().push(record);
                    }
                }
            }
            for parent in &mut parents {
                let records = key(parent.value(relation.source_field))
                    .and_then(|value| groups.get(&value))
                    .cloned()
                    .unwrap_or_default();
                let loaded = if relation.is_many() {
                    Related::Many(records)
                } else {
                    if records.len() > 1 {
                        return Err(DbErr::Custom(format!(
                            "Single-valued relation '{}.{}' returned multiple rows",
                            relation.source.label(),
                            relation.name
                        )));
                    }
                    Related::One(records.into_iter().next().map(Box::new))
                };
                parent.related.insert(relation.name.clone(), loaded);
            }
        }
        Ok(())
    })
}

async fn prefetch_many_to_many<C: ConnectionTrait>(
    relation: &Relation,
    keys: &[Value],
    children: &LoadTree,
    db: &C,
) -> Result<HashMap<Value, Vec<Record>>, DbErr> {
    let through = relation
        .through
        .as_ref()
        .expect("many-to-many intermediary");
    let mut links = Vec::new();
    let empty = LoadTree::new();
    for batch in keys.chunks(1000) {
        let mut query = through.model.select();
        query.and_where(
            crate::lookup::column(
                through.model.table_name(),
                through.model,
                through.source_field,
            )
            .is_in(batch.iter().cloned()),
        );
        links.extend(fetch(through.model, query, &empty, db).await?);
    }
    let mut seen = HashSet::new();
    let targets: Vec<_> = links
        .iter()
        .filter_map(|record| key(record.value(through.target_field)))
        .filter(|value| seen.insert(value.clone()))
        .collect();
    let mut records = HashMap::new();
    for batch in targets.chunks(1000) {
        let mut query = relation.target.select();
        query.and_where(
            crate::lookup::column(
                relation.target.table_name(),
                relation.target,
                relation.target_field,
            )
            .is_in(batch.iter().cloned()),
        );
        for record in fetch(relation.target, query, children, db).await? {
            if let Some(value) = key(record.value(relation.target_field)) {
                records.insert(value, record);
            }
        }
    }
    let mut groups = HashMap::<Value, Vec<Record>>::new();
    for link in links {
        if let (Some(source), Some(target)) = (
            key(link.value(through.source_field)),
            key(link.value(through.target_field)),
        ) {
            if let Some(record) = records.get(&target) {
                groups.entry(source).or_default().push(record.clone());
            }
        }
    }
    Ok(groups)
}

fn key(value: &Value) -> Option<Value> {
    if value == &value.as_null() {
        return None;
    }
    // PostgreSQL can join integer keys of different widths. Normalize cache keys
    // too, so a valid SQL match is also matched during batched prefetch assembly.
    Some(match value {
        Value::TinyInt(Some(value)) => Value::BigInt(Some(i64::from(*value))),
        Value::SmallInt(Some(value)) => Value::BigInt(Some(i64::from(*value))),
        Value::Int(Some(value)) => Value::BigInt(Some(i64::from(*value))),
        Value::TinyUnsigned(Some(value)) => Value::BigInt(Some(i64::from(*value))),
        Value::SmallUnsigned(Some(value)) => Value::BigInt(Some(i64::from(*value))),
        Value::Unsigned(Some(value)) => Value::BigInt(Some(i64::from(*value))),
        Value::BigUnsigned(Some(value)) if *value <= i64::MAX as u64 => {
            Value::BigInt(Some(*value as i64))
        }
        _ => value.clone(),
    })
}
