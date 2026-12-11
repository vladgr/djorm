use super::*;
use sea_orm::sqlx::postgres::PgPoolOptions;
use sea_orm::MockDatabase;

fn lazy_options(url: &str) -> ConnectOptions {
    let mut options = ConnectOptions::new(url);
    options
        .min_connections(0)
        .max_connections(3)
        .connect_lazy(true);
    options
}

#[test]
fn missing_default_has_a_clear_error() {
    let state = DefaultDatabase::new();
    let error = state.get().unwrap_err().to_string();
    assert!(error.contains("not initialized"));
    assert!(error.contains("djorm::db::connect"));
}

#[tokio::test]
async fn creates_and_reuses_one_lazy_postgres_pool_with_the_given_options() {
    let state = DefaultDatabase::new();
    let connection = state
        .connect(lazy_options("postgresql://localhost/djorm"))
        .await
        .unwrap();
    let pool = connection.get_postgres_connection_pool();
    assert_eq!(pool.options().get_max_connections(), 3);
    assert_eq!(pool.size(), 0);
    assert!(!pool.is_closed());
    assert!(std::ptr::eq(connection, state.get().unwrap()));

    let error = state
        .connect(lazy_options("postgres://localhost/other"))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("already initialized"));
    assert!(std::ptr::eq(connection, state.get().unwrap()));
    connection.close_by_ref().await.unwrap();
    assert!(pool.is_closed());
}

#[tokio::test]
async fn rejects_invalid_urls_without_initializing_and_allows_a_retry() {
    let state = DefaultDatabase::new();
    for url in [
        "mysql://localhost/db",
        "sqlite::memory:",
        "not a database URL",
        "postgres://[",
    ] {
        assert!(state.connect(lazy_options(url)).await.is_err(), "{url}");
        assert!(state.get().is_err());
    }
    let connection = state
        .connect(lazy_options("postgres://localhost/djorm"))
        .await
        .unwrap();
    connection.close_by_ref().await.unwrap();
}

#[tokio::test]
async fn rejects_disconnected_non_postgres_and_closed_connections() {
    let state = DefaultDatabase::new();
    assert!(state
        .set_default(DatabaseConnection::Disconnected)
        .await
        .is_err());
    for backend in [DbBackend::MySql, DbBackend::Sqlite] {
        let error = state
            .set_default(MockDatabase::new(backend).into_connection())
            .await
            .unwrap_err();
        assert!(error.to_string().contains("PostgreSQL only"));
    }
    let pool = PgPoolOptions::new()
        .min_connections(0)
        .connect_lazy("postgres://localhost/djorm")
        .unwrap();
    pool.close().await;
    let error = state.set_default(pool.into()).await.unwrap_err();
    assert!(error.to_string().contains("closed"));
    assert!(state.get().is_err());
}

#[tokio::test]
async fn accepts_an_existing_pgpool_without_opening_another_pool() {
    let state = DefaultDatabase::new();
    let pool = PgPoolOptions::new()
        .min_connections(0)
        .max_connections(7)
        .connect_lazy("postgres://localhost/djorm")
        .unwrap();
    let connection = state.set_default(pool.clone().into()).await.unwrap();
    assert_eq!(
        connection
            .get_postgres_connection_pool()
            .options()
            .get_max_connections(),
        7
    );
    assert_eq!(pool.size(), 0);
    connection.close_by_ref().await.unwrap();
    assert!(pool.is_closed());
}

#[tokio::test]
async fn concurrent_initialization_has_one_success_and_cannot_replace_the_default() {
    let state = DefaultDatabase::new();
    let options = lazy_options("postgres://localhost/djorm");
    let (first, second) = tokio::join!(state.connect(options.clone()), state.connect(options));
    assert_eq!(usize::from(first.is_ok()) + usize::from(second.is_ok()), 1);
    let error = if first.is_err() {
        first.unwrap_err()
    } else {
        second.unwrap_err()
    };
    assert!(error.to_string().contains("already initialized"));
    assert!(state
        .set_default(MockDatabase::new(DbBackend::Postgres).into_connection())
        .await
        .is_err());
    state.get().unwrap().close_by_ref().await.unwrap();
}
