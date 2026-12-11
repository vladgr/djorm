use django::model;

#[model(table = "core_audit_event")]
pub struct AuditEvent {
    #[primary_key]
    pub id: i64,
    pub message: String,
}
