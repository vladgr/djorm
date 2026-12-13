use djorm::sea_orm::Value;
use djorm::{
    BigDecimal, Date, DateTime, DateTimeLocal, DateTimeUtc, DateTimeWithTimeZone, Decimal, Json,
    LookupValue, Model, Time, Uuid,
};

macro_rules! value_model {
    ($name:ident, $table:literal, $ty:ty) => {
        #[djorm::model(app = "sql_filter", table = $table)]
        pub struct $name {
            pub value: $ty,
        }
    };
}

value_model!(Signed8, "signed8", i8);
value_model!(Signed16, "signed16", i16);
value_model!(Signed32, "signed32", i32);
value_model!(Signed64, "signed64", i64);
value_model!(Unsigned8, "unsigned8", u8);
value_model!(Unsigned16, "unsigned16", u16);
value_model!(Unsigned32, "unsigned32", u32);
value_model!(Unsigned64, "unsigned64", u64);
value_model!(Float32, "float32", f32);
value_model!(Float64, "float64", f64);
value_model!(FixedDecimal, "fixed_decimal", Decimal);
value_model!(PreciseDecimal, "precise_decimal", BigDecimal);
value_model!(Text, "texts", String);
#[djorm::model(app = "sql_filter", table = "characters")]
pub struct Character {
    #[sea_orm(column_type = "Char(Some(1))")]
    pub value: String,
}
value_model!(Boolean, "booleans", bool);
value_model!(Identifier, "identifiers", Uuid);
#[djorm::model(app = "sql_filter", table = "documents")]
pub struct Document {
    #[sea_orm(column_type = "JsonBinary")]
    pub value: Json,
}
value_model!(Binary, "binaries", Vec<u8>);
value_model!(CalendarDate, "calendar_dates", Date);
value_model!(ClockTime, "clock_times", Time);
value_model!(Timestamp, "timestamps", DateTime);
value_model!(UtcTimestamp, "utc_timestamps", DateTimeUtc);
value_model!(LocalTimestamp, "local_timestamps", DateTimeLocal);
value_model!(ZonedTimestamp, "zoned_timestamps", DateTimeWithTimeZone);
value_model!(Nullable, "nullables", Option<i32>);

fn assert_filter(
    model: Model,
    table: &str,
    path: &str,
    value: impl Into<LookupValue>,
    predicate: &str,
) {
    assert_eq!(
        model.objects().filter((path, value.into())).query(),
        format!(
            "SELECT \"{table}\".\"id\" AS \"__dj0_0\", \"{table}\".\"value\" AS \"__dj0_1\" \
             FROM \"{table}\" WHERE \"{table}\".\"value\" {predicate}"
        ),
        "{table}.{path}",
    );
}

fn assert_comparisons(model: Model, table: &str, value: impl Into<LookupValue>, literal: &str) {
    let value = value.into();
    for (suffix, operator) in [
        ("", "="),
        ("__exact", "="),
        ("__gt", ">"),
        ("__gte", ">="),
        ("__lte", "<="),
        ("__lt", "<"),
    ] {
        assert_filter(
            model,
            table,
            &format!("value{suffix}"),
            value.clone(),
            &format!("{operator} {literal}"),
        );
    }
}

#[test]
fn signed_integer_comparisons() {
    assert_comparisons(Signed8::metadata(), "signed8", -8i8, "-8");
    assert_comparisons(Signed16::metadata(), "signed16", -1600i16, "-1600");
    assert_comparisons(Signed32::metadata(), "signed32", -32000i32, "-32000");
    assert_comparisons(Signed64::metadata(), "signed64", -640000i64, "-640000");
}

#[test]
fn unsigned_integer_comparisons() {
    assert_comparisons(Unsigned8::metadata(), "unsigned8", 8u8, "8");
    assert_comparisons(Unsigned16::metadata(), "unsigned16", 1600u16, "1600");
    assert_comparisons(Unsigned32::metadata(), "unsigned32", 32000u32, "32000");
    assert_comparisons(Unsigned64::metadata(), "unsigned64", 640000u64, "640000");
}

#[test]
fn floating_point_comparisons() {
    assert_comparisons(Float32::metadata(), "float32", 1.25f32, "1.25");
    assert_comparisons(Float64::metadata(), "float64", 2.5f64, "2.5");
}

#[test]
fn decimal_comparisons() {
    assert_comparisons(
        FixedDecimal::metadata(),
        "fixed_decimal",
        Decimal::new(1995, 2),
        "19.95",
    );
    assert_comparisons(
        PreciseDecimal::metadata(),
        "precise_decimal",
        "12345678901234567890.123456789"
            .parse::<BigDecimal>()
            .unwrap(),
        "12345678901234567890.123456789",
    );
}

#[test]
fn string_comparisons_and_contains() {
    assert_comparisons(Text::metadata(), "texts", "Rust", "'Rust'");
    assert_filter(
        Text::metadata(),
        "texts",
        "value__contains",
        "Rust",
        r#"LIKE '%Rust%' ESCAPE E'\\'"#,
    );
}

