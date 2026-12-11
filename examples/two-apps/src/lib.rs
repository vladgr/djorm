django::apps!();

/// Configure django::db once during application startup, then execute without
/// threading a database handle through this function or its callers.
pub async fn articles_with_authors() -> Result<Vec<django::Record>, django::sea_orm::DbErr> {
    apps::core::models::article::Article::objects()
        .select_related("author")
        .all()
        .await
}

#[cfg(test)]
mod tests {
    use django::sea_orm::sea_query::PostgresQueryBuilder;
    use django::{get_model, registry};

    use crate::apps::core::models::article::Article;
    use crate::apps::user::models::user::User;

    #[test]
    fn discovers_apps_and_models_without_module_lists() {
        assert_eq!(
            registry().apps().map(|app| app.label()).collect::<Vec<_>>(),
            ["core", "user"]
        );
        assert_eq!(registry().models().count(), 3);
        assert!(get_model("core", "Article").is::<Article>());
        assert!(get_model("user", "user").is::<User>());
        assert_eq!(get_model("core", "Article"), get_model("core", "ARTICLE"));
        assert_eq!(django::get_model!(Article), get_model("core", "article"));
        assert_eq!(Article::metadata(), get_model("core", "article"));
    }

    #[test]
    fn carries_real_seaorm_column_metadata() {
        let article = get_model("core", "Article");
        assert_eq!(article.table_name(), "core_article");
        assert_eq!(article.label(), "core.Article");
        assert!(article.get_field("id").primary_key);
        assert!(article.get_field("id").auto_increment);
        assert!(article.get_field("summary").nullable);
        assert!(get_model("user", "user").get_field("email").unique);
        assert_eq!(
            article.select().to_string(PostgresQueryBuilder),
            r#"SELECT "id", "title", "summary", "author_id" FROM "core_article""#
        );
    }

    #[test]
    fn discovers_models_in_nested_directories() {
        let event = get_model("core", "AuditEvent");
        assert_eq!(event.table_name(), "core_audit_event");
        assert!(event.get_field("id").primary_key);
    }

    #[test]
    fn resolves_cross_app_relations_with_a_renamed_dependency() {
        let author = registry()
            .resolve_path(Article::metadata(), "author", true)
            .unwrap();
        assert_eq!(author[0].target, User::metadata());
        let articles = registry()
            .resolve_path(User::metadata(), "articles", false)
            .unwrap();
        assert!(articles[0].is_many());
        let sql = get_model("core", "Article")
            .objects()
            .select_related("author")
            .build(django::sea_orm::DbBackend::Postgres)
            .to_string();
        assert!(sql.contains("LEFT JOIN"));
    }

    #[tokio::test]
    async fn queries_the_default_pool_with_a_renamed_dependency() {
        use django::sea_orm::{DbBackend, MockDatabase, Value};
        use std::collections::BTreeMap;

        let values: BTreeMap<String, Value> = [
            ("__dj0_0", 1i64.into()),
            ("__dj0_1", "Article".into()),
            ("__dj0_2", Value::String(None)),
            ("__dj0_3", 10i64.into()),
            ("__dj1_0", 10i64.into()),
            ("__dj1_1", "author@example.com".into()),
            ("__dj1_2", true.into()),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect();
        let connection = MockDatabase::new(DbBackend::Postgres)
            .append_query_results([[values]])
            .into_connection();
        django::db::set_default(connection).await.unwrap();
        let records = super::articles_with_authors().await.unwrap();
        assert_eq!(
            records[0]
                .related_one("author")
                .unwrap()
                .get::<String>("email"),
            "author@example.com"
        );
    }

    #[test]
    #[should_panic(expected = "Model 'core.missing' is not registered")]
    fn unknown_model_is_a_runtime_error() {
        get_model("core", "missing");
    }

    #[test]
    #[should_panic(expected = "App 'missing' is not registered")]
    fn unknown_app_is_a_runtime_error() {
        get_model("missing", "User");
    }
}
