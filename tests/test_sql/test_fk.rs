#[djorm::model(app = "sql_fk", table = "countries")]
pub struct Country {
    pub name: String,
}

#[djorm::model(app = "sql_fk", table = "authors")]
pub struct Author {
    pub name: String,
    #[foreign_key(Country, related_name = "authors")]
    pub country_id: i64,
}

#[djorm::model(app = "sql_fk", table = "articles")]
pub struct Article {
    pub title: String,
    #[foreign_key(Author, related_name = "articles")]
    #[sea_orm(column_name = "writer_id")]
    pub author_id: Option<i64>,
}

const ARTICLE: &str = r#"SELECT "articles"."id" AS "__dj0_0", "articles"."title" AS "__dj0_1", "articles"."writer_id" AS "__dj0_2" FROM "articles""#;
const AUTHOR: &str = r#"SELECT "authors"."id" AS "__dj0_0", "authors"."name" AS "__dj0_1", "authors"."country_id" AS "__dj0_2" FROM "authors""#;

#[test]
fn stored_foreign_key() {
    assert_eq!(
        Article::metadata()
            .objects()
            .filter(("author_id", 7))
            .query(),
        format!(r#"{ARTICLE} WHERE "articles"."writer_id" = 7"#),
    );
}

#[test]
fn terminal_relation_key() {
    assert_eq!(
        Article::metadata().objects().filter(("author", 7)).query(),
        format!(
            r#"{ARTICLE} LEFT JOIN "authors" AS "__djl0" ON "articles"."writer_id" = "__djl0"."id" WHERE "__djl0"."id" = 7"#
        ),
    );
}

#[test]
fn forward_relation_filter() {
    assert_eq!(
        Article::metadata()
            .objects()
            .filter(("author__name", "Ada"))
            .query(),
        format!(
            r#"{ARTICLE} LEFT JOIN "authors" AS "__djl0" ON "articles"."writer_id" = "__djl0"."id" WHERE "__djl0"."name" = 'Ada'"#
        ),
    );
}

#[test]
fn reverse_relation_filter() {
    assert_eq!(
        Author::metadata()
            .objects()
            .filter(("articles__title", "Rust"))
            .query(),
        format!(
            r#"{AUTHOR} LEFT JOIN "articles" AS "__djl0" ON "authors"."id" = "__djl0"."writer_id" WHERE "__djl0"."title" = 'Rust'"#
        ),
    );
}

#[test]
fn nested_relation_filter() {
    assert_eq!(
        Article::metadata()
            .objects()
            .filter(("author__country__name", "NL"))
            .query(),
        format!(
            r#"{ARTICLE} LEFT JOIN "authors" AS "__djl0" ON "articles"."writer_id" = "__djl0"."id" LEFT JOIN "countries" AS "__djl1" ON "__djl0"."country_id" = "__djl1"."id" WHERE "__djl1"."name" = 'NL'"#
        ),
    );
}

#[test]
fn missing_relation_filter() {
    assert_eq!(
        Article::metadata()
            .objects()
            .filter(("author__name__isnull", true))
            .query(),
        format!(
            r#"{ARTICLE} LEFT JOIN "authors" AS "__djl0" ON "articles"."writer_id" = "__djl0"."id" WHERE "__djl0"."name" IS NULL"#
        ),
    );
}

#[test]
fn select_related_sql() {
    assert_eq!(
        Article::metadata()
            .objects()
            .filter(("pk", 1))
            .select_related("author")
            .query(),
        r#"SELECT "articles"."id" AS "__dj0_0", "articles"."title" AS "__dj0_1", "articles"."writer_id" AS "__dj0_2", "__dj1"."id" AS "__dj1_0", "__dj1"."name" AS "__dj1_1", "__dj1"."country_id" AS "__dj1_2" FROM "articles" LEFT JOIN "authors" AS "__dj1" ON "articles"."writer_id" = "__dj1"."id" WHERE "articles"."id" = 1"#,
    );
}
