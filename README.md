# Djorm

Django-inspired functionality for Rust, built on SeaORM with PostgreSQL as the
only enabled database driver. It implements app discovery, model declarations,
a dynamic model registry, string-based field lookups across relationships,
nested relation loading, and a shared PostgreSQL pool.

## App discovery

Put apps inside `src/apps`, with models under each app's `models` module:

```text
src/
    lib.rs                 # or main.rs for a binary-only project
    apps/
        core/
            models/
                article.rs
        user/
            models/
                user.rs
```

Add the runtime and build helper to your project's `Cargo.toml`. While developing
locally, point these dependencies at this checkout:

```toml
[dependencies]
djorm = { path = "../djorm" }

[build-dependencies]
djorm-build = { path = "../djorm/djorm-build" }
```

Create `build.rs`:

```rust
fn main() -> std::io::Result<()> {
    djorm_build::discover_apps()
}
```

In `src/lib.rs` (or `src/main.rs` for a binary-only project):

```rust
djorm::apps!();
```

The build helper generates public modules for every app, Rust file, and nested
directory. You don't need `mod.rs` files or a central list of models. New files,
new apps, and removals are tracked through Cargo's directory change detection.
Generation happens in `OUT_DIR`, leaving your source tree untouched. An empty
app directory is registered too.

You can also supply conventional `mod.rs` files or `foo.rs` with a `foo/`
directory. In that case the source file owns its child module declarations and
their visibility and `cfg` attributes. Discovery doesn't add declarations inside
a handwritten module. Both `foo.rs` and `foo/mod.rs` together are an error.
App entries at the root of `src/apps` must have directories; keep helper files
inside an app. Hidden entries and non-Rust files are skipped. Symlinks and
invalid module names produce build errors; keyword names use raw identifiers.

Invoke `apps!()` once per crate, at crate root. A package with both a library and
a binary should declare its apps in the library and import them from the binary;
see `examples/two-apps`. This avoids registering the same app twice.

## Declaring models

In `src/apps/core/models/article.rs`:

```rust
use djorm::model;

#[model(table = "core_article")]
pub struct Article {
    #[max_length(200)]
    pub title: String,
    pub summary: Option<String>,
}
```

This attribute generates a real SeaORM entity, column and primary-key enums,
active model, and row type. `Article` aliases the generated row type, and
`Article::objects()` returns a typed manager backed by SeaORM `Select<Entity>`.
Use `Article::objects().sea_orm()` to access the SeaORM select directly. The generated entity
module is `article` inside the file's module. `Clone`, `Debug`, and `PartialEq`
are supplied automatically; additional derives such as `Default` are preserved.
Field visibility and relative type paths are preserved across the generated
entity module. Types imported by the containing module are available to it.

The app label comes from `apps::<app>::models`. For models outside that
convention, explicitly set `#[model(app = "core", table = "core_article")]`.
Table names are explicit in this step, following Ormada's declaration style.

Primary-key rules:

- A model without a primary key gets a public `id: i64` automatically.
- An existing `id` field is used instead of adding another one.
- `#[primary_key]` selects another field if needed.
- Integer keys auto-increment by default. Override this with
  `#[primary_key(auto_increment = false)]`; other key types default to false.
- This step supports one primary key per model. Nullable keys are rejected.

`Option<T>` supplies nullability. `#[unique]` maps to SeaORM's unique constraint,
and `#[max_length(200)]` maps `String` or `Option<String>` to a bounded varchar.
These describe the schema; they don't run validation or create database tables.
Native field-level `#[sea_orm(...)]` options, such as `column_name`, `column_type`,
and `default_value`, are forwarded. Ignored fields are excluded from database
metadata. Conditional compilation is supported for whole models, rather than
individual fields; model-level `cfg_attr` is not supported yet.

Model field types are available directly from `djorm`, for example
`pub published: djorm::DateTime` or `use djorm::{Date, DateTime, Time};`.
These are the same types as SeaORM's prelude:

