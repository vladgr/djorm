use std::collections::BTreeMap;

use djorm::sea_orm::sea_query::{Condition, Expr, Order};
use djorm::sea_orm::{
    ColumnTrait, DbBackend, MockDatabase, QuerySelect, QueryTrait, Value, Values,
};
use djorm::{
    get_model, lookup, Date, DateTimeWithTimeZone, Lookup, LookupValue, Registry, RelationKind,
    Time, F, Q,
};

mod models {
    #[djorm::model(app = "lookups", table = "authors")]
    pub struct Author {
        pub name: String,
        pub age: i32,
        #[unique]
        pub code: String,
    }

    #[djorm::model(app = "lookups", table = "entries")]
    #[many_to_many(Tag, name = "tags", through = EntryTag,
        from_field = "entry_id", to_field = "tag_code", related_name = "entries")]
    pub struct Entry {
        #[sea_orm(column_name = "headline")]
        pub title: String,
        pub score: i32,
        pub published: djorm::DateTime,
        pub day: djorm::Date,
        pub clock: djorm::Time,
        pub zoned: djorm::DateTimeWithTimeZone,
        pub active: bool,
        #[foreign_key(Author, related_name = "entries")]
        #[sea_orm(column_name = "writer_id")]
        pub author_id: Option<i64>,
        #[foreign_key(Author, related_name = "reviewed")]
        pub reviewer_id: Option<i64>,
    }

    #[djorm::model(app = "lookups", table = "tags")]
    pub struct Tag {
        #[primary_key]
        pub code: String,
        pub name: String,
        pub age: i32,
        #[foreign_key(Author, related_name = "tags")]
        pub owner_id: Option<i64>,
    }

    #[djorm::model(app = "lookups", table = "entry_tags")]
    pub struct EntryTag {
        #[foreign_key(Entry, related_name = "+")]
        pub entry_id: i32,
        #[foreign_key(Tag, to_field = "code", related_name = "+")]
        pub tag_code: String,
    }

    #[djorm::model(app = "lookups", table = "nodes")]
    #[many_to_many("self", name = "following", through = NodeLink,
        from_field = "from_id", to_field = "to_id", related_name = "followers")]
    pub struct Node {
        #[foreign_key("self", related_name = "children")]
        pub parent_id: Option<i64>,
    }

    #[djorm::model(app = "lookups", table = "node_links")]
    pub struct NodeLink {
        #[foreign_key(Node, related_name = "+")]
        pub from_id: i64,
        #[foreign_key(Node, related_name = "+")]
        pub to_id: i64,
    }

    #[djorm::model(app = "lookups", table = "__djl0")]
    pub struct AliasCollision {
        #[foreign_key(Author, related_name = "+")]
        pub author_id: i64,
    }

    #[djorm::model(app = "lookups", table = "named_foreign_keys")]
    pub struct NamedForeignKey {
        #[foreign_key(Author, related_name = "+")]
        pub author: i64,
    }

    #[djorm::model(app = "lookups", table = "lookup_fields")]
    pub struct LookupFields {
        pub exact: String,
        pub year: i32,
    }

    #[djorm::model(app = "lookups", table = "keyword_references")]
    pub struct KeywordReference {
        #[foreign_key(LookupFields, related_name = "+")]
        pub record_id: i64,
    }
}
use models::{AliasCollision, Author, Entry, EntryTag, Node, NodeLink, Tag};

fn build(path: &str, value: impl Into<LookupValue>) -> djorm::sea_orm::Statement {
    get_model("lookups", "Entry")
        .objects()
        .filter((path, value.into()))
        .build(DbBackend::Postgres)
}

fn values(statement: &djorm::sea_orm::Statement) -> &[Value] {
    &statement.values.as_ref().unwrap().0
}

#[test]
fn all_text_lookups_work_on_local_fk_and_m2m_fields() {
    for (field, joins) in [
        ("title", 0),
        ("author__name", 1),
        ("tags__name", 2),
        ("tags__owner__name", 3),
        ("author__entries__title", 2),
    ] {
        for (op, sql_op, expected) in [
            ("exact", " = ", "Rust"),
            ("iexact", " ILIKE ", "Rust"),
            ("contains", " LIKE ", "%Rust%"),
            ("icontains", " ILIKE ", "%Rust%"),
            ("startswith", " LIKE ", "Rust%"),
            ("istartswith", " ILIKE ", "Rust%"),
            ("endswith", " LIKE ", "%Rust"),
            ("iendswith", " ILIKE ", "%Rust"),
            ("regex", " ~ ", "Rust"),
            ("iregex", " ~* ", "Rust"),
            ("search", " @@ ", "Rust"),
        ] {
            let statement = build(&format!("{field}__{op}"), "Rust");
            assert!(
                statement.sql.contains(sql_op),
                "{field}__{op}: {}",
                statement.sql
            );
            assert_eq!(statement.sql.matches("LEFT JOIN").count(), joins);
            assert_eq!(values(&statement), &[Value::from(expected)]);
        }
    }
    assert!(build("title__search", "Rust")
        .sql
        .contains("to_tsvector(COALESCE("));
    assert!(build("title__search", "Rust")
        .sql
        .contains("plainto_tsquery($1)"));
}

#[test]
fn all_numeric_comparisons_work_through_both_relationship_types() {
    for field in ["score", "author__age", "tags__age", "tags__owner__age"] {
        for (suffix, op) in [
            ("", "="),
            ("__exact", "="),
            ("__gt", ">"),
            ("__gte", ">="),
            ("__lt", "<"),
            ("__lte", "<="),
        ] {
            let statement = build(&format!("{field}{suffix}"), 42);
            assert!(statement.sql.ends_with(&format!(" {op} $1")));
            assert_eq!(values(&statement), &[42.into()]);
        }
        let statement = build(&format!("{field}__in"), vec![1, 3, 5]);
        assert!(statement.sql.ends_with(" IN ($1, $2, $3)"));
        assert_eq!(values(&statement), &[1.into(), 3.into(), 5.into()]);
        let statement = build(&format!("{field}__range"), (2, 8));
        assert!(statement.sql.ends_with(" BETWEEN $1 AND $2"));
        assert_eq!(values(&statement), &[2.into(), 8.into()]);
    }
}

