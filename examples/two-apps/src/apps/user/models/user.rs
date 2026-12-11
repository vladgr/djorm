use django::model;

#[model(table = "user_user")]
pub struct User {
    #[primary_key]
    pub id: i64,
    #[unique]
    #[max_length(254)]
    pub email: String,
    pub active: bool,
}