| Type | Value |
| --- | --- |
| `djorm::Date` | Date without a time. |
| `djorm::Time` | Time without a date. |
| `djorm::DateTime` | Date and time without a timezone. |
| `djorm::DateTimeWithTimeZone` | Date and time with a fixed UTC offset. |
| `djorm::DateTimeUtc` | Date and time in UTC. |
| `djorm::DateTimeLocal` | Date and time in the local timezone. |
| `djorm::Json` | JSON value (`serde_json::Value`). |
| `djorm::Uuid` | UUID (`uuid::Uuid`). |
| `djorm::Decimal` | Fixed-precision decimal (`rust_decimal::Decimal`). |
| `djorm::BigDecimal` | Arbitrary-precision decimal (`bigdecimal::BigDecimal`). |

The equivalent `ChronoDate`, `ChronoTime`, `ChronoDateTime`,
`ChronoDateTimeWithTimeZone`, `ChronoDateTimeUtc`, and `ChronoDateTimeLocal`
names are also available directly from `djorm`. Primitive Rust types such as
`String`, `bool`, and integers are used as usual, and `Option<T>` makes any
supported field type nullable.

JSON, UUID, and both decimal types are enabled by default:

```rust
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
```

UUID primary keys do not auto-increment; supply a UUID when inserting a row.
`JsonBinary` selects PostgreSQL JSONB, which supports JSON equality filters.
Decimal values can be parsed from strings to preserve their precision, for
example `"19.95".parse::<djorm::Decimal>()?`. JSON, UUID, and decimal values
can be passed directly to `filter` and `lookup`, including `Option<T>` values
for nullable fields.

## Dynamic lookup

```rust
use djorm::{get_model, registry, Model};

let article: Model = get_model("core", "Article");
assert_eq!(article, get_model("core", "article"));
assert_eq!(article.table_name(), "core_article");
assert!(article.get_field("id").primary_key);
assert!(article.get_field("summary").nullable);

for app in registry().apps() {
    for model in app.models() {
        println!("{} -> {}", model.label(), model.table_name());
    }
}
```

`Model` is a cheap, copyable model class descriptor, analogous to the class
returned by Django's `apps.get_model`. It is not a row instance. It exposes field
metadata and the concrete SeaORM row's type identity. App labels are exact;
model names are ASCII case insensitive. Listing order is deterministic.

`get_model("core", "Missing")` panics with:

```text
Model 'core.Missing' is not registered. Available models in 'core': [Article]
```

Unknown apps and unknown fields also panic with descriptive messages.
`registry().try_get_model(...)` returns a `Result` if a caller needs to handle
missing models explicitly. Duplicate app/model names fail registry initialization
with both source module paths, instead of silently replacing a model.
Models with the same name in different apps are allowed.

The registry initializes lazily and is shared across threads. All annotated
models linked into the binary participate; discovery doesn't connect to a
database or read project directories at runtime. `Registry::from_models(...)`
also creates an isolated registry from explicit model descriptors.

## Shared PostgreSQL pool

Configure the pool once in your application's Tokio startup function:

```rust
let url = std::env::var("DATABASE_URL")?;
djorm::db::connect(url).await?;

let articles = Article::objects().all().await?;
let records = djorm::get_model("core", "Article")
    .objects()
    .select_related("author")
    .all()
    .await?;
```

SeaORM already wraps a SQLx `PgPool`. Djorm shares that pool across typed and
dynamic queries, and SQLx acquires and releases connections for each statement.
Nested prefetches reuse the same pool. No new pool is created per query, and
queries don't hold a global initialization lock while executing.

Pass SeaORM `ConnectOptions` to configure pool sizing and timeouts:

```rust
let mut options = djorm::db::ConnectOptions::new(url);
options.min_connections(0).max_connections(16);
djorm::db::connect(options).await?;
```

Alternatively, install an existing SQLx `PgPool` or PostgreSQL SeaORM
`DatabaseConnection` with `djorm::db::set_default(pool).await?`. Both startup
methods reject reinitialization, including concurrent attempts, rather than
replacing the shared database. Failed initialization can be retried. Only
PostgreSQL URLs and connections are accepted.

Query construction and `build(...)` remain lazy and don't require pool setup.
`all().await` executes the query; typed managers also support `one().await`.
Execution before configuration returns an actionable `DbErr`. Calling `all()`
again executes again; result caching is separate from pooling.

For an explicit connection or transaction, use `all_on(&connection)` or the
typed manager's `one_on(&connection)`. They work without a configured default:

