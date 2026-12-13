use djorm::{lookup, Q};

#[djorm::model(app = "sql_q", table = "products")]
pub struct Product {
    pub name: String,
    pub price: i32,
    pub active: bool,
}

const SELECT: &str = r#"SELECT "products"."id" AS "__dj0_0", "products"."name" AS "__dj0_1", "products"."price" AS "__dj0_2", "products"."active" AS "__dj0_3" FROM "products""#;

#[test]
fn and_conditions() {
    assert_eq!(
        Product::metadata()
            .objects()
            .filter(Q(("price__gte", 10)) & Q(("active", true)))
            .query(),
        format!(r#"{SELECT} WHERE "products"."price" >= 10 AND "products"."active" = TRUE"#),
    );
}

#[test]
fn or_conditions() {
    assert_eq!(
        Product::metadata()
            .objects()
            .filter(Q(("name", "Rust")) | Q(("name", "Postgres")))
            .query(),
        format!(r#"{SELECT} WHERE "products"."name" = 'Rust' OR "products"."name" = 'Postgres'"#),
    );
}

#[test]
fn negated_condition() {
    assert_eq!(
        Product::metadata()
            .objects()
            .filter(!Q(("active", true)))
            .query(),
        format!(r#"{SELECT} WHERE NOT "products"."active" = TRUE"#),
    );
}

#[test]
fn nested_conditions() {
    assert_eq!(
        Product::metadata()
            .objects()
            .filter((Q(("name", "Rust")) | Q(("name", "Postgres"))) & !Q(("price__lt", 10)),)
            .query(),
        format!(
            r#"{SELECT} WHERE ("products"."name" = 'Rust' OR "products"."name" = 'Postgres') AND (NOT "products"."price" < 10)"#
        ),
    );
}

#[test]
fn negated_group() {
    assert_eq!(
        Product::metadata()
            .objects()
            .filter(!(Q(("price__lt", 10)) | Q(("active", false))))
            .query(),
        format!(r#"{SELECT} WHERE NOT ("products"."price" < 10 OR "products"."active" = FALSE)"#),
    );
}

#[test]
fn lookup_group() {
    assert_eq!(
        Product::metadata()
            .objects()
            .filter(Q([lookup("name", "Rust"), lookup("price__gte", 10),]) | Q(("active", true)))
            .query(),
        format!(
            r#"{SELECT} WHERE ("products"."name" = 'Rust' AND "products"."price" >= 10) OR "products"."active" = TRUE"#
        ),
    );
}

#[test]
fn empty_condition() {
    assert_eq!(Product::metadata().objects().filter(Q(())).query(), SELECT);
    assert_eq!(
        Product::metadata()
            .objects()
            .filter(Q(()) | Q(("price", 10)))
            .query(),
        format!(r#"{SELECT} WHERE "products"."price" = 10"#),
    );
}

#[test]
fn borrowed_condition() {
    let active = Q(("active", true));
    assert_eq!(
        Product::metadata()
            .objects()
            .filter(&active & Q(("price__gte", 10)))
            .query(),
        format!(r#"{SELECT} WHERE "products"."active" = TRUE AND "products"."price" >= 10"#),
    );
    assert_eq!(
        Product::metadata().objects().filter(!&active).query(),
        format!(r#"{SELECT} WHERE NOT "products"."active" = TRUE"#),
    );
}
