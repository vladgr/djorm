use std::collections::BTreeMap;

use djorm::sea_orm::{DatabaseConnection, DbBackend, MockDatabase, Value};
use djorm::{db, get_model};

#[djorm::model(app = "pooled", table = "users")]
pub struct User {
    pub name: String,
}

#[djorm::model(app = "pooled", table = "articles")]
pub struct Article {
    pub title: String,
    #[foreign_key(User, related_name = "articles")]
    pub author_id: i64,
}

fn row(values: &[(&str, Value)]) -> BTreeMap<String, Value> {
    values
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value.clone()))
        .collect()
}

// A default is configured once per process. Keep global-pool assertions in one
// test; other integration test binaries have their own independent default.
#[tokio::test]
async fn typed_dynamic_join_and_prefetch_queries_share_the_configured_default() {
    let typed = row(&[
        ("id", 1i64.into()),
        ("title", "Typed".into()),
        ("author_id", 10i64.into()),
    ]);
    let dynamic = row(&[
        ("__dj0_0", 1i64.into()),
        ("__dj0_1", "Dynamic".into()),
        ("__dj0_2", 10i64.into()),
    ]);
    let joined = row(&[
        ("__dj0_0", 1i64.into()),
        ("__dj0_1", "Joined".into()),
        ("__dj0_2", 10i64.into()),
        ("__dj1_0", 10i64.into()),
        ("__dj1_1", "Alice".into()),
    ]);
    let author = row(&[("__dj0_0", 10i64.into()), ("__dj0_1", "Alice".into())]);
    let connection = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([
            vec![typed.clone()],
            vec![typed],
            vec![dynamic.clone()],
            vec![joined],
            vec![dynamic],
            vec![author],
        ])
        .into_connection();

    // Constructing a queryset or its execution future does not access the pool.
    let typed_future = Article::objects().all();
    let query = get_model("pooled", "Article").objects();
    let dynamic_future = query.all();
    assert!(db::get().is_err());

    let configured = db::set_default(connection).await.unwrap();
    assert!(std::ptr::eq(configured, db::get().unwrap()));
    assert_eq!(typed_future.await.unwrap()[0].title, "Typed");
    assert_eq!(
        Article::objects().one().await.unwrap().unwrap().title,
        "Typed"
    );
    assert_eq!(
        dynamic_future.await.unwrap()[0].get::<String>("title"),
        "Dynamic"
    );

    let records = Article::objects()
        .select_related("author")
        .all()
        .await
        .unwrap();
    assert_eq!(
        records[0]
            .related_one("author")
            .unwrap()
            .get::<String>("name"),
        "Alice"
    );
    let records = get_model("pooled", "Article")
        .objects()
        .prefetch_related("author")
        .all()
        .await
        .unwrap();
    assert_eq!(
        records[0]
            .related_one("author")
            .unwrap()
            .get::<String>("name"),
        "Alice"
    );

    let DatabaseConnection::MockDatabaseConnection(mock) = configured else {
        panic!("the test must use a mock connection");
    };
    let logger = DatabaseConnection::MockDatabaseConnection(mock.clone());
    assert_eq!(logger.into_transaction_log().len(), 6);

    let error = db::set_default(MockDatabase::new(DbBackend::Postgres).into_connection())
        .await
        .unwrap_err();
    assert!(error.to_string().contains("already initialized"));
    db::close().await.unwrap();
}
