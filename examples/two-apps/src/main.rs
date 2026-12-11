use django::sea_orm::sea_query::PostgresQueryBuilder;
use django::{get_model, registry};

use djorm_two_apps::apps::core::models::article::Article;

fn main() {
    for app in registry().apps() {
        for model in app.models() {
            println!("{} -> {}", model.label(), model.table_name());
        }
    }

    let article = get_model("core", "Article");
    println!("{}", article.select().to_string(PostgresQueryBuilder));
    println!(
        "{}",
        article
            .objects()
            .select_related("author")
            .build(django::sea_orm::DbBackend::Postgres)
    );
    assert_eq!(article, django::get_model!(Article));
}
