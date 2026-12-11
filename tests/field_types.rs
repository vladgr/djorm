use std::collections::BTreeMap;

use djorm::sea_orm::{ColumnType, DbBackend, MockDatabase, QueryTrait, Value};
use djorm::{lookup, BigDecimal, Decimal, Json, Uuid, F};

#[djorm::model(app = "catalog", table = "products")]
pub struct Product {
    #[primary_key]
    pub id: djorm::Uuid,
    #[sea_orm(column_type = "JsonBinary")]
    pub metadata: djorm::Json,
    #[sea_orm(column_type = "Decimal(Some((12, 2)))")]
    pub price: djorm::Decimal,
    pub precise_price: Option<djorm::BigDecimal>,
}

fn product() -> Product {
    Product {
        id: "67e55044-10b1-426f-9247-bb680e5fe0c8".parse().unwrap(),
        metadata: r#"{"published":true,"tags":["rust"]}"#.parse().unwrap(),
        price: "19.95".parse().unwrap(),
        precise_price: Some(
            "123456789012345678901234567890.1234567890123456789"
                .parse()
                .unwrap(),
        ),
    }
}

#[test]
fn field_types_keep_their_database_metadata() {
    let model = Product::metadata();
    assert_eq!(model.primary_key().column_type, ColumnType::Uuid);
    assert!(!model.primary_key().auto_increment);
    assert_eq!(
        model.get_field("metadata").column_type,
        ColumnType::JsonBinary
    );
    assert_eq!(
        model.get_field("price").column_type,
        ColumnType::Decimal(Some((12, 2)))
    );
    assert_eq!(
        model.get_field("precise_price").column_type,
        ColumnType::Decimal(None)
    );
    assert!(model.get_field("precise_price").nullable);
}

#[test]
fn native_values_are_bound_by_typed_and_dynamic_lookups() {
    let product = product();
    let precise_price = product.precise_price.clone().unwrap();
    let filters = vec![
        lookup("id", product.id),
        lookup("metadata", product.metadata.clone()),
        lookup("price__gte", product.price),
        lookup("precise_price", precise_price.clone()),
    ];
    let queries = [
        Product::objects()
            .filter(filters.clone())
            .build(DbBackend::Postgres),
        Product::metadata()
            .objects()
            .filter(filters)
            .build(DbBackend::Postgres),
    ];
    for query in queries {
        assert!(query.sql.contains(r#""products"."id" = $1"#));
        assert!(query.sql.contains(r#""products"."metadata" = $2"#));
        assert!(query.sql.contains(r#""products"."price" >= $3"#));
        assert!(query.sql.contains(r#""products"."precise_price" = $4"#));
        assert_eq!(
            query.values.unwrap().0,
            vec![
                product.id.into(),
                product.metadata.clone().into(),
                product.price.into(),
                precise_price.clone().into(),
            ]
        );
    }
}

#[test]
fn native_values_support_lists_ranges_and_nulls() {
    let product = product();
    let query = Product::metadata()
        .objects()
        .filter([
            lookup("id__in", [product.id, Uuid::nil()]),
            lookup("price__range", (Decimal::new(1000, 2), product.price)),
            lookup("precise_price", None::<BigDecimal>),
            lookup("metadata", Json::Null),
        ])
        .build(DbBackend::Postgres);
    assert!(query.sql.contains(r#""products"."id" IN ($1, $2)"#));
    assert!(query
        .sql
        .contains(r#""products"."price" BETWEEN $3 AND $4"#));
    assert!(query.sql.contains(r#""products"."precise_price" IS NULL"#));
    assert!(query.sql.contains(r#""products"."metadata" = $5"#));
    assert_eq!(
        query.values.unwrap().0,
        vec![
            product.id.into(),
            Uuid::nil().into(),
            Decimal::new(1000, 2).into(),
            product.price.into(),
            Json::Null.into(),
        ]
    );
}

#[test]
fn f_arithmetic_accepts_decimal_fields_and_constants_without_precision_loss() {
    let amount: BigDecimal = "0.12345678901234567890123456789".parse().unwrap();
    let query = Product::objects()
        .filter([
            lookup("price__gte", F("price") + Decimal::new(1, 2)),
            lookup("precise_price__gte", amount.clone() + F("price")),
            lookup("price__lt", F("precise_price") - F("price")),
        ])
        .build(DbBackend::Postgres);
    assert_eq!(
        query.values.unwrap().0,
        vec![Decimal::new(1, 2).into(), amount.into()]
    );
}

fn row(product: &Product, aliased: bool) -> BTreeMap<String, Value> {
    [
        ("id", product.id.into()),
        ("metadata", product.metadata.clone().into()),
        ("price", product.price.into()),
        ("precise_price", product.precise_price.clone().into()),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (name, value))| {
        let name = if aliased {
            format!("__dj0_{index}")
        } else {
            name.into()
        };
        (name, value)
    })
    .collect()
}

#[tokio::test]
async fn typed_rows_and_dynamic_records_preserve_values_and_nulls() {
    let product = product();
    let mut nullable = product.clone();
    nullable.id = Uuid::nil();
    nullable.metadata = Json::Null;
    nullable.precise_price = None;
    let db = MockDatabase::new(DbBackend::Postgres)
        .append_query_results([
            vec![row(&product, false), row(&nullable, false)],
            vec![row(&product, true), row(&nullable, true)],
        ])
        .into_connection();

    let rows = Product::objects().all_on(&db).await.unwrap();
    assert_eq!(rows, [product.clone(), nullable.clone()]);

    let records = Product::metadata().objects().all_on(&db).await.unwrap();
    assert_eq!(records[0].get::<Uuid>("id"), product.id);
    assert_eq!(records[0].get::<Json>("metadata"), product.metadata);
    assert_eq!(records[0].get::<Decimal>("price"), product.price);
    assert_eq!(
        records[0].get::<Option<BigDecimal>>("precise_price"),
        product.precise_price
    );
    assert_eq!(records[0].to_model::<Product>().unwrap(), product);
    assert_eq!(records[1].to_model::<Product>().unwrap(), nullable);
}
