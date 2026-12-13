use djorm::{F, Q};

#[djorm::model(app = "sql_f", table = "items")]
pub struct Item {
    pub amount: i32,
    pub minimum: i32,
    pub enabled: bool,
}

const SELECT: &str = r#"SELECT "items"."id" AS "__dj0_0", "items"."amount" AS "__dj0_1", "items"."minimum" AS "__dj0_2", "items"."enabled" AS "__dj0_3" FROM "items""#;

#[test]
fn field_comparisons() {
    for (suffix, operator) in [
        ("", "="),
        ("__exact", "="),
        ("__gt", ">"),
        ("__gte", ">="),
        ("__lte", "<="),
        ("__lt", "<"),
    ] {
        assert_eq!(
            Item::metadata()
                .objects()
                .filter((format!("amount{suffix}"), F("minimum")))
                .query(),
            format!(r#"{SELECT} WHERE "items"."amount" {operator} "items"."minimum""#),
        );
    }
}

#[test]
fn arithmetic() {
    for (expression, expected) in [
        (F("minimum") + 2, r#""items"."minimum" + 2"#),
        (F("minimum") - 2, r#""items"."minimum" - 2"#),
        (F("minimum") * 2, r#""items"."minimum" * 2"#),
        (F("minimum") / 2, r#""items"."minimum" / 2"#),
        (F("minimum") % 2, r#""items"."minimum" % 2"#),
    ] {
        assert_eq!(
            Item::metadata()
                .objects()
                .filter(("amount__gte", expression))
                .query(),
            format!(r#"{SELECT} WHERE "items"."amount" >= {expected}"#),
        );
    }
}

#[test]
fn grouped_arithmetic() {
    assert_eq!(
        Item::metadata()
            .objects()
            .filter(("amount__gt", (F("minimum") + 2) * 3))
            .query(),
        format!(r#"{SELECT} WHERE "items"."amount" > ("items"."minimum" + 2) * 3"#),
    );
}

#[test]
fn literal_on_the_left() {
    assert_eq!(
        Item::metadata()
            .objects()
            .filter(("amount__gt", 10 - F("minimum")))
            .query(),
        format!(r#"{SELECT} WHERE "items"."amount" > 10 - "items"."minimum""#),
    );
}

#[test]
fn negative_field() {
    assert_eq!(
        Item::metadata()
            .objects()
            .filter(("amount", -F("minimum")))
            .query(),
        format!(r#"{SELECT} WHERE "items"."amount" = (-("items"."minimum"))"#),
    );
}

#[test]
fn boolean_filters() {
    assert_eq!(
        Item::metadata().objects().filter(F("enabled")).query(),
        format!(r#"{SELECT} WHERE "items"."enabled""#),
    );
    assert_eq!(
        Item::metadata().objects().filter(!F("enabled")).query(),
        format!(r#"{SELECT} WHERE NOT "items"."enabled""#),
    );
}

#[test]
fn f_inside_q() {
    assert_eq!(
        Item::metadata()
            .objects()
            .filter(Q(("amount__gte", F("minimum") + 2)) | Q(F("enabled")))
            .query(),
        format!(r#"{SELECT} WHERE "items"."amount" >= "items"."minimum" + 2 OR "items"."enabled""#),
    );
}
