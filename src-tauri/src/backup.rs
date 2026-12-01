//! Backup and restore.
//!
//! Spec §10.2: never copy a live WAL database with the filesystem; use the
//! SQLite online backup API, then run `PRAGMA integrity_check` on the result and
//! write a manifest. Restore never overwrites a running database: the validated
//! file is staged and applied on the next start, after the current database has
//! itself been backed up.
//!
//! Security notes for this module (2026-12-01 review):
//!  * verification never mutates the caller's file or its `-wal`/`-shm` sidecars;
//!  * file deletion is only ever applied inside a managed backup root, never to
//!    an absolute path that arrived inside an imported database;
//!  * a backup is validated against the real migration chain and required
//!    schema before it can replace the live database.

use std::io::Read;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager};

use crate::db::{migrations, Database, SCHEMA_VERSION};
use crate::errors::{coded, coded_detail, AppResult};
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

/// Tables that every restorable database must provide.
const REQUIRED_TABLES: &[&str] = &[
    "schema_migrations",
    "categories",
    "instruments",
    "instrument_settings",
    "data_sources",
    "instrument_source_bindings",
    "quotes",
    "price_bars",
    "reference_prices",
    "watchlists",
    "watchlist_items",
    "alert_rules",
    "alert_events",
    "collector_runs",
    "backup_history",
    "app_settings",
];

pub fn default_backup_dir(app: &AppHandle, settings: &AppSettings) -> PathBuf {
    if let Some(dir) = settings.backup_dir.as_ref().filter(|d| !d.trim().is_empty()) {
        return PathBuf::from(dir);
    }
    app.path()
        .app_data_dir()
        .map(|d| d.join("backups"))
        .unwrap_or_else(|_| PathBuf::from("backups"))
}

/// Every directory this application is willing to create or delete backups in.
fn managed_roots(app: &AppHandle, settings: &AppSettings) -> Vec<PathBuf> {
    let mut roots = vec![default_backup_dir(app, settings)];
    if let Ok(dir) = app.path().app_data_dir() {
        roots.push(dir.join("backups"));
    }
    roots.sort();
    roots.dedup();
    roots
}

fn canonical(path: &Path) -> Option<PathBuf> {
    path.canonicalize().ok()
}

/// True when `path` resolves to a regular file strictly inside `root`.
fn inside_root(path: &Path, root: &Path) -> bool {
    let (Some(target), Some(base)) = (canonical(path), canonical(root)) else {
        return false;
    };
    target.starts_with(&base) && target != base
}

fn is_managed_in(roots: &[PathBuf], path: &Path) -> bool {
    path.is_file() && roots.iter().any(|root| inside_root(path, root))
}

fn is_managed(app: &AppHandle, settings: &AppSettings, path: &Path) -> bool {
    is_managed_in(&managed_roots(app, settings), path)
}

fn file_sha256(path: &Path) -> AppResult<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// A private copy of a candidate database (plus its sidecars) used for every
/// read-only check. Removed automatically when dropped.
struct Prepared {
    dir: PathBuf,
    db: PathBuf,
}

