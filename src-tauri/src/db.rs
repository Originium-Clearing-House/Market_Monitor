//! SQLite persistence layer.
//!
//! One connection guarded by a mutex is deliberate: the collector writes a
//! handful of rows every few seconds and the UI reads on demand, so a pool
//! would add complexity without a measurable win on a single-user desktop app.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};

use crate::errors::{AppError, AppResult};
use crate::models::*;
use crate::sources::NormalizedQuote;
use crate::util::{now_ms, parse_decimal};
use rust_decimal::Decimal;

/// Ordered migration list. Every entry is idempotent (`IF NOT EXISTS` /
/// `OR IGNORE`) and records itself in `schema_migrations`, so applying the same
/// list to a fresh or an existing database converges on the same schema.
const MIGRATIONS: &[(&str, &str)] = &[
    (
        "0001",
        include_str!("../migrations/0001_initial_schema.sql"),
    ),
    ("0002", include_str!("../migrations/0002_quote_ohlc.sql")),
    ("0003", include_str!("../migrations/0003_alert_unread.sql")),
    ("0004", include_str!("../migrations/0004_plastic_catalogue.sql")),
];

/// Latest applied revision. Backups record this value; a backup at an older
/// revision is still restorable because the runner upgrades it on next open.
pub const SCHEMA_VERSION: &str = "0004";

/// The ordered migration list, exposed so the backup importer can validate an
/// unknown file against the *real* schema chain instead of trusting a version
/// string inside it.
pub fn migrations() -> &'static [(&'static str, &'static str)] {
    MIGRATIONS
}

pub struct Database {
    conn: Mutex<Connection>,
    path: PathBuf,
}

