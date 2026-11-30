-- BT Market Monitor V1.0 - initial SQLite schema draft
-- Prices are stored as decimal TEXT to avoid binary floating-point rounding.
-- Timestamps are UTC Unix milliseconds.
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS schema_migrations (
  version TEXT PRIMARY KEY,
  applied_at_ms INTEGER NOT NULL,
  description TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS categories (
  category_id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  sort_order INTEGER NOT NULL DEFAULT 0,
  enabled INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0,1)),
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS instruments (
  instrument_id TEXT PRIMARY KEY,
  category_id TEXT NOT NULL REFERENCES categories(category_id),
  symbol TEXT NOT NULL,
  display_name TEXT NOT NULL,
  market_code TEXT NOT NULL,
  quote_type TEXT NOT NULL CHECK (quote_type IN ('spot','futures_continuous','fx','exchange_spot','reference_rate')),
  quote_currency TEXT NOT NULL,
  quote_unit TEXT NOT NULL,
  price_scale INTEGER NOT NULL DEFAULT 2,
  region TEXT,
  grade TEXT,
  product_family TEXT,
  variant_key TEXT NOT NULL DEFAULT 'default',
  is_deleted INTEGER NOT NULL DEFAULT 0 CHECK (is_deleted IN (0,1)),
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  UNIQUE(category_id, symbol, variant_key)
);
CREATE INDEX IF NOT EXISTS idx_instruments_category ON instruments(category_id, is_deleted);

CREATE TABLE IF NOT EXISTS instrument_settings (
  instrument_id TEXT PRIMARY KEY REFERENCES instruments(instrument_id),
  collection_enabled INTEGER NOT NULL DEFAULT 1 CHECK (collection_enabled IN (0,1)),
  retention_days INTEGER CHECK (retention_days IS NULL OR retention_days > 0),
  collection_interval_override_secs INTEGER CHECK (collection_interval_override_secs IS NULL OR collection_interval_override_secs > 0),
  display_decimals INTEGER,
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS data_sources (
  source_id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  provider_name TEXT,
  source_type TEXT NOT NULL,
  access_mode TEXT NOT NULL DEFAULT 'free' CHECK (access_mode IN ('free','paid','unknown')),
  requires_api_key INTEGER NOT NULL DEFAULT 0 CHECK (requires_api_key IN (0,1)),
  official_docs_url TEXT,
  data_url TEXT,
  terms_url TEXT,
  attribution_text TEXT,
  license_status TEXT NOT NULL DEFAULT 'unverified',
  automation_allowed INTEGER NOT NULL DEFAULT 0 CHECK (automation_allowed IN (0,1)),
  min_poll_interval_secs INTEGER NOT NULL DEFAULT 10 CHECK (min_poll_interval_secs > 0),
  freshness_ttl_secs INTEGER,
  declared_delay_secs INTEGER,
  validation_state TEXT NOT NULL DEFAULT 'UNVERIFIED' CHECK (validation_state IN ('UNVERIFIED','ACTIVE','DEGRADED','DISABLED')),
  last_tested_at_ms INTEGER,
  last_success_at_ms INTEGER,
  last_error_code TEXT,
  notes TEXT,
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS instrument_source_bindings (
  binding_id TEXT PRIMARY KEY,
  instrument_id TEXT NOT NULL REFERENCES instruments(instrument_id),
  source_id TEXT NOT NULL REFERENCES data_sources(source_id),
  source_symbol TEXT NOT NULL,
  source_market TEXT,
  priority INTEGER NOT NULL DEFAULT 100,
  enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)),
  source_timezone TEXT,
  source_unit TEXT,
  source_currency TEXT,
  price_multiplier TEXT NOT NULL DEFAULT '1',
  supports_historical INTEGER NOT NULL DEFAULT 0 CHECK (supports_historical IN (0,1)),
  supports_previous_close INTEGER NOT NULL DEFAULT 0 CHECK (supports_previous_close IN (0,1)),
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  UNIQUE(instrument_id, source_id, source_symbol)
);
CREATE INDEX IF NOT EXISTS idx_bindings_instrument ON instrument_source_bindings(instrument_id, enabled, priority);
CREATE INDEX IF NOT EXISTS idx_bindings_source ON instrument_source_bindings(source_id, enabled, priority);

