use djorm::{Registry, RelationKind};

#[djorm::model(app = "m2mvalidation", table = "teams")]
#[many_to_many(Member, name = "members", through = Membership,
    from_field = "team_id", to_field = "member_id")]
#[many_to_many(Member, name = "private_members", through = Membership,
    from_field = "team_id", to_field = "member_id", related_name = "+")]
pub struct Team {}

#[djorm::model(app = "m2mvalidation", table = "members")]
pub struct Member {}

#[djorm::model(app = "m2mvalidation", table = "memberships")]
pub struct Membership {
    #[foreign_key(Team, related_name = "+")]
    pub team_id: i64,
    #[foreign_key(Member, related_name = "+")]
    pub member_id: i64,
}

#[djorm::model(app = "m2mvalidation", table = "unknown_target")]
#[many_to_many("Missing", name = "members", through = Membership,
    from_field = "team_id", to_field = "member_id")]
pub struct UnknownTarget {}

#[djorm::model(app = "m2mvalidation", table = "unknown_through")]
#[many_to_many(
    Member,
    name = "members",
    through = "Missing",
    from_field = "team_id",
    to_field = "member_id"
)]
pub struct UnknownThrough {}

#[djorm::model(app = "m2mvalidation", table = "same_fields")]
#[many_to_many(
    Member,
    name = "members",
    through = "self",
    from_field = "member_id",
    to_field = "member_id"
)]
pub struct SameFields {}

#[djorm::model(app = "m2mvalidation", table = "wrong_endpoint")]
#[many_to_many(Member, name = "members", through = Membership,
    from_field = "team_id", to_field = "member_id")]
pub struct WrongEndpoint {}

#[djorm::model(app = "m2mvalidation", table = "missing_field")]
#[many_to_many(
    Member,
    name = "members",
    through = "self",
    from_field = "missing",
    to_field = "member_id"
)]
pub struct MissingField {
    pub member_id: i64, // A plain scalar is also not a declared foreign key.
}

#[djorm::model(app = "m2mvalidation", table = "duplicates")]
#[many_to_many(Member, name = "members", through = DuplicateLink,
    from_field = "source_id", to_field = "member_id", related_name = "+")]
#[many_to_many(Member, name = "members", through = DuplicateLink,
    from_field = "source_id", to_field = "member_id", related_name = "+")]
pub struct Duplicate {}

#[djorm::model(app = "m2mvalidation", table = "duplicate_links")]
pub struct DuplicateLink {
    #[foreign_key(Duplicate, related_name = "+")]
    pub source_id: i64,
    #[foreign_key(Member, related_name = "+")]
    pub member_id: i64,
}

#[test]
fn supplies_default_reverse_access_after_resolving_intermediary_foreign_keys() {
    let registry =
        Registry::from_models([Membership::metadata(), Member::metadata(), Team::metadata()])
            .unwrap();
    let reverse = registry
        .resolve_path(Member::metadata(), "team_set", false)
        .unwrap();
    assert_eq!(reverse[0].kind, RelationKind::ManyToMany);
    assert_eq!(
        reverse[0].through.as_ref().unwrap().source_field,
        "member_id"
    );
    assert_eq!(registry.relations(Member::metadata()).len(), 1);
    assert!(registry
        .resolve_path(Team::metadata(), "private_members", false)
        .is_ok());
    let sql = registry
        .objects(Member::metadata())
        .filter(("team_set__pk", 3))
        .build(djorm::sea_orm::DbBackend::Postgres)
        .sql;
    assert_eq!(sql.matches("LEFT JOIN").count(), 2);
}

#[test]
fn reports_unknown_models_and_invalid_intermediary_declarations() {
    for (models, expected) in [
        (vec![UnknownTarget::metadata()], "Missing"),
        (
            vec![UnknownThrough::metadata(), Member::metadata()],
            "Missing",
        ),
        (
            vec![SameFields::metadata(), Member::metadata()],
            "distinct intermediary foreign keys",
        ),
        (
            vec![MissingField::metadata(), Member::metadata()],
            "foreign key",
        ),
        (
            vec![
                WrongEndpoint::metadata(),
                Team::metadata(),
                Member::metadata(),
                Membership::metadata(),
            ],
            "WrongEndpoint",
        ),
    ] {
        let error = Registry::from_models(models).unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");
    }
}

#[test]
fn duplicate_m2m_names_are_rejected() {
    let error = Registry::from_models([
        Duplicate::metadata(),
        DuplicateLink::metadata(),
        Member::metadata(),
    ])
    .unwrap_err();
    assert!(error.to_string().contains("duplicate relation 'members'"));
}