impl Database {
    pub fn open(path: &Path) -> AppResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000;",
        )?;
        let db = Self {
            conn: Mutex::new(conn),
            path: path.to_path_buf(),
        };
        db.migrate()?;
        Ok(db)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn migrate(&self) -> AppResult<()> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| AppError::from("database lock poisoned"))?;
        let has_table: Option<String> = conn
            .query_row(
                "SELECT name FROM sqlite_master WHERE type='table' AND name='schema_migrations'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        for (version, sql) in MIGRATIONS {
            let applied: Option<String> = if has_table.is_some() {
                conn.query_row(
                    "SELECT version FROM schema_migrations WHERE version = ?1",
                    params![version],
                    |row| row.get(0),
                )
                .optional()
                .unwrap_or(None)
            } else {
                None
            };
            if applied.is_none() {
                let tx = conn.transaction()?;
                tx.execute_batch(sql)?;
                tx.commit()?;
                tracing::info!("applied schema migration {}", version);
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------- categories

    pub fn categories(&self) -> AppResult<Vec<Category>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT category_id, name, sort_order, enabled FROM categories ORDER BY sort_order",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(Category {
                    category_id: row.get(0)?,
                    name: row.get(1)?,
                    sort_order: row.get(2)?,
                    enabled: row.get::<_, i64>(3)? == 1,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn set_category_enabled(&self, category_id: &str, enabled: bool) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE categories SET enabled = ?1, updated_at_ms = ?2 WHERE category_id = ?3",
            params![enabled as i64, now_ms(), category_id],
        )?;
        Ok(())
    }

    // ------------------------------------------------------------ instruments

    pub fn instruments(&self) -> AppResult<Vec<Instrument>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT i.instrument_id, i.category_id, i.symbol, i.display_name, i.market_code,
                    i.quote_type, i.quote_currency, i.quote_unit, i.price_scale, i.region,
                    i.grade, i.product_family, i.is_pinned, i.sort_order,
                    COALESCE(s.collection_enabled, 1), s.retention_days, s.display_decimals,
                    b.source_id, b.source_symbol, COALESCE(d.validation_state, 'UNVERIFIED'),
                    b.enabled
             FROM instruments i
             LEFT JOIN instrument_settings s ON s.instrument_id = i.instrument_id
             LEFT JOIN instrument_source_bindings b ON b.instrument_id = i.instrument_id
                  AND b.enabled = 1
                  AND b.priority = (SELECT MIN(priority) FROM instrument_source_bindings
                                    WHERE instrument_id = i.instrument_id AND enabled = 1)
             LEFT JOIN data_sources d ON d.source_id = b.source_id
             WHERE i.is_deleted = 0
             ORDER BY i.category_id, i.sort_order, i.instrument_id",
        )?;
        let rows = stmt
            .query_map([], |row| {
                let source_id: Option<String> = row.get(17)?;
                let source_state: String = row.get(19)?;
                let binding_enabled: Option<i64> = row.get(20)?;
                let availability = match (&source_id, source_state.as_str()) {
                    (None, _) => "unavailable",
                    (Some(_), "DISABLED") => "disabled",
                    (Some(_), _) if binding_enabled != Some(1) => "disabled",
                    _ => "available",
                };
                Ok(Instrument {
                    instrument_id: row.get(0)?,
                    category_id: row.get(1)?,
                    symbol: row.get(2)?,
                    display_name: row.get(3)?,
                    market_code: row.get(4)?,
                    quote_type: row.get(5)?,
                    quote_currency: row.get(6)?,
                    quote_unit: row.get(7)?,
                    price_scale: row.get(8)?,
                    region: row.get(9)?,
                    grade: row.get(10)?,
                    product_family: row.get(11)?,
                    is_pinned: row.get::<_, i64>(12)? == 1,
                    sort_order: row.get(13)?,
                    collection_enabled: row.get::<_, i64>(14)? == 1,
                    retention_days: row.get(15)?,
                    display_decimals: row.get(16)?,
                    source_id,
                    source_symbol: row.get(18)?,
                    source_state,
                    availability: availability.to_string(),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn set_instrument_enabled(&self, instrument_id: &str, enabled: bool) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO instrument_settings (instrument_id, collection_enabled, created_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?3, ?3)
             ON CONFLICT(instrument_id) DO UPDATE SET collection_enabled = ?2, updated_at_ms = ?3",
            params![instrument_id, enabled as i64, now_ms()],
        )?;
        Ok(())
    }

    pub fn set_instrument_retention(
        &self,
        instrument_id: &str,
        retention_days: Option<i64>,
    ) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE instrument_settings SET retention_days = ?1, updated_at_ms = ?2
             WHERE instrument_id = ?3",
            params![retention_days, now_ms(), instrument_id],
        )?;
        Ok(())
    }

    /// Instruments that currently qualify for collection (spec §9.1).
    pub fn collectable(&self) -> AppResult<Vec<Collectable>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT i.instrument_id, i.source_id, i.source_symbol, i.currency, i.unit,
                    i.quote_type, i.price_scale, i.freshness_ttl, i.min_poll
             FROM (
               SELECT i2.instrument_id AS instrument_id, b.source_id AS source_id,
                      b.source_symbol AS source_symbol, COALESCE(b.source_currency, i2.quote_currency) AS currency,
                      COALESCE(b.source_unit, i2.quote_unit) AS unit, i2.quote_type AS quote_type,
                      i2.price_scale AS price_scale, COALESCE(d.freshness_ttl_secs, 120) AS freshness_ttl,
                      d.min_poll_interval_secs AS min_poll
               FROM instruments i2
               JOIN categories c ON c.category_id = i2.category_id AND c.enabled = 1
               JOIN instrument_settings s ON s.instrument_id = i2.instrument_id AND s.collection_enabled = 1
               JOIN instrument_source_bindings b ON b.instrument_id = i2.instrument_id AND b.enabled = 1
               JOIN data_sources d ON d.source_id = b.source_id AND d.validation_state <> 'DISABLED'
               WHERE i2.is_deleted = 0
                 AND b.priority = (SELECT MIN(priority) FROM instrument_source_bindings
                                   WHERE instrument_id = i2.instrument_id AND enabled = 1)
             ) i
             ORDER BY i.source_id, i.instrument_id",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(Collectable {
                    instrument_id: row.get(0)?,
                    source_id: row.get(1)?,
                    source_symbol: row.get(2)?,
                    currency: row.get(3)?,
                    unit: row.get(4)?,
                    quote_type: row.get(5)?,
                    price_scale: row.get(6)?,
                    freshness_ttl_secs: row.get(7)?,
                    min_poll_interval_secs: row.get(8)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    // ---------------------------------------------------------------- sources

    /// The freshness TTL the source itself declares, used when a quote is read
    /// so staleness does not depend on the value frozen at write time.
    pub fn freshness_ttl_for(&self, source_id: &str) -> AppResult<i64> {
        let conn = self.lock()?;
        let ttl: Option<i64> = conn
            .query_row(
                "SELECT freshness_ttl_secs FROM data_sources WHERE source_id = ?1",
                [source_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        Ok(ttl.unwrap_or(90).max(1))
    }

    pub fn sources(&self) -> AppResult<Vec<SourceInfo>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT source_id, name, provider_name, source_type, access_mode, requires_api_key,
                    official_docs_url, data_url, terms_url, attribution_text, license_status,
                    automation_allowed, min_poll_interval_secs, freshness_ttl_secs,
                    declared_delay_secs, validation_state, last_tested_at_ms, last_success_at_ms,
                    last_error_code, notes
             FROM data_sources ORDER BY source_id",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(SourceInfo {
                    source_id: row.get(0)?,
                    name: row.get(1)?,
                    provider_name: row.get(2)?,
                    source_type: row.get(3)?,
                    access_mode: row.get(4)?,
                    requires_api_key: row.get::<_, i64>(5)? == 1,
                    official_docs_url: row.get(6)?,
                    data_url: row.get(7)?,
                    terms_url: row.get(8)?,
                    attribution_text: row.get(9)?,
                    license_status: row.get(10)?,
                    automation_allowed: row.get::<_, i64>(11)? == 1,
                    min_poll_interval_secs: row.get(12)?,
                    freshness_ttl_secs: row.get(13)?,
                    declared_delay_secs: row.get(14)?,
                    validation_state: row.get(15)?,
                    last_tested_at_ms: row.get(16)?,
                    last_success_at_ms: row.get(17)?,
                    last_error_code: row.get(18)?,
                    notes: row.get(19)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn mark_source_result(
        &self,
        source_id: &str,
        ok: bool,
        error_code: Option<&str>,
    ) -> AppResult<()> {
        let conn = self.lock()?;
        let now = now_ms();
        if ok {
            conn.execute(
                "UPDATE data_sources SET last_tested_at_ms = ?1, last_success_at_ms = ?1,
                        last_error_code = NULL, validation_state = CASE
                          WHEN validation_state = 'DISABLED' THEN 'DISABLED' ELSE 'DEGRADED' END,
                        updated_at_ms = ?1
                 WHERE source_id = ?2",
                params![now, source_id],
            )?;
        } else {
            conn.execute(
                "UPDATE data_sources SET last_tested_at_ms = ?1, last_error_code = ?2,
                        updated_at_ms = ?1
                 WHERE source_id = ?3",
                params![now, error_code, source_id],
            )?;
        }
        Ok(())
    }

    pub fn set_source_validation(&self, source_id: &str, state: &str) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE data_sources SET validation_state = ?1, updated_at_ms = ?2 WHERE source_id = ?3",
            params![state, now_ms(), source_id],
        )?;
        Ok(())
    }

    // ----------------------------------------------------------------- quotes

    /// Insert or update one normalized quote. Returns true when a new
    /// (instrument, source, market_time) row was created.
    pub fn upsert_quote(&self, q: &NormalizedQuote) -> AppResult<bool> {
        let conn = self.lock()?;
        let inserted = conn.execute(
            "INSERT INTO quotes
               (instrument_id, source_id, market_time_ms, fetched_at_ms, price, currency, unit,
                bid, ask, volume, quote_type, data_status, declared_delay_secs, raw_hash,
                raw_payload, created_at_ms, open_price, high_price, low_price)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)
             ON CONFLICT(instrument_id, source_id, market_time_ms) DO UPDATE SET
               fetched_at_ms = excluded.fetched_at_ms,
               price = excluded.price,
               bid = excluded.bid,
               ask = excluded.ask,
               volume = excluded.volume,
               data_status = excluded.data_status,
               open_price = excluded.open_price,
               high_price = excluded.high_price,
               low_price = excluded.low_price,
               raw_hash = excluded.raw_hash,
               raw_payload = excluded.raw_payload",
            params![
                q.instrument_id,
                q.source_id,
                q.market_time_ms,
                q.fetched_at_ms,
                q.price_text,
                q.currency,
                q.unit,
                q.bid_text,
                q.ask_text,
                q.volume_text,
                q.quote_type,
                q.data_status,
                q.declared_delay_secs,
                q.raw_hash,
                q.raw_payload,
                now_ms(),
                q.open_text,
                q.high_text,
                q.low_text
            ],
        )?;
        Ok(inserted > 0)
    }

    pub fn latest_quote(&self, instrument_id: &str, source_id: &str) -> AppResult<Option<QuoteRow>> {
        let conn = self.lock()?;
        let row = conn
            .query_row(
                "SELECT instrument_id, source_id, market_time_ms, fetched_at_ms, price, currency,
                        unit, bid, ask, volume, quote_type, data_status, declared_delay_secs,
                        open_price, high_price, low_price
                 FROM quotes WHERE instrument_id = ?1 AND source_id = ?2
                 ORDER BY market_time_ms DESC LIMIT 1",
                params![instrument_id, source_id],
                map_quote_row,
            )
            .optional()?;
        Ok(row)
    }

    pub fn quotes_between(
        &self,
        instrument_id: &str,
        source_id: &str,
        from_ms: i64,
        to_ms: i64,
    ) -> AppResult<Vec<(i64, String, Option<String>)>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT market_time_ms, price, volume FROM quotes
             WHERE instrument_id = ?1 AND source_id = ?2
               AND market_time_ms BETWEEN ?3 AND ?4
             ORDER BY market_time_ms ASC",
        )?;
        let rows = stmt
            .query_map(params![instrument_id, source_id, from_ms, to_ms], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn reference_price(
        &self,
        instrument_id: &str,
        trade_date: &str,
    ) -> AppResult<Option<(String, String)>> {
        let conn = self.lock()?;
        let row = conn
            .query_row(
                "SELECT close_price, ref_type FROM reference_prices
                 WHERE instrument_id = ?1 AND trade_date = ?2",
                params![instrument_id, trade_date],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        Ok(row)
    }

    pub fn latest_reference(&self, instrument_id: &str) -> AppResult<Option<(String, String, String)>> {
        let conn = self.lock()?;
        let row = conn
            .query_row(
                "SELECT trade_date, close_price, ref_type FROM reference_prices
                 WHERE instrument_id = ?1 ORDER BY trade_date DESC LIMIT 1",
                params![instrument_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        Ok(row)
    }

    /// Record the last quote of a trade date as a local-observation reference.
    /// It is labelled `local_last_quote` so it can never be presented as an
    /// exchange close (spec §4.2).
    pub fn upsert_reference(
        &self,
        instrument_id: &str,
        trade_date: &str,
        price: &str,
        ref_type: &str,
        source_id: &str,
        market_time_ms: i64,
    ) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO reference_prices
               (instrument_id, trade_date, close_price, ref_type, source_id, market_time_ms, created_at_ms)
             VALUES (?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT(instrument_id, trade_date) DO UPDATE SET
               close_price = excluded.close_price, ref_type = excluded.ref_type,
               source_id = excluded.source_id, market_time_ms = excluded.market_time_ms",
            params![instrument_id, trade_date, price, ref_type, source_id, market_time_ms, now_ms()],
        )?;
        Ok(())
    }

    // ------------------------------------------------------------- watchlist

    pub fn watchlist(&self) -> AppResult<Vec<String>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT instrument_id FROM watchlist_items WHERE watchlist_id = 'default'
             ORDER BY sort_order, instrument_id",
        )?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn set_watchlist(&self, ids: &[String]) -> AppResult<()> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM watchlist_items WHERE watchlist_id = 'default'", [])?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO watchlist_items (watchlist_id, instrument_id, sort_order)
                 VALUES ('default', ?1, ?2)",
            )?;
            for (index, id) in ids.iter().enumerate() {
                stmt.execute(params![id, (index as i64 + 1) * 10])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    // ---------------------------------------------------------------- alerts

    pub fn alert_rules(&self, instrument_id: Option<&str>) -> AppResult<Vec<AlertRule>> {
        let conn = self.lock()?;
        let mut out = Vec::new();
        if let Some(id) = instrument_id {
            let mut stmt = conn.prepare(
                "SELECT rule_id, instrument_id, kind, threshold, enabled, armed, triggered_at_ms,
                        note, created_at_ms, updated_at_ms
                 FROM alert_rules WHERE instrument_id = ?1 ORDER BY created_at_ms DESC",
            )?;
            let rows = stmt.query_map(params![id], map_alert_rule)?.collect::<Result<Vec<_>, _>>()?;
            out.extend(rows);
        } else {
            let mut stmt = conn.prepare(
                "SELECT rule_id, instrument_id, kind, threshold, enabled, armed, triggered_at_ms,
                        note, created_at_ms, updated_at_ms
                 FROM alert_rules ORDER BY created_at_ms DESC",
            )?;
            let rows = stmt.query_map([], map_alert_rule)?.collect::<Result<Vec<_>, _>>()?;
            out.extend(rows);
        }
        Ok(out)
    }

    pub fn insert_alert_rule(&self, rule: &AlertRule) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO alert_rules
               (rule_id, instrument_id, kind, threshold, enabled, armed, triggered_at_ms, note,
                created_at_ms, updated_at_ms)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![
                rule.rule_id,
                rule.instrument_id,
                rule.kind,
                rule.threshold,
                rule.enabled as i64,
                rule.armed as i64,
                rule.triggered_at_ms,
                rule.note,
                rule.created_at_ms,
                rule.updated_at_ms
            ],
        )?;
        Ok(())
    }

    pub fn update_alert_state(&self, rule_id: &str, armed: bool, triggered_at_ms: Option<i64>) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE alert_rules SET armed = ?1, triggered_at_ms = ?2, updated_at_ms = ?3
             WHERE rule_id = ?4",
            params![armed as i64, triggered_at_ms, now_ms(), rule_id],
        )?;
        Ok(())
    }

    pub fn set_alert_enabled(&self, rule_id: &str, enabled: bool) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE alert_rules SET enabled = ?1, armed = 1, triggered_at_ms = NULL, updated_at_ms = ?2
             WHERE rule_id = ?3",
            params![enabled as i64, now_ms(), rule_id],
        )?;
        Ok(())
    }

    /// Edits a rule in place. Changing the condition re-arms it, because the old
    /// trigger no longer describes what the user is now asking for.
    pub fn update_alert_rule(
        &self,
        rule_id: &str,
        kind: &str,
        threshold: &str,
        note: Option<&str>,
    ) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE alert_rules
                SET kind = ?1, threshold = ?2, note = ?3, armed = 1, triggered_at_ms = NULL,
                    updated_at_ms = ?4
              WHERE rule_id = ?5",
            params![kind, threshold, note, now_ms(), rule_id],
        )?;
        Ok(())
    }

    pub fn delete_alert_rule(&self, rule_id: &str) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute("DELETE FROM alert_rules WHERE rule_id = ?1", params![rule_id])?;
        Ok(())
    }

    pub fn insert_alert_event(&self, event: &AlertEvent) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO alert_events
               (event_id, rule_id, instrument_id, kind, threshold, trigger_price, trigger_time_ms,
                rule_state, notified, notify_error, quote_time_ms, source_id, created_at_ms,
                acknowledged, notify_result)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
            params![
                event.event_id,
                event.rule_id,
                event.instrument_id,
                event.kind,
                event.threshold,
                event.trigger_price,
                event.trigger_time_ms,
                event.rule_state,
                event.notified as i64,
                event.notify_error,
                event.quote_time_ms,
                event.source_id,
                event.created_at_ms,
                event.acknowledged as i64,
                event.notify_result
            ],
        )?;
        Ok(())
    }

    /// Records the *request* outcome. `accepted` means the shell took the toast,
    /// never that the user saw it; `suppressed` means the OS or the app switch
    /// intentionally blocked it.
    pub fn mark_event_notified(
        &self,
        event_id: &str,
        result: &str,
        error: Option<&str>,
    ) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE alert_events
                SET notified = ?1, notify_error = ?2, notify_result = ?3,
                    notify_requested_at_ms = ?4
              WHERE event_id = ?5",
            params![
                (result == "accepted") as i64,
                error,
                result,
                now_ms(),
                event_id
            ],
        )?;
        Ok(())
    }

    /// Number of events the user has not acknowledged yet.
    pub fn unacknowledged_count(&self) -> AppResult<i64> {
        let conn = self.lock()?;
        Ok(conn.query_row(
            "SELECT COUNT(*) FROM alert_events WHERE acknowledged = 0",
            [],
            |row| row.get(0),
        )?)
    }

    /// Marks every unread event (or only `ids`) as acknowledged.
    pub fn acknowledge_events(&self, ids: Option<&[String]>) -> AppResult<usize> {
        let conn = self.lock()?;
        match ids {
            Some(list) if !list.is_empty() => {
                let mut changed = 0usize;
                for id in list {
                    changed += conn.execute(
                        "UPDATE alert_events SET acknowledged = 1 WHERE event_id = ?1",
                        params![id],
                    )?;
                }
                Ok(changed)
            }
            Some(_) => Ok(0),
            None => Ok(conn.execute(
                "UPDATE alert_events SET acknowledged = 1 WHERE acknowledged = 0",
                [],
            )?),
        }
    }

    pub fn alert_events(&self, instrument_id: Option<&str>, limit: i64) -> AppResult<Vec<AlertEvent>> {
        let conn = self.lock()?;
        let mut out = Vec::new();
        if let Some(id) = instrument_id {
            let mut stmt = conn.prepare(
                "SELECT event_id, rule_id, instrument_id, kind, threshold, trigger_price,
                        trigger_time_ms, rule_state, notified, notify_error, quote_time_ms,
                        source_id, created_at_ms, acknowledged, notify_result
                 FROM alert_events WHERE instrument_id = ?1
                 ORDER BY trigger_time_ms DESC LIMIT ?2",
            )?;
            out.extend(
                stmt.query_map(params![id, limit], map_alert_event)?
                    .collect::<Result<Vec<_>, _>>()?,
            );
        } else {
            let mut stmt = conn.prepare(
                "SELECT event_id, rule_id, instrument_id, kind, threshold, trigger_price,
                        trigger_time_ms, rule_state, notified, notify_error, quote_time_ms,
                        source_id, created_at_ms, acknowledged, notify_result
                 FROM alert_events ORDER BY trigger_time_ms DESC LIMIT ?1",
            )?;
            out.extend(
                stmt.query_map(params![limit], map_alert_event)?
                    .collect::<Result<Vec<_>, _>>()?,
            );
        }
        Ok(out)
    }

    // -------------------------------------------------------------- settings

    pub fn load_settings(&self) -> AppResult<AppSettings> {
        let conn = self.lock()?;
        let raw: Option<String> = conn
            .query_row("SELECT value FROM app_settings WHERE key = 'app'", [], |row| row.get(0))
            .optional()?;
        match raw {
            Some(text) => Ok(serde_json::from_str(&text).unwrap_or_default()),
            None => Ok(AppSettings::default()),
        }
    }

    pub fn save_settings(&self, settings: &AppSettings) -> AppResult<()> {
        let conn = self.lock()?;
        let text = serde_json::to_string(settings)?;
        conn.execute(
            "INSERT INTO app_settings (key, value, updated_at_ms) VALUES ('app', ?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = ?1, updated_at_ms = ?2",
            params![text, now_ms()],
        )?;
        Ok(())
    }

    // ------------------------------------------------------------- collector

    pub fn record_run(
        &self,
        source_id: &str,
        started_at_ms: i64,
        finished_at_ms: i64,
        instrument_count: i64,
        ok_count: i64,
        error_code: Option<&str>,
        message: Option<&str>,
    ) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO collector_runs
               (run_id, source_id, started_at_ms, finished_at_ms, instrument_count, ok_count, error_code, message)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                uuid::Uuid::new_v4().to_string(),
                source_id,
                started_at_ms,
                finished_at_ms,
                instrument_count,
                ok_count,
                error_code,
                message
            ],
        )?;
        Ok(())
    }

    // ---------------------------------------------------------------- backup

    pub fn insert_backup(&self, record: &BackupRecord) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO backup_history
               (backup_id, path, created_at_ms, size_bytes, schema_version, integrity_ok, manifest_path, note)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                record.backup_id,
                record.path,
                record.created_at_ms,
                record.size_bytes,
                record.schema_version,
                record.integrity_ok as i64,
                record.manifest_path,
                record.note
            ],
        )?;
        Ok(())
    }

    pub fn backups(&self, limit: i64) -> AppResult<Vec<BackupRecord>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT backup_id, path, created_at_ms, size_bytes, schema_version, integrity_ok,
                    manifest_path, note
             FROM backup_history ORDER BY created_at_ms DESC LIMIT ?1",
        )?;
        let rows = stmt
            .query_map(params![limit], |row| {
                Ok(BackupRecord {
                    backup_id: row.get(0)?,
                    path: row.get(1)?,
                    created_at_ms: row.get(2)?,
                    size_bytes: row.get(3)?,
                    schema_version: row.get(4)?,
                    integrity_ok: row.get::<_, i64>(5)? == 1,
                    manifest_path: row.get(6)?,
                    note: row.get(7)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn last_backup_ms(&self) -> AppResult<Option<i64>> {
        let conn = self.lock()?;
        Ok(conn
            .query_row("SELECT MAX(created_at_ms) FROM backup_history", [], |row| row.get(0))
            .optional()?
            .flatten())
    }

    pub fn delete_backup_record(&self, backup_id: &str) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute("DELETE FROM backup_history WHERE backup_id = ?1", params![backup_id])?;
        Ok(())
    }

    // ----------------------------------------------------------- maintenance

    pub fn counts(&self) -> AppResult<(i64, i64)> {
        let conn = self.lock()?;
        let quotes: i64 = conn.query_row("SELECT COUNT(*) FROM quotes", [], |row| row.get(0))?;
        let alerts: i64 =
            conn.query_row("SELECT COUNT(*) FROM alert_events", [], |row| row.get(0))?;
        Ok((quotes, alerts))
    }

    /// Apply per-instrument retention. `None` retention means "keep forever"
    /// (decision D-06), so nothing is deleted unless the user configured it.
    pub fn apply_retention(&self, default_days: Option<i64>) -> AppResult<usize> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT i.instrument_id, COALESCE(s.retention_days, ?1)
             FROM instruments i
             LEFT JOIN instrument_settings s ON s.instrument_id = i.instrument_id",
        )?;
        let rows = stmt
            .query_map(params![default_days], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<i64>>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut removed = 0usize;
        let now = now_ms();
        // Collector run rows are diagnostics, not history: keep 30 days.
        let run_cutoff = now - 30 * 86_400_000;
        let _ = conn.execute(
            "DELETE FROM collector_runs WHERE started_at_ms < ?1",
            params![run_cutoff],
        );
        for (instrument_id, days) in rows {
            if let Some(days) = days {
                if days > 0 {
                    let cutoff = now - days * 86_400_000;
                    removed += conn.execute(
                        "DELETE FROM quotes WHERE instrument_id = ?1 AND market_time_ms < ?2",
                        params![instrument_id, cutoff],
                    )?;
                }
            }
        }
        Ok(removed)
    }

    pub fn integrity_check(&self) -> AppResult<bool> {
        let conn = self.lock()?;
        let result: String = conn.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
        Ok(result == "ok")
    }

    pub fn file_size(&self) -> i64 {
        std::fs::metadata(&self.path)
            .map(|m| m.len() as i64)
            .unwrap_or(0)
    }

    /// Safe snapshot copy using SQLite's online backup API (spec §10.2).
    pub fn backup_to(&self, destination: &Path) -> AppResult<()> {
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if destination.exists() {
            std::fs::remove_file(destination)?;
        }
        let source = self.lock()?;
        source.backup(
            rusqlite::MAIN_DB,
            destination,
            None::<fn(rusqlite::backup::Progress)>,
        )?;
        Ok(())
    }

    fn lock(&self) -> AppResult<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| AppError::from("database lock poisoned"))
    }
}

