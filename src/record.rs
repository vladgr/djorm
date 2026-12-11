use std::collections::BTreeMap;

use sea_orm::sea_query::ValueType;
use sea_orm::{DbErr, Value};

use crate::{Model, RegisteredModel};

/// A dynamically loaded row with an explicit, eagerly populated relation cache.
/// Accessing the cache never performs a database query.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    model: Model,
    values: BTreeMap<&'static str, Value>,
    pub(crate) related: BTreeMap<String, Related>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Related {
    One(Option<Box<Record>>),
    Many(Vec<Record>),
}

impl Record {
    #[doc(hidden)]
    pub fn from_values(model: Model, values: Vec<Value>) -> Self {
        assert_eq!(
            model.fields().len(),
            values.len(),
            "model decoder field count mismatch"
        );
        Self {
            model,
            values: model
                .fields()
                .iter()
                .map(|field| field.name)
                .zip(values)
                .collect(),
            related: BTreeMap::new(),
        }
    }

    pub fn model(&self) -> Model {
        self.model
    }

    pub fn values(&self) -> &BTreeMap<&'static str, Value> {
        &self.values
    }

    #[track_caller]
    pub fn value(&self, field: &str) -> &Value {
        self.values
            .get(field)
            .unwrap_or_else(|| panic!("Model '{}' has no field '{field}'", self.model.label()))
    }

    pub fn try_get<T: ValueType>(&self, field: &str) -> Result<T, DbErr> {
        let value = self.values.get(field).ok_or_else(|| {
            DbErr::Custom(format!(
                "Model '{}' has no field '{field}'",
                self.model.label()
            ))
        })?;
        <T as ValueType>::try_from(value.clone()).map_err(|error| {
            DbErr::Type(format!(
                "Cannot read '{}.{field}': {error}",
                self.model.label()
            ))
        })
    }

    #[track_caller]
    pub fn get<T: ValueType>(&self, field: &str) -> T {
        self.try_get(field)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    #[track_caller]
    pub fn related(&self, name: &str) -> &Related {
        self.related
            .get(name)
            .unwrap_or_else(|| panic!("Relation '{}.{name}' was not loaded", self.model.label()))
    }

    /// Return the loaded single related object; `None` means a SQL NULL/missing
    /// related row. An unloaded relation or a collection is a runtime error.
    #[track_caller]
    pub fn related_one(&self, name: &str) -> Option<&Record> {
        match self.related(name) {
            Related::One(record) => record.as_deref(),
            Related::Many(_) => panic!("Relation '{}.{name}' is a collection", self.model.label()),
        }
    }

    #[track_caller]
    pub fn related_many(&self, name: &str) -> &[Record] {
        match self.related(name) {
            Related::Many(records) => records,
            Related::One(_) => panic!("Relation '{}.{name}' is single-valued", self.model.label()),
        }
    }

    pub fn is_loaded(&self, name: &str) -> bool {
        self.related.contains_key(name)
    }

    /// Recover the concrete SeaORM row while leaving the related cache on this
    /// record. A model/type mismatch is reported before decoding its fields.
    pub fn to_model<T: RegisteredModel>(&self) -> Result<T, DbErr> {
        if !self.model.is::<T>() {
            return Err(DbErr::Type(format!(
                "Cannot convert '{}' to '{}'",
                self.model.label(),
                T::model().label()
            )));
        }
        T::from_record(self)
    }
}
