-- BT Market Monitor V1.0 - initial schema (revision 0001)
--
-- Prices are decimal TEXT; timestamps are UTC Unix milliseconds.
-- Quotes dedupe on (instrument_id, source_id, market_time_ms): a later response
-- for the same market timestamp updates the row instead of duplicating it.
--
-- ADR-0001 revisions applied here:
--  * instrument sort/pin columns (not the same concept as window pinning)
--  * alert_events intentionally has NO foreign key to alert_rules: deleting a
--    rule must not delete its history (spec §7.1 soft-delete principle)
--  * price_bars carries bar_origin so source-native and locally aggregated bars
--    can never be confused
--  * reference_prices carries ref_type (close / settlement / local last quote)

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
  is_pinned INTEGER NOT NULL DEFAULT 0 CHECK (is_pinned IN (0,1)),
  sort_order INTEGER NOT NULL DEFAULT 0,
  is_deleted INTEGER NOT NULL DEFAULT 0 CHECK (is_deleted IN (0,1)),
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  UNIQUE(category_id, symbol)
);
CREATE INDEX IF NOT EXISTS idx_instruments_category ON instruments(category_id, is_deleted);

CREATE TABLE IF NOT EXISTS instrument_settings (
  instrument_id TEXT PRIMARY KEY REFERENCES instruments(instrument_id),
  collection_enabled INTEGER NOT NULL DEFAULT 1 CHECK (collection_enabled IN (0,1)),
  retention_days INTEGER CHECK (retention_days IS NULL OR retention_days > 0),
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
  validation_state TEXT NOT NULL DEFAULT 'UNVERIFIED'
    CHECK (validation_state IN ('UNVERIFIED','ACTIVE','DEGRADED','DISABLED')),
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
  data_status TEXT NOT NULL CHECK (data_status IN
    ('REALTIME','DELAYED','UPDATED_UNVERIFIED','STALE','ERROR','MARKET_CLOSED','UNAVAILABLE')),
  declared_delay_secs INTEGER,
  raw_hash TEXT NOT NULL,
  raw_payload TEXT,
  created_at_ms INTEGER NOT NULL,
  UNIQUE(instrument_id, source_id, market_time_ms)
);
CREATE INDEX IF NOT EXISTS idx_quotes_instrument_time ON quotes(instrument_id, market_time_ms DESC);
CREATE INDEX IF NOT EXISTS idx_quotes_source_fetched ON quotes(source_id, fetched_at_ms DESC);

CREATE TABLE IF NOT EXISTS price_bars (
  bar_id INTEGER PRIMARY KEY AUTOINCREMENT,
  instrument_id TEXT NOT NULL REFERENCES instruments(instrument_id),
  source_id TEXT,
  timeframe TEXT NOT NULL,
  bar_time_ms INTEGER NOT NULL,
  open TEXT NOT NULL,
  high TEXT NOT NULL,
  low TEXT NOT NULL,
  close TEXT NOT NULL,
  volume TEXT,
  bar_origin TEXT NOT NULL CHECK (bar_origin IN ('native','local')),
  created_at_ms INTEGER NOT NULL,
  UNIQUE(instrument_id, timeframe, bar_time_ms, bar_origin)
);
CREATE INDEX IF NOT EXISTS idx_bars_instrument_tf ON price_bars(instrument_id, timeframe, bar_time_ms DESC);

CREATE TABLE IF NOT EXISTS reference_prices (
  instrument_id TEXT NOT NULL REFERENCES instruments(instrument_id),
  trade_date TEXT NOT NULL,
  close_price TEXT NOT NULL,
  ref_type TEXT NOT NULL CHECK (ref_type IN ('close','settlement','local_last_quote')),
  source_id TEXT,
  market_time_ms INTEGER,
  created_at_ms INTEGER NOT NULL,
  PRIMARY KEY(instrument_id, trade_date)
);

CREATE TABLE IF NOT EXISTS watchlists (
  watchlist_id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  created_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS watchlist_items (
  watchlist_id TEXT NOT NULL REFERENCES watchlists(watchlist_id) ON DELETE CASCADE,
  instrument_id TEXT NOT NULL REFERENCES instruments(instrument_id),
  sort_order INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY(watchlist_id, instrument_id)
);

CREATE TABLE IF NOT EXISTS alert_rules (
  rule_id TEXT PRIMARY KEY,
  instrument_id TEXT NOT NULL REFERENCES instruments(instrument_id),
  kind TEXT NOT NULL CHECK (kind IN
    ('price_above','price_below','change_amount_up','change_amount_down','change_pct_up','change_pct_down')),
  threshold TEXT NOT NULL,
  enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)),
  armed INTEGER NOT NULL DEFAULT 1 CHECK (armed IN (0,1)),
  triggered_at_ms INTEGER,
  note TEXT,
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_rules_instrument ON alert_rules(instrument_id, enabled);