#[derive(Debug, Clone)]
pub struct Collectable {
    pub instrument_id: String,
    pub source_id: String,
    pub source_symbol: String,
    pub currency: String,
    pub unit: String,
    pub quote_type: String,
    pub price_scale: i64,
    pub freshness_ttl_secs: i64,
    pub min_poll_interval_secs: i64,
}

#[derive(Debug, Clone)]
pub struct QuoteRow {
    pub instrument_id: String,
    pub source_id: String,
    pub market_time_ms: i64,
    pub fetched_at_ms: i64,
    pub price: String,
    pub currency: String,
    pub unit: String,
    pub bid: Option<String>,
    pub ask: Option<String>,
    pub volume: Option<String>,
    pub quote_type: String,
    pub data_status: String,
    pub declared_delay_secs: Option<i64>,
    /// Day open / high / low as published by the source snapshot, when it
    /// publishes them at all. `None` means "the source did not say", not "zero".
    pub open_price: Option<String>,
    pub high_price: Option<String>,
    pub low_price: Option<String>,
}

fn map_quote_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<QuoteRow> {
    Ok(QuoteRow {
        instrument_id: row.get(0)?,
        source_id: row.get(1)?,
        market_time_ms: row.get(2)?,
        fetched_at_ms: row.get(3)?,
        price: row.get(4)?,
        currency: row.get(5)?,
        unit: row.get(6)?,
        bid: row.get(7)?,
        ask: row.get(8)?,
        volume: row.get(9)?,
        quote_type: row.get(10)?,
        data_status: row.get(11)?,
        declared_delay_secs: row.get(12)?,
        open_price: row.get(13)?,
        high_price: row.get(14)?,
        low_price: row.get(15)?,
    })
}

