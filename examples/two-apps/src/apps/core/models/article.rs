use django::model;

#[model(table = "core_article")]
pub struct Article {
    // An auto-incrementing id: i64 is supplied automatically.
    #[max_length(200)]
    pub title: String,
    pub summary: Option<String>,
    #[foreign_key("user.User", related_name = "articles")]
    pub author_id: Option<i64>,
}