```rust
use djorm::sea_orm::TransactionTrait;

let transaction = djorm::db::get()?.begin().await?;
let records = djorm::get_model("core", "Article").objects()
    .prefetch_related("author__articles")
    .all_on(&transaction)
    .await?;
transaction.commit().await?;
```

Every statement in that loading plan, including prefetches, uses the supplied
transaction. These explicit methods also keep tests independent by accepting
PostgreSQL mock connections. Existing `all(&db)` calls become `all()` for the
default pool or `all_on(&db)` for an explicit connection.

Call `djorm::db::close().await?` during application shutdown to close the pool
gracefully. Closing leaves the default configured; it is not a pool replacement
API.

## Compile-time lookup and SeaORM access

Rust cannot validate arbitrary runtime strings at compile time. When the type
is known, use a checked Rust path:

```rust
use crate::apps::core::models::article::Article;

let article = djorm::get_model!(Article); // wrong paths/types fail compilation
assert!(article.is::<Article>());
assert_eq!(article, Article::metadata());

let typed_query = Article::objects().sea_orm(); // SeaORM Select<Entity>
let dynamic_query = article.select();     // SeaQuery SelectStatement

use djorm::sea_orm::sea_query::PostgresQueryBuilder;
let sql = dynamic_query.to_string(PostgresQueryBuilder);
assert_eq!(sql, r#"SELECT "id", "title", "summary" FROM "core_article""#);
```

## Declaring relationships

Use `#[foreign_key(...)]` on the stored foreign-key field. The relation name is
the field name with a trailing `_id` removed. `name` overrides that name;
`to_field` defaults to the target's primary key and must reference a unique field
or primary key. These are Rust field names, including when a column is renamed
with `#[sea_orm(column_name = "...")]`.

Here is a graph suitable for three-level loading. Explicit app labels let this
example live in a single module; models under `src/apps` can infer their labels:

```rust
use djorm::model;

#[model(app = "demo", table = "countries")]
pub struct Country {
    pub name: String,
}

#[model(app = "demo", table = "companies")]
pub struct Company {
    pub name: String,
    #[foreign_key("demo.Country", related_name = "companies")]
    pub country_id: i64,
}

#[model(app = "demo", table = "users")]
pub struct User {
    #[foreign_key("demo.Company", related_name = "users")]
    pub company_id: Option<i64>,
}

#[model(app = "demo", table = "articles")]
pub struct Article {
    pub title: String,
    #[foreign_key(User, related_name = "articles")]
    pub author_id: i64,
}
```

String targets accept `"app.Model"`, `"Model"` within the source app, and
`"self"`. A Rust type path such as `User` or `crate::apps::user::models::user::User`
is also supported and catches an unknown target type at compile time. Targets
resolve after all model descriptors have been collected, so self-relations and
mutually referring models don't recursively initialize their metadata.

`#[one_to_one(User, related_name = "profile")]` declares a unique foreign key
and a single-object reverse relation. `related_name` defines the reverse name:
`User.articles` in the example is a collection. When omitted, the default is
`<source_model>_set` for a collection, or `<source_model>` for a unique foreign
key. `related_name = "+"` disables reverse access. Duplicate relation names,
missing targets, and invalid target fields fail registry initialization with a
descriptive error. Multiple foreign keys to the same model need distinct reverse
names (or reverse access disabled).

## Many-to-many relationships

Declare M2M relations on the model, with an explicit intermediary model:

```rust
#[djorm::model(app = "demo", table = "articles")]
#[many_to_many("demo.Tag", name = "tags", through = "demo.ArticleTag",
    from_field = "article_id", to_field = "tag_id", related_name = "articles")]
pub struct Article {
    pub title: String,
    pub score: i32,
    pub published: djorm::DateTime,
    #[foreign_key("demo.User", related_name = "articles")]
    pub author_id: i64,
}

#[djorm::model(app = "demo", table = "tags")]
pub struct Tag {
    pub name: String,
}

#[djorm::model(app = "demo", table = "article_tags")]
pub struct ArticleTag {
    #[foreign_key(Article, related_name = "+")]
    pub article_id: i64,
    #[foreign_key(Tag, related_name = "+")]
    pub tag_id: i64,
}
```