fn map_alert_rule(row: &rusqlite::Row<'_>) -> rusqlite::Result<AlertRule> {
    Ok(AlertRule {
        rule_id: row.get(0)?,
        instrument_id: row.get(1)?,
        kind: row.get(2)?,
        threshold: row.get(3)?,
        enabled: row.get::<_, i64>(4)? == 1,
        armed: row.get::<_, i64>(5)? == 1,
        triggered_at_ms: row.get(6)?,
        note: row.get(7)?,
        created_at_ms: row.get(8)?,
        updated_at_ms: row.get(9)?,
    })
}

fn map_alert_event(row: &rusqlite::Row<'_>) -> rusqlite::Result<AlertEvent> {
    Ok(AlertEvent {
        event_id: row.get(0)?,
        rule_id: row.get(1)?,
        instrument_id: row.get(2)?,
        kind: row.get(3)?,
        threshold: row.get(4)?,
        trigger_price: row.get(5)?,
        trigger_time_ms: row.get(6)?,
        rule_state: row.get(7)?,
        notified: row.get::<_, i64>(8)? == 1,
        notify_error: row.get(9)?,
        quote_time_ms: row.get(10)?,
        source_id: row.get(11)?,
        created_at_ms: row.get(12)?,
        acknowledged: row.get::<_, i64>(13)? == 1,
        notify_result: row.get(14)?,
    })
}

