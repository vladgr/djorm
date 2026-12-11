use super::*;

fn expansion(source: &str) -> syn::Result<TokenStream2> {
    expand(
        syn::parse_str("table = \"core_article\"")?,
        syn::parse_str(source)?,
        quote!(::djorm),
    )
}

#[test]
fn rejects_invalid_or_duplicate_model_options() {
    for source in [
        "",
        "table = \"\"",
        "table = \"articles\", table = \"other\"",
        "table = \"articles\", app = \"\"",
        "table = \"articles\", unknown = \"x\"",
    ] {
        assert!(syn::parse_str::<ModelConfig>(source).is_err(), "{source}");
    }
}

#[test]
fn rejects_models_that_cannot_be_seaorm_entities() {
    for source in [
        "pub enum Article { A }",
        "pub struct Article(String);",
        "pub struct Article<T> { value: T }",
        "pub struct Article { #[primary_key] id: Option<i64> }",
        "pub struct Article { #[sea_orm(primary_key, nullable)] id: i64 }",
        "pub struct Article { #[primary_key] a: i64, #[primary_key] b: i64 }",
        "pub struct Article { #[max_length(0)] title: String }",
        "pub struct Article { #[max_length(20)] title: i64 }",
    ] {
        assert!(expansion(source).is_err(), "{source}");
    }
}

#[test]
fn expanded_models_are_valid_rust_syntax() {
    for source in [
        "pub struct Article { title: String }",
        "pub struct Article { id: i32, #[max_length(20)] title: Option<String> }",
        "pub struct Article { #[primary_key(auto_increment = false)] code: String }",
        "pub struct Article { #[sea_orm(primary_key, auto_increment = false)] code: String }",
        "#[derive(Clone, Debug, Default)] pub struct Article { title: String }",
        "pub struct Article { pub(super) title: super::Text, local: self::Text }",
    ] {
        let tokens = expansion(source).unwrap();
        syn::parse2::<syn::File>(tokens).unwrap();
    }
}

#[test]
fn conditional_fields_fail_instead_of_corrupting_metadata() {
    let error = expansion("pub struct Article { #[cfg(test)] title: String }").unwrap_err();
    assert!(error.to_string().contains("conditional fields"));
}

#[test]
fn primary_key_options_do_not_depend_on_attribute_order() {
    for source in [
        "pub struct Article { #[sea_orm(auto_increment = false)] #[primary_key] id: i64 }",
        "pub struct Article { #[primary_key] #[sea_orm(auto_increment = false)] id: i64 }",
    ] {
        let tokens = expansion(source).unwrap();
        assert!(tokens.to_string().contains("auto_increment = false"));
    }
}

#[test]
fn parses_dynamic_and_typed_relation_declarations() {
    for source in [
        r#"pub struct Article { #[foreign_key("user.User", related_name = "articles")] author_id: i64 }"#,
        r#"pub struct Article { #[foreign_key(super::User, related_name = "articles")] author_id: Option<i64> }"#,
        r#"pub struct Profile { #[one_to_one(User, related_name = "profile")] user_id: i64 }"#,
        r#"pub struct Node { #[foreign_key("self", related_name = "children")] parent_id: Option<i64> }"#,
    ] {
        syn::parse2::<syn::File>(expansion(source).unwrap()).unwrap();
    }
}

#[test]
fn rejects_malformed_relation_declarations_at_expansion_time() {
    for source in [
        r#"pub struct Article { #[foreign_key("")] author_id: i64 }"#,
        r#"pub struct Article { #[foreign_key("user.User", name = "a__b")] author_id: i64 }"#,
        r#"pub struct Article { #[foreign_key("user.User", invalid = "x")] author_id: i64 }"#,
        r#"pub struct Article { #[foreign_key(User)] #[one_to_one(User)] author_id: i64 }"#,
        r#"pub struct Article { #[foreign_key(User)] #[sea_orm(ignore)] author_id: i64 }"#,
    ] {
        assert!(expansion(source).is_err(), "{source}");
    }
}

#[test]
fn parses_model_level_many_to_many_with_dynamic_and_typed_models() {
    for source in [
        r#"#[many_to_many(Tag, name = "tags", through = EntryTag, from_field = "entry_id", to_field = "tag_id")] pub struct Entry {}"#,
        r#"#[many_to_many("app.Tag", name = "tags", through = "app.EntryTag", from_field = "entry_id", to_field = "tag_id", related_name = "+")] pub struct Entry {}"#,
        r#"#[many_to_many("self", name = "follows", through = super::Link, from_field = "from_id", to_field = "to_id")] pub struct Entry {}"#,
    ] {
        syn::parse2::<syn::File>(expansion(source).unwrap()).unwrap();
    }
}

#[test]
fn rejects_malformed_many_to_many_declarations_at_expansion_time() {
    for source in [
        r#"#[many_to_many(Tag)] pub struct Entry {}"#,
        r#"#[many_to_many(Tag, name = "tags", from_field = "a", to_field = "b")] pub struct Entry {}"#,
        r#"#[many_to_many(Tag, through = Link, from_field = "a", to_field = "b")] pub struct Entry {}"#,
        r#"#[many_to_many(Tag, name = "tags", through = Link, to_field = "b")] pub struct Entry {}"#,
        r#"#[many_to_many(Tag, name = "tags", through = Link, from_field = "a")] pub struct Entry {}"#,
        r#"#[many_to_many("", name = "tags", through = Link, from_field = "a", to_field = "b")] pub struct Entry {}"#,
        r#"#[many_to_many(Tag, name = "a__b", through = Link, from_field = "a", to_field = "b")] pub struct Entry {}"#,
        r#"#[many_to_many(Tag, name = "tags", through = Link, through = Other, from_field = "a", to_field = "b")] pub struct Entry {}"#,
        r#"#[many_to_many(Tag, name = "tags", through = Link, from_field = "a", to_field = "b", unknown = "x")] pub struct Entry {}"#,
        r#"#[many_to_many(Tag, name = "tags", name = "other", through = Link, from_field = "a", to_field = "b")] pub struct Entry {}"#,
    ] {
        assert!(expansion(source).is_err(), "{source}");
    }
}
