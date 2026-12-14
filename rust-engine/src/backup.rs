use crate::db::SynapseDb;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

static BACKUP_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

struct BackupGuard;
impl Drop for BackupGuard {
    fn drop(&mut self) {
        BACKUP_IN_PROGRESS.store(false, Ordering::SeqCst);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub filename: String,
    pub filepath: String,
    pub size_bytes: u64,
    pub size_formatted: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntegrityReport {
    pub healthy: bool,
    pub messages: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupResult {
    pub success: bool,
    pub filename: String,
    pub filepath: String,
    pub size_bytes: u64,
    pub duration_ms: u64,
    pub pruned_count: Option<usize>,
    pub error: Option<String>,
}

pub fn default_backup_dir() -> PathBuf {
    std::env::var("SYNAPSE_BACKUP_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("./backups"))
}

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub fn verify_live_integrity(db: &SynapseDb) -> IntegrityReport {
    let conn = match db.lock_conn() {
        Ok(c) => c,
        Err(e) => {
            return IntegrityReport {
                healthy: false,
                messages: vec![e.to_string()],
            };
        }
    };

    let mut stmt = match conn.prepare("PRAGMA integrity_check") {
        Ok(s) => s,
        Err(e) => {
            return IntegrityReport {
                healthy: false,
                messages: vec![e.to_string()],
            };
        }
    };

    let messages: Vec<String> = match stmt.query_map([], |row| row.get::<_, String>(0)) {
        Ok(rows) => rows.filter_map(Result::ok).collect(),
        Err(e) => {
            return IntegrityReport {
                healthy: false,
                messages: vec![e.to_string()],
            };
        }
    };

    let healthy = messages.len() == 1 && messages[0] == "ok";
    IntegrityReport { healthy, messages }
}

pub fn list_backups(backup_dir: &Path) -> Vec<BackupInfo> {
    let _ = std::fs::create_dir_all(backup_dir);
    let mut backups = Vec::new();

    let entries = match std::fs::read_dir(backup_dir) {
        Ok(e) => e,
        Err(_) => return backups,
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !path.is_file() || !fname.starts_with("synapse-backup-") || !fname.ends_with(".db") {
            continue;
        }
        let Ok(meta) = path.metadata() else {
            continue;
        };
        let created_at = meta
            .modified()
            .map(|t| DateTime::<Utc>::from(t).to_rfc3339())
            .unwrap_or_else(|_| Utc::now().to_rfc3339());
        let size_bytes = meta.len();

        backups.push(BackupInfo {
            filename: fname.to_string(),
            filepath: path.to_string_lossy().into_owned(),
            size_bytes,
            size_formatted: format_bytes(size_bytes),
            created_at,
        });
    }

    backups.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    backups
}

pub fn prune_old_backups(backup_dir: &Path, keep_count: usize) -> usize {
    let backups = list_backups(backup_dir);
    if backups.len() <= keep_count {
        return 0;
    }

    let now_ms = Utc::now().timestamp_millis();
    let twenty_four_hours_ms: i64 = 24 * 60 * 60 * 1000;

    let anchor_filename = backups
        .iter()
        .find(|b| {
            DateTime::parse_from_rfc3339(&b.created_at)
                .map(|dt| now_ms - dt.timestamp_millis() >= twenty_four_hours_ms)
                .unwrap_or(false)
        })
        .map(|b| b.filename.clone());

    let mut deleted = 0;
    for backup in backups.iter().skip(keep_count) {
        if anchor_filename.as_deref() == Some(backup.filename.as_str()) {
            continue;
        }
        match std::fs::remove_file(&backup.filepath) {
            Ok(_) => deleted += 1,
            Err(e) => eprintln!(
                "[synapse-rs/backup] Failed to prune old backup '{}': {e}",
                backup.filepath
            ),
        }
    }

    deleted
}

pub fn create_database_backup(db: &SynapseDb, backup_dir: &Path) -> BackupResult {
    let start = Instant::now();
    if BACKUP_IN_PROGRESS
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return BackupResult {
            success: false,
            filename: String::new(),
            filepath: backup_dir.to_string_lossy().into_owned(),
            size_bytes: 0,
            duration_ms: start.elapsed().as_millis() as u64,
            pruned_count: None,
            error: Some("Another database backup is already in progress".to_string()),
        };
    }
    let _guard = BackupGuard;
    if let Err(e) = std::fs::create_dir_all(backup_dir) {
        return BackupResult {
            success: false,
            filename: String::new(),
            filepath: backup_dir.to_string_lossy().into_owned(),
            size_bytes: 0,
            duration_ms: start.elapsed().as_millis() as u64,
            pruned_count: None,
            error: Some(e.to_string()),
        };
    }

    let ts = Utc::now()
        .format("%Y-%m-%dT%H-%M-%S-%3fZ")
        .to_string();
    let filename = format!("synapse-backup-{ts}.db");
    let target_path = backup_dir.join(&filename);
    let target_str = target_path.to_string_lossy().into_owned();

    let existing_backups = list_backups(backup_dir);
    let max_existing_size = existing_backups
        .iter()
        .map(|b| b.size_bytes)
        .max()
        .unwrap_or(0);

    let vacuum_result = {
        let conn = match db.lock_conn() {
            Ok(c) => c,
            Err(e) => {
                return BackupResult {
                    success: false,
                    filename,
                    filepath: target_str,
                    size_bytes: 0,
                    duration_ms: start.elapsed().as_millis() as u64,
                    pruned_count: None,
                    error: Some(e.to_string()),
                };
            }
        };
        let escaped = target_str.replace('\'', "''");
        conn.execute(&format!("VACUUM INTO '{escaped}'"), [])
    };

    match vacuum_result {
        Ok(_) => {
            let size_bytes = std::fs::metadata(&target_path)
                .map(|m| m.len())
                .unwrap_or(0);
            let integrity = verify_live_integrity(db);
            let size_healthy = max_existing_size == 0 || size_bytes * 2 >= max_existing_size;
            let pruned_count = if integrity.healthy && size_healthy {
                prune_old_backups(backup_dir, 7)
            } else {
                0
            };

            BackupResult {
                success: true,
                filename,
                filepath: target_str,
                size_bytes,
                duration_ms: start.elapsed().as_millis() as u64,
                pruned_count: Some(pruned_count),
                error: None,
            }
        }
        Err(e) => {
            let _ = std::fs::remove_file(&target_path);
            BackupResult {
                success: false,
                filename,
                filepath: target_str,
                size_bytes: 0,
                duration_ms: start.elapsed().as_millis() as u64,
                pruned_count: None,
                error: Some(e.to_string()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn verifies_integrity_creates_vacuum_backup_and_lists_it() {
        let db = SynapseDb::open_in_memory().unwrap();
        let integrity = verify_live_integrity(&db);
        assert!(integrity.healthy);
        assert_eq!(integrity.messages, vec!["ok"]);

        let tmp_dir = std::env::temp_dir().join(format!("synapse-backup-test-{}", Uuid::new_v4()));
        let res = create_database_backup(&db, &tmp_dir);
        assert!(res.success, "backup error: {:?}", res.error);
        assert!(res.size_bytes > 0);
        assert!(Path::new(&res.filepath).exists());

        let listed = list_backups(&tmp_dir);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].filename, res.filename);

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn prunes_excess_backups_keeping_requested_count() {
        let tmp_dir = std::env::temp_dir().join(format!("synapse-prune-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&tmp_dir).unwrap();

        for i in 0..10 {
            let p = tmp_dir.join(format!("synapse-backup-2026-01-01T00-00-0{i}-000Z.db"));
            std::fs::write(&p, b"sqlite-placeholder").unwrap();
        }

        let pruned = prune_old_backups(&tmp_dir, 7);
        assert_eq!(pruned, 3);
        assert_eq!(list_backups(&tmp_dir).len(), 7);

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
