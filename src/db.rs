//! Configure the application's shared PostgreSQL pool once at startup.
//!
//! Query builders don't access this pool until execution. SeaORM/SQLx acquires
//! and releases pooled connections for each statement, including prefetches.

use std::sync::OnceLock;

use sea_orm::{ConnectionTrait, Database, DatabaseConnection, DbBackend, DbErr};
use tokio::sync::Mutex;

pub use sea_orm::sqlx::PgPool;
pub use sea_orm::ConnectOptions;

struct DefaultDatabase {
    connection: OnceLock<DatabaseConnection>,
    initialize: Mutex<()>,
}

impl DefaultDatabase {
    const fn new() -> Self {
        Self {
            connection: OnceLock::new(),
            initialize: Mutex::const_new(()),
        }
    }

    fn get(&self) -> Result<&DatabaseConnection, DbErr> {
        self.connection.get().ok_or_else(|| {
            DbErr::Custom(
                "Default PostgreSQL pool is not initialized; call djorm::db::connect(...) \
                 or djorm::db::set_default(...) during startup"
                    .into(),
            )
        })
    }

    async fn connect(&self, options: ConnectOptions) -> Result<&DatabaseConnection, DbErr> {
        // Serialize initialization, including opening the pool, so concurrent
        // startup calls never create multiple pools or silently replace one.
        let _guard = self.initialize.lock().await;
        self.ensure_uninitialized()?;
        let url = options.get_url();
        if !(url.starts_with("postgres://") || url.starts_with("postgresql://")) {
            return Err(DbErr::Custom(
                "Djorm supports PostgreSQL only; use a postgres:// or postgresql:// URL".into(),
            ));
        }
        url.parse::<sea_orm::sqlx::postgres::PgConnectOptions>()
            .map_err(|_| DbErr::Custom("Invalid PostgreSQL connection URL".into()))?;
        // A failed or cancelled attempt leaves the default uninitialized so
        // startup can retry. Only a successfully created pool is installed.
        self.install(Database::connect(options).await?)
    }

    async fn set_default(
        &self,
        connection: DatabaseConnection,
    ) -> Result<&DatabaseConnection, DbErr> {
        let _guard = self.initialize.lock().await;
        self.ensure_uninitialized()?;
        self.install(connection)
    }

    fn ensure_uninitialized(&self) -> Result<(), DbErr> {
        if self.connection.get().is_some() {
            return Err(already_initialized());
        }
        Ok(())
    }

    fn install(&self, connection: DatabaseConnection) -> Result<&DatabaseConnection, DbErr> {
        if matches!(&connection, DatabaseConnection::Disconnected) {
            return Err(DbErr::Custom(
                "Cannot use a disconnected default PostgreSQL pool".into(),
            ));
        }
        if connection.get_database_backend() != DbBackend::Postgres {
            return Err(DbErr::Custom("Djorm supports PostgreSQL only".into()));
        }
        if matches!(
            &connection,
            DatabaseConnection::SqlxPostgresPoolConnection(_)
        ) && connection.get_postgres_connection_pool().is_closed()
        {
            return Err(DbErr::Custom(
                "Cannot use a closed default PostgreSQL pool".into(),
            ));
        }
        self.connection
            .set(connection)
            .map_err(|_| already_initialized())?;
        self.get()
    }
}

fn already_initialized() -> DbErr {
    DbErr::Custom("Default PostgreSQL pool is already initialized".into())
}

static DEFAULT: DefaultDatabase = DefaultDatabase::new();

/// Open and install the shared pool. Accepts a PostgreSQL URL or SeaORM
/// ConnectOptions for pool sizing and timeouts. Call once during startup.
/// Reinitialization returns an error without opening another pool.
pub async fn connect(
    options: impl Into<ConnectOptions>,
) -> Result<&'static DatabaseConnection, DbErr> {
    DEFAULT.connect(options.into()).await
}

/// Install an existing SQLx PgPool or PostgreSQL SeaORM DatabaseConnection.
/// PostgreSQL mock connections are also accepted for isolated test binaries.
pub async fn set_default(
    connection: impl Into<DatabaseConnection>,
) -> Result<&'static DatabaseConnection, DbErr> {
    DEFAULT.set_default(connection.into()).await
}

/// Access the shared pool, for example to start an explicit transaction.
pub fn get() -> Result<&'static DatabaseConnection, DbErr> {
    DEFAULT.get()
}

/// Gracefully close the shared pool during application shutdown. The default
/// remains configured; later queries return SQLx's pool-closed error.
pub async fn close() -> Result<(), DbErr> {
    get()?.close_by_ref().await
}

#[cfg(test)]
mod tests;
