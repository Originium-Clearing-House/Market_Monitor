//! Backup and restore.
//!
//! Spec §10.2: never copy a live WAL database with the filesystem; use the
//! SQLite online backup API, then run `PRAGMA integrity_check` on the result and
//! write a manifest. Restore never overwrites a running database: the validated
//! file is staged and applied on the next start, after the current database has
//! itself been backed up.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager};

use crate::db::{Database, SCHEMA_VERSION};
use crate::errors::{coded, coded_detail, AppError, AppResult};
use crate::models::{AppSettings, BackupRecord};
use crate::util::now_ms;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupManifest {
    pub app_version: String,
    pub schema_version: String,
    pub created_at_ms: i64,
    pub size_bytes: i64,
    pub sha256: String,
    pub integrity: String,
}

pub fn default_backup_dir(app: &AppHandle, settings: &AppSettings) -> PathBuf {
    if let Some(dir) = settings.backup_dir.as_ref().filter(|d| !d.trim().is_empty()) {
        return PathBuf::from(dir);
    }
    app.path()
        .app_data_dir()
        .map(|d| d.join("backups"))
        .unwrap_or_else(|_| PathBuf::from("backups"))
}

fn file_sha256(path: &Path) -> AppResult<String> {
    let bytes = std::fs::read(path)?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok(format!("{:x}", hasher.finalize()))
}

pub fn verify_file(path: &Path) -> bool {
    let ok = match rusqlite::Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    ) {
        Ok(conn) => {
            let result: Result<String, _> =
                conn.query_row("PRAGMA integrity_check", [], |row| row.get(0));
            matches!(result, Ok(ref value) if value == "ok")
        }
        Err(_) => false,
    };
    // Opening a WAL database for verification leaves empty -shm/-wal files next
    // to the backup; they are not part of the backup and would confuse the user.
    for suffix in ["-shm", "-wal"] {
        let side = std::path::PathBuf::from(format!("{}{suffix}", path.display()));
        if side.exists() {
            let _ = std::fs::remove_file(side);
        }
    }
    ok
}

pub fn create_backup(
    app: &AppHandle,
    db: &Database,
    settings: &AppSettings,
    note: Option<&str>,
) -> AppResult<BackupRecord> {
    let dir = default_backup_dir(app, settings);
    std::fs::create_dir_all(&dir)?;
    let stamp = crate::util::to_local(now_ms()).format("%Y%m%d-%H%M%S").to_string();
    let file = dir.join(format!("btmm-backup-{stamp}.db"));

    db.backup_to(&file)?;
    let integrity_ok = verify_file(&file);
    if !integrity_ok {
        let _ = std::fs::remove_file(&file);
        return Err(coded(
            "BACKUP_INTEGRITY_FAILED",
            "备份完整性校验失败，已删除该备份",
        ));
    }

    let size_bytes = std::fs::metadata(&file).map(|m| m.len() as i64).unwrap_or(0);
    let sha256 = file_sha256(&file).unwrap_or_default();
    let manifest = BackupManifest {
        app_version: app.package_info().version.to_string(),
        schema_version: SCHEMA_VERSION.to_string(),
        created_at_ms: now_ms(),
        size_bytes,
        sha256,
        integrity: "ok".into(),
    };
    let manifest_path = dir.join(format!("btmm-backup-{stamp}.manifest.json"));
    std::fs::write(&manifest_path, serde_json::to_string_pretty(&manifest)?)?;

    let record = BackupRecord {
        backup_id: uuid::Uuid::new_v4().to_string(),
        path: file.to_string_lossy().to_string(),
        created_at_ms: manifest.created_at_ms,
        size_bytes,
        schema_version: Some(SCHEMA_VERSION.to_string()),
        integrity_ok,
        manifest_path: Some(manifest_path.to_string_lossy().to_string()),
        note: note.map(|n| n.to_string()),
    };
    db.insert_backup(&record)?;
    prune(db, settings)?;
    Ok(record)
}

/// Keep the newest `backup_keep` backups, never deleting the only usable one.
fn prune(db: &Database, settings: &AppSettings) -> AppResult<()> {
    let keep = settings.backup_keep.max(1) as usize;
    let records = db.backups(500)?;
    if records.len() <= keep {
        return Ok(());
    }
    for record in records.into_iter().skip(keep) {
        let path = PathBuf::from(&record.path);
        if path.exists() {
            let _ = std::fs::remove_file(&path);
        }
        if let Some(manifest) = record.manifest_path.as_ref() {
            let _ = std::fs::remove_file(manifest);
        }
        db.delete_backup_record(&record.backup_id)?;
    }
    Ok(())
}

