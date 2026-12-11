use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::sync::OnceLock;

use crate::relation::RelationTarget;
use crate::{Model, QuerySet, Relation, RelationKind, RelationPathError, ThroughRelation};

#[doc(hidden)]
pub struct ModelRegistration {
    model: fn() -> Model,
}

impl ModelRegistration {
    pub const fn new(model: fn() -> Model) -> Self {
        Self { model }
    }
}

#[doc(hidden)]
pub struct AppRegistration {
    labels: &'static [&'static str],
}

impl AppRegistration {
    pub const fn new(labels: &'static [&'static str]) -> Self {
        Self { labels }
    }
}

inventory::collect!(ModelRegistration);
inventory::collect!(AppRegistration);

#[derive(Debug)]
pub struct App {
    label: &'static str,
    models: BTreeMap<&'static str, Model>,
}

impl App {
    pub fn label(&self) -> &'static str {
        self.label
    }

    /// Models in stable lookup-name order.
    pub fn models(&self) -> impl ExactSizeIterator<Item = Model> + '_ {
        self.models.values().copied()
    }
}

/// An immutable collection of apps and models. The global instance is lazy and
/// thread safe; an explicit registry is useful for isolated consumers and tests.
#[derive(Debug, Default)]
pub struct Registry {
    apps: BTreeMap<&'static str, App>,
    relations: BTreeMap<&'static str, Vec<Relation>>,
}

impl Registry {
    pub fn from_models(models: impl IntoIterator<Item = Model>) -> Result<Self, RegistryError> {
        let mut registry = Self::default();
        for model in models {
            registry.add_model(model)?;
        }
        registry.resolve_relations()?;
        Ok(registry)
    }

    /// Apps in stable label order, including empty apps discovered by `apps!()`.
    pub fn apps(&self) -> impl ExactSizeIterator<Item = &App> {
        self.apps.values()
    }

