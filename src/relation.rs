use std::error::Error;
use std::fmt;

use crate::Model;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelationKind {
    BelongsTo,
    HasOne,
    HasMany,
    ManyToMany,
}

/// A resolved relationship. Field names refer to Rust fields; SQL uses each
/// field's actual SeaORM column name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relation {
    pub name: String,
    pub source: Model,
    pub target: Model,
    pub source_field: &'static str,
    pub target_field: &'static str,
    pub kind: RelationKind,
    pub through: Option<ThroughRelation>,
}

/// The two foreign-key fields on an explicit many-to-many intermediary model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThroughRelation {
    pub model: Model,
    pub source_field: &'static str,
    pub target_field: &'static str,
}

impl Relation {
    pub fn is_many(&self) -> bool {
        matches!(self.kind, RelationKind::HasMany | RelationKind::ManyToMany)
    }
}

#[doc(hidden)]
#[derive(Clone, Copy)]
pub enum RelationTarget {
    Label(&'static str),
    Typed(fn() -> Model),
}

#[doc(hidden)]
pub struct RelationSpec {
    pub name: &'static str,
    pub target: RelationTarget,
    pub field: &'static str,
    pub to_field: Option<&'static str>,
    pub related_name: Option<&'static str>,
    pub one_to_one: bool,
}

#[doc(hidden)]
pub struct ManyToManySpec {
    pub name: &'static str,
    pub target: RelationTarget,
    pub through: RelationTarget,
    pub from_field: &'static str,
    pub to_field: &'static str,
    pub related_name: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationPathError {
    pub path: String,
    pub model: &'static str,
    pub segment: String,
    pub reason: String,
}

impl fmt::Display for RelationPathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Invalid relation path '{}' at '{}.{}': {}",
            self.path, self.model, self.segment, self.reason
        )
    }
}

impl Error for RelationPathError {}
