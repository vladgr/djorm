use djorm::sea_orm::sea_query::{ColumnType, PostgresQueryBuilder, StringLen};
use djorm::sea_orm::{DbBackend, QueryTrait};
use djorm::{get_model, registry, LookupError, Model, Registry};

mod apps {
    pub mod core {
        pub type Text = String;

        pub mod models {
            type LocalText = String;

            #[djorm::model(table = "core_article")]
            pub struct Article {
                #[max_length(200)]
                pub title: String,
                pub summary: Option<String>,
            }

            #[djorm::model(table = "core_manual_id")]
            pub struct ManualId {
                #[primary_key(auto_increment = false)]
                pub key: i32,
                #[sea_orm(column_name = "type", enum_name = "Kind")]
                pub kind: String,
            }

            #[djorm::model(table = "core_existing_id")]
            #[derive(Default, Clone, Debug, PartialEq)]
            pub struct ExistingId {
                pub id: i32,
                #[unique]
                pub name: String,
            }

            #[djorm::model(table = "core_native_key")]
            pub struct NativeKey {
                #[sea_orm(primary_key, auto_increment = false)]
                pub code: String,
                #[sea_orm(ignore)]
                pub transient: String,
            }

            #[djorm::model(table = "core_relative_paths")]
            pub struct RelativePaths {
                pub local: self::LocalText,
                pub parent: super::Text,
                hidden: String,
            }

            impl RelativePaths {
                pub fn new() -> Self {
                    Self {
                        id: 1,
                        local: "local".into(),
                        parent: "parent".into(),
                        hidden: "hidden".into(),
                    }
                }

                pub fn hidden(&self) -> &str {
                    &self.hidden
                }
            }

            #[djorm::model(table = "excluded")]
            #[cfg(any())]
            pub struct Excluded {
                pub value: String,
            }
        }
    }

    pub mod user {
        pub mod models {
            #[djorm::model(table = "user_article")]
            pub struct Article {
                pub heading: String,
            }
        }
    }
}

use apps::core::models::{Article, ExistingId, ManualId, NativeKey, RelativePaths};

#[test]
fn discovers_annotated_models_with_standard_rust_module_wiring() {
    assert_eq!(
        registry().apps().map(|app| app.label()).collect::<Vec<_>>(),
        ["core", "user"]
    );
    assert_eq!(registry().models().count(), 6);
    assert_eq!(get_model("core", "article"), Article::metadata());
    assert_eq!(get_model("core", "ARTICLE"), Model::of::<Article>());
    assert_eq!(djorm::get_model!(Article), get_model("core", "Article"));
    assert!(get_model("core", "Article").is::<Article>());
    assert!(!get_model("user", "Article").is::<Article>());
}

#[test]
fn metadata_matches_generated_columns() {
    let article = Article::metadata();
    assert_eq!(article.app_label(), "core");
    assert_eq!(article.name(), "Article");
    assert_eq!(article.model_name(), "article");
    assert_eq!(article.label(), "core.Article");
    assert_eq!(article.table_name(), "core_article");
    assert_eq!(
        article
            .fields()
            .iter()
            .map(|field| field.name)
            .collect::<Vec<_>>(),
        ["id", "title", "summary"]
    );
    assert_eq!(
        article.get_field("title").column_type,
        ColumnType::String(StringLen::N(200))
    );
    assert!(article.get_field("id").primary_key);
    assert!(article.get_field("id").auto_increment);
    assert!(article.get_field("summary").nullable);
    assert!(!article.get_field("title").nullable);
    assert!(ExistingId::metadata().get_field("name").unique);
    assert_eq!(ExistingId::metadata().fields().len(), 2);
    assert_eq!(ExistingId::default().id, 0);
}

#[test]
fn native_seaorm_options_and_custom_primary_key_are_preserved() {
    let manual = ManualId::metadata();
    assert!(manual.get_field("key").primary_key);
    assert!(!manual.get_field("key").auto_increment);
    assert_eq!(manual.get_field("kind").column_name, "type");
    assert_eq!(manual.fields().len(), 2);
    assert_eq!(
        manual.select().to_string(PostgresQueryBuilder),
        r#"SELECT "key", "type" FROM "core_manual_id""#
    );
    assert_eq!(NativeKey::metadata().fields().len(), 1);
    assert!(!NativeKey::metadata().get_field("code").auto_increment);
    let row = NativeKey {
        code: "a".into(),
        transient: "memory only".into(),
    };
    assert_eq!(row.transient, "memory only");
}

#[test]
fn typed_objects_uses_the_same_table_and_columns() {
    assert_eq!(
        Article::objects().build(DbBackend::Postgres).to_string(),
        r#"SELECT "core_article"."id", "core_article"."title", "core_article"."summary" FROM "core_article""#
    );
}

#[test]
fn generated_module_preserves_relative_types_and_private_field_access() {
    let row = RelativePaths::new();
    assert_eq!(row.local, "local");
    assert_eq!(row.parent, "parent");
    assert_eq!(row.hidden(), "hidden");
    assert_eq!(RelativePaths::metadata().fields().len(), 4);
}

#[test]
fn missing_names_have_structured_errors() {
    assert_eq!(
        registry().try_get_model("missing", "Article"),
        Err(LookupError::AppNotFound {
            app: "missing".into(),
            available: vec!["core", "user"]
        })
    );
    let error = registry().try_get_model("core", "missing").unwrap_err();
    assert!(matches!(
        &error,
        LookupError::ModelNotFound { app: "core", .. }
    ));
    assert!(error.to_string().contains("core.missing"));
    assert!(registry().try_get_model("Core", "Article").is_err());
}

#[test]
#[should_panic(expected = "Model 'core.missing' is not registered")]
fn missing_model_panics_by_default() {
    get_model("core", "missing");
}

#[test]
#[should_panic(expected = "App 'missing' is not registered")]
fn missing_app_panics_by_default() {
    get_model("missing", "Article");
}

#[test]
#[should_panic(expected = "Model 'core.Article' has no field 'missing'")]
fn missing_field_panics_by_default() {
    Article::metadata().get_field("missing");
}

#[test]
fn isolated_registry_rejects_duplicates_and_does_not_change_the_global_registry() {
    let article = Article::metadata();
    let isolated = Registry::from_models([article]).unwrap();
    assert_eq!(isolated.apps().count(), 1);
    assert_eq!(isolated.get_model("core", "Article"), article);
    let error = Registry::from_models([article, article]).unwrap_err();
    assert_eq!(error.label, "core.article");
    assert_eq!(registry().apps().count(), 2);
}

#[test]
fn registry_can_be_shared_across_threads() {
    let expected = Article::metadata();
    let threads: Vec<_> = (0..4)
        .map(|_| std::thread::spawn(|| get_model("core", "Article")))
        .collect();
    for thread in threads {
        assert_eq!(thread.join().unwrap(), expected);
    }
}
