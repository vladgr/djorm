use djorm::lookup;

#[djorm::model(app = "sql_m2m", table = "articles")]
#[many_to_many(Tag, name = "tags", through = ArticleTag,
    from_field = "article_id", to_field = "tag_id", related_name = "articles")]
pub struct Article {
    pub title: String,
}

#[djorm::model(app = "sql_m2m", table = "tags")]
pub struct Tag {
    pub name: String,
}

#[djorm::model(app = "sql_m2m", table = "article_tags")]
pub struct ArticleTag {
    #[foreign_key(Article, related_name = "+")]
    pub article_id: i64,
    #[foreign_key(Tag, related_name = "+")]
    pub tag_id: i64,
}

const ARTICLE: &str =
    r#"SELECT "articles"."id" AS "__dj0_0", "articles"."title" AS "__dj0_1" FROM "articles""#;
const TAG: &str = r#"SELECT "tags"."id" AS "__dj0_0", "tags"."name" AS "__dj0_1" FROM "tags""#;
const TAG_JOINS: &str = r#"LEFT JOIN "article_tags" AS "__djl0" ON "articles"."id" = "__djl0"."article_id" LEFT JOIN "tags" AS "__djl1" ON "__djl0"."tag_id" = "__djl1"."id""#;

#[test]
fn forward_relation_filter() {
    assert_eq!(
        Article::metadata()
            .objects()
            .filter(("tags__name", "Rust"))
            .query(),
        format!(r#"{ARTICLE} {TAG_JOINS} WHERE "__djl1"."name" = 'Rust'"#),
    );
}

#[test]
fn reverse_relation_filter() {
    assert_eq!(
        Tag::metadata()
            .objects()
            .filter(("articles__title", "Rust"))
            .query(),
        format!(
            r#"{TAG} LEFT JOIN "article_tags" AS "__djl0" ON "tags"."id" = "__djl0"."tag_id" LEFT JOIN "articles" AS "__djl1" ON "__djl0"."article_id" = "__djl1"."id" WHERE "__djl1"."title" = 'Rust'"#
        ),
    );
}

#[test]
fn terminal_relation_key() {
    assert_eq!(
        Article::metadata().objects().filter(("tags", 7)).query(),
        format!(r#"{ARTICLE} {TAG_JOINS} WHERE "__djl1"."id" = 7"#),
    );
}

#[test]
fn grouped_filters_share_joins() {
    assert_eq!(
        Article::metadata()
            .objects()
            .filter([lookup("tags__name", "Rust"), lookup("tags__id__gt", 1),])
            .query(),
        format!(r#"{ARTICLE} {TAG_JOINS} WHERE "__djl1"."name" = 'Rust' AND "__djl1"."id" > 1"#),
    );
}

#[test]
fn chained_filters_use_separate_joins() {
    assert_eq!(
        Article::metadata()
            .objects()
            .filter(("tags__name", "Rust"))
            .filter(("tags__name", "Postgres"))
            .query(),
        format!(
            r#"{ARTICLE} {TAG_JOINS} LEFT JOIN "article_tags" AS "__djl2" ON "articles"."id" = "__djl2"."article_id" LEFT JOIN "tags" AS "__djl3" ON "__djl2"."tag_id" = "__djl3"."id" WHERE "__djl1"."name" = 'Rust' AND "__djl3"."name" = 'Postgres'"#
        ),
    );
}

#[test]
fn prefetch_sql_returns_the_primary_query() {
    assert_eq!(
        Article::metadata()
            .objects()
            .filter(("pk", 1))
            .prefetch_related("tags")
            .query(),
        format!(r#"{ARTICLE} WHERE "articles"."id" = 1"#),
    );
}

#[test]
fn distinct_relation_filter() {
    assert_eq!(
        Article::metadata()
            .objects()
            .filter(("tags__name", "Rust"))
            .distinct()
            .query(),
        format!(
            r#"SELECT DISTINCT "articles"."id" AS "__dj0_0", "articles"."title" AS "__dj0_1" FROM "articles" {TAG_JOINS} WHERE "__djl1"."name" = 'Rust'"#
        ),
    );
}