`from_field` and `to_field` are the two **Rust field names on the intermediary**.
They must declare foreign keys to the source and target respectively. Their
`to_field` options determine the endpoint keys; string keys, unique non-PK keys,
renamed columns, and differing integer widths are supported. Targets and
`through` accept either string labels or Rust model types. Typed targets receive
compiler checking; the registry validates the complete mapping before queries.
Intermediary models are discovered and registered just like other models.

`related_name` defaults to `<source_model>_set`; `"+"` suppresses reverse M2M
access. Multiple M2M declarations per model are supported. Self M2M relations
are directional: use separate intermediary fields for the two endpoints, and
the reverse relation follows them in the opposite direction. Automatic junction
table generation, symmetrical self-relations, and collection writes are not
implemented. Create the tables and database constraints separately, including
a unique constraint on the two intermediary keys if duplicate links are unwanted.

## Dynamic field lookups

Use `(path, value)` for one condition. This works on both a typed manager and a
runtime model, including through FK, reverse FK, and M2M paths:

```rust
let articles = Article::objects()
    .filter(("score__gte", 10))
    .filter(("title__startswith", "Rust"))
    .all().await?; // typed Vec<Article>

let articles = djorm::get_model("demo", "Article").objects()
    .filter(("author__company__name__iexact", "Acme"))
    .filter(("tags__name__in", vec!["rust", "postgres"]))
    .prefetch_related("tags")
    .distinct()
    .all().await?; // Vec<Record>
```

The field suffix defaults to `exact`. `pk` aliases the actual primary key, and a
terminal relation name compares the referenced target key: `("author", 7)` or
`("tags__in", [1, 2])`. Stored FK fields are also available directly, such as
`("author_id__gte", 7)`. Paths use Rust field names; SQL uses the real column names.

Use `lookup(...)` to combine different Rust value types in one filter call:

```rust
use djorm::lookup;

let query = Article::objects().filter([
    lookup("tags__name__icontains", String::from("Rust")),
    lookup("tags__id__range", 1..=10),
]);

let path: String = format!("{}__gte", "score");
let query = query.filter((path, 20));
```

Conditions in a group are ANDed and share joins, so the **same related object**
must satisfy both tag conditions above. Chained `filter(...)` calls use separate
joins and can match different objects in a collection. Arrays of tuples work for
homogeneous values; `Vec<Lookup>` supports groups assembled at runtime. Use
`Q(...)` below to compose these lookups with AND, OR, and NOT. SeaQuery
`Condition` and `SimpleExpr` remain accepted for native expressions.

Supported lookups:

| Suffix | Value and behavior |
| --- | --- |
| `exact`, `iexact` | Scalar equality; `iexact` is case insensitive text equality. An omitted suffix means `exact`. |
| `contains`, `icontains` | Text substring; the `i` form ignores case. |
| `startswith`, `istartswith`, `endswith`, `iendswith` | Text prefix/suffix, with optional case insensitivity. |
| `in` | Vector, array, or slice of scalar values. An empty list matches nothing; NULL entries are ignored. |
| `gt`, `gte`, `lt`, `lte` | Scalar comparisons. |
| `range` | Exactly two inclusive bounds: a pair, two-element list, or `start..=end`. |
| `date`, `time` | Cast a datetime to its date/time component. |
| `year`, `month`, `day`, `week`, `week_day` | Extract from a date or datetime. `week` uses ISO weeks; `week_day` is Sunday=1 through Saturday=7. |
| `hour`, `minute`, `second` | Extract from a time or datetime; `second` discards fractional seconds. |
| `isnull` | Boolean: `true` for IS NULL, `false` for IS NOT NULL. |
| `search` | PostgreSQL full-text search using `to_tsvector` and `plainto_tsquery`, with the database's default search configuration. |
| `regex`, `iregex` | PostgreSQL regular expression matching, case sensitive/insensitive respectively. |

Date/time transforms can be chained with comparisons, including `in`, `range`,
and `isnull`, or with compatible transforms:

```rust
let query = Article::objects().filter([
    lookup("published__date__gte", "2026-01-01"),
    lookup("published__year__in", [2025, 2026]),
    lookup("published__week_day__range", (2, 6)),
    lookup("published__time__hour__lt", 12),
]);
```

