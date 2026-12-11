use std::collections::BTreeMap;

use djorm::sea_orm::{DbBackend, MockDatabase, QueryTrait, Value};
use djorm::{get_model, registry, RelationKind};

mod models {
    #[djorm::model(app = "relations", table = "countries")]
    pub struct Country {
        pub name: String,
    }

    #[djorm::model(app = "relations", table = "companies")]
    pub struct Company {
        pub name: String,
        #[foreign_key("relations.Country", related_name = "companies")]
        pub country_id: i64,
    }

    #[djorm::model(app = "relations", table = "users")]
    pub struct User {
        pub name: String,
        #[foreign_key("relations.Company", related_name = "users")]
        pub company_id: Option<i64>,
    }

    #[djorm::model(app = "relations", table = "articles")]
    pub struct Article {
        pub title: String,
        #[foreign_key(User, related_name = "articles")]
        pub author_id: i64,
        #[foreign_key("relations.User", related_name = "reviewed_articles")]
        pub reviewer_id: Option<i64>,
    }

    #[djorm::model(app = "relations", table = "profiles")]
    pub struct Profile {
        #[one_to_one(User, related_name = "profile")]
        pub user_id: i64,
        pub bio: String,
    }

    #[djorm::model(app = "relations", table = "nodes")]
    pub struct Node {
        #[foreign_key("self", related_name = "children")]
        pub parent_id: Option<i64>,
    }

    #[djorm::model(app = "relations", table = "editions")]
    pub struct Edition {
        #[primary_key]
        pub code: String,
    }

    #[djorm::model(app = "relations", table = "references")]
    pub struct Reference {
        #[foreign_key(
            "relations.Edition",
            name = "edition",
            to_field = "code",
            related_name = "references"
        )]
        pub edition_code: String,
    }

    #[djorm::model(app = "relations", table = "legacy_articles")]
    pub struct LegacyArticle {
        #[foreign_key(User, related_name = "legacy_articles")]
        pub author_id: i32,
    }

    #[djorm::model(app = "relations", table = "renamed_articles")]
    pub struct RenamedArticle {
        #[foreign_key(User, related_name = "renamed_articles")]
        #[sea_orm(column_name = "writer", enum_name = "Writer")]
        pub author_id: i64,
    }

    #[djorm::model(app = "relations", table = "__dj1")]
    pub struct AliasCollision {
        #[foreign_key(Country, related_name = "+")]
        pub country_id: i64,
    }
}

use models::{
    AliasCollision, Article, Country, Edition, LegacyArticle, Node, Profile, Reference,
    RenamedArticle, User,
};

fn row(groups: &[(usize, Vec<Value>)]) -> BTreeMap<String, Value> {
    groups
        .iter()
        .flat_map(|(id, values)| {
            values
                .iter()
                .enumerate()
                .map(move |(index, value)| (format!("__dj{id}_{index}"), value.clone()))
        })
        .collect()
}

fn user(id: i64, company: Option<i64>) -> Vec<Value> {
    vec![id.into(), format!("User {id}").into(), company.into()]
}

fn article(id: i64, author: i64, reviewer: Option<i64>) -> Vec<Value> {
    vec![
        id.into(),
        format!("Article {id}").into(),
        author.into(),
        reviewer.into(),
    ]
}

#[test]
fn resolves_forward_reverse_and_one_to_one_metadata() {
    let relation = registry()
        .resolve_path(Article::metadata(), "author__company__country", true)
        .unwrap();
    assert_eq!(relation.len(), 3);
    assert_eq!(relation[0].target, User::metadata());
    assert_eq!(relation[2].target, Country::metadata());
    let reverse = registry()
        .resolve_path(User::metadata(), "articles", false)
        .unwrap();
    assert_eq!(reverse[0].kind, RelationKind::HasMany);
    let profile = registry()
        .resolve_path(User::metadata(), "profile", true)
        .unwrap();
    assert_eq!(profile[0].kind, RelationKind::HasOne);
    assert!(Profile::metadata().get_field("user_id").unique);
}

#[test]
fn validates_every_path_segment_and_rejects_collection_joins() {
    for path in [
        "",
        "author__",
        "__author",
        "author____company",
        "author__missing",
        "title",
        "Author",
    ] {
        assert!(
            registry()
                .resolve_path(Article::metadata(), path, false)
                .is_err(),
            "{path}"
        );
    }
    let error = registry()
        .resolve_path(User::metadata(), "articles__author", true)
        .unwrap_err();
    assert!(error.to_string().contains("use prefetch_related"));
}