    pub fn models(&self) -> impl Iterator<Item = Model> + '_ {
        self.apps.values().flat_map(App::models)
    }

    pub fn objects(&self, model: Model) -> QuerySet<'_> {
        assert_eq!(
            self.get_model(model.app_label(), model.name()),
            model,
            "the model belongs to another registry"
        );
        QuerySet::new(self, model)
    }

    pub fn relations(&self, model: Model) -> &[Relation] {
        self.relations
            .get(model.label())
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Resolve every segment immediately, without making any database queries.
    pub fn resolve_path(
        &self,
        model: Model,
        path: &str,
        select_related: bool,
    ) -> Result<Vec<Relation>, RelationPathError> {
        let mut current = model;
        let mut resolved = Vec::new();
        for segment in path.split("__") {
            let error = |reason| RelationPathError {
                path: path.to_owned(),
                model: current.label(),
                segment: segment.to_owned(),
                reason,
            };
            if segment.is_empty() {
                return Err(error("path segments must not be empty".into()));
            }
            let relation = self
                .relations(current)
                .iter()
                .find(|relation| relation.name == segment)
                .ok_or_else(|| {
                    error(format!(
                        "unknown relation; available relations: [{}]",
                        self.relations(current)
                            .iter()
                            .map(|relation| relation.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ))
                })?;
            if select_related && relation.is_many() {
                return Err(error(
                    "select_related cannot follow a collection; use prefetch_related".into(),
                ));
            }
            resolved.push(relation.clone());
            current = relation.target;
        }
        Ok(resolved)
    }

    /// App labels are exact; model names are ASCII case insensitive, like Django.
    ///
    /// # Panics
    /// Panics with a lookup error when the app or model is not registered.
    #[track_caller]
    pub fn get_model(&self, app_name: &str, model_name: &str) -> Model {
        self.try_get_model(app_name, model_name)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    pub fn try_get_model(&self, app_name: &str, model_name: &str) -> Result<Model, LookupError> {
        let app = self
            .apps
            .get(app_name)
            .ok_or_else(|| LookupError::AppNotFound {
                app: app_name.to_owned(),
                available: self.apps.keys().copied().collect(),
            })?;
        app.models
            .get(model_name.to_ascii_lowercase().as_str())
            .copied()
            .ok_or_else(|| LookupError::ModelNotFound {
                app: app.label,
                model: model_name.to_owned(),
                available: app.models().map(Model::name).collect(),
            })
    }

    fn add_app(&mut self, label: &'static str) -> &mut App {
        self.apps.entry(label).or_insert_with(|| App {
            label,
            models: BTreeMap::new(),
        })
    }

    fn add_model(&mut self, model: Model) -> Result<(), RegistryError> {
        let app = self.add_app(model.app_label());
        if let Some(previous) = app.models.get(model.model_name()) {
            return Err(RegistryError {
                label: format!("{}.{}", model.app_label(), model.model_name()),
                first: previous.source(),
                second: model.source(),
                message: None,
            });
        }
        app.models.insert(model.model_name(), model);
        Ok(())
    }

    fn resolve_relations(&mut self) -> Result<(), RegistryError> {
        let models: Vec<_> = self.models().collect();
        for source in models {
            for spec in source.relation_specs() {
                let target = self.resolve_target(source, spec.target)?;
                let field = source
                    .fields()
                    .iter()
                    .find(|field| field.name == spec.field)
                    .ok_or_else(|| {
                        RegistryError::relation(
                            source,
                            format!("unknown foreign-key field '{}'", spec.field),
                        )
                    })?;
                let target_field = match spec.to_field {
                    Some(name) => target.fields().iter().find(|field| field.name == name),
                    None => target.fields().iter().find(|field| field.primary_key),
                }
                .ok_or_else(|| {
                    RegistryError::relation(
                        source,
                        format!(
                            "relation '{}' refers to an unknown field on '{}'",
                            spec.name,
                            target.label()
                        ),
                    )
                })?;
                if !target_field.primary_key && !target_field.unique {
                    return Err(RegistryError::relation(
                        source,
                        format!(
                            "target field '{}.{}' must be a primary key or unique",
                            target.label(),
                            target_field.name
                        ),
                    ));
                }
                self.add_relation(Relation {
                    name: spec.name.to_owned(),
                    source,
                    target,
                    source_field: field.name,
                    target_field: target_field.name,
                    kind: RelationKind::BelongsTo,
                    through: None,
                })?;
                if spec.related_name != Some("+") {
                    let reverse_name = spec.related_name.map(str::to_owned).unwrap_or_else(|| {
                        if spec.one_to_one || field.unique || field.primary_key {
                            source.model_name().to_owned()
                        } else {
                            format!("{}_set", source.model_name())
                        }
                    });
                    self.add_relation(Relation {
                        name: reverse_name,
                        source: target,
                        target: source,
                        source_field: target_field.name,
                        target_field: field.name,
                        kind: if spec.one_to_one || field.unique || field.primary_key {
                            RelationKind::HasOne
                        } else {
                            RelationKind::HasMany
                        },
                        through: None,
                    })?;
                }
            }
        }
        // Resolve intermediary foreign keys only after every ordinary relation
        // exists, independently of registration/declaration order.
        let models: Vec<_> = self.models().collect();
        for source in models {
            for spec in source.many_to_many_specs() {
                let target = self.resolve_target(source, spec.target)?;
                let through = self.resolve_target(source, spec.through)?;
                if spec.from_field == spec.to_field {
                    return Err(RegistryError::relation(
                        source,
                        "many_to_many requires two distinct intermediary foreign keys",
                    ));
                }
                let endpoint = |field, model| {
                    self.relations(through).iter().find(|relation| {
                        relation.kind == RelationKind::BelongsTo
                            && relation.source_field == field && relation.target == model
                    }).cloned().ok_or_else(|| RegistryError::relation(source,
                        format!("many_to_many '{}' requires '{}.{}' to be a foreign key to '{}'", spec.name, through.label(), field, model.label())))
                };
                let from = endpoint(spec.from_field, source)?;
                let to = endpoint(spec.to_field, target)?;
                self.add_relation(Relation {
                    name: spec.name.to_owned(),
                    source,
                    target,
                    source_field: from.target_field,
                    target_field: to.target_field,
                    kind: RelationKind::ManyToMany,
                    through: Some(ThroughRelation {
                        model: through,
                        source_field: from.source_field,
                        target_field: to.source_field,
                    }),
                })?;
                if spec.related_name != Some("+") {
                    self.add_relation(Relation {
                        name: spec
                            .related_name
                            .map(str::to_owned)
                            .unwrap_or_else(|| format!("{}_set", source.model_name())),
                        source: target,
                        target: source,
                        source_field: to.target_field,
                        target_field: from.target_field,
                        kind: RelationKind::ManyToMany,
                        through: Some(ThroughRelation {
                            model: through,
                            source_field: to.source_field,
                            target_field: from.source_field,
                        }),
                    })?;
                }
            }
        }
        for relations in self.relations.values_mut() {
            relations.sort_by(|a, b| a.name.cmp(&b.name));
        }
        Ok(())
    }

    fn resolve_target(
        &self,
        source: Model,
        target: RelationTarget,
    ) -> Result<Model, RegistryError> {
        match target {
            RelationTarget::Typed(target) => {
                let target = target();
                let registered = self
                    .try_get_model(target.app_label(), target.name())
                    .map_err(|error| RegistryError::relation(source, error.to_string()))?;
                if registered != target {
                    return Err(RegistryError::relation(
                        source,
                        "target Rust type does not match its registered model",
                    ));
                }
                Ok(target)
            }
            RelationTarget::Label("self") => Ok(source),
            RelationTarget::Label(label) => {
                let (app, name) = label.split_once('.').unwrap_or((source.app_label(), label));
                self.try_get_model(app, name)
                    .map_err(|error| RegistryError::relation(source, error.to_string()))
            }
        }
    }

    fn add_relation(&mut self, relation: Relation) -> Result<(), RegistryError> {
        let relations = self.relations.entry(relation.source.label()).or_default();
        if relations
            .iter()
            .any(|existing| existing.name == relation.name)
        {
            return Err(RegistryError::relation(
                relation.source,
                format!(
                    "duplicate relation '{}'; set distinct names/related_name values",
                    relation.name
                ),
            ));
        }
        relations.push(relation);
        Ok(())
    }

    fn discover() -> Result<Self, RegistryError> {
        // Inventory order is unspecified; sorting also makes duplicate errors stable.
        let mut models: Vec<_> = inventory::iter::<ModelRegistration>
            .into_iter()
            .map(|registration| (registration.model)())
            .collect();
        models.sort_by_key(|model| (model.app_label(), model.model_name(), model.source()));
        let mut registry = Self::from_models(models)?;
        for registration in inventory::iter::<AppRegistration> {
            for &label in registration.labels {
                registry.add_app(label);
            }
        }
        Ok(registry)
    }
}

static REGISTRY: OnceLock<Registry> = OnceLock::new();

/// Discover all models linked into this binary, once, without database access.
pub fn registry() -> &'static Registry {
    REGISTRY.get_or_init(|| Registry::discover().unwrap_or_else(|error| panic!("{error}")))
}

/// Return a model class descriptor, never an `Option`.
///
/// # Panics
/// Panics for an unknown app/model or a duplicate model registration.
#[track_caller]
pub fn get_model(app_name: &str, model_name: &str) -> Model {
    registry().get_model(app_name, model_name)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LookupError {
    AppNotFound {
        app: String,
        available: Vec<&'static str>,
    },
    ModelNotFound {
        app: &'static str,
        model: String,
        available: Vec<&'static str>,
    },
}

impl fmt::Display for LookupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AppNotFound { app, available } => write!(
                f,
                "App '{app}' is not registered. Available apps: [{}]",
                available.join(", ")
            ),
            Self::ModelNotFound {
                app,
                model,
                available,
            } => write!(
                f,
                "Model '{app}.{model}' is not registered. Available models in '{app}': [{}]",
                available.join(", ")
            ),
        }
    }
}

impl Error for LookupError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryError {
    pub label: String,
    pub first: &'static str,
    pub second: &'static str,
    message: Option<String>,
}

impl RegistryError {
    fn relation(source: Model, message: impl Into<String>) -> Self {
        Self {
            label: source.label().to_owned(),
            first: source.source(),
            second: source.source(),
            message: Some(message.into()),
        }
    }
}

impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(message) = &self.message {
            return write!(f, "Invalid relation on '{}': {message}", self.label);
        }
        write!(
            f,
            "Duplicate model '{}': '{}' and '{}' register the same app/model name",
            self.label, self.first, self.second
        )
    }
}

impl Error for RegistryError {}