pub fn list(db: &Database, limit: i64) -> AppResult<Vec<BackupRecord>> {
    db.backups(limit)
}

fn staged_path(db: &Database) -> PathBuf {
    let dir = db.path().parent().unwrap_or_else(|| Path::new("."));
    dir.join("btmm.db.restore-pending")
}

/// Stage a validated backup for the next start.
pub fn request_restore(db: &Database, backup_path: &Path) -> AppResult<()> {
    if !backup_path.exists() {
        return Err(coded("BACKUP_NOT_FOUND", "备份文件不存在"));
    }
    if !verify_file(backup_path) {
        return Err(coded(
            "BACKUP_INTEGRITY_FAILED",
            "该备份未通过完整性校验，拒绝恢复",
        ));
    }
    let target = staged_path(db);
    std::fs::copy(backup_path, &target)?;
    tracing::info!("staged restore from {}", backup_path.display());
    Ok(())
}

/// Called before the database is opened on startup.
pub fn apply_pending_restore(db_path: &Path) -> AppResult<Option<PathBuf>> {
    let dir = db_path.parent().unwrap_or_else(|| Path::new("."));
    let staged = dir.join("btmm.db.restore-pending");
    if !staged.exists() {
        return Ok(None);
    }
    if !verify_file(&staged) {
        let _ = std::fs::remove_file(&staged);
        return Err(AppError::Coded {
            code: "BACKUP_INTEGRITY_FAILED",
            message: "暂存的恢复文件已损坏，已丢弃".into(),
            detail: None,
        });
    }
    let backup_version: Option<String> = rusqlite::Connection::open_with_flags(
        &staged,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .ok()
    .and_then(|conn| {
        conn.query_row(
            "SELECT version FROM schema_migrations ORDER BY version DESC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .ok()
    });
    // Older backups are accepted: the migration runner upgrades them the next
    // time the database is opened. A backup from a newer build cannot be
    // downgraded, so it is refused.
    let compatible = match backup_version.as_deref() {
        Some(version) => version <= SCHEMA_VERSION,
        None => false,
    };
    if !compatible {
        let _ = std::fs::remove_file(&staged);
        return Err(AppError::Coded {
            code: "BACKUP_SCHEMA_MISMATCH",
            message: format!(
                "备份的数据库版本（{}）比当前程序（{}）更新，已拒绝恢复",
                backup_version.unwrap_or_else(|| "未知".into()),
                SCHEMA_VERSION
            ),
            detail: None,
        });
    }
    // Keep the pre-restore database under a clearly marked name.
    let stamp = crate::util::to_local(now_ms()).format("%Y%m%d-%H%M%S");
    let displaced = dir.join(format!("btmm-pre-restore-{stamp}.db"));
    if db_path.exists() {
        let _ = std::fs::rename(db_path, &displaced);
        for suffix in ["-wal", "-shm"] {
            let side = PathBuf::from(format!("{}{suffix}", db_path.display()));
            let _ = std::fs::remove_file(side);
        }
    }
    std::fs::rename(&staged, db_path)?;
    tracing::info!("restored database from staged backup");
    Ok(Some(displaced))
}

/// Decide whether the daily backup still needs to run.
pub fn due_for_daily(db: &Database, settings: &AppSettings) -> AppResult<bool> {
    if !settings.backup_enabled {
        return Ok(false);
    }
    let last = db.last_backup_ms()?;
    let now = now_ms();
    match last {
        None => Ok(true),
        Some(ms) => Ok(now - ms >= 20 * 3_600_000),
    }
}

pub fn describe_backup(record: &BackupRecord) -> String {
    format!(
        "{} · {:.2} MB · {}",
        crate::util::to_local(record.created_at_ms).format("%Y-%m-%d %H:%M"),
        record.size_bytes as f64 / 1_048_576.0,
        record
            .note
            .clone()
            .unwrap_or_else(|| if record.integrity_ok { "完整性通过".into() } else { "完整性未知".into() })
    )
}

pub fn require_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
}

pub fn _unused(_: AppError) {
    let _ = coded_detail("UNUSED", "unused", "unused");
}