#[test]
fn character_comparisons() {
    assert_comparisons(Character::metadata(), "characters", 'R', "'R'");
}

#[test]
fn boolean_equality() {
    for (value, literal) in [(true, "TRUE"), (false, "FALSE")] {
        for path in ["value", "value__exact"] {
            assert_filter(
                Boolean::metadata(),
                "booleans",
                path,
                value,
                &format!("= {literal}"),
            );
        }
    }
}

#[test]
fn uuid_comparisons() {
    let id = Uuid::parse_str("67e55044-10b1-426f-9247-bb680e5fe0c8").unwrap();
    assert_comparisons(
        Identifier::metadata(),
        "identifiers",
        id,
        "'67e55044-10b1-426f-9247-bb680e5fe0c8'",
    );
}

#[test]
fn json_equality() {
    let document: Json = r#"{"active":true}"#.parse().unwrap();
    for path in ["value", "value__exact"] {
        assert_filter(
            Document::metadata(),
            "documents",
            path,
            document.clone(),
            r#"= E'{\"active\":true}'"#,
        );
    }
}

#[test]
fn binary_equality() {
    for path in ["value", "value__exact"] {
        assert_filter(
            Binary::metadata(),
            "binaries",
            path,
            Value::from(vec![0u8, 1, 255]),
            r#"= '\x0001FF'"#,
        );
    }
}

#[test]
fn date_comparisons() {
    assert_comparisons(
        CalendarDate::metadata(),
        "calendar_dates",
        Date::from_ymd_opt(2026, 12, 13).unwrap(),
        "'2026-12-13'",
    );
}

#[test]
fn time_comparisons() {
    assert_comparisons(
        ClockTime::metadata(),
        "clock_times",
        Time::from_hms_opt(11, 12, 13).unwrap(),
        "'11:12:13.000000'",
    );
}

#[test]
fn datetime_comparisons() {
    let timestamp = Date::from_ymd_opt(2026, 12, 13)
        .unwrap()
        .and_hms_opt(11, 12, 13)
        .unwrap();
    assert_comparisons(
        Timestamp::metadata(),
        "timestamps",
        timestamp,
        "'2026-12-13 11:12:13.000000'",
    );
}

#[test]
fn utc_datetime_comparisons() {
    let timestamp: DateTimeUtc = "2026-12-13T11:12:13Z".parse().unwrap();
    assert_comparisons(
        UtcTimestamp::metadata(),
        "utc_timestamps",
        timestamp,
        "'2026-12-13 11:12:13.000000 +00:00'",
    );
}

#[test]
fn zoned_datetime_comparisons() {
    let timestamp = DateTimeWithTimeZone::parse_from_rfc3339("2026-12-13T11:12:13+01:00").unwrap();
    assert_comparisons(
        ZonedTimestamp::metadata(),
        "zoned_timestamps",
        timestamp,
        "'2026-12-13 11:12:13.000000 +01:00'",
    );
}

#[test]
fn local_datetime_comparisons() {
    let timestamp: DateTimeLocal = "2026-12-13T11:12:13+01:00".parse().unwrap();
    // The local offset depends on the machine running the suite.
    let literal = format!("'{}'", timestamp.format("%Y-%m-%d %H:%M:%S%.6f %:z"));
    assert_comparisons(
        LocalTimestamp::metadata(),
        "local_timestamps",
        timestamp,
        &literal,
    );
}

#[test]
fn nullable_equality_and_comparisons() {
    assert_comparisons(Nullable::metadata(), "nullables", Some(10), "10");
    for path in ["value", "value__exact"] {
        assert_filter(
            Nullable::metadata(),
            "nullables",
            path,
            None::<i32>,
            "IS NULL",
        );
    }
}

#[test]
fn temporal_string_values_are_cast() {
    assert_comparisons(
        CalendarDate::metadata(),
        "calendar_dates",
        "2026-12-13",
        "CAST('2026-12-13' AS date)",
    );
    assert_comparisons(
        ClockTime::metadata(),
        "clock_times",
        "11:12:13",
        "CAST('11:12:13' AS time)",
    );
    assert_comparisons(
        Timestamp::metadata(),
        "timestamps",
        "2026-12-13 11:12:13",
        "CAST('2026-12-13 11:12:13' AS timestamp)",
    );
    assert_comparisons(
        ZonedTimestamp::metadata(),
        "zoned_timestamps",
        "2026-12-13T11:12:13+01:00",
        "CAST('2026-12-13T11:12:13+01:00' AS timestamptz)",
    );
}

#[test]
fn query_renders_escaped_literals_and_can_be_reused() {
    let query = Text::metadata().objects().filter(("value", "O'Reilly $1"));
    let expected = r#"SELECT "texts"."id" AS "__dj0_0", "texts"."value" AS "__dj0_1" FROM "texts" WHERE "texts"."value" = E'O\'Reilly $1'"#;
    assert_eq!(query.query(), expected);
    assert_eq!(query.query(), expected);
}