#[test]
fn accepts_runtime_strings_owned_and_borrowed_values_and_lists() {
    let path = String::from("title__startswith");
    let text = String::from("hello");
    assert_eq!(values(&build(&path, &text)), &["hello%".into()]);
    assert_eq!(values(&build(&path, text.clone())), &["hello%".into()]);
    assert_eq!(values(&build("score__in", [1, 2])), &[1.into(), 2.into()]);
    assert_eq!(
        values(&build("score__in", &[1, 2][..])),
        &[1.into(), 2.into()]
    );
    assert_eq!(values(&build("score__range", 1..=2)), &[1.into(), 2.into()]);
    let numbers = vec![1, 2];
    assert_eq!(values(&build("score__in", &numbers)), &[1.into(), 2.into()]);
    let filters = vec![
        lookup(path, text),
        lookup("score__in", [1, 2]),
        lookup("active", true),
    ];
    let query = Entry::objects().filter(&filters);
    assert_eq!(query.build(DbBackend::Postgres).values.unwrap().0.len(), 4);
    let query = Entry::objects().filter(filters.as_slice());
    assert_eq!(query.build(DbBackend::Postgres).values.unwrap().0.len(), 4);
}

#[test]
fn every_temporal_transform_is_chainable() {
    for (name, expression) in [
        ("year", "EXTRACT(year FROM"),
        ("month", "EXTRACT(month FROM"),
        ("day", "EXTRACT(day FROM"),
        ("week", "EXTRACT(week FROM"),
        ("week_day", "EXTRACT(DOW FROM"),
        ("hour", "EXTRACT(hour FROM"),
        ("minute", "EXTRACT(minute FROM"),
        ("second", "FLOOR(EXTRACT(SECOND FROM"),
    ] {
        for prefix in [
            "published",
            "zoned",
            "author__entries__published",
            "tags__entries__published",
        ] {
            let statement = build(&format!("{prefix}__{name}__gte"), 2);
            assert!(statement.sql.contains(expression), "{}", statement.sql);
            assert!(statement.sql.ends_with(" >= $1"));
            assert_eq!(values(&statement), &[2.into()]);
            let exact = build(&format!("{prefix}__{name}"), 2);
            assert!(exact.sql.ends_with(" = $1"));
        }
    }
    let weekday = build("day__week_day__in", [1, 7]);
    assert!(weekday.sql.contains("EXTRACT(DOW FROM"));
    assert!(weekday.sql.contains("+ 1"));
    assert!(weekday.sql.ends_with(" IN ($1, $2)"));
    assert!(build("clock__hour", 8).sql.contains("EXTRACT(hour FROM"));
    assert!(build("published__date__year__range", [2020, 2026])
        .sql
        .contains("BETWEEN"));
    assert!(build("published__time__second", 9)
        .sql
        .contains("FLOOR(EXTRACT(SECOND FROM CAST("));
}