#[test]
fn accepts_borrowed_runtime_paths_and_keeps_query_clones_independent() {
    let paths = vec!["author".to_owned(), "author__company".to_owned()];
    let base = get_model("relations", "Article").objects();
    let loaded = base.clone().select_related(&paths);
    assert_eq!(
        loaded
            .build(DbBackend::Postgres)
            .to_string()
            .matches("LEFT JOIN")
            .count(),
        2
    );
    assert!(!base.build(DbBackend::Postgres).to_string().contains("JOIN"));
}

#[test]
#[should_panic(expected = "Invalid relation path 'author__compny'")]
fn invalid_dynamic_path_panics_before_database_access() {
    get_model("relations", "Article")
        .objects()
        .select_related("author__compny");
}

#[test]
fn builds_three_joins_with_shared_prefixes_and_short_aliases() {
    let query = Article::objects().select_related([
        "author",
        "author__company",
        "author__company__country",
        "author__company",
    ]);
    let sql = query.build(DbBackend::Postgres).to_string();
    assert_eq!(sql.matches("LEFT JOIN").count(), 3);
    assert!(
        sql.contains(r#"LEFT JOIN "users" AS "__dj1" ON "articles"."author_id" = "__dj1"."id""#)
    );
    assert!(
        sql.contains(r#"LEFT JOIN "companies" AS "__dj2" ON "__dj1"."company_id" = "__dj2"."id""#)
    );
    assert!(sql.contains(r#"LEFT JOIN "countries" AS "__dj3""#));
    let dynamic = get_model("relations", "Article")
        .objects()
        .select_related("author__company__country");
    assert_eq!(sql, dynamic.build(DbBackend::Postgres).to_string());
}

#[test]
fn repeated_target_tables_and_self_relations_use_distinct_aliases() {
    let sql = Article::objects()
        .select_related(["author", "reviewer"])
        .build(DbBackend::Postgres)
        .to_string();
    assert_eq!(sql.matches("LEFT JOIN \"users\"").count(), 2);
    let sql = Node::objects()
        .select_related("parent__parent__parent")
        .build(DbBackend::Postgres)
        .to_string();
    assert_eq!(sql.matches("LEFT JOIN \"nodes\"").count(), 3);
    let sql = AliasCollision::objects()
        .select_related("country")
        .build(DbBackend::Postgres)
        .to_string();
    assert!(sql.contains(r#"LEFT JOIN "countries" AS "__dj2""#));
    let sql = RenamedArticle::objects()
        .select_related("author")
        .build(DbBackend::Postgres)
        .to_string();
    assert!(sql.contains(r#""renamed_articles"."writer" = "__dj1"."id""#));
}

#[tokio::test]
async fn joins_and_hydrates_three_levels_in_one_query() {
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([[row(&[
            (0, article(1, 10, None)),
            (1, user(10, Some(20))),
            (2, vec![20i64.into(), "Company".into(), 30i64.into()]),
            (3, vec![30i64.into(), "Netherlands".into()]),
        ])]])
        .into_connection();
    let records = Article::objects()
        .select_related("author__company__country")
        .all_on(&db)
        .await
        .unwrap();
    let author = records[0].related_one("author").unwrap();
    let company = author.related_one("company").unwrap();
    let country = company.related_one("country").unwrap();
    assert_eq!(country.get::<String>("name"), "Netherlands");
    assert_eq!(records[0].to_model::<Article>().unwrap().author_id, 10);
    assert!(records[0].to_model::<User>().is_err());
    assert_eq!(db.into_transaction_log().len(), 1);
}

#[tokio::test]
async fn nullable_joins_do_not_drop_root_rows_or_decode_missing_children() {
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([[row(&[
            (0, user(1, None)),
            (
                1,
                vec![
                    Value::BigInt(None),
                    Value::String(None),
                    Value::BigInt(None),
                ],
            ),
            (2, vec![Value::BigInt(None), Value::String(None)]),
        ])]])
        .into_connection();
    let records = User::objects()
        .select_related("company__country")
        .all_on(&db)
        .await
        .unwrap();
    assert_eq!(records.len(), 1);
    assert!(records[0].is_loaded("company"));
    assert!(records[0].related_one("company").is_none());
    assert_eq!(db.into_transaction_log().len(), 1);
}

#[tokio::test]
async fn joins_reverse_one_to_one_and_prefetches_missing_reverse_objects() {
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([[row(&[
            (0, user(10, None)),
            (1, vec![1i64.into(), 10i64.into(), "Bio".into()]),
        ])]])
        .into_connection();
    let records = User::objects()
        .select_related("profile")
        .all_on(&db)
        .await
        .unwrap();
    assert_eq!(
        records[0]
            .related_one("profile")
            .unwrap()
            .get::<String>("bio"),
        "Bio"
    );
    assert_eq!(db.into_transaction_log().len(), 1);

    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([vec![row(&[(0, user(10, None))])], vec![]])
        .into_connection();
    let records = User::objects()
        .prefetch_related("profile")
        .all_on(&db)
        .await
        .unwrap();
    assert!(records[0].is_loaded("profile"));
    assert!(records[0].related_one("profile").is_none());
    assert_eq!(db.into_transaction_log().len(), 2);
}

#[tokio::test]
async fn prefetches_a_shared_forward_chain_without_n_plus_one_queries() {
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([
            vec![
                row(&[(0, article(1, 10, None))]),
                row(&[(0, article(2, 10, None))]),
            ],
            vec![row(&[(0, user(10, Some(20)))])],
            vec![row(&[(
                0,
                vec![20i64.into(), "Company".into(), 30i64.into()],
            )])],
            vec![row(&[(0, vec![30i64.into(), "Netherlands".into()])])],
        ])
        .into_connection();
    let records = get_model("relations", "Article")
        .objects()
        .prefetch_related(["author", "author__company", "author__company__country"])
        .all_on(&db)
        .await
        .unwrap();
    for record in &records {
        let country = record
            .related_one("author")
            .unwrap()
            .related_one("company")
            .unwrap()
            .related_one("country")
            .unwrap();
        assert_eq!(country.get::<String>("name"), "Netherlands");
    }
    let log = db.into_transaction_log();
    assert_eq!(log.len(), 4);
    assert!(format!("{log:?}").contains("BigInt(Some(10))"));
}

#[tokio::test]
async fn prefetches_reverse_collections_including_empty_ones() {
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([
            vec![row(&[(0, user(10, None))]), row(&[(0, user(20, None))])],
            vec![
                row(&[(0, article(1, 10, None))]),
                row(&[(0, article(2, 10, None))]),
            ],
        ])
        .into_connection();
    let records = User::objects()
        .prefetch_related(["articles", "articles"])
        .all_on(&db)
        .await
        .unwrap();
    assert_eq!(records[0].related_many("articles").len(), 2);
    assert!(records[1].related_many("articles").is_empty());
    assert_eq!(db.into_transaction_log().len(), 2);
}

#[tokio::test]
async fn follows_three_reverse_levels_in_batches() {
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([
            vec![row(&[(0, vec![30i64.into(), "Netherlands".into()])])],
            vec![row(&[(
                0,
                vec![20i64.into(), "Company".into(), 30i64.into()],
            )])],
            vec![row(&[(0, user(10, Some(20)))])],
            vec![row(&[(0, article(1, 10, None))])],
        ])
        .into_connection();
    let records = Country::objects()
        .prefetch_related("companies__users__articles")
        .all_on(&db)
        .await
        .unwrap();
    let articles =
        records[0].related_many("companies")[0].related_many("users")[0].related_many("articles");
    assert_eq!(articles[0].get::<i64>("id"), 1);
    assert_eq!(db.into_transaction_log().len(), 4);
}

#[tokio::test]
async fn prefetch_below_a_joined_prefix_batches_across_all_parents() {
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([
            vec![
                row(&[(0, article(1, 10, None)), (1, user(10, None))]),
                row(&[(0, article(2, 20, None)), (1, user(20, None))]),
            ],
            vec![
                row(&[(0, article(3, 10, None))]),
                row(&[(0, article(4, 20, None))]),
            ],
        ])
        .into_connection();
    let records = Article::objects()
        .select_related("author")
        .prefetch_related("author__articles")
        .all_on(&db)
        .await
        .unwrap();
    assert_eq!(
        records[0]
            .related_one("author")
            .unwrap()
            .related_many("articles")[0]
            .get::<i64>("id"),
        3
    );
    assert_eq!(
        records[1]
            .related_one("author")
            .unwrap()
            .related_many("articles")[0]
            .get::<i64>("id"),
        4
    );
    assert_eq!(db.into_transaction_log().len(), 2);
}

#[tokio::test]
async fn a_join_satisfies_an_overlapping_prefetch_in_either_call_order() {
    for query in [
        Article::objects()
            .prefetch_related("author")
            .select_related("author"),
        Article::objects()
            .select_related("author")
            .prefetch_related("author"),
    ] {
        let db = MockDatabase::new(DbBackend::Postgres)
            .append_query_results([[row(&[(0, article(1, 10, None)), (1, user(10, None))])]])
            .into_connection();
        let records = query.all_on(&db).await.unwrap();
        assert_eq!(
            records[0].related_one("author").unwrap().get::<i64>("id"),
            10
        );
        assert_eq!(db.into_transaction_log().len(), 1);
    }
}

#[tokio::test]
async fn no_prefetch_queries_for_empty_roots_or_all_null_keys() {
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([Vec::<BTreeMap<String, Value>>::new()])
        .into_connection();
    let records = Article::objects()
        .prefetch_related("author__company")
        .all_on(&db)
        .await
        .unwrap();
    assert!(records.is_empty());
    assert_eq!(db.into_transaction_log().len(), 1);

    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([[row(&[(0, user(1, None))])]])
        .into_connection();
    let records = User::objects()
        .prefetch_related("company__country")
        .all_on(&db)
        .await
        .unwrap();
    assert!(records[0].related_one("company").is_none());
    assert_eq!(db.into_transaction_log().len(), 1);
}

#[tokio::test]
async fn chunks_large_prefetches_and_deduplicates_shared_keys() {
    let roots: Vec<_> = (0..1001i64)
        .map(|id| row(&[(0, article(id, id, None))]))
        .collect();
    let first: Vec<_> = (0..1000i64).map(|id| row(&[(0, user(id, None))])).collect();
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([roots, first, vec![row(&[(0, user(1000, None))])]])
        .into_connection();
    let records = Article::objects()
        .prefetch_related("author")
        .all_on(&db)
        .await
        .unwrap();
    assert_eq!(records.len(), 1001);
    assert_eq!(
        records[1000]
            .related_one("author")
            .unwrap()
            .get::<i64>("id"),
        1000
    );
    assert_eq!(db.into_transaction_log().len(), 3);
}

#[tokio::test]
async fn supports_string_keys_and_explicit_target_fields() {
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([
            vec![row(&[(0, vec![1i64.into(), "v1".into()])])],
            vec![row(&[(0, vec!["v1".into()])])],
        ])
        .into_connection();
    let records = Reference::objects()
        .prefetch_related("edition")
        .all_on(&db)
        .await
        .unwrap();
    assert_eq!(
        records[0]
            .related_one("edition")
            .unwrap()
            .get::<String>("code"),
        "v1"
    );
    assert_eq!(
        records[0]
            .related_one("edition")
            .unwrap()
            .to_model::<Edition>()
            .unwrap()
            .code,
        "v1"
    );
}

#[tokio::test]
async fn matches_integer_keys_across_storage_widths() {
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([
            vec![row(&[(0, vec![1i64.into(), 10i32.into()])])],
            vec![row(&[(0, user(10, None))])],
        ])
        .into_connection();
    let records = LegacyArticle::objects()
        .prefetch_related("author")
        .all_on(&db)
        .await
        .unwrap();
    assert_eq!(
        records[0].related_one("author").unwrap().get::<i64>("id"),
        10
    );
}

#[tokio::test]
async fn refuses_multiple_rows_for_a_single_object_relation() {
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([
            vec![row(&[(0, user(10, None))])],
            vec![
                row(&[(0, vec![1i64.into(), 10i64.into(), "First".into()])]),
                row(&[(0, vec![2i64.into(), 10i64.into(), "Second".into()])]),
            ],
        ])
        .into_connection();
    let error = User::objects()
        .prefetch_related("profile")
        .all_on(&db)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("returned multiple rows"));
}

#[tokio::test]
async fn propagates_database_and_row_decoding_errors() {
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_errors([djorm::sea_orm::DbErr::Custom(
            "database unavailable".into(),
        )])
        .into_connection();
    let error = Article::objects()
        .select_related("author")
        .all_on(&db)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("database unavailable"));

    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([[row(&[(
            0,
            vec![1i64.into(), 42i64.into(), 10i64.into(), Value::BigInt(None)],
        )])]])
        .into_connection();
    assert!(Article::objects().dynamic().all_on(&db).await.is_err());
}

#[test]
fn preserves_typed_filters_limits_and_the_seaorm_escape_hatch() {
    use djorm::sea_orm::{ColumnTrait, QuerySelect};
    let base = Article::objects()
        .filter(models::article::Column::Id.eq(7))
        .limit(2);
    let sql = base
        .clone()
        .select_related("author")
        .build(DbBackend::Postgres)
        .to_string();
    assert!(sql.contains(r#"WHERE "articles"."id" = 7"#));
    assert!(sql.ends_with("LIMIT 2"));
    assert_eq!(
        base.clone().build(DbBackend::Postgres),
        base.sea_orm().build(DbBackend::Postgres)
    );
}