CREATE TABLE IF NOT EXISTS quotes (
  quote_id INTEGER PRIMARY KEY AUTOINCREMENT,
  instrument_id TEXT NOT NULL REFERENCES instruments(instrument_id),
  source_id TEXT NOT NULL REFERENCES data_sources(source_id),
  market_time_ms INTEGER NOT NULL,
  fetched_at_ms INTEGER NOT NULL,
  price TEXT NOT NULL,
  currency TEXT NOT NULL,
  unit TEXT NOT NULL,
  bid TEXT,
  ask TEXT,
  volume TEXT,
  quote_type TEXT NOT NULL,
  data_status TEXT NOT NULL CHECK (data_status IN ('REALTIME','DELAYED','UPDATED_UNVERIFIED','STALE','ERROR','MARKET_CLOSED','UNAVAILABLE')),
  declared_delay_secs INTEGER,
  raw_hash TEXT NOT NULL,
  raw_payload TEXT,
  created_at_ms INTEGER NOT NULL,
  UNIQUE(instrument_id, source_id, market_time_ms, price, raw_hash)
);
CREATE INDEX IF NOT EXISTS idx_quotes_instrument_time ON quotes(instrument_id, market_time_ms DESC);
CREATE INDEX IF NOT EXISTS idx_quotes_source_fetched ON quotes(source_id, fetched_at_ms DESC);

CREATE TABLE IF NOT EXISTS price_bars (
  instrument_id TEXT NOT NULL REFERENCES instruments(instrument_id),
  source_id TEXT NOT NULL REFERENCES data_sources(source_id),
  timeframe TEXT NOT NULL CHECK (timeframe IN ('1m','5m','15m','1h','1d','1w','1M','session')),
  start_time_ms INTEGER NOT NULL,
  end_time_ms INTEGER NOT NULL,
  open_price TEXT NOT NULL,
  high_price TEXT NOT NULL,
  low_price TEXT NOT NULL,
  close_price TEXT NOT NULL,
  volume TEXT,
  sample_count INTEGER NOT NULL DEFAULT 0,
  bar_origin TEXT NOT NULL CHECK (bar_origin IN ('SOURCE_NATIVE','LOCAL_AGGREGATED')),
  data_status TEXT NOT NULL,
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  PRIMARY KEY(instrument_id, source_id, timeframe, start_time_ms)
);
CREATE INDEX IF NOT EXISTS idx_bars_lookup ON price_bars(instrument_id, timeframe, start_time_ms DESC);

CREATE TABLE IF NOT EXISTS reference_prices (
  reference_id INTEGER PRIMARY KEY AUTOINCREMENT,
  instrument_id TEXT NOT NULL REFERENCES instruments(instrument_id),
  source_id TEXT NOT NULL REFERENCES data_sources(source_id),
  reference_type TEXT NOT NULL CHECK (reference_type IN ('PREVIOUS_TRADING_CLOSE','PREVIOUS_SETTLEMENT','OTHER')),
  reference_price TEXT NOT NULL,
  currency TEXT NOT NULL,
  unit TEXT NOT NULL,
  market_time_ms INTEGER NOT NULL,
  fetched_at_ms INTEGER NOT NULL,
  note TEXT,
  UNIQUE(instrument_id, source_id, reference_type, market_time_ms)
);
CREATE INDEX IF NOT EXISTS idx_reference_latest ON reference_prices(instrument_id, reference_type, market_time_ms DESC);

CREATE TABLE IF NOT EXISTS watchlists (
  watchlist_id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  is_default INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0,1)),
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS watchlist_items (
  watchlist_id TEXT NOT NULL REFERENCES watchlists(watchlist_id) ON DELETE CASCADE,
  instrument_id TEXT NOT NULL REFERENCES instruments(instrument_id),
  sort_order INTEGER NOT NULL DEFAULT 0,
  added_at_ms INTEGER NOT NULL,
  PRIMARY KEY(watchlist_id, instrument_id)
);
CREATE INDEX IF NOT EXISTS idx_watchlist_sort ON watchlist_items(watchlist_id, sort_order);

CREATE TABLE IF NOT EXISTS alert_rules (
  rule_id TEXT PRIMARY KEY,
  instrument_id TEXT NOT NULL REFERENCES instruments(instrument_id),
  rule_name TEXT,
  rule_type TEXT NOT NULL CHECK (rule_type IN ('PRICE_ABOVE','PRICE_BELOW','CHANGE_UP','CHANGE_DOWN','PCT_UP','PCT_DOWN')),
  threshold_value TEXT NOT NULL,
  baseline_type TEXT NOT NULL DEFAULT 'PREVIOUS_TRADING_CLOSE',
  enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)),
  armed INTEGER NOT NULL DEFAULT 1 CHECK (armed IN (0,1)),
  last_triggered_at_ms INTEGER,
  last_evaluated_quote_id INTEGER,
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_alert_rules_active ON alert_rules(instrument_id, enabled, armed);

