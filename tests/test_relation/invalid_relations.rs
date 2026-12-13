use djorm::{Registry, RelationKind};

#[djorm::model(app = "registrycases", table = "targets")]
pub struct Target {
    pub value: String,
}

#[djorm::model(app = "registrycases", table = "missing_targets")]
pub struct MissingTarget {
    #[foreign_key("registrycases.Missing")]
    pub target_id: i64,
}

#[djorm::model(app = "registrycases", table = "missing_fields")]
pub struct MissingField {
    #[foreign_key(Target, to_field = "missing")]
    pub target_id: i64,
}

#[djorm::model(app = "registrycases", table = "nonunique_fields")]
pub struct NonUniqueField {
    #[foreign_key(Target, to_field = "value")]
    pub target_value: String,
}

#[djorm::model(app = "registrycases", table = "first_links")]
pub struct FirstLink {
    #[foreign_key(Target, related_name = "links")]
    pub target_id: i64,
}

#[djorm::model(app = "registrycases", table = "second_links")]
pub struct SecondLink {
    #[foreign_key(Target, related_name = "links")]
    pub target_id: i64,
}

#[djorm::model(app = "registrycases", table = "entries")]
pub struct Entry {
    #[foreign_key(Target)]
    pub target_id: i64,
}

#[djorm::model(app = "registrycases", table = "unidirectional")]
pub struct Unidirectional {
    #[foreign_key(Target, related_name = "+")]
    pub target_id: i64,
}

// These invalid declarations deliberately live in a separate test binary.
// Tests build isolated registries rather than initializing the global one.
#[test]
fn reports_unknown_targets_and_fields_and_nonunique_target_fields() {
    let error = Registry::from_models([MissingTarget::metadata()]).unwrap_err();
    assert!(error.to_string().contains("Missing"));
    let error = Registry::from_models([Target::metadata(), MissingField::metadata()]).unwrap_err();
    assert!(error.to_string().contains("unknown field"));
    let error =
        Registry::from_models([Target::metadata(), NonUniqueField::metadata()]).unwrap_err();
    assert!(error
        .to_string()
        .contains("must be a primary key or unique"));
}

#[test]
fn rejects_duplicate_reverse_relation_names() {
    let error = Registry::from_models([
        Target::metadata(),
        FirstLink::metadata(),
        SecondLink::metadata(),
    ])
    .unwrap_err();
    assert!(error.to_string().contains("duplicate relation 'links'"));
}

#[test]
fn supplies_default_reverse_names_and_can_suppress_reverse_access() {
    let registry = Registry::from_models([
        Target::metadata(),
        Entry::metadata(),
        Unidirectional::metadata(),
    ])
    .unwrap();
    let relations = registry.relations(Target::metadata());
    assert_eq!(relations.len(), 1);
    assert_eq!(relations[0].name, "entry_set");
    assert_eq!(relations[0].kind, RelationKind::HasMany);
    let sql = registry
        .objects(Entry::metadata())
        .select_related("target")
        .build(djorm::sea_orm::DbBackend::Postgres)
        .to_string();
    assert!(sql.contains("LEFT JOIN"));
}
