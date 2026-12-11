use std::any::TypeId;
use std::fmt;

use sea_orm::sea_query::{Alias, Expr, Iden, Query, SelectStatement, SimpleExpr};
use sea_orm::{
    ColumnTrait, ColumnType, DbErr, EntityName, EntityTrait, Iterable, ModelTrait, QueryResult,
};

use crate::relation::{ManyToManySpec, RelationSpec};
use crate::{QuerySet, Record};

/// A concrete SeaORM row type participating in Djorm's model registry.
pub trait RegisteredModel: ModelTrait + 'static {
    fn model() -> Model;

    #[doc(hidden)]
    fn decode(row: &QueryResult, columns: &[String]) -> Result<Option<Record>, DbErr>;

    fn from_record(record: &Record) -> Result<Self, DbErr>;
}

/// Database field metadata, derived from the generated SeaORM column.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: &'static str,
    pub column_name: String,
    pub column_type: ColumnType,
    pub nullable: bool,
    pub unique: bool,
    pub primary_key: bool,
    pub auto_increment: bool,
}

impl Field {
    #[doc(hidden)]
    pub fn from_column<C: ColumnTrait>(
        name: &'static str,
        column: C,
        primary_key: bool,
        auto_increment: bool,
    ) -> Self {
        let definition = column.def();
        Self {
            name,
            column_name: Iden::to_string(&column),
            column_type: definition.get_column_type().clone(),
            nullable: definition.is_null(),
            unique: definition.is_unique(),
            primary_key,
            auto_increment,
        }
    }
}

/// A model class descriptor, analogous to the class returned by Django's
/// `apps.get_model`. This describes a model; it is not a database row.
#[derive(Clone, Copy)]
pub struct Model {
    definition: &'static ModelDefinition,
}

impl Model {
    #[doc(hidden)]
    pub const fn from_definition(definition: &'static ModelDefinition) -> Self {
        Self { definition }
    }

    pub fn of<T: RegisteredModel>() -> Self {
        T::model()
    }

    pub fn app_label(self) -> &'static str {
        self.definition.app_label
    }

    /// The Rust model name, for example `Article`.
    pub fn name(self) -> &'static str {
        self.definition.name
    }

    /// The case-insensitive lookup key, for example `article`.
    pub fn model_name(self) -> &'static str {
        &self.definition.model_name
    }

    /// A Django-style label, for example `core.Article`.
    pub fn label(self) -> &'static str {
        &self.definition.label
    }

    pub fn table_name(self) -> &'static str {
        &self.definition.table_name
    }

    pub fn fields(self) -> &'static [Field] {
        &self.definition.fields
    }

    #[track_caller]
    pub fn get_field(self, name: &str) -> &'static Field {
        self.fields()
            .iter()
            .find(|field| field.name == name)
            .unwrap_or_else(|| panic!("Model '{}' has no field '{name}'", self.label()))
    }

    pub fn is<T: RegisteredModel>(self) -> bool {
        self.definition.type_id == TypeId::of::<T>()
    }

    pub fn objects(self) -> QuerySet<'static> {
        crate::registry().objects(self)
    }

    /// Build a dynamic SELECT using the same columns and table as SeaORM.
    /// For eager loading and execution, use `objects()`.
    pub fn select(self) -> SelectStatement {
        Query::select()
            .columns(
                self.fields()
                    .iter()
                    .map(|field| Alias::new(field.column_name.as_str())),
            )
            .from(Alias::new(self.table_name()))
            .to_owned()
    }

    pub(crate) fn source(self) -> &'static str {
        self.definition.source
    }

    pub(crate) fn relation_specs(self) -> &'static [RelationSpec] {
        &self.definition.relations
    }

    pub(crate) fn many_to_many_specs(self) -> &'static [ManyToManySpec] {
        &self.definition.many_to_many
    }

    pub(crate) fn decode(
        self,
        row: &QueryResult,
        columns: &[String],
    ) -> Result<Option<Record>, DbErr> {
        (self.definition.decode)(row, columns)
    }

    pub(crate) fn select_expression(self, field: usize, table: &str) -> SimpleExpr {
        (self.definition.select_expression)(field, table)
    }

    #[track_caller]
    pub fn primary_key(self) -> &'static Field {
        self.fields()
            .iter()
            .find(|field| field.primary_key)
            .unwrap_or_else(|| panic!("Model '{}' has no primary key", self.label()))
    }
}

impl fmt::Debug for Model {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Model")
            .field("label", &self.label())
            .field("table_name", &self.table_name())
            .field("fields", &self.fields())
            .finish()
    }
}

impl PartialEq for Model {
    fn eq(&self, other: &Self) -> bool {
        self.definition.type_id == other.definition.type_id
    }
}

impl Eq for Model {}

#[doc(hidden)]
pub struct ModelDefinition {
    app_label: &'static str,
    name: &'static str,
    model_name: String,
    label: String,
    table_name: String,
    source: &'static str,
    type_id: TypeId,
    fields: Vec<Field>,
    relations: Vec<RelationSpec>,
    many_to_many: Vec<ManyToManySpec>,
    decode: fn(&QueryResult, &[String]) -> Result<Option<Record>, DbErr>,
    select_expression: fn(usize, &str) -> SimpleExpr,
}

impl ModelDefinition {
    pub fn new<T: RegisteredModel>(
        app_label: &'static str,
        name: &'static str,
        source: &'static str,
        fields: Vec<Field>,
        relations: Vec<RelationSpec>,
        many_to_many: Vec<ManyToManySpec>,
    ) -> Self {
        Self {
            app_label,
            name,
            model_name: name.to_ascii_lowercase(),
            label: format!("{app_label}.{name}"),
            table_name: T::Entity::default().table_name().to_owned(),
            source,
            type_id: TypeId::of::<T>(),
            fields,
            relations,
            many_to_many,
            decode: T::decode,
            select_expression: select_expression::<T>,
        }
    }
}

fn select_expression<T: RegisteredModel>(field: usize, table: &str) -> SimpleExpr {
    let column = <T::Entity as EntityTrait>::Column::iter()
        .nth(field)
        .expect("model field and SeaORM column order must match");
    column.select_as(Expr::col((Alias::new(table), column)))
}

/// Infer the app label from `...::apps::<app>::models::...`.
#[doc(hidden)]
#[track_caller]
pub fn app_label(module_path: &'static str) -> &'static str {
    let parts: Vec<_> = module_path.split("::").collect();
    for part in parts.windows(3) {
        if part[0] == "apps" && part[2] == "models" {
            return part[1].strip_prefix("r#").unwrap_or(part[1]);
        }
    }
    panic!(
        "Model '{module_path}' must be inside apps::<app>::models; \
         alternatively specify #[model(app = \"app_name\", table = \"table_name\")]"
    );
}