Native date/time values use `djorm::Date`, `djorm::Time`, `djorm::DateTime`, and
the timezone-aware variants listed above.
Date/time string values are bound and cast to the appropriate PostgreSQL type;
invalid date/time values or regex patterns produce a database `DbErr` at
execution. Timezone-aware extraction/casting uses the PostgreSQL session's
`TimeZone`; there is currently no Django-style per-query timezone setting.
`exact`/`iexact` with `None::<T>` mean IS NULL. Traversal uses LEFT JOINs, so
`author__name__isnull = true` also matches a missing author.

All values are bound parameters. Text contains/prefix/suffix lookups escape
literal `%`, `_`, and backslashes; regex values retain their pattern syntax.
Collection joins can return duplicate root rows; call `distinct()` (available on
dynamic querysets, or via SeaORM's `QuerySelect` on typed managers) when needed.
Filtering doesn't populate or restrict relation caches: use `select_related` or
`prefetch_related` to load related records. Filtering and SQL inspection remain
lazy and require no configured database.

Unknown fields, relations, suffixes, incompatible transforms, and invalid value
shapes panic when the filter is added. For example, `"score__gtee"` is a runtime
error. Use `try_filter((path, value)) -> Result<_, FilterError>` to handle such
errors explicitly. Arbitrary runtime strings receive no compile-time validation.

Semantics reference: [Django field lookups](https://docs.djangoproject.com/en/5.2/ref/models/querysets/#field-lookups),
[multi-valued relationship filters](https://docs.djangoproject.com/en/5.2/topics/db/queries/#spanning-multi-valued-relationships),
and [PostgreSQL full-text search](https://docs.djangoproject.com/en/5.2/ref/contrib/postgres/search/#the-search-lookup).

## Q() conditions

Wrap a filter in `Q(...)`, then use `&` for AND, `|` for OR, and `!` for NOT.
Both typed managers and dynamic querysets accept the resulting condition:

```rust
use djorm::{lookup, F, Q};

let query = Article::objects().filter(
    (Q(("title__startswith", "Rust")) | Q(("title__startswith", "Postgres")))
        & !Q(("score__lt", 10)),
);

let condition = Q([
    lookup("score__gte", F("author__age")),
    lookup("published__year", 2026),
]);
let query = djorm::get_model("demo", "Article").objects()
    .filter(&condition | Q(("tags__name", "rust")));
```

`Q(...)` accepts the same inputs as `filter(...)`: a `(path, value)` tuple,
lookup arrays/vectors/slices, a boolean `F(...)`, or a native SeaQuery condition.
Lookups inside a group are ANDed. Parentheses preserve grouping; Rust gives `!`
precedence over `&`, and `&` precedence over `|`. Conditions can be cloned or
borrowed on either side of an operator, including `!&condition`.

Rust has no optional function arguments, so use `Q(())` or
`QueryCondition::default()` for an empty condition. It adds no WHERE clause and
is ignored when combined with `&` or `|`; negating an empty condition leaves it
empty. This supports assembling filters at runtime:

```rust
let mut condition = Q(());
for name in ["rust", "postgres"] {
    condition = condition | Q(("tags__name", name));
}
let query = Article::objects().filter(condition);
```

All branches in one filter call share relationship joins, including `F()`
references. AND conditions on a collection therefore apply to the same joined
row; chained filter calls create separate join groups. OR branches retain LEFT
JOINs so a local condition can match even when a related row is missing.
Negation emits SQL `NOT` over the grouped condition. NULL comparisons follow
PostgreSQL's three-valued logic, and collection negation applies to each joined
row. Use `isnull` for explicit NULL tests and `distinct()` when collection joins
produce duplicate root rows.

Construction remains lazy: lookups are validated when the condition is passed
to `filter(...)` or `try_filter(...)`, using that query's registry.
`try_filter(...)` reports the failing lookup path even inside nested conditions.

## F() field expressions

`F("field")` references a database column instead of a Rust value. Use it in
typed or dynamic filters to compare fields and compute values in PostgreSQL:

```rust
use djorm::{lookup, F};

#[djorm::model(app = "demo", table = "companies")]
pub struct Company {
    pub employees: i32,
    pub chairs: i32,
    pub name: String,
    pub search_name: String,
    pub active: bool,
}

let companies = Company::objects()
    .filter(("employees__gt", F("chairs") * 2))
    .all().await?;

let query = djorm::get_model("demo", "Company").objects().filter([
    lookup("employees__gte", F("chairs") + 10),
    lookup("name__icontains", F("search_name")),
]);

let inactive = Company::objects().filter(!F("active"));
```

Paths use Rust field names, including `pk`, related fields such as
`F("author__age")`, and date/time transforms such as `F("published__year")`.
SQL uses the registered column names. A terminal foreign-key reference such as
`F("author")` uses the stored key value without joining the target table.
Related paths share the same LEFT JOINs as other conditions in that filter
call; chained filter calls create separate join groups.

| Operation | Example |
| --- | --- |
| Compare fields | `("employees__gt", F("chairs"))` |
| Numeric arithmetic | `F("chairs") + 2`, `F("chairs") - F("employees")`, `F("chairs") * 2`, `F("chairs") / 2`, `F("chairs") % 2` |
| Constants on the left | `10 - F("chairs")` |
| Grouping and negation | `(F("chairs") + 2) * 3`, `-F("chairs")` |
| Power | `F("chairs").pow(2)` |
| Integer bitwise operations | `F("chairs") & 3`, `F("chairs") \| 1`, `F("chairs") ^ 1`, `F("chairs") << 1`, `F("chairs") >> 1` |
| Boolean filters | `.filter(F("active"))`, `.filter(!F("active"))` |

Arithmetic supports integers, floats, `Decimal`, and `BigDecimal`. Modulo
requires integer or decimal operands; bitwise operations require integers.
PostgreSQL applies its arithmetic rules, including integer division. Numeric
constants are bound parameters, and parentheses preserve expression grouping.
Expressions can be cloned or borrowed when reused, for example
`let chairs = F("chairs");` followed by `("employees__gt", &chairs + 2)`.

The comparison lookups (`exact`, `gt`, `gte`, `lt`, `lte`) accept field
expressions. Text lookups also accept text expressions; `contains`,
`startswith`, `endswith`, and their case-insensitive forms escape wildcard
characters in the referenced field inside SQL. NULL field values follow SQL
comparison semantics. Use `("field__isnull", true)` to test for NULL explicitly.

Expressions currently apply to filter values and boolean filters. `in`,
`range`, and `isnull` retain their literal-value forms. Field paths, transforms,
and operand types are validated when adding a filter; `try_filter` returns a
`FilterError` for invalid expressions. Construction and SQL inspection stay
lazy and require no configured database.

Semantics reference: [Django F() expressions](https://docs.djangoproject.com/en/5.2/ref/models/expressions/#f-expressions).

## select_related and prefetch_related

Rust uses an array for multiple paths. A single string, slices, and vectors of
runtime-built strings are supported too:

```rust
let articles = Article::objects()
    .select_related(["author", "author__company", "author__company__country"])
    .all()
    .await?;

let paths: Vec<String> = vec!["author__company__country".into()];
let articles = djorm::get_model("demo", "Article")
    .objects()
    .prefetch_related(paths)
    .all()
    .await?;
```

Both forms use the same registry and path validator. An unknown relation, an
empty segment, or an ordinary field used as a relation panics when the path is
added, before SQL execution. For example, `"author__compny"` reports the model,
failing segment, and available relations. Lookup names are case sensitive.
`registry().resolve_path(model, path, select_related)` exposes the validator as a
`Result` for callers that want to handle invalid paths explicitly. Declaration
syntax and typed targets have compile-time checks; arbitrary relation strings
are checked at runtime.

`select_related` uses LEFT JOINs and hydrates the entire requested single-object
chain in the primary query. It supports foreign keys and reverse one-to-one
relations. Nullable or missing related rows become `None` without dropping the
root row. Following a collection with `select_related` is an error suggesting
`prefetch_related`.

`prefetch_related` supports single objects, reverse collections, and M2M. It
fetches roots first, then related rows with `WHERE ... IN (...)`, and attaches
the results in memory. Each edge batches distinct non-NULL keys in groups of
1,000. Empty result sets and all-NULL keys cause no follow-up queries. Repeated
paths and shared prefixes are merged, so adding `"author"` alongside
`"author__company"` doesn't load the author twice. The number of queries depends
on requested edges and key batches, rather than the number of individual rows.
For M2M it first fetches intermediary rows for the source keys, then fetches the
distinct target keys and attaches the targets to their sources. Both stages
batch at 1,000 keys and support further nested prefetches. Shared targets are
fetched once per edge; empty intermediary results skip the target query.

Joins and prefetches can be combined:

```rust
let users = djorm::get_model("demo", "User").objects()
    .select_related("company__country")
    .prefetch_related("articles__author")
    .all()
    .await?;
```

A joined prefix also satisfies a prefetch request for that prefix. Prefetches
beneath joined objects batch across all roots. Root filters, ordering, limits,
and offsets survive the transition from a typed manager:

```rust
use djorm::sea_orm::{ColumnTrait, QuerySelect};

let query = Article::objects()
    .filter(article::Column::Id.eq(7))
    .limit(10)
    .select_related("author");
```

A dynamic queryset also supports `filter(SeaQueryCondition)`, `order_by("field",
Order::Asc)`, `limit(n)`, and `offset(n)`. `query()` returns the primary PostgreSQL
SQL as a string with parameter values rendered as SQL literals, without executing
it. `build(DbBackend::Postgres)` returns the statement with placeholders and bound
values. For example:

```rust
let sql = Article::metadata().objects().filter(("score__gte", 10)).query();
println!("{sql}");
```

Prefetch statements depend on fetched keys and are constructed during execution.
`all().await` uses the shared pool;
`all_on(&connection).await` uses an explicit connection or transaction. Database
and decoding errors return `DbErr`.

## Reading loaded records

Eager queries and dynamic `Model::objects()` queries return `Vec<Record>`, with
typed field values and a relation cache:

```rust
let title: String = articles[0].get("title");
let author = articles[0].related_one("author").unwrap();
let company = author.related_one("company");
let typed_article: Article = articles[0].to_model::<Article>()?;

let posts = users[0].related_many("articles");
assert!(users[0].is_loaded("articles"));
```

`related_one` returns `Option<&Record>` and `related_many` returns `&[Record]`.
Missing single objects and empty collections are cached explicitly. An unloaded
relation, wrong cardinality, unknown field, or incompatible `get::<T>` type is
a runtime error. `try_get::<T>` and `to_model::<T>` return a `Result` for fallible
conversion. Reading a cache never triggers another query. Ordinary
`Article::objects().all().await?` still returns typed SeaORM rows; adding an
eager-loading method switches to dynamic records.

This stage supports foreign keys, one-to-one links, explicit many-to-many through
models, and their reverse relations. Dynamic writes, migrations, and hooks remain
future work. Relation declarations supply loading metadata; they do not create database
constraints or generate SeaORM `Related<T>` implementations.

## Checks

Run these from this directory:

```sh
cargo test --workspace
cargo run -p djorm-two-apps
```

Integration tests are grouped by area:

| Directory | Coverage | Run this group |
| --- | --- | --- |
| `tests/test_db/` | Shared database pool, explicit connections, and unconfigured execution. | `cargo test --test 'test_db*'` |
| `tests/test_app/` | App discovery, model registration, metadata, and duplicate names. | `cargo test --test 'test_app*'` |
| `tests/test_filter/` | Lookups, field types, and Q()/F() expressions. | `cargo test --test 'test_filter*'` |
| `tests/test_relation/` | Foreign keys, many-to-many relations, validation, and eager loading. | `cargo test --test 'test_relation*'` |
| `tests/test_sql/` | Complete SQL assertions for field comparisons, foreign keys, many-to-many relations, and Q()/F() expressions. | `cargo test --test test_sql` |

Tests that change the global pool or declare invalid models have separate Cargo
targets within their group, preserving process isolation. The quoted target
patterns above include these targets.

The tests and example require no PostgreSQL server. They cover discovery,
metadata, every requested field lookup, lookup errors, duplicate names, generated entities, PostgreSQL SQL,
and eager loading through SeaORM's mock database, including nested hydration,
query counts, and shared-pool execution. Pool initialization tests use lazy pools
without opening network connections. Run `cargo test --workspace` after any
significant implementation or dependency change, as required by
[AGENTS.md](AGENTS.md). Documentation-only
and trivial nonfunctional changes do not require tests unless requested.

Design reference: [Ormada](https://github.com/slavpetroff/ormada).