CREATE TABLE IF NOT EXISTS alert_events (
  event_id TEXT PRIMARY KEY,
  rule_id TEXT NOT NULL,
  instrument_id TEXT NOT NULL,
  kind TEXT NOT NULL,
  threshold TEXT NOT NULL,
  trigger_price TEXT NOT NULL,
  trigger_time_ms INTEGER NOT NULL,
  rule_state TEXT NOT NULL,
  notified INTEGER NOT NULL DEFAULT 0 CHECK (notified IN (0,1)),
  notify_error TEXT,
  quote_time_ms INTEGER,
  source_id TEXT,
  created_at_ms INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_events_time ON alert_events(trigger_time_ms DESC);
CREATE INDEX IF NOT EXISTS idx_events_rule ON alert_events(rule_id, trigger_time_ms DESC);

CREATE TABLE IF NOT EXISTS collector_runs (
  run_id TEXT PRIMARY KEY,
  source_id TEXT NOT NULL,
  started_at_ms INTEGER NOT NULL,
  finished_at_ms INTEGER,
  instrument_count INTEGER NOT NULL DEFAULT 0,
  ok_count INTEGER NOT NULL DEFAULT 0,
  error_code TEXT,
  message TEXT
);
CREATE INDEX IF NOT EXISTS idx_runs_source ON collector_runs(source_id, started_at_ms DESC);

CREATE TABLE IF NOT EXISTS backup_history (
  backup_id TEXT PRIMARY KEY,
  path TEXT NOT NULL,
  created_at_ms INTEGER NOT NULL,
  size_bytes INTEGER NOT NULL,
  schema_version TEXT,
  integrity_ok INTEGER NOT NULL DEFAULT 0 CHECK (integrity_ok IN (0,1)),
  manifest_path TEXT,
  note TEXT
);

CREATE TABLE IF NOT EXISTS app_settings (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL,
  updated_at_ms INTEGER NOT NULL
);

-- ---------------------------------------------------------------------------
-- Seed: the six target categories of spec §2.3. They start disabled and the
-- first-run screen lets the user pick which ones to monitor (spec §2.8).
-- ---------------------------------------------------------------------------
INSERT OR IGNORE INTO categories VALUES ('precious_metals','贵金属',1,0,0,0);
INSERT OR IGNORE INTO categories VALUES ('china_gold','国内黄金',2,0,0,0);
INSERT OR IGNORE INTO categories VALUES ('industrial_metals','工业金属',3,0,0,0);
INSERT OR IGNORE INTO categories VALUES ('energy','能源',4,0,0,0);
INSERT OR IGNORE INTO categories VALUES ('fx','外汇',5,0,0,0);
INSERT OR IGNORE INTO categories VALUES ('plastic_resins','塑料原材料',6,0,0,0);

-- Instruments. Those without a compliant free source stay in the catalogue with
-- availability UNAVAILABLE; §20.3 forbids removing them or faking numbers.
INSERT OR IGNORE INTO instruments
  (instrument_id,category_id,symbol,display_name,market_code,quote_type,quote_currency,quote_unit,price_scale,region,grade,product_family,is_pinned,sort_order,is_deleted,created_at_ms,updated_at_ms)
VALUES
  ('xauusd','precious_metals','XAU/USD','现货黄金 XAU/USD','XAU','spot','USD','金衡盎司',2,NULL,NULL,NULL,1,10,0,0,0),
  ('xagusd','precious_metals','XAG/USD','现货白银 XAG/USD','XAG','spot','USD','金衡盎司',3,NULL,NULL,NULL,0,20,0,0,0),
  ('au9999','china_gold','Au99.99','上金所 Au99.99','SGE','exchange_spot','CNY','克',2,NULL,NULL,NULL,1,30,0,0,0),
  ('autd','china_gold','Au(T+D)','上金所 Au(T+D)','SGE','exchange_spot','CNY','克',2,NULL,NULL,NULL,0,40,0,0,0),
  ('cu_spot_east','industrial_metals','CU-SPOT-E','铜 华东现货','CN-SPOT','spot','CNY','吨',0,'华东',NULL,'铜',0,50,0,0,0),
  ('cu_national_avg','industrial_metals','CU-AVG','铜 全国均价','CN-SPOT','spot','CNY','吨',0,'全国',NULL,'铜',0,51,0,0,0),
  ('cu0','industrial_metals','CU0','沪铜主力（期货口径）','SHFE','futures_continuous','CNY','吨',0,NULL,NULL,'铜',1,52,0,0,0),
  ('al_spot_east','industrial_metals','AL-SPOT-E','铝 华东现货','CN-SPOT','spot','CNY','吨',0,'华东',NULL,'铝',0,60,0,0,0),
  ('al_national_avg','industrial_metals','AL-AVG','铝 全国均价','CN-SPOT','spot','CNY','吨',0,'全国',NULL,'铝',0,61,0,0,0),
  ('al0','industrial_metals','AL0','沪铝主力（期货口径）','SHFE','futures_continuous','CNY','吨',0,NULL,NULL,'铝',0,62,0,0,0),
  ('zn_spot_east','industrial_metals','ZN-SPOT-E','锌 华东现货','CN-SPOT','spot','CNY','吨',0,'华东',NULL,'锌',0,70,0,0,0),
  ('zn_national_avg','industrial_metals','ZN-AVG','锌 全国均价','CN-SPOT','spot','CNY','吨',0,'全国',NULL,'锌',0,71,0,0,0),
  ('zn0','industrial_metals','ZN0','沪锌主力（期货口径）','SHFE','futures_continuous','CNY','吨',0,NULL,NULL,'锌',0,72,0,0,0),
  ('wti','energy','CL','WTI 近月（期货口径）','NYMEX','futures_continuous','USD','桶',2,NULL,NULL,'原油',1,80,0,0,0),
  ('brent','energy','OIL','Brent 近月（期货口径）','ICE','futures_continuous','USD','桶',2,NULL,NULL,'原油',0,90,0,0,0),
  ('usdcny','fx','USD/CNY','美元/人民币 在岸','CNY','fx','CNY','1美元',4,NULL,NULL,NULL,1,100,0,0,0),
  ('usdcnh','fx','USD/CNH','美元/人民币 离岸','CNH','fx','CNY','1美元',4,NULL,NULL,NULL,1,110,0,0,0),
  ('pvc','plastic_resins','V0','PVC 主力（期货口径）','DCE','futures_continuous','CNY','吨',0,NULL,'SG-5 待核','PVC',0,120,0,0,0),
  ('pp','plastic_resins','PP0','PP 主力（期货口径）','DCE','futures_continuous','CNY','吨',0,NULL,NULL,'PP',0,130,0,0,0),
  ('pe','plastic_resins','L0','LLDPE 主力（期货口径）','DCE','futures_continuous','CNY','吨',0,NULL,NULL,'PE',0,140,0,0,0),
  ('abs','plastic_resins','ABS','ABS 通用注塑（待接入）','CN-SPOT','spot','CNY','吨',0,NULL,'通用注塑','ABS',0,150,0,0,0),
  ('ps','plastic_resins','PS','PS 通用（待接入）','CN-SPOT','spot','CNY','吨',0,NULL,'GPPS','PS',0,160,0,0,0),
  ('pet','plastic_resins','PET','PET（待接入）','CN-SPOT','spot','CNY','吨',0,NULL,NULL,'PET',0,170,0,0,0),
  ('pc','plastic_resins','PC','PC 通用注塑（待接入）','CN-SPOT','spot','CNY','吨',0,NULL,'通用注塑','PC',0,180,0,0,0);

INSERT OR IGNORE INTO instrument_settings
  (instrument_id,collection_enabled,retention_days,display_decimals,created_at_ms,updated_at_ms)
SELECT instrument_id,1,NULL,NULL,0,0 FROM instruments;

-- Sources. license_status=unverified and automation_allowed=0 are deliberate:
-- the provider terms were not obtainable. The app therefore treats them as
-- user-approved personal-reference sources (see docs/DATA_SOURCES.md).
INSERT OR IGNORE INTO data_sources
  (source_id,name,provider_name,source_type,access_mode,requires_api_key,official_docs_url,data_url,terms_url,attribution_text,license_status,automation_allowed,min_poll_interval_secs,freshness_ttl_secs,declared_delay_secs,validation_state,last_tested_at_ms,last_success_at_ms,last_error_code,notes,created_at_ms,updated_at_ms)
VALUES
  ('sina','新浪财经行情接口','新浪财经','public_webpage','free',0,NULL,'https://hq.sinajs.cn/list=','https://www.sina.com.cn/','数据来源：新浪财经', 'unverified',0,5,90,NULL,'DEGRADED',NULL,NULL,NULL,'公开网页行情接口；条款未取得可核验文本，按个人参考用途使用，可一键关闭。',0,0),
  ('goldapi','gold-api.com','gold-api.com','public_api','free',0,NULL,'https://api.gold-api.com/price/','https://gold-api.com/','数据来源：gold-api.com','unverified',0,60,600,60,'DEGRADED',NULL,NULL,NULL,'免费无 Key，更新频率低，仅作贵金属备用源。',0,0),
  ('tencent','腾讯行情接口','腾讯','public_webpage','free',0,NULL,'https://qt.gtimg.cn/q=','https://www.qq.com/','数据来源：腾讯行情','unverified',0,10,90,NULL,'DEGRADED',NULL,NULL,NULL,'备用来源；字段口径待与新浪交叉核对。',0,0);

-- Bindings that reach a real, probed endpoint. Everything else stays without a
-- binding and therefore renders as UNAVAILABLE.
INSERT OR IGNORE INTO instrument_source_bindings
  (binding_id,instrument_id,source_id,source_symbol,source_market,priority,enabled,source_timezone,source_unit,source_currency,price_multiplier,supports_historical,supports_previous_close,created_at_ms,updated_at_ms)
VALUES
  ('b_xauusd_sina','xauusd','sina','hf_XAU','GLOBAL',10,1,'Asia/Shanghai','USD/oz','USD','1',0,0,0,0),
  ('b_xagusd_sina','xagusd','sina','hf_XAG','GLOBAL',10,1,'Asia/Shanghai','USD/oz','USD','1',0,0,0,0),
  ('b_au9999_sina','au9999','sina','gds_AU9999','SGE',10,1,'Asia/Shanghai','CNY/g','CNY','1',0,0,0,0),
  ('b_autd_sina','autd','sina','gds_AUTD','SGE',10,1,'Asia/Shanghai','CNY/g','CNY','1',0,0,0,0),
  ('b_cu0_sina','cu0','sina','nf_CU0','SHFE',10,1,'Asia/Shanghai','CNY/t','CNY','1',0,0,0,0),
  ('b_al0_sina','al0','sina','nf_AL0','SHFE',10,1,'Asia/Shanghai','CNY/t','CNY','1',0,0,0,0),
  ('b_zn0_sina','zn0','sina','nf_ZN0','SHFE',10,1,'Asia/Shanghai','CNY/t','CNY','1',0,0,0,0),
  ('b_wti_sina','wti','sina','hf_CL','NYMEX',10,1,'Asia/Shanghai','USD/bbl','USD','1',0,0,0,0),
  ('b_brent_sina','brent','sina','hf_OIL','ICE',10,1,'Asia/Shanghai','USD/bbl','USD','1',0,0,0,0),
  ('b_usdcny_sina','usdcny','sina','fx_susdcny','CNY',10,1,'Asia/Shanghai','CNY','CNY','1',0,0,0,0),
  ('b_usdcnh_sina','usdcnh','sina','fx_susdcnh','CNH',10,1,'Asia/Shanghai','CNY','CNY','1',0,0,0,0),
  ('b_pvc_sina','pvc','sina','nf_V0','DCE',10,1,'Asia/Shanghai','CNY/t','CNY','1',0,0,0,0),
  ('b_pp_sina','pp','sina','nf_PP0','DCE',10,1,'Asia/Shanghai','CNY/t','CNY','1',0,0,0,0),
  ('b_pe_sina','pe','sina','nf_L0','DCE',10,1,'Asia/Shanghai','CNY/t','CNY','1',0,0,0,0);

INSERT OR IGNORE INTO watchlists VALUES ('default','默认自选',0);
INSERT OR IGNORE INTO watchlist_items VALUES
  ('default','xauusd',10),('default','xagusd',20),('default','au9999',30),('default','autd',40),
  ('default','cu0',50),('default','al0',60),('default','zn0',70),('default','wti',80),
  ('default','brent',90),('default','usdcny',100),('default','usdcnh',110),
  ('default','pvc',120),('default','pp',130),('default','pe',140);

INSERT OR IGNORE INTO schema_migrations VALUES ('0001','0','initial schema + seed');