/// Convert a stored price text to Decimal for arithmetic.
pub fn as_decimal(text: &str) -> Option<Decimal> {
    parse_decimal(text)
}

#[derive(Debug, Clone)]
pub struct ExportRow {
    pub instrument_id: String,
    pub symbol: String,
    pub display_name: String,
    pub category_id: String,
    pub price: String,
    pub currency: String,
    pub unit: String,
    pub quote_type: String,
    pub region: Option<String>,
    pub grade: Option<String>,
    pub source_id: String,
    pub market_time_ms: i64,
    pub fetched_at_ms: i64,
    pub data_status: String,
}

impl Database {
    /// Rows for CSV/XLSX export. `ids` empty means every instrument.
    pub fn export_rows(
        &self,
        ids: &[String],
        from_ms: i64,
        to_ms: i64,
    ) -> AppResult<Vec<ExportRow>> {
        let conn = self.lock()?;
        let mut sql = String::from(
            "SELECT q.instrument_id, i.symbol, i.display_name, i.category_id, q.price, q.currency,
                    q.unit, q.quote_type, i.region, i.grade, q.source_id, q.market_time_ms,
                    q.fetched_at_ms, q.data_status
             FROM quotes q JOIN instruments i ON i.instrument_id = q.instrument_id
             WHERE q.market_time_ms BETWEEN ?1 AND ?2",
        );
        if !ids.is_empty() {
            let placeholders = vec!["?"; ids.len()].join(",");
            sql.push_str(&format!(" AND q.instrument_id IN ({placeholders})"));
        }
        sql.push_str(" ORDER BY q.instrument_id, q.market_time_ms LIMIT 200000");

        let mut params: Vec<&dyn rusqlite::ToSql> = vec![&from_ms, &to_ms];
        for id in ids {
            params.push(id);
        }

        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map(params.as_slice(), |row| {
                Ok(ExportRow {
                    instrument_id: row.get(0)?,
                    symbol: row.get(1)?,
                    display_name: row.get(2)?,
                    category_id: row.get(3)?,
                    price: row.get(4)?,
                    currency: row.get(5)?,
                    unit: row.get(6)?,
                    quote_type: row.get(7)?,
                    region: row.get(8)?,
                    grade: row.get(9)?,
                    source_id: row.get(10)?,
                    market_time_ms: row.get(11)?,
                    fetched_at_ms: row.get(12)?,
                    data_status: row.get(13)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "btmm-ds04-{tag}-{}",
                uuid::Uuid::new_v4()
            ));
            std::fs::create_dir_all(&dir).unwrap();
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

    fn old_event(id: &str) -> AlertEvent {
        AlertEvent {
            event_id: id.into(),
            rule_id: "rule-1".into(),
            instrument_id: "xauusd".into(),
            kind: "price_above".into(),
            threshold: "2100".into(),
            trigger_price: "2150".into(),
            trigger_time_ms: 1_700_000_000_000,
            rule_state: "TRIGGERED".into(),
            notified: true,
            notify_error: None,
            notify_result: None,
            acknowledged: false,
            quote_time_ms: Some(1_700_000_000_000),
            source_id: Some("sina".into()),
            created_at_ms: 1_700_000_000_000,
        }
    }

    #[test]
    fn t23_upgrade_does_not_flood_history_with_unread_events() {
        let temp = TempDir::new("t23a");
        let path = temp.path().join("legacy.db");
        {
            let conn = Connection::open(&path).unwrap();
            for (_, sql) in migrations().iter().take(2) {
                conn.execute_batch(sql).unwrap();
            }
            // A row written by 1.2.0, before the acknowledged column existed.
            conn.execute(
                "INSERT INTO alert_events
                   (event_id, rule_id, instrument_id, kind, threshold, trigger_price,
                    trigger_time_ms, rule_state, notified, notify_error, quote_time_ms,
                    source_id, created_at_ms)
                 VALUES ('legacy-1','r','xauusd','price_above','2100','2150',1,'TRIGGERED',1,NULL,1,'sina',1)",
                [],
            )
            .unwrap();
        }

        let db = Database::open(&path).expect("0003 must apply to a 1.2.0 database");
        let events = db.alert_events(None, 10).unwrap();
        assert_eq!(events.len(), 1);
        assert!(
            events[0].acknowledged,
            "history must stay acknowledged after the upgrade"
        );
        assert_eq!(db.unacknowledged_count().unwrap(), 0);
    }

    #[test]
    fn t23_unread_survives_reopen_and_new_events_stay_unread() {
        let temp = TempDir::new("t23b");
        let path = temp.path().join("unread.db");
        let db = Database::open(&path).unwrap();
        db.insert_alert_event(&old_event("e1")).unwrap();
        assert_eq!(db.unacknowledged_count().unwrap(), 1);

        // Acknowledge, then a later event must still be unread.
        assert_eq!(db.acknowledge_events(None).unwrap(), 1);
        assert_eq!(db.unacknowledged_count().unwrap(), 0);

        db.insert_alert_event(&old_event("e2")).unwrap();
        assert_eq!(db.unacknowledged_count().unwrap(), 1);
        drop(db);

        // Reopen: unread state is stored, not in memory.
        let reopened = Database::open(&path).unwrap();
        assert_eq!(reopened.unacknowledged_count().unwrap(), 1);
        let events = reopened.alert_events(None, 10).unwrap();
        assert_eq!(events.len(), 2);
        assert!(events
            .iter()
            .any(|event| event.event_id == "e2" && !event.acknowledged));
    }

    #[test]
    fn t25_new_plastic_catalogue_entries_have_no_invented_source() {
        let temp = TempDir::new("t25");
        let db = Database::open(&temp.path().join("catalogue.db")).unwrap();
        let instruments = db.instruments().unwrap();
        for id in ["hdpe", "ldpe", "hips"] {
            assert!(
                instruments.iter().any(|item| item.instrument_id == id),
                "{id} missing from the catalogue"
            );
        }
        // Listing a product is not a licence to fabricate a quote for it.
        let collectable = db.collectable().unwrap();
        for id in ["hdpe", "ldpe", "hips"] {
            assert!(
                !collectable.iter().any(|item| item.instrument_id == id),
                "{id} has no verified source and must not be collected"
            );
        }
    }

    #[test]
    fn t22_notification_result_is_stored_consistently() {
        let temp = TempDir::new("t22");
        let db = Database::open(&temp.path().join("notify.db")).unwrap();
        db.insert_alert_event(&old_event("n1")).unwrap();

        db.mark_event_notified("n1", "suppressed", Some("系统安静时段"))
            .unwrap();
        let stored = db.alert_events(None, 10).unwrap();
        assert_eq!(stored[0].notify_result.as_deref(), Some("suppressed"));
        assert!(
            !stored[0].notified,
            "suppressed must not look like a delivered notification"
        );
        assert_eq!(stored[0].notify_error.as_deref(), Some("系统安静时段"));

        db.mark_event_notified("n1", "accepted", None).unwrap();
        let accepted = db.alert_events(None, 10).unwrap();
        assert_eq!(accepted[0].notify_result.as_deref(), Some("accepted"));
        assert!(accepted[0].notified);
    }
}