#[test]
fn date_and_time_accept_native_values_or_bound_strings_with_casts() {
    let date = Date::from_ymd_opt(2026, 12, 9).unwrap();
    let time = Time::from_hms_opt(11, 12, 13).unwrap();
    let statement = build("published__date", date);
    assert!(statement
        .sql
        .contains(r#"CAST("entries"."published" AS date) = $1"#));
    assert_eq!(values(&statement), &[date.into()]);
    assert_eq!(values(&build("published__time", time)), &[time.into()]);
    let statement = build("published__date__in", ["2026-01-01", "2026-12-09"]);
    assert!(statement
        .sql
        .ends_with(" IN (CAST($1 AS date), CAST($2 AS date))"));
    assert_eq!(
        values(&statement),
        &["2026-01-01".into(), "2026-12-09".into()]
    );
    assert!(build("published__time__gte", "11:00:00")
        .sql
        .ends_with(" >= CAST($1 AS time)"));
    assert!(build("zoned__gte", "2026-12-09T11:00:00+01:00")
        .sql
        .ends_with(" >= CAST($1 AS timestamptz)"));
    assert!(build("published", date.and_time(time))
        .sql
        .ends_with(" = $1"));
}

#[test]
fn escapes_like_wildcards_and_binds_all_user_input() {
    let input = r#"x%_\'; DROP TABLE entries; --"#;
    for suffix in [
        "contains",
        "icontains",
        "startswith",
        "istartswith",
        "endswith",
        "iendswith",
        "iexact",
    ] {
        let statement = build(&format!("title__{suffix}"), input);
        assert!(!statement.sql.contains("DROP"));
        assert!(statement.sql.ends_with(r#" ESCAPE E'\\'"#));
        let escaped = input
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let expected = match suffix {
            "contains" | "icontains" => format!("%{escaped}%"),
            "startswith" | "istartswith" => format!("{escaped}%"),
            "endswith" | "iendswith" => format!("%{escaped}"),
            _ => escaped,
        };
        assert_eq!(values(&statement), &[expected.into()]);
    }
    for suffix in ["exact", "regex", "iregex", "search"] {
        let statement = build(&format!("title__{suffix}"), input);
        assert!(!statement.sql.contains("DROP"));
        assert_eq!(values(&statement), &[input.into()]);
    }
    assert!(Entry::objects()
        .try_filter(("title; DROP TABLE entries", input))
        .is_err());
}

#[test]
fn handles_null_comparisons_and_empty_in_lists() {
    for path in ["title", "author_id", "author__name", "tags__name", "tags"] {
        assert!(build(path, Option::<String>::None)
            .sql
            .ends_with(" IS NULL"));
        assert!(build(&format!("{path}__isnull"), true)
            .sql
            .ends_with(" IS NULL"));
        assert!(build(&format!("{path}__isnull"), false)
            .sql
            .ends_with(" IS NOT NULL"));
        assert!(build(&format!("{path}__iexact"), Option::<String>::None)
            .sql
            .ends_with(" IS NULL"));
    }
    assert!(build("score__in", Vec::<i32>::new()).sql.ends_with("FALSE"));
    assert!(build("score__in", [None::<i32>]).sql.ends_with("FALSE"));
    assert_eq!(values(&build("score__in", [None, Some(4)])), &[4.into()]);
}

#[test]
fn fk_aliases_terminal_relations_and_renamed_columns() {
    let raw = build("author_id__gte", 3);
    assert!(raw.sql.ends_with(r#""entries"."writer_id" >= $1"#));
    assert!(!raw.sql.contains("JOIN"));
    let related = build("author", 3);
    assert!(related
        .sql
        .contains(r#""entries"."writer_id" = "__djl0"."id""#));
    assert!(related.sql.ends_with(r#""__djl0"."id" = $1"#));
    assert!(build("pk__in", [1, 2])
        .sql
        .ends_with(r#""entries"."id" IN ($1, $2)"#));
    assert!(build("tags__pk__in", ["rust", "orm"])
        .sql
        .ends_with(r#""__djl1"."code" IN ($1, $2)"#));
    assert!(build("tags__in", ["rust"])
        .sql
        .ends_with(r#""__djl1"."code" IN ($1)"#));
    assert!(build("title", "hello")
        .sql
        .contains(r#""entries"."headline" = $1"#));
}

#[test]
fn many_to_many_joins_use_intermediary_fields_and_reverse_correctly() {
    let relation = &djorm::registry()
        .resolve_path(Entry::metadata(), "tags", false)
        .unwrap()[0];
    assert_eq!(relation.kind, RelationKind::ManyToMany);
    let through = relation.through.as_ref().unwrap();
    assert_eq!(through.model, EntryTag::metadata());
    assert_eq!(through.source_field, "entry_id");
    assert_eq!(through.target_field, "tag_code");
    let statement = build("tags__name__contains", "Rust");
    assert!(statement
        .sql
        .contains(r#"LEFT JOIN "entry_tags" AS "__djl0" ON "entries"."id" = "__djl0"."entry_id""#));
    assert!(statement
        .sql
        .contains(r#"LEFT JOIN "tags" AS "__djl1" ON "__djl0"."tag_code" = "__djl1"."code""#));
    let reverse = Tag::objects()
        .filter(("entries__score__gte", 5))
        .build(DbBackend::Postgres);
    assert!(reverse
        .sql
        .contains(r#""tags"."code" = "__djl0"."tag_code""#));
    assert!(reverse
        .sql
        .contains(r#""__djl0"."entry_id" = "__djl1"."id""#));
    assert_eq!(values(&reverse), &[5.into()]);
}

#[test]
fn grouped_filters_share_joins_and_chained_filters_can_match_different_rows() {
    let grouped = Entry::objects()
        .filter([
            lookup("tags__name__startswith", "Rust"),
            lookup("tags__age__gte", 18),
        ])
        .build(DbBackend::Postgres);
    assert_eq!(grouped.sql.matches("LEFT JOIN").count(), 2);
    assert!(grouped.sql.contains(r#""__djl1"."name" LIKE $1"#));
    assert!(grouped.sql.contains(r#""__djl1"."age" >= $2"#));
    let chained = Entry::objects()
        .filter(("tags__name__startswith", "Rust"))
        .filter(("tags__age__gte", 18))
        .build(DbBackend::Postgres);
    assert_eq!(chained.sql.matches("LEFT JOIN").count(), 4);
    assert!(chained.sql.contains(r#""__djl3"."age" >= $2"#));
    let reverse = Author::objects()
        .filter([("entries__score__gt", 2), ("entries__score__lt", 7)])
        .build(DbBackend::Postgres);
    assert_eq!(reverse.sql.matches("LEFT JOIN").count(), 1);
}

#[test]
fn self_relations_multiple_fks_and_colliding_table_aliases_are_unambiguous() {
    let statement = Node::objects()
        .filter([
            lookup("parent__parent__pk", 3),
            lookup("following__followers__pk", 4),
        ])
        .build(DbBackend::Postgres);
    assert_eq!(statement.sql.matches("LEFT JOIN").count(), 6);
    let statement = Entry::objects()
        .filter([lookup("author__name", "a"), lookup("reviewer__name", "b")])
        .build(DbBackend::Postgres);
    assert_eq!(statement.sql.matches("LEFT JOIN").count(), 2);
    assert!(statement.sql.contains(r#""__djl0"."name" = $1"#));
    assert!(statement.sql.contains(r#""__djl1"."name" = $2"#));
    let collision = AliasCollision::objects()
        .filter(("author__name", "a"))
        .build(DbBackend::Postgres);
    assert!(collision
        .sql
        .contains(r#"FROM "__djl0" LEFT JOIN "authors" AS "__djl1""#));
}

#[test]
fn dynamic_filters_keep_typed_results_and_compose_with_native_conditions() {
    let condition = Condition::any()
        .add(Expr::col((models::entry::Entity, models::entry::Column::Score)).gt(1))
        .add(Expr::col((models::entry::Entity, models::entry::Column::Score)).lt(0));
    let base = Entry::objects()
        .filter(condition)
        .filter(("author__age__gte", 18))
        .limit(10);
    let statement = base.clone().build(DbBackend::Postgres);
    assert!(statement.sql.contains(" OR "));
    assert!(statement.sql.contains(" >= $3"));
    let dynamic = base
        .dynamic()
        .filter(("tags__name", "Rust"))
        .select_related("author")
        .prefetch_related("tags__owner")
        .order_by("score", Order::Desc)
        .distinct();
    let sql = dynamic.build(DbBackend::Postgres).sql;
    assert!(sql.starts_with("SELECT DISTINCT "));
    assert!(sql.contains(r#""__djl2"."name" = $4"#));
    assert!(sql.contains(r#"LEFT JOIN "authors" AS "__dj1""#));
    assert!(sql.contains(r#"ORDER BY "entries"."score" DESC LIMIT"#));
    let typed = Entry::objects().filter(models::entry::Column::Id.eq(7));
    assert_eq!(
        typed.clone().build(DbBackend::Postgres),
        typed.sea_orm().build(DbBackend::Postgres)
    );
}

#[test]
fn q_operators_preserve_boolean_grouping_and_bound_parameter_order() {
    let score = Q(("score__gte", 10));
    let title = Q(("title", "Rust"));
    let active = Q(("active", true));
    for (condition, expected, bound) in [
        (
            &score & &title,
            r#""entries"."score" >= $1 AND "entries"."headline" = $2"#,
            vec![10.into(), "Rust".into()],
        ),
        (
            &score | &title,
            r#""entries"."score" >= $1 OR "entries"."headline" = $2"#,
            vec![10.into(), "Rust".into()],
        ),
        (!&score, r#"NOT "entries"."score" >= $1"#, vec![10.into()]),
        (
            !(&score & &title),
            r#"NOT ("entries"."score" >= $1 AND "entries"."headline" = $2)"#,
            vec![10.into(), "Rust".into()],
        ),
        (
            !(&score | &title),
            r#"NOT ("entries"."score" >= $1 OR "entries"."headline" = $2)"#,
            vec![10.into(), "Rust".into()],
        ),
        (
            (&score | &title) & &active,
            r#"("entries"."score" >= $1 OR "entries"."headline" = $2) AND "entries"."active" = $3"#,
            vec![10.into(), "Rust".into(), true.into()],
        ),
        (
            &score & (&title | &active),
            r#""entries"."score" >= $1 AND ("entries"."headline" = $2 OR "entries"."active" = $3)"#,
            vec![10.into(), "Rust".into(), true.into()],
        ),
        (
            &score | &title & &active,
            r#""entries"."score" >= $1 OR ("entries"."headline" = $2 AND "entries"."active" = $3)"#,
            vec![10.into(), "Rust".into(), true.into()],
        ),
    ] {
        for statement in [
            Entry::objects()
                .filter(&condition)
                .build(DbBackend::Postgres),
            Entry::metadata()
                .objects()
                .filter(condition)
                .build(DbBackend::Postgres),
        ] {
            assert_eq!(statement.sql.split_once(" WHERE ").unwrap().1, expected);
            assert_eq!(values(&statement), bound);
        }
    }
}

#[test]
fn q_accepts_existing_filter_inputs_and_reuses_cloned_or_borrowed_conditions() {
    let lookups = vec![lookup("score__gte", F("pk") + 1), lookup("title", "Rust")];
    let grouped = Q(&lookups);
    let native = Q(Condition::any().add(models::entry::Column::Score.lt(100)));
    let active = Q(F("active"));
    let statement = Entry::objects()
        .filter((Q(&grouped) | native.clone()) & !active)
        .build(DbBackend::Postgres);
    assert_eq!(
        statement.sql.split_once(" WHERE ").unwrap().1,
        r#"(("entries"."score" >= "entries"."id" + $1 AND "entries"."headline" = $2) OR "entries"."score" < $3) AND (NOT "entries"."active")"#,
    );
    assert_eq!(values(&statement), &[1.into(), "Rust".into(), 100.into()]);

    let simple = Q(models::entry::Column::Id.eq(7));
    assert_eq!(
        Entry::objects().filter(simple).build(DbBackend::Postgres),
        Entry::objects()
            .filter(models::entry::Column::Id.eq(7))
            .build(DbBackend::Postgres),
    );
    assert_eq!(
        Entry::objects().filter(&grouped).build(DbBackend::Postgres),
        Entry::objects().filter(lookups).build(DbBackend::Postgres),
    );
    assert_eq!(
        Entry::objects()
            .filter(!!grouped.clone())
            .build(DbBackend::Postgres),
        Entry::objects().filter(grouped).build(DbBackend::Postgres),
    );
    assert_eq!(
        Entry::objects().filter(native).build(DbBackend::Postgres),
        Entry::objects()
            .filter(("score__lt", 100))
            .build(DbBackend::Postgres),
    );
    // Arrays remain AND groups, including heterogeneous Lookup values.
    assert_eq!(
        Entry::objects()
            .filter(Q([lookup("score__gt", 1), lookup("active", true)]))
            .build(DbBackend::Postgres),
        Entry::objects()
            .filter([lookup("score__gt", 1), lookup("active", true)])
            .build(DbBackend::Postgres),
    );
}

#[test]
fn empty_q_is_neutral_for_both_connectors_and_negation() {
    let base = Entry::objects().build(DbBackend::Postgres);
    let score = Q(("score__gt", 10));
    let filtered = Entry::objects().filter(&score).build(DbBackend::Postgres);
    for empty in [
        Q(()),
        djorm::QueryCondition::default(),
        Q(Vec::<Lookup>::new()),
        Q([] as [Lookup; 0]),
        !Q(()),
        Q(()) & Q(()),
        Q(()) | !Q(()),
        !(Q(()) & !Q(())),
    ] {
        assert_eq!(
            Entry::objects().filter(&empty).build(DbBackend::Postgres),
            base,
        );
        for condition in [
            &empty & &score,
            &score & &empty,
            &empty | &score,
            &score | &empty,
            (&empty | &score) & &empty,
        ] {
            assert_eq!(
                Entry::objects()
                    .filter(condition)
                    .build(DbBackend::Postgres),
                filtered,
            );
        }
    }
    let mut condition = Q(());
    for value in [1, 2, 3] {
        condition = condition | Q(("score", value));
    }
    let statement = Entry::objects()
        .filter(condition)
        .build(DbBackend::Postgres);
    assert_eq!(statement.sql.matches(" OR ").count(), 2);
    assert_eq!(values(&statement), &[1.into(), 2.into(), 3.into()]);
}

#[test]
fn q_shares_relation_joins_across_branches_and_f_expressions() {
    let grouped = Entry::objects()
        .filter(
            (Q(("tags__name", "Rust")) | Q(("author__name", "Ada")))
                & !Q(("tags__age__lt", F("tags__owner__age"))),
        )
        .build(DbBackend::Postgres);
    assert_eq!(grouped.sql.matches("LEFT JOIN").count(), 4);
    assert!(grouped.sql.contains(r#""__djl1"."name" = $1"#));
    assert!(grouped.sql.contains(r#""__djl2"."name" = $2"#));
    assert!(grouped
        .sql
        .contains(r#"NOT "__djl1"."age" < "__djl3"."age""#));
    assert_eq!(values(&grouped), &["Rust".into(), "Ada".into()]);

    let chained = Entry::objects()
        .filter(Q(("tags__name", "Rust")))
        .dynamic()
        .filter(Q(("tags__age__gt", 18)) | Q(("tags__age__lt", 3)))
        .select_related("author")
        .build(DbBackend::Postgres);
    assert_eq!(chained.sql.matches("LEFT JOIN").count(), 5);
    assert!(chained
        .sql
        .contains(r#""__djl3"."age" > $2 OR "__djl3"."age" < $3"#));
    assert!(chained.sql.contains(r#"LEFT JOIN "authors" AS "__dj1""#));
    assert_eq!(values(&chained), &["Rust".into(), 18.into(), 3.into()]);

    let reverse = Author::objects()
        .filter(Q(("entries__score__gt", 10)) & Q(("entries__active", true)))
        .build(DbBackend::Postgres);
    assert_eq!(reverse.sql.matches("LEFT JOIN").count(), 1);
}

#[test]
fn q_negates_null_checks_and_keeps_empty_in_distinct_from_empty_q() {
    let null = Entry::objects()
        .filter(!Q(("author_id", None::<i64>)))
        .build(DbBackend::Postgres);
    assert!(null.sql.contains(r#"NOT "entries"."writer_id" IS NULL"#));
    assert!(values(&null).is_empty());

    let empty_in = Q(("score__in", Vec::<i32>::new()));
    let statement = Entry::objects()
        .filter(&empty_in | Q(("active", true)))
        .build(DbBackend::Postgres);
    assert!(statement.sql.contains(" OR "));
    let negated = Entry::objects()
        .filter(!empty_in)
        .build(DbBackend::Postgres);
    assert!(negated.sql.contains("NOT"));
}

#[test]
fn invalid_nested_q_conditions_fail_during_filter_construction() {
    for (invalid, path) in [
        (Q(("missing", 1)), "missing"),
        (Q(("tags__missing", 1)), "tags__missing"),
        (Q(("score__range", [1])), "score__range"),
        (Q(("score__gt", F("author__missing"))), "score__gt"),
        (Q(F("score")), "F()"),
    ] {
        let nested = !(Q(("active", true)) | invalid);
        let typed = Entry::objects().try_filter(&nested).unwrap_err();
        let dynamic = Entry::metadata().objects().try_filter(nested).unwrap_err();
        assert_eq!(typed, dynamic);
        assert_eq!(typed.path, path);
        assert_eq!(typed.model, "lookups.Entry");
    }
}

#[test]
#[should_panic(expected = "Invalid lookup 'author__nmae' on 'lookups.Entry'")]
fn q_filter_panics_for_nested_lookup_typos() {
    Entry::objects().filter(!Q(("author__nmae", "Ada")) | Q(("active", true)));
}

#[test]
fn q_resolves_with_the_supplied_registry_and_leaves_clones_unchanged() {
    let registry = Registry::from_models([
        Entry::metadata(),
        Author::metadata(),
        EntryTag::metadata(),
        Tag::metadata(),
    ])
    .unwrap();
    let base = registry.objects(Entry::metadata());
    let condition = Q(("tags__name", "Rust")) | !Q(("author__age__lt", 18));
    let filtered = base.clone().filter(&condition).limit(3);
    assert!(!base.build(DbBackend::Postgres).sql.contains("WHERE"));
    assert!(!base.build(DbBackend::Postgres).sql.contains("JOIN"));
    let statement = filtered.build(DbBackend::Postgres);
    assert_eq!(statement.sql.matches("LEFT JOIN").count(), 3);
    assert!(statement.sql.contains(" OR "));
    assert_eq!(values(&statement), &["Rust".into(), 18.into(), 3u64.into()]);
    assert!(djorm::db::get().is_err());
}

#[tokio::test]
async fn q_filters_preserve_typed_rows_and_dynamic_record_loading() {
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([[Author {
            id: 1,
            name: "Ada".into(),
            age: 30,
            code: "ada".into(),
        }]])
        .append_query_results([vec![row(vec![
            1i64.into(),
            "Ada".into(),
            30.into(),
            "ada".into(),
        ])]])
        .into_connection();
    let condition = Q(("age__gte", 18)) & !Q(("name", "Bob"));
    let authors: Vec<Author> = Author::objects()
        .filter(&condition)
        .all_on(&db)
        .await
        .unwrap();
    let records = Author::metadata()
        .objects()
        .filter(condition)
        .all_on(&db)
        .await
        .unwrap();
    assert_eq!(authors[0].name, "Ada");
    assert_eq!(records[0].to_model::<Author>().unwrap().id, authors[0].id);
    assert!(!records[0].is_loaded("entries"));
    assert_eq!(db.into_transaction_log().len(), 2);
}

#[test]
fn rejects_unknown_paths_invalid_transform_types_and_value_shapes_at_construction() {
    let invalid: Vec<Lookup> = vec![
        lookup("", 1),
        lookup("score__", 1),
        lookup("__score", 1),
        lookup("score____gte", 1),
        lookup("missing", 1),
        lookup("author__missing", 1),
        lookup("tags__missing__name", 1),
        lookup("score__gtee", 1),
        lookup("score__gte__exact", 1),
        lookup("score__year", 1),
        lookup("title__date", "2026-12-09"),
        lookup("day__hour", 8),
        lookup("clock__year", 2026),
        lookup("published__year__month", 3),
        lookup("published__date__time", "12:00"),
        lookup("title__isnull", "true"),
        lookup("score__contains", "3"),
        lookup("title__contains", 3),
        lookup("score__exact", "3"),
        lookup("active", 1),
        lookup("score__gt", Option::<i32>::None),
        lookup("score__in", 1),
        lookup("score__range", 1),
        lookup("score__range", [1]),
        lookup("score__range", [1, 2, 3]),
        lookup("score__range", [None, Some(2)]),
        lookup("score", [1, 2]),
        lookup("score__in", ["bad"]),
        lookup("published__date", 20261209),
    ];
    for lookup in invalid {
        let path = lookup.path.clone();
        let error = Entry::objects().try_filter(lookup.clone()).unwrap_err();
        assert_eq!(error.path, path);
        assert!(error.to_string().contains("lookups.Entry"));
        assert!(get_model("lookups", "Entry")
            .objects()
            .try_filter(lookup)
            .is_err());
    }
}

#[test]
#[should_panic(expected = "Invalid lookup 'author__nmae' on 'lookups.Entry'")]
fn filter_panics_for_string_typos_without_requiring_database_setup() {
    Entry::objects().filter(("author__nmae", "Rust"));
}

#[test]
fn uses_isolated_registry_and_preserves_clones_and_laziness() {
    let registry = Registry::from_models([
        Entry::metadata(),
        Author::metadata(),
        EntryTag::metadata(),
        Tag::metadata(),
    ])
    .unwrap();
    let base = registry.objects(Entry::metadata());
    let filtered = base
        .clone()
        .filter(("tags__owner__name__iexact", "a"))
        .limit(3)
        .offset(1);
    assert_eq!(
        filtered
            .build(DbBackend::Postgres)
            .sql
            .matches("LEFT JOIN")
            .count(),
        3
    );
    assert!(!base.build(DbBackend::Postgres).sql.contains("JOIN"));
    assert!(djorm::db::get().is_err());
}

fn row(values: Vec<Value>) -> BTreeMap<String, Value> {
    values
        .into_iter()
        .enumerate()
        .map(|(index, value)| (format!("__dj0_{index}"), value))
        .collect()
}

#[tokio::test]
async fn typed_filter_execution_keeps_native_row_type() {
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([[Author {
            id: 1,
            name: "Ada".into(),
            age: 30,
            code: "ada".into(),
        }]])
        .into_connection();
    let authors: Vec<Author> = Author::objects()
        .filter(("age__gte", 18))
        .all_on(&db)
        .await
        .unwrap();
    assert_eq!(authors[0].name, "Ada");
    let log = db.into_transaction_log();
    assert_eq!(log.len(), 1);
    assert!(format!("{log:?}").contains("age"));
}

#[tokio::test]
async fn filtering_does_not_populate_relation_caches() {
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([vec![
            row(vec![1i64.into(), "Ada".into(), 30.into(), "ada".into()]),
            row(vec![2i64.into(), "Bob".into(), 40.into(), "bob".into()]),
            row(vec![
                3i64.into(),
                "No tags".into(),
                50.into(),
                "none".into(),
            ]),
        ]])
        .into_connection();
    let authors = Author::objects()
        .filter(("tags__name__icontains", "rust"))
        .dynamic()
        .all_on(&db)
        .await
        .unwrap();
    assert!(!authors[0].is_loaded("tags"));
    assert_eq!(db.into_transaction_log().len(), 1);
}

#[tokio::test]
async fn m2m_prefetch_caches_collections_and_nested_paths_without_n_plus_one() {
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([
            vec![
                row(vec![1i64.into(), Value::BigInt(None)]),
                row(vec![2i64.into(), Value::BigInt(None)]),
                row(vec![3i64.into(), Value::BigInt(None)]),
            ],
            vec![
                row(vec![1i64.into(), 1i64.into(), 10i64.into()]),
                row(vec![2i64.into(), 2i64.into(), 10i64.into()]),
                row(vec![3i64.into(), 2i64.into(), 20i64.into()]),
            ],
            vec![
                row(vec![10i64.into(), 100i64.into()]),
                row(vec![20i64.into(), Value::BigInt(None)]),
            ],
            vec![row(vec![100i64.into(), Value::BigInt(None)])],
        ])
        .into_connection();
    let nodes = Node::objects()
        .filter(("following__pk__gte", 10))
        .prefetch_related("following__parent")
        .all_on(&db)
        .await
        .unwrap();
    assert_eq!(nodes[0].related_many("following").len(), 1);
    assert_eq!(nodes[1].related_many("following").len(), 2);
    assert_eq!(nodes[2].related_many("following").len(), 0);
    for node in &nodes[..2] {
        let following = &node.related_many("following")[0];
        assert_eq!(following.get::<i64>("id"), 10);
        assert_eq!(
            following.related_one("parent").unwrap().get::<i64>("id"),
            100
        );
    }
    assert!(nodes[1].related_many("following")[1]
        .related_one("parent")
        .is_none());
    let queries = db.into_transaction_log();
    assert_eq!(queries.len(), 4);
    let log = format!("{queries:?}");
    assert!(log.contains("node_links"));
    assert!(log.contains("100"));
}

#[tokio::test]
async fn reverse_m2m_and_integer_width_normalization_work_in_prefetch() {
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([
            vec![
                row(vec![
                    "rust".into(),
                    "Rust".into(),
                    1.into(),
                    Value::BigInt(None),
                ]),
                row(vec![
                    "empty".into(),
                    "Empty".into(),
                    2.into(),
                    Value::BigInt(None),
                ]),
            ],
            vec![row(vec![1i64.into(), 42i32.into(), "rust".into()])],
            vec![entry_row(42)],
        ])
        .into_connection();
    let tags = Tag::objects()
        .prefetch_related("entries")
        .all_on(&db)
        .await
        .unwrap();
    assert_eq!(tags[0].related_many("entries")[0].get::<i64>("id"), 42);
    assert!(tags[1].related_many("entries").is_empty());
    assert_eq!(db.into_transaction_log().len(), 3);
}

fn entry_row(id: i64) -> BTreeMap<String, Value> {
    let date = Date::from_ymd_opt(2026, 12, 9).unwrap();
    let time = Time::from_hms_opt(11, 0, 0).unwrap();
    let zoned: DateTimeWithTimeZone = "2026-12-09T11:00:00+01:00".parse().unwrap();
    row(vec![
        id.into(),
        "Post".into(),
        5.into(),
        date.and_time(time).into(),
        date.into(),
        time.into(),
        zoned.into(),
        true.into(),
        Value::BigInt(None),
        Value::BigInt(None),
    ])
}

#[tokio::test]
async fn forward_m2m_uses_normalized_parent_keys_and_skips_empty_links() {
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([
            vec![entry_row(42), entry_row(43)],
            vec![row(vec![1i64.into(), 42i32.into(), "rust".into()])],
            vec![row(vec![
                "rust".into(),
                "Rust".into(),
                1.into(),
                Value::BigInt(None),
            ])],
        ])
        .into_connection();
    let entries = Entry::objects()
        .prefetch_related("tags")
        .all_on(&db)
        .await
        .unwrap();
    assert_eq!(
        entries[0].related_many("tags")[0].get::<String>("code"),
        "rust"
    );
    assert!(entries[1].related_many("tags").is_empty());
    assert_eq!(db.into_transaction_log().len(), 3);

    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([vec![row(vec![1i64.into(), Value::BigInt(None)])], vec![]])
        .into_connection();
    let nodes = Node::objects()
        .prefetch_related("following")
        .all_on(&db)
        .await
        .unwrap();
    assert!(nodes[0].related_many("following").is_empty());
    assert_eq!(db.into_transaction_log().len(), 2);
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([Vec::<BTreeMap<String, Value>>::new()])
        .into_connection();
    assert!(Node::objects()
        .prefetch_related("following")
        .all_on(&db)
        .await
        .unwrap()
        .is_empty());
    assert_eq!(db.into_transaction_log().len(), 1);
}

#[test]
#[should_panic(expected = "select_related cannot follow a collection")]
fn m2m_select_related_reports_use_prefetch() {
    Entry::objects().select_related("tags__owner");
}

#[test]
fn intermediary_types_are_registered_normally() {
    assert!(get_model("lookups", "NodeLink").is::<NodeLink>());
    assert_eq!(get_model("lookups", "Entry").fields().len(), 10);
    let statement = Entry::objects()
        .filter([lookup("score__range", (1, 3)), lookup("title", "Rust")])
        .build(DbBackend::Postgres);
    assert_eq!(
        statement.values,
        Some(Values(vec![1.into(), 3.into(), "Rust".into()]))
    );
}

#[test]
fn fk_fields_without_id_suffix_and_fields_named_like_lookups_are_resolved() {
    let direct = models::NamedForeignKey::objects()
        .filter(("author__gte", 3))
        .build(DbBackend::Postgres);
    assert!(!direct.sql.contains("JOIN"));
    assert!(direct
        .sql
        .ends_with(r#""named_foreign_keys"."author" >= $1"#));
    let nested = models::NamedForeignKey::objects()
        .filter(("author__name__iexact", "Ada"))
        .build(DbBackend::Postgres);
    assert_eq!(nested.sql.matches("LEFT JOIN").count(), 1);
    assert!(nested.sql.contains(r#""__djl0"."name" ILIKE $1"#));
    let keyword = models::KeywordReference::objects()
        .filter(("record__exact", "yes"))
        .build(DbBackend::Postgres);
    assert!(keyword.sql.ends_with(r#""__djl0"."exact" = $1"#));
    let keyword = models::KeywordReference::objects()
        .filter(("record__year__gte", 2026))
        .build(DbBackend::Postgres);
    assert!(keyword.sql.ends_with(r#""__djl0"."year" >= $1"#));
}

#[test]
fn f_references_compare_fields_on_typed_and_dynamic_queries() {
    for (suffix, operator) in [
        ("exact", "="),
        ("gt", ">"),
        ("gte", ">="),
        ("lt", "<"),
        ("lte", "<="),
    ] {
        let path = format!("score__{suffix}");
        let reference = F(String::from("author__age"));
        let queries = [
            Entry::objects()
                .filter((&path, &reference))
                .build(DbBackend::Postgres),
            get_model("lookups", "Entry")
                .objects()
                .filter((&path, reference))
                .build(DbBackend::Postgres),
        ];
        for statement in queries {
            assert!(
                statement
                    .sql
                    .ends_with(&format!(r#""entries"."score" {operator} "__djl0"."age""#)),
                "{}",
                statement.sql
            );
            assert_eq!(statement.sql.matches("LEFT JOIN").count(), 1);
            assert!(values(&statement).is_empty());
        }
    }
    assert!(build("score__gt", F("pk"))
        .sql
        .ends_with(r#""entries"."score" > "entries"."id""#));
}

#[test]
fn f_foreign_keys_use_stored_columns_and_preserve_null_comparisons() {
    let statement = build("author_id", F("reviewer"));
    assert!(!statement.sql.contains("JOIN"));
    assert!(statement
        .sql
        .ends_with(r#""entries"."writer_id" = "entries"."reviewer_id""#));
    assert!(!statement.sql.contains("IS NULL"));
    let named = models::NamedForeignKey::objects()
        .filter(("id", F("author")))
        .build(DbBackend::Postgres);
    assert!(!named.sql.contains("JOIN"));
    assert!(named
        .sql
        .ends_with(r#""named_foreign_keys"."id" = "named_foreign_keys"."author""#));
    let keyword = models::KeywordReference::objects()
        .filter(("record__exact", F("record__exact")))
        .build(DbBackend::Postgres);
    assert_eq!(keyword.sql.matches("LEFT JOIN").count(), 1);
    assert!(keyword
        .sql
        .ends_with(r#""__djl0"."exact" = "__djl0"."exact""#));
}

#[test]
fn f_arithmetic_preserves_operand_order_grouping_and_bound_constants() {
    for (expression, expected, bound) in [
        (F("score") + 2, r#""entries"."score" + $1"#, vec![2.into()]),
        (F("score") - 2, r#""entries"."score" - $1"#, vec![2.into()]),
        (F("score") * 2, r#""entries"."score" * $1"#, vec![2.into()]),
        (F("score") / 2, r#""entries"."score" / $1"#, vec![2.into()]),
        (F("score") % 2, r#""entries"."score" % $1"#, vec![2.into()]),
        (2 + F("score"), r#"$1 + "entries"."score""#, vec![2.into()]),
        (2 - F("score"), r#"$1 - "entries"."score""#, vec![2.into()]),
        (2 * F("score"), r#"$1 * "entries"."score""#, vec![2.into()]),
        (2 / F("score"), r#"$1 / "entries"."score""#, vec![2.into()]),
        (2 % F("score"), r#"$1 % "entries"."score""#, vec![2.into()]),
        (-F("score"), r#"-("entries"."score")"#, vec![]),
        (
            F("score").pow(2),
            r#"POWER("entries"."score", $1)"#,
            vec![2.into()],
        ),
        (
            (F("score") + 2) * (F("pk") - 3),
            r#"("entries"."score" + $1) * ("entries"."id" - $2)"#,
            vec![2.into(), 3.into()],
        ),
        (
            F("score") - (F("pk") - 3),
            r#""entries"."score" - ("entries"."id" - $1)"#,
            vec![3.into()],
        ),
    ] {
        let statement = build("score__gt", expression);
        assert!(
            statement.sql.contains(expected),
            "{expected}: {}",
            statement.sql
        );
        assert_eq!(values(&statement), bound);
    }
    let reusable = F("score");
    let statement = build("score__gte", &reusable + &reusable);
    assert!(statement
        .sql
        .ends_with(r#""entries"."score" >= "entries"."score" + "entries"."score""#));
}

#[test]
fn f_supports_integer_bitwise_operations_and_boolean_negation() {
    for (expression, operator) in [
        (F("score") & 2, "&"),
        (F("score") | 2, "|"),
        (F("score") ^ 2, "#"),
        (F("score") << 2, "<<"),
        (F("score") >> 2, ">>"),
    ] {
        let statement = build("score", expression);
        assert!(
            statement
                .sql
                .contains(&format!(r#""entries"."score" {operator} $1"#)),
            "{}",
            statement.sql
        );
        assert_eq!(values(&statement), &[2.into()]);
    }
    let statement = build("active", !F("active"));
    assert!(
        statement.sql.contains(r#"NOT "entries"."active""#),
        "{}",
        statement.sql
    );
    assert!(values(&statement).is_empty());
    for (expression, expected) in [
        (F("active"), r#"WHERE "entries"."active""#),
        (!F("active"), r#"WHERE NOT "entries"."active""#),
    ] {
        let typed = Entry::objects()
            .filter(expression.clone())
            .build(DbBackend::Postgres);
        let dynamic = Entry::metadata()
            .objects()
            .filter(expression)
            .build(DbBackend::Postgres);
        assert!(typed.sql.ends_with(expected), "{}", typed.sql);
        assert!(dynamic.sql.ends_with(expected), "{}", dynamic.sql);
    }
    assert!(Entry::objects().try_filter(F("score")).is_err());
    assert!(Entry::metadata().objects().try_filter(F("title")).is_err());
}

#[test]
fn f_references_share_group_joins_and_keep_chained_groups_separate() {
    let grouped = Entry::objects()
        .filter([
            lookup("tags__age__gt", F("tags__owner__age")),
            lookup("score__gte", F("tags__age") + F("author__age")),
        ])
        .build(DbBackend::Postgres);
    assert_eq!(grouped.sql.matches("LEFT JOIN").count(), 4);
    assert!(grouped.sql.contains(r#""__djl1"."age" > "__djl2"."age""#));
    assert!(grouped.sql.contains(r#""__djl1"."age" + "__djl3"."age""#));
    let chained = Entry::objects()
        .filter(("tags__age__gt", F("tags__owner__age")))
        .filter(("tags__age__lt", F("tags__owner__age") + 10))
        .build(DbBackend::Postgres);
    assert_eq!(chained.sql.matches("LEFT JOIN").count(), 6);
    assert!(chained
        .sql
        .contains(r#""__djl4"."age" < "__djl5"."age" + $1"#));
    let reverse = Author::objects()
        .filter(("age__gte", F("entries__score")))
        .build(DbBackend::Postgres);
    assert_eq!(reverse.sql.matches("LEFT JOIN").count(), 1);
    let collision = AliasCollision::objects()
        .filter(("author__name", F("author__name")))
        .build(DbBackend::Postgres);
    assert_eq!(collision.sql.matches("LEFT JOIN").count(), 1);
    assert!(collision
        .sql
        .ends_with(r#""__djl1"."name" = "__djl1"."name""#));
}

#[test]
fn f_resolves_date_transforms_on_both_sides() {
    let statement = build("day", F("published__date"));
    assert!(statement
        .sql
        .ends_with(r#""entries"."day" = CAST("entries"."published" AS date)"#));
    let statement = build(
        "published__year__gte",
        F("author__entries__published__year") + 1,
    );
    assert!(statement
        .sql
        .contains(r#"EXTRACT(year FROM "entries"."published")"#));
    assert!(statement
        .sql
        .contains(r#"EXTRACT(year FROM "__djl1"."published")"#));
    assert!(statement.sql.contains("+ $1"));
    assert_eq!(values(&statement), &[1.into()]);
}

#[test]
fn f_text_lookups_escape_referenced_patterns_in_sql() {
    for (suffix, operator) in [
        ("contains", " LIKE "),
        ("icontains", " ILIKE "),
        ("startswith", " LIKE "),
        ("istartswith", " ILIKE "),
        ("endswith", " LIKE "),
        ("iendswith", " ILIKE "),
    ] {
        let statement = build(&format!("title__{suffix}"), F("author__name"));
        assert!(statement.sql.contains(operator), "{}", statement.sql);
        assert!(statement
            .sql
            .contains(r#"REPLACE(REPLACE(REPLACE("__djl0"."name", CHR(92)"#));
        assert!(statement.sql.contains("ESCAPE E'\\\\'"));
        assert!(values(&statement).is_empty());
    }
    assert!(build("title__iexact", F("author__name"))
        .sql
        .ends_with(r#"LOWER("entries"."headline") = LOWER("__djl0"."name")"#));
    assert!(build("title__regex", F("author__name"))
        .sql
        .ends_with(r#""entries"."headline" ~ "__djl0"."name""#));
    assert!(build("title__iregex", F("author__name"))
        .sql
        .ends_with(r#""entries"."headline" ~* "__djl0"."name""#));
    assert!(build("title__search", F("author__name"))
        .sql
        .contains(r#"plainto_tsquery("__djl0"."name")"#));
}

#[test]
fn invalid_f_references_and_operations_fail_before_execution() {
    for invalid in [
        lookup("score", F("")),
        lookup("score", F("score__")),
        lookup("score", F("missing")),
        lookup("score", F("author__missing")),
        lookup("score", F("score\0")),
        lookup("score", F("score__gte")),
        lookup("score", F("score__year")),
        lookup("score", F("title")),
        lookup("score", F("title") + 1),
        lookup("score", F("score") + "bad"),
        lookup("score", F("score") + [1, 2]),
        lookup("score", F("score") + None::<i32>),
        lookup("score", -F("title")),
        lookup("score", !F("score")),
        lookup("score", F("score") & 1.5),
        lookup("score", F("score").pow(2) & 3),
        lookup("score", F("score") % 1.5),
        lookup("score", F("title").pow(2)),
        lookup("score__in", F("score")),
        lookup("score__range", F("score")),
        lookup("active__isnull", F("active")),
        lookup("title__icontains", F("score")),
    ] {
        let error = Entry::objects().try_filter(invalid.clone()).unwrap_err();
        assert_eq!(error.path, invalid.path);
        assert_eq!(error.model, "lookups.Entry");
        assert!(get_model("lookups", "Entry")
            .objects()
            .try_filter(invalid)
            .is_err());
    }
    let error = Entry::objects()
        .try_filter(("score__gt", F("author__missing")))
        .unwrap_err();
    assert!(error.reason.contains("author__missing"));
}

#[test]
fn f_expressions_use_the_supplied_registry_and_leave_clones_unchanged() {
    let registry = Registry::from_models([
        Entry::metadata(),
        Author::metadata(),
        EntryTag::metadata(),
        Tag::metadata(),
    ])
    .unwrap();
    let base = registry.objects(Entry::metadata());
    let filtered = base
        .clone()
        .filter(("score__gt", F("tags__owner__age") + 1));
    assert!(!base.build(DbBackend::Postgres).sql.contains("JOIN"));
    assert_eq!(
        filtered
            .build(DbBackend::Postgres)
            .sql
            .matches("LEFT JOIN")
            .count(),
        3
    );
    assert!(djorm::db::get().is_err());
}

#[tokio::test]
async fn f_filters_preserve_typed_rows_and_dynamic_record_loading() {
    let author: BTreeMap<String, Value> = [
        ("id", 1i64.into()),
        ("name", "Alice".into()),
        ("age", 20.into()),
        ("code", "a".into()),
    ]
    .into_iter()
    .map(|(name, value)| (name.into(), value))
    .collect();
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([vec![author], vec![entry_row(42)]])
        .into_connection();
    let authors: Vec<Author> = Author::objects()
        .filter(("age__gt", F("entries__score") + 1))
        .all_on(&db)
        .await
        .unwrap();
    assert_eq!(authors[0].name, "Alice");
    let records = get_model("lookups", "Entry")
        .objects()
        .filter(("score__gt", F("author__age") + 2))
        .all_on(&db)
        .await
        .unwrap();
    assert_eq!(records[0].to_model::<Entry>().unwrap().id, 42);
    assert!(!records[0].is_loaded("author"));
    assert_eq!(db.into_transaction_log().len(), 2);
}

#[tokio::test]
async fn m2m_prefetch_bounds_both_link_and_target_parameter_batches() {
    let parents: Vec<_> = (1..=1001i64)
        .map(|id| row(vec![id.into(), Value::BigInt(None)]))
        .collect();
    let links: Vec<_> = (1..=1001i64)
        .map(|id| row(vec![id.into(), id.into(), (id + 2000).into()]))
        .collect();
    let targets: Vec<_> = (2001..=3001i64)
        .map(|id| row(vec![id.into(), Value::BigInt(None)]))
        .collect();
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([
            parents,
            links[..1000].to_vec(),
            links[1000..].to_vec(),
            targets[..1000].to_vec(),
            targets[1000..].to_vec(),
        ])
        .into_connection();
    let nodes = Node::objects()
        .prefetch_related("following")
        .all_on(&db)
        .await
        .unwrap();
    assert_eq!(nodes.len(), 1001);
    assert_eq!(nodes[0].related_many("following")[0].get::<i64>("id"), 2001);
    assert_eq!(
        nodes[1000].related_many("following")[0].get::<i64>("id"),
        3001
    );
    assert_eq!(db.into_transaction_log().len(), 5);
}

#[tokio::test]
async fn nested_m2m_prefetch_populates_each_collection() {
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([
            vec![row(vec![1i64.into(), Value::BigInt(None)])],
            vec![row(vec![1i64.into(), 1i64.into(), 2i64.into()])],
            vec![row(vec![2i64.into(), Value::BigInt(None)])],
            vec![row(vec![2i64.into(), 2i64.into(), 3i64.into()])],
            vec![row(vec![3i64.into(), Value::BigInt(None)])],
        ])
        .into_connection();
    let nodes = Node::objects()
        .prefetch_related("following__following")
        .all_on(&db)
        .await
        .unwrap();
    let following = &nodes[0].related_many("following")[0];
    assert_eq!(following.get::<i64>("id"), 2);
    assert_eq!(following.related_many("following")[0].get::<i64>("id"), 3);
    assert_eq!(db.into_transaction_log().len(), 5);
}
