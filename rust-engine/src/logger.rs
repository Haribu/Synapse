use crate::db::SynapseDb;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemLogEntry {
    pub id: i64,
    pub level: String,
    pub tag: String,
    pub message: String,
    pub details: Option<Value>,
    pub created_at: String,
}

pub fn write_log(
    db: &SynapseDb,
    level: &str,
    tag: &str,
    message: &str,
    details: Option<&Value>,
) {
    let Ok(conn) = db.lock_conn() else {
        return;
    };

    let details_json = details.map(|d| d.to_string());
    let _ = conn.execute(
        "INSERT INTO system_logs (level, tag, message, details, created_at) VALUES (?1, ?2, ?3, ?4, datetime('now'))",
        params![level, tag, message, details_json],
    );

    let _ = conn.execute(
        "DELETE FROM system_logs WHERE id IN (SELECT id FROM system_logs ORDER BY id DESC LIMIT -1 OFFSET 1000)",
        [],
    );
}

pub fn get_recent_logs(db: &SynapseDb, limit: i64) -> Vec<SystemLogEntry> {
    let clamped = limit.clamp(1, 1000);
    let Ok(conn) = db.lock_conn() else {
        return Vec::new();
    };

    let Ok(mut stmt) = conn.prepare(
        "SELECT id, level, tag, message, details, created_at FROM system_logs ORDER BY id DESC LIMIT ?1",
    ) else {
        return Vec::new();
    };

    let Ok(rows) = stmt.query_map(params![clamped], |row| {
        let raw_details: Option<String> = row.get(4)?;
        let parsed_details = raw_details.and_then(|s| serde_json::from_str::<Value>(&s).ok());
        Ok(SystemLogEntry {
            id: row.get(0)?,
            level: row.get(1)?,
            tag: row.get(2)?,
            message: row.get(3)?,
            details: parsed_details,
            created_at: row.get(5)?,
        })
    }) else {
        return Vec::new();
    };

    rows.filter_map(Result::ok).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn writes_reads_newest_first_and_round_trips_json_details() {
        let db = SynapseDb::open_in_memory().unwrap();
        let meta = json!({ "feeds": 42, "status": "healthy" });

        write_log(&db, "INFO", "SyncEngine", "First entry", None);
        write_log(&db, "SYNC", "SyncEngine", "Second entry", Some(&meta));

        let logs = get_recent_logs(&db, 10);
        assert_eq!(logs.len(), 2);
        assert_eq!(logs[0].message, "Second entry");
        assert_eq!(logs[0].level, "SYNC");
        assert_eq!(logs[0].details, Some(meta));
        assert_eq!(logs[1].message, "First entry");
        assert!(logs[0].id > logs[1].id);
    }

    #[test]
    fn respects_limit_parameter() {
        let db = SynapseDb::open_in_memory().unwrap();
        for i in 0..15 {
            write_log(&db, "INFO", "Test", &format!("Entry {i}"), None);
        }

        let logs = get_recent_logs(&db, 5);
        assert_eq!(logs.len(), 5);
        assert_eq!(logs[0].message, "Entry 14");
    }
}