impl Drop for Prepared {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn prepare(path: &Path) -> AppResult<Prepared> {
    if !path.is_file() {
        return Err(coded("BACKUP_NOT_FOUND", "备份文件不存在"));
    }
    let dir = std::env::temp_dir().join(format!("btmm-verify-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir)?;
    let db = dir.join("candidate.db");
    std::fs::copy(path, &db)?;
    // A WAL database must be opened together with its committed frames; copying
    // only the main file would silently drop the newest transactions.
    for suffix in ["-wal", "-shm"] {
        let source = PathBuf::from(format!("{}{suffix}", path.display()));
        if source.is_file() {
            let target = PathBuf::from(format!("{}{suffix}", db.display()));
            std::fs::copy(&source, &target)?;
        }
    }
    Ok(Prepared { dir, db })
}

/// Opens the private copy read-only so no journal sidecar is ever written next
/// to the caller's file.
fn open_copy(db: &Path) -> AppResult<Connection> {
    Ok(Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?)
}

fn integrity_ok(db: &Path) -> bool {
    let Ok(conn) = open_copy(db) else {
        return false;
    };
    matches!(
        conn.query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0)),
        Ok(ref value) if value == "ok"
    )
}

/// Read-only integrity check. The caller's file and sidecars are untouched.
pub fn verify_file(path: &Path) -> bool {
    match prepare(path) {
        Ok(prepared) => integrity_ok(&prepared.db),
        Err(_) => false,
    }
}

fn columns(conn: &Connection, table: &str) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Validates the migration chain and required schema, migrating a private copy
/// forward when it is an older-but-known revision. Never touches the input.
fn validate_schema(db: &Path) -> Result<(), String> {
    let mut conn = Connection::open(db).map_err(|e| format!("无法打开备份：{e}"))?;
    conn.execute_batch("PRAGMA foreign_keys=ON;")
        .map_err(|e| format!("无法初始化备份连接：{e}"))?;

    let mut versions: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT version FROM schema_migrations ORDER BY version")
            .map_err(|e| format!("缺少 schema_migrations：{e}"))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| format!("读取迁移版本失败：{e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("读取迁移版本失败：{e}"))?;
        rows
    };

    let expected: Vec<&str> = migrations().iter().map(|(v, _)| *v).collect();
    if versions.is_empty() {
        return Err("备份没有迁移记录，不是本应用的数据库".into());
    }
    if versions.len() > expected.len() {
        return Err("备份的迁移版本比当前程序更新".into());
    }
    for (index, version) in versions.iter().enumerate() {
        if version != expected[index] {
            return Err(format!(
                "迁移链不连续：期望 {}，实际 {version}",
                expected[index]
            ));
        }
    }

    // Apply only the missing, known migrations on the private copy.
    let pending: Vec<&(&str, &str)> = migrations().iter().skip(versions.len()).collect();
    for (_version, sql) in pending {
        let tx = conn
            .transaction()
            .map_err(|e| format!("无法开始迁移事务：{e}"))?;
        tx.execute_batch(sql)
            .map_err(|e| format!("备份无法升级到当前结构：{e}"))?;
        tx.commit()
            .map_err(|e| format!("提交迁移事务失败：{e}"))?;
    }

    for table in REQUIRED_TABLES {
        let exists: Option<String> = conn
            .query_row(
                "SELECT name FROM sqlite_master WHERE type='table' AND name=?1",
                [table],
                |row| row.get(0),
            )
            .ok();
        if exists.is_none() {
            return Err(format!("备份缺少必需表 {table}"));
        }
    }

    let quote_columns = columns(&conn, "quotes").map_err(|e| e.message())?;
    for column in ["open_price", "high_price", "low_price"] {
        if !quote_columns.iter().any(|value| value == column) {
            return Err(format!("备份缺少 quotes.{column}"));
        }
    }
    let instrument_columns = columns(&conn, "instruments").map_err(|e| e.message())?;
    for column in ["instrument_id", "display_name", "quote_unit", "price_scale"] {
        if !instrument_columns.iter().any(|value| value == column) {
            return Err(format!("备份缺少 instruments.{column}"));
        }
    }

    if versions.len() < expected.len() {
        versions.push(expected[versions.len()].to_string());
    }
    Ok(())
}

/// Compares a side manifest when one exists. A missing manifest is allowed for
/// backups created by older builds, but a mismatch always rejects the file.
fn check_manifest(path: &Path) -> AppResult<()> {
    let Some(manifest_path) = manifest_for(path) else {
        return Ok(());
    };
    if !manifest_path.is_file() {
        tracing::warn!(
            "backup has no side manifest; schema validation only: {}",
            path.display()
        );
        return Ok(());
    }
    let text = std::fs::read_to_string(&manifest_path)?;
    let manifest: BackupManifest = serde_json::from_str(&text)
        .map_err(|error| coded_detail("BACKUP_MANIFEST_INVALID", "备份清单无法解析", error.to_string()))?;
    let size = std::fs::metadata(path).map(|m| m.len() as i64).unwrap_or(-1);
    let sha256 = file_sha256(path)?;
    if size != manifest.size_bytes || !sha256.eq_ignore_ascii_case(&manifest.sha256) {
        return Err(coded(
            "BACKUP_MANIFEST_MISMATCH",
            "备份内容与清单不一致，已拒绝恢复",
        ));
    }
    Ok(())
}

fn manifest_for(path: &Path) -> Option<PathBuf> {
    let stem = path.file_stem()?.to_string_lossy().to_string();
    Some(path.with_file_name(format!("{stem}.manifest.json")))
}

/// Never reuses an existing path, so a second backup in the same second cannot
/// delete or overwrite a file that already passed verification.
fn unique_backup_file(dir: &Path, stamp: &str) -> AppResult<PathBuf> {
    for _ in 0..16 {
        let suffix = &uuid::Uuid::new_v4().simple().to_string()[..8];
        let candidate = dir.join(format!("btmm-backup-{stamp}-{suffix}.db"));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err(coded(
        "BACKUP_NAME_CONFLICT",
        "无法生成唯一的备份文件名",
    ))
}

pub fn create_backup(
    app: &AppHandle,
    db: &Database,
    settings: &AppSettings,
    note: Option<&str>,
) -> AppResult<BackupRecord> {
    let dir = default_backup_dir(app, settings);
    std::fs::create_dir_all(&dir)?;
    let stamp = crate::util::to_local(now_ms())
        .format("%Y%m%d-%H%M%S")
        .to_string();

    // Unique file per backup: a seconds-only name meant two backups in the same
    // second shared a path, and the second one overwrote the first.
    let file = unique_backup_file(&dir, &stamp)?;

    db.backup_to(&file)?;
    if !verify_file(&file) {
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
    let manifest_path = manifest_for(&file).expect("backup path has a file stem");
    std::fs::write(&manifest_path, serde_json::to_string_pretty(&manifest)?)?;

    let record = BackupRecord {
        backup_id: uuid::Uuid::new_v4().to_string(),
        path: file.to_string_lossy().to_string(),
        created_at_ms: manifest.created_at_ms,
        size_bytes,
        schema_version: Some(SCHEMA_VERSION.to_string()),
        integrity_ok: true,
        manifest_path: Some(manifest_path.to_string_lossy().to_string()),
        note: note.map(|n| n.to_string()),
    };
    db.insert_backup(&record)?;
    prune(app, db, settings)?;
    Ok(record)
}

/// Keep the newest `backup_keep` backups, never deleting the only usable one.
///
/// Files are only removed when they resolve inside a managed backup root; a
/// path that came from an imported `backup_history` row cannot delete arbitrary
/// user files.
fn prune(app: &AppHandle, db: &Database, settings: &AppSettings) -> AppResult<()> {
    prune_with_roots(
        db,
        &managed_roots(app, settings),
        settings.backup_keep.max(1) as usize,
    )
}

fn prune_with_roots(db: &Database, roots: &[PathBuf], keep: usize) -> AppResult<()> {
    let keep = keep.max(1);
    let records = db.backups(500)?;
    if records.len() <= keep {
        return Ok(());
    }
    for record in records.into_iter().skip(keep) {
        let path = PathBuf::from(&record.path);
        let allowed = roots.iter().any(|root| inside_root(&path, root));
        if allowed {
            if path.is_file() {
                let _ = std::fs::remove_file(&path);
            }
            if let Some(manifest) = record.manifest_path.as_ref() {
                let manifest_path = PathBuf::from(manifest);
                if roots.iter().any(|root| inside_root(&manifest_path, root))
                    && manifest_path.is_file()
                {
                    let _ = std::fs::remove_file(&manifest_path);
                }
            }
        } else {
            tracing::warn!(
                "skipping prune outside managed backup roots: {}",
                record.path
            );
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

/// Verifies that a caller-supplied path is a file inside this app's backup roots.
pub fn verify_managed(app: &AppHandle, settings: &AppSettings, path: &Path) -> AppResult<bool> {
    verify_managed_in(&managed_roots(app, settings), path)
}

fn verify_managed_in(roots: &[PathBuf], path: &Path) -> AppResult<bool> {
    if !is_managed_in(roots, path) {
        return Err(coded(
            "PATH_NOT_ALLOWED",
            "只允许校验备份目录内的文件；请先把备份放入备份目录",
        ));
    }
    Ok(verify_file(path))
}

/// Stage a validated backup for the next start.
pub fn request_restore(
    app: &AppHandle,
    db: &Database,
    settings: &AppSettings,
    backup_path: &Path,
) -> AppResult<()> {
    if !is_managed(app, settings, backup_path) {
        return Err(coded(
            "PATH_NOT_ALLOWED",
            "只允许恢复备份目录内的文件；请先把备份放入备份目录",
        ));
    }
    let prepared = prepare(backup_path)?;
    if !integrity_ok(&prepared.db) {
        return Err(coded(
            "BACKUP_INTEGRITY_FAILED",
            "该备份未通过完整性校验，拒绝恢复",
        ));
    }
    check_manifest(backup_path)?;
    validate_schema(&prepared.db)
        .map_err(|detail| coded_detail("BACKUP_SCHEMA_INVALID", "备份结构不受支持", detail))?;

    let target = staged_path(db);
    let temp = target.with_extension("restore-tmp");
    std::fs::copy(backup_path, &temp)?;
    if let Err(error) = std::fs::rename(&temp, &target) {
        let _ = std::fs::remove_file(&temp);
        return Err(error.into());
    }
    tracing::info!(
        "staged restore from {} (schema verified)",
        backup_path.display()
    );
    Ok(())
}

/// Snapshot the current database with the SQLite backup API so committed WAL
/// frames survive even when the main file alone would not.
fn snapshot_current(db_path: &Path, target: &Path) -> AppResult<()> {
    if target.exists() {
        std::fs::remove_file(target)?;
    }
    let conn = Connection::open(db_path)?;
    conn.backup(
        rusqlite::MAIN_DB,
        target,
        None::<fn(rusqlite::backup::Progress)>,
    )?;
    Ok(())
}

/// Called before the database is opened on startup.
pub fn apply_pending_restore(db_path: &Path) -> AppResult<Option<PathBuf>> {
    let dir = db_path.parent().unwrap_or_else(|| Path::new("."));
    let staged = dir.join("btmm.db.restore-pending");
    if !staged.exists() {
        return Ok(None);
    }

    let prepared = prepare(&staged)?;
    if !integrity_ok(&prepared.db) {
        let _ = std::fs::remove_file(&staged);
        return Err(coded(
            "BACKUP_INTEGRITY_FAILED",
            "暂存的恢复文件已损坏，已丢弃",
        ));
    }
    if let Err(detail) = validate_schema(&prepared.db) {
        let _ = std::fs::remove_file(&staged);
        return Err(coded_detail(
            "BACKUP_SCHEMA_INVALID",
            "暂存的恢复文件结构不受支持，已丢弃",
            detail,
        ));
    }

    // Keep the pre-restore database as a *consistent* copy, including cursor
    // frames that only live in the WAL file.
    let stamp = crate::util::to_local(now_ms())
        .format("%Y%m%d-%H%M%S")
        .to_string();
    let displaced = dir.join(format!("btmm-pre-restore-{stamp}.db"));
    if db_path.exists() {
        snapshot_current(db_path, &displaced)?;
    }

    let swap_old = dir.join(".btmm.db.swap-old");
    let had_db = db_path.exists();
    if had_db {
        if let Err(error) = std::fs::rename(db_path, &swap_old) {
            return Err(coded_detail(
                "RESTORE_SWAP_FAILED",
                "无法替换当前数据库，已保持原库",
                error.to_string(),
            ));
        }
    }
    for suffix in ["-wal", "-shm"] {
        let side = PathBuf::from(format!("{}{suffix}", db_path.display()));
        if side.is_file() {
            let _ = std::fs::remove_file(side);
        }
    }
    if let Err(error) = std::fs::rename(&staged, db_path) {
        if had_db && swap_old.exists() {
            let _ = std::fs::rename(&swap_old, db_path);
        }
        return Err(coded_detail(
            "RESTORE_SWAP_FAILED",
            "替换数据库失败，已尝试恢复原库",
            error.to_string(),
        ));
    }
    let _ = std::fs::remove_file(&swap_old);
    if let Err(error) = quarantine_imported_history(db_path, Some(&displaced)) {
        tracing::warn!("restored database but could not quarantine imported history: {error}");
    }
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

/// Imported `backup_history` rows describe another machine's disk. They are
/// quarantined instead of being trusted as delete instructions, and the
/// pre-restore snapshot is registered so the user keeps a rollback point.
fn quarantine_imported_history(db_path: &Path, displaced: Option<&Path>) -> AppResult<()> {
    let conn = Connection::open(db_path)?;
    conn.execute(
        "UPDATE backup_history
            SET integrity_ok = 0,
                note = COALESCE(note, '') || ' [导入备份的历史记录，未在本机验证]'",
        [],
    )?;
    if let Some(path) = displaced {
        let size = std::fs::metadata(path).map(|m| m.len() as i64).unwrap_or(0);
        conn.execute(
            "INSERT INTO backup_history
               (backup_id, path, created_at_ms, size_bytes, schema_version, integrity_ok,
                manifest_path, note)
             VALUES (?1,?2,?3,?4,?5,1,NULL,?6)",
            rusqlite::params![
                uuid::Uuid::new_v4().to_string(),
                path.to_string_lossy().to_string(),
                now_ms(),
                size,
                SCHEMA_VERSION,
                "恢复前自动快照（可手动恢复）",
            ],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::migrations;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "btmm-ds01-{tag}-{}",
                uuid::Uuid::new_v4()
            ));
            std::fs::create_dir_all(&dir).expect("temp dir");
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn record(id: &str, path: &Path, at: i64, manifest: Option<&Path>) -> BackupRecord {
        BackupRecord {
            backup_id: id.into(),
            path: path.to_string_lossy().into_owned(),
            created_at_ms: at,
            size_bytes: 1,
            schema_version: Some(SCHEMA_VERSION.into()),
            integrity_ok: true,
            manifest_path: manifest.map(|p| p.to_string_lossy().into_owned()),
            note: None,
        }
    }

    #[test]
    fn t01_prune_never_touches_files_outside_managed_roots() {
        let temp = TempDir::new("t01");
        let root = temp.path().join("backups");
        std::fs::create_dir_all(&root).unwrap();
        let db = Database::open(&temp.path().join("t01.db")).unwrap();

        let canary = temp.path().join("canary.txt");
        std::fs::write(&canary, b"canary-bytes").unwrap();
        let canary_manifest = temp.path().join("canary.manifest.json");
        std::fs::write(&canary_manifest, b"manifest-bytes").unwrap();

        let newest = root.join("btmm-backup-newest.db");
        std::fs::write(&newest, b"newest").unwrap();
        db.insert_backup(&record("newest", &newest, 30, None)).unwrap();
        db.insert_backup(&record("old-a", &canary, 20, Some(&canary_manifest)))
            .unwrap();
        db.insert_backup(&record("old-b", &canary, 10, Some(&canary_manifest)))
            .unwrap();

        prune_with_roots(&db, std::slice::from_ref(&root), 1).unwrap();

        assert_eq!(std::fs::read(&canary).unwrap(), b"canary-bytes");
        assert_eq!(std::fs::read(&canary_manifest).unwrap(), b"manifest-bytes");
        assert!(newest.exists(), "the kept backup must survive prune");
        assert_eq!(db.backups(10).unwrap().len(), 1);
    }

    #[test]
    fn t02_verify_is_side_effect_free_for_invalid_input_with_sidecars() {
        let temp = TempDir::new("t02");
        let input = temp.path().join("broken.db");
        std::fs::write(&input, vec![0x42u8; 4096]).unwrap();
        let wal = PathBuf::from(format!("{}-wal", input.display()));
        let shm = PathBuf::from(format!("{}-shm", input.display()));
        std::fs::write(&wal, b"wal-canary").unwrap();
        std::fs::write(&shm, b"shm-canary").unwrap();

        assert!(!verify_file(&input));
        assert_eq!(std::fs::read(&input).unwrap(), vec![0x42u8; 4096]);
        assert_eq!(std::fs::read(&wal).unwrap(), b"wal-canary");
        assert_eq!(std::fs::read(&shm).unwrap(), b"shm-canary");
    }

    #[test]
    fn t03_snapshot_keeps_committed_rows_still_living_in_wal() {
        let temp = TempDir::new("t03");
        let live = temp.path().join("live.db");
        let writer = Connection::open(&live).unwrap();
        let mode: String = writer
            .query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))
            .unwrap();
        assert_eq!(mode.to_lowercase(), "wal");
        writer
            .execute_batch("CREATE TABLE t(x INTEGER NOT NULL);")
            .unwrap();
        writer
            .execute("INSERT INTO t(x) VALUES (1),(2)", [])
            .unwrap();
        // The writer stays open on purpose: the frames are committed but not yet
        // checkpointed into the main file.
        let wal_size = std::fs::metadata(format!("{}-wal", live.display()))
            .map(|m| m.len())
            .unwrap_or(0);
        assert!(wal_size > 0, "test needs an un-checkpointed WAL");

        let snapshot = temp.path().join("snapshot.db");
        snapshot_current(&live, &snapshot).unwrap();

        let reader = Connection::open(&snapshot).unwrap();
        let count: i64 = reader
            .query_row("SELECT COUNT(*) FROM t", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 2, "snapshot lost committed WAL rows");
    }

    fn make_db_with(path: &Path, setup: impl FnOnce(&Connection)) {
        let conn = Connection::open(path).unwrap();
        if let Err(error) = conn.execute_batch(migrations()[0].1) {
            panic!("fixture 0001 failed: {error}");
        }
        setup(&conn);
    }

    #[test]
    fn t04_rejects_forged_or_future_schema() {
        let temp = TempDir::new("t04");

        let only_tag = temp.path().join("only-tag.db");
        {
            let conn = Connection::open(&only_tag).unwrap();
            conn.execute_batch(
                "CREATE TABLE schema_migrations (version TEXT PRIMARY KEY, applied_at_ms INTEGER, description TEXT);
                 INSERT INTO schema_migrations(version, applied_at_ms, description) VALUES ('0002',0,'forged');",
            )
            .unwrap();
        }
        assert!(validate_schema(&only_tag).is_err(), "forged single tag must be rejected");

        let future = temp.path().join("future.db");
        make_db_with(&future, |conn| {
            conn.execute("INSERT INTO schema_migrations(version, applied_at_ms, description) VALUES ('9999',0,'future')", [])
                .unwrap();
        });
        assert!(validate_schema(&future).is_err(), "future migration must be rejected");

        let missing_tables = temp.path().join("missing-tables.db");
        {
            let conn = Connection::open(&missing_tables).unwrap();
            conn.execute_batch(
                "CREATE TABLE schema_migrations (version TEXT PRIMARY KEY, applied_at_ms INTEGER, description TEXT);
                 INSERT INTO schema_migrations(version, applied_at_ms, description) VALUES ('0001',0,'forged');",
            )
            .unwrap();
        }
        assert!(
            validate_schema(&missing_tables).is_err(),
            "missing tables must be rejected"
        );

        let missing_column = temp.path().join("missing-column.db");
        make_db_with(&missing_column, |conn| {
            conn.execute("INSERT INTO schema_migrations(version, applied_at_ms, description) VALUES ('0002',0,'forged')", [])
                .unwrap();
        });
        assert!(
            validate_schema(&missing_column).is_err(),
            "0002 tag without the new columns must be rejected"
        );
    }

    #[test]
    fn t05_legacy_0001_upgrade_keeps_rules_quotes_and_settings() {
        let temp = TempDir::new("t05");
        let path = temp.path().join("legacy.db");
        make_db_with(&path, |conn| {
            conn.execute(
                "INSERT INTO quotes (instrument_id, source_id, market_time_ms, fetched_at_ms,
                                     price, currency, unit, quote_type, data_status, raw_hash, created_at_ms)
                 VALUES ('xauusd','sina',1000,2000,'2000.5','USD','金衡盎司','spot','REALTIME','hash',3000)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO alert_rules (rule_id, instrument_id, kind, threshold, enabled, armed, created_at_ms, updated_at_ms)
                 VALUES ('rule-1','xauusd','price_above','2100',1,1,0,0)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO app_settings (key, value, updated_at_ms) VALUES ('theme','black-gold',0)",
                [],
            )
            .unwrap();
        });

        validate_schema(&path).expect("a genuine 0001 backup must upgrade");

        let conn = Connection::open(&path).unwrap();
        let columns = columns(&conn, "quotes").unwrap();
        for column in ["open_price", "high_price", "low_price"] {
            assert!(columns.iter().any(|c| c == column), "missing {column}");
        }
        let quotes: i64 = conn
            .query_row("SELECT COUNT(*) FROM quotes", [], |row| row.get(0))
            .unwrap();
        let rules: i64 = conn
            .query_row("SELECT COUNT(*) FROM alert_rules", [], |row| row.get(0))
            .unwrap();
        let theme: String = conn
            .query_row("SELECT value FROM app_settings WHERE key='theme'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!((quotes, rules, theme.as_str()), (1, 1, "black-gold"));
    }

    #[test]
    fn t06_manifest_mismatch_is_rejected() {
        let temp = TempDir::new("t06");
        let file = temp.path().join("btmm-backup-x.db");
        std::fs::write(&file, b"payload").unwrap();
        let manifest_path = manifest_for(&file).unwrap();
        let manifest = BackupManifest {
            app_version: "1.2.0".into(),
            schema_version: SCHEMA_VERSION.into(),
            created_at_ms: 1,
            size_bytes: 999,
            sha256: "0000".into(),
            integrity: "ok".into(),
        };
        std::fs::write(&manifest_path, serde_json::to_string(&manifest).unwrap()).unwrap();
        let error = check_manifest(&file).unwrap_err();
        assert_eq!(error.code(), "BACKUP_MANIFEST_MISMATCH");
        assert!(check_manifest(&file).is_err(), "must stay rejected");
    }

    #[test]
    fn t07_two_backups_in_the_same_second_get_distinct_paths() {
        let temp = TempDir::new("t07");
        let first = unique_backup_file(temp.path(), "20261201-101010").unwrap();
        std::fs::write(&first, b"first").unwrap();
        let second = unique_backup_file(temp.path(), "20261201-101010").unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read(&first).unwrap(), b"first");
    }

    #[test]
    fn t09_successful_restore_keeps_rollback_snapshot_and_quarantines_history() {
        let temp = TempDir::new("t09");
        let db_path = temp.path().join("btmm.db");
        let live = Database::open(&db_path).unwrap();
        let mut old_settings = AppSettings::default();
        old_settings.theme = "old-theme".into();
        live.save_settings(&old_settings).unwrap();
        drop(live);

        // The candidate is produced with the backup API so it is a single,
        // self-contained database (no un-checkpointed WAL beside it). It also
        // carries a history row pointing at another machine's path.
        let candidate = temp.path().join("candidate.db");
        let strander = temp.path().join("other-machine.db");
        {
            let other = Database::open(&candidate).unwrap();
            let mut new_settings = AppSettings::default();
            new_settings.theme = "new-theme".into();
            other.save_settings(&new_settings).unwrap();
            other.insert_backup(&record("imported", &strander, 1, None)).unwrap();
        }
        let staged = temp.path().join("btmm.db.restore-pending");
        snapshot_current(&candidate, &staged).unwrap();

        let displaced = apply_pending_restore(&db_path)
            .expect("valid staged backup must restore")
            .expect("a rollback snapshot must be reported");
        assert!(displaced.exists(), "rollback snapshot must exist");

        let restored = Database::open(&db_path).unwrap();
        assert_eq!(restored.load_settings().unwrap().theme, "new-theme");
        let history = restored.backups(50).unwrap();
        let imported = history
            .iter()
            .find(|row| row.backup_id == "imported")
            .expect("imported row is kept for audit");
        assert!(!imported.integrity_ok, "imported row must be quarantined");
        assert!(history
            .iter()
            .any(|row| row.note.as_deref() == Some("恢复前自动快照（可手动恢复）")));

        let before = Database::open(&displaced).unwrap();
        assert_eq!(before.load_settings().unwrap().theme, "old-theme");
    }

    #[test]
    fn t08_broken_staged_restore_is_discarded_and_old_db_stays_openable() {
        let temp = TempDir::new("t08");
        let db_path = temp.path().join("btmm.db");
        let db = Database::open(&db_path).unwrap();
        let mut settings = AppSettings::default();
        settings.theme = "black-gold".into();
        db.save_settings(&settings).unwrap();
        drop(db);

        let staged = temp.path().join("btmm.db.restore-pending");
        std::fs::write(&staged, b"not a database").unwrap();
        let error = apply_pending_restore(&db_path).unwrap_err();
        assert_eq!(error.code(), "BACKUP_INTEGRITY_FAILED");
        assert!(!staged.exists(), "corrupt staging file must be dropped");

        let reopened = Database::open(&db_path).expect("original db must stay usable");
        let theme = reopened.load_settings().unwrap().theme;
        assert_eq!(theme, "black-gold");
    }
}
