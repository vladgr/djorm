// Keep duplicate declarations in a separate test binary: the global registry
// intentionally refuses to initialize when any linked model names conflict.
mod first {
    #[djorm::model(app = "core", table = "first_article")]
    pub struct Article {
        pub title: String,
    }
}

mod second {
    #[djorm::model(app = "core", table = "second_article")]
    pub struct ARTICLE {
        pub title: String,
    }
}

#[test]
fn duplicate_names_are_case_insensitive_and_report_both_definitions() {
    let error =
        djorm::Registry::from_models([first::Article::metadata(), second::ARTICLE::metadata()])
            .unwrap_err();
    assert_eq!(error.label, "core.article");
    assert!(error.first.contains("first"));
    assert!(error.second.contains("second"));
}

#[test]
#[should_panic(expected = "Duplicate model 'core.article'")]
fn duplicates_fail_global_registry_initialization() {
    djorm::get_model("core", "article");
}