CREATE TABLE IF NOT EXISTS alert_events (
  event_id TEXT PRIMARY KEY,
  rule_id TEXT NOT NULL REFERENCES alert_rules(rule_id),
  instrument_id TEXT NOT NULL REFERENCES instruments(instrument_id),
  quote_id INTEGER REFERENCES quotes(quote_id),
  triggered_price TEXT NOT NULL,
  threshold_value TEXT NOT NULL,
  message TEXT NOT NULL,
  market_time_ms INTEGER NOT NULL,
  triggered_at_ms INTEGER NOT NULL,
  notification_status TEXT NOT NULL DEFAULT 'PENDING',
  notification_error TEXT
);
CREATE INDEX IF NOT EXISTS idx_alert_events_time ON alert_events(triggered_at_ms DESC);

CREATE TABLE IF NOT EXISTS collector_runs (
  run_id TEXT PRIMARY KEY,
  source_id TEXT REFERENCES data_sources(source_id),
  instrument_id TEXT REFERENCES instruments(instrument_id),
  started_at_ms INTEGER NOT NULL,
  completed_at_ms INTEGER,
  outcome TEXT NOT NULL,
  http_status INTEGER,
  quote_count INTEGER NOT NULL DEFAULT 0,
  error_code TEXT,
  error_message TEXT
);
CREATE INDEX IF NOT EXISTS idx_collector_runs_time ON collector_runs(started_at_ms DESC);

CREATE TABLE IF NOT EXISTS backup_history (
  backup_id TEXT PRIMARY KEY,
  file_path TEXT NOT NULL,
  file_size_bytes INTEGER,
  schema_version TEXT,
  app_version TEXT,
  checksum_sha256 TEXT,
  created_at_ms INTEGER NOT NULL,
  backup_type TEXT NOT NULL CHECK (backup_type IN ('AUTOMATIC','MANUAL')),
  integrity_status TEXT NOT NULL DEFAULT 'PENDING',
  error_message TEXT
);
CREATE INDEX IF NOT EXISTS idx_backup_history_time ON backup_history(created_at_ms DESC);

CREATE TABLE IF NOT EXISTS app_settings (
  setting_key TEXT PRIMARY KEY,
  setting_value TEXT NOT NULL,
  updated_at_ms INTEGER NOT NULL
);

INSERT OR IGNORE INTO categories(category_id, name, sort_order, enabled, created_at_ms, updated_at_ms) VALUES
 ('precious_metals','贵金属',10,0,CAST(strftime('%s','now') AS INTEGER) * 1000,CAST(strftime('%s','now') AS INTEGER) * 1000),
 ('china_gold','国内黄金',20,0,CAST(strftime('%s','now') AS INTEGER) * 1000,CAST(strftime('%s','now') AS INTEGER) * 1000),
 ('industrial_metals','工业金属',30,0,CAST(strftime('%s','now') AS INTEGER) * 1000,CAST(strftime('%s','now') AS INTEGER) * 1000),
 ('energy','能源',40,0,CAST(strftime('%s','now') AS INTEGER) * 1000,CAST(strftime('%s','now') AS INTEGER) * 1000),
 ('fx','外汇',50,0,CAST(strftime('%s','now') AS INTEGER) * 1000,CAST(strftime('%s','now') AS INTEGER) * 1000),
 ('plastic_resins','塑料原材料',60,0,CAST(strftime('%s','now') AS INTEGER) * 1000,CAST(strftime('%s','now') AS INTEGER) * 1000);

INSERT OR IGNORE INTO watchlists(watchlist_id, name, is_default, created_at_ms, updated_at_ms)
VALUES ('default','我的自选',1,CAST(strftime('%s','now') AS INTEGER) * 1000,CAST(strftime('%s','now') AS INTEGER) * 1000);

INSERT OR IGNORE INTO schema_migrations(version, applied_at_ms, description)
VALUES ('0001', CAST(strftime('%s','now') AS INTEGER) * 1000, 'Initial BT Market Monitor V1.0 schema');
