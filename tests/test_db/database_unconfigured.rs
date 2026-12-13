use std::collections::BTreeMap;

use djorm::sea_orm::{DbBackend, MockDatabase, TransactionTrait, Value};
use djorm::{db, get_model};

#[djorm::model(app = "unconfigured", table = "articles")]
pub struct Article {
    pub title: String,
}

#[test]
fn construction_and_sql_inspection_do_not_require_database_configuration() {
    let query = get_model("unconfigured", "Article").objects().limit(2);
    assert!(query
        .build(DbBackend::Postgres)
        .to_string()
        .ends_with("LIMIT 2"));
    assert!(db::get().is_err());
}

#[tokio::test]
async fn evaluation_without_a_default_pool_returns_an_actionable_error() {
    for error in [
        Article::objects().all().await.unwrap_err(),
        Article::objects().one().await.unwrap_err(),
        get_model("unconfigured", "Article")
            .objects()
            .all()
            .await
            .unwrap_err(),
        db::close().await.unwrap_err(),
    ] {
        assert!(error.to_string().contains("not initialized"));
    }
}

#[tokio::test]
async fn explicit_connections_and_transactions_work_without_a_default() {
    let typed: BTreeMap<String, Value> = [
        ("id".to_owned(), 1i64.into()),
        ("title".to_owned(), "Explicit".into()),
    ]
    .into_iter()
    .collect();
    let dynamic: BTreeMap<String, Value> = [
        ("__dj0_0".to_owned(), 1i64.into()),
        ("__dj0_1".to_owned(), "Transaction".into()),
    ]
    .into_iter()
    .collect();
    let connection = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([vec![typed.clone()], vec![typed], vec![dynamic]])
        .into_connection();
    assert_eq!(
        Article::objects().all_on(&connection).await.unwrap()[0].title,
        "Explicit"
    );
    assert_eq!(
        Article::objects()
            .one_on(&connection)
            .await
            .unwrap()
            .unwrap()
            .title,
        "Explicit"
    );
    let transaction = connection.begin().await.unwrap();
    let records = get_model("unconfigured", "Article")
        .objects()
        .all_on(&transaction)
        .await
        .unwrap();
    assert_eq!(records[0].get::<String>("title"), "Transaction");
    transaction.commit().await.unwrap();
    assert!(db::get().is_err());
}

#[tokio::test]
async fn explicit_queries_also_enforce_postgres_only() {
    let connection = MockDatabase::new(DbBackend::MySql).into_connection();
    assert!(Article::objects()
        .all_on(&connection)
        .await
        .unwrap_err()
        .to_string()
        .contains("PostgreSQL only"));
    assert!(Article::objects()
        .one_on(&connection)
        .await
        .unwrap_err()
        .to_string()
        .contains("PostgreSQL only"));
    assert!(get_model("unconfigured", "Article")
        .objects()
        .all_on(&connection)
        .await
        .unwrap_err()
        .to_string()
        .contains("PostgreSQL only"));
}
