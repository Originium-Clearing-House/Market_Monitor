//! Market data sources: the adapter trait plus the Sina implementation.
//!
//! Spec §3.1: URLs, parsing and rate limits live in an adapter, never in the UI
//! or in one giant function. The registry (data_sources table) owns the
//! metadata; this module owns the wire format.
//!
//! Layout notes (verified against live responses on 2026-11-30, see
//! docs/DATA_SOURCES.md):
//!
//! ```text
//! hf_XAU    price,bid?,bid,ask,high,low,time,prev_close,open,...
//! gds_AU9999 price,0,bid,ask,high,low,time,prev_close,open,volume,...
//! nf_CU0    name,HHMMSS,open,high,low,prev_close?,bid,ask,price,settle?,prev_settle,...
//! fx_susdcny HH:MM:SS,bid,ask,prev_close,diff?,open,high,low,price,name,change_pct,change,...
//! ```
//!
//! The `nf_` last field 10 is the previous *settlement*, not a close, so the
//! reference type is recorded as `settlement` and shown as such (spec §4.2).

use async_trait::async_trait;
use chrono::{Local, NaiveDate, NaiveDateTime, TimeZone};
use rust_decimal::Decimal;

use crate::util::{parse_decimal, sha_like};

/// Refuse a body that cannot be a quote batch; prevents a hostile or broken
/// endpoint from making the GBK decoder allocate without bound.
const MAX_RESPONSE_BYTES: usize = 1_048_576;

#[derive(Debug, Clone)]
pub struct NormalizedQuote {
    pub instrument_id: String,
    pub source_id: String,
    pub market_time_ms: i64,
    pub fetched_at_ms: i64,
    pub price_text: String,
    pub currency: String,
    pub unit: String,
    pub bid_text: Option<String>,
    pub ask_text: Option<String>,
    pub volume_text: Option<String>,
    /// Day open / high / low straight from the snapshot; never derived.
    pub open_text: Option<String>,
    pub high_text: Option<String>,
    pub low_text: Option<String>,
    pub quote_type: String,
    pub data_status: String,
    pub declared_delay_secs: Option<i64>,
    pub raw_hash: String,
    pub raw_payload: Option<String>,
    pub prev_close_text: Option<String>,
    pub prev_close_type: Option<String>,
    pub source_name: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SourceRequest {
    pub instrument_id: String,
    pub source_symbol: String,
    pub currency: String,
    pub unit: String,
    pub quote_type: String,
}

#[derive(Debug, Clone, Default)]
pub struct RawQuote {
    pub source_symbol: String,
    pub market_time_ms: Option<i64>,
    pub price: Option<Decimal>,
    pub bid: Option<Decimal>,
    pub ask: Option<Decimal>,
    pub open: Option<Decimal>,
    pub high: Option<Decimal>,
    pub low: Option<Decimal>,
    pub prev_close: Option<Decimal>,
    pub prev_close_type: Option<String>,
    pub volume: Option<Decimal>,
    pub raw: String,
}

#[derive(Debug, thiserror::Error)]
pub enum AdapterError {
    #[error("http {status}: {detail}")]
    Http { status: u16, detail: String },
    #[error("transport: {0}")]
    Transport(String),
    #[error("parse failed: {0}")]
    Parse(String),
    #[error("source returned no quotes")]
    Empty,
}

impl AdapterError {
    pub fn code(&self) -> &'static str {
        match self {
            AdapterError::Http { .. } => "SOURCE_HTTP_ERROR",
            AdapterError::Transport(_) => "SOURCE_UNAVAILABLE",
            AdapterError::Parse(_) => "SOURCE_PARSE_FAILED",
            AdapterError::Empty => "SOURCE_EMPTY",
        }
    }
}

#[async_trait]
pub trait MarketDataAdapter: Send + Sync {
    fn source_id(&self) -> &'static str;
    fn min_poll_interval_secs(&self) -> u64;
    fn freshness_ttl_secs(&self) -> i64;

    async fn fetch_quotes(
        &self,
        client: &reqwest::Client,
        requests: &[SourceRequest],
    ) -> Result<Vec<RawQuote>, AdapterError>;
}

// ---------------------------------------------------------------------------
// Sina
// ---------------------------------------------------------------------------

pub struct SinaAdapter {
    client_referer: &'static str,
}

impl Default for SinaAdapter {
    fn default() -> Self {
        Self {
            client_referer: "https://finance.sina.com.cn",
        }
    }
}

impl SinaAdapter {
    fn endpoint(symbols: &[&str]) -> String {
        format!("https://hq.sinajs.cn/list={}", symbols.join(","))
    }

    fn parse_line(symbol: &str, body: &str) -> Option<RawQuote> {
        let fields: Vec<&str> = body.split(',').collect();
        // Each family has its own required length. A single `len() >= 10` let
        // `nf_`/`fx_` reach `fields[14]`/`fields[17]` on short rows, which
        // aborted the release build (panic = "abort").
        let min_fields = if symbol.starts_with("hf_") {
            13
        } else if symbol.starts_with("gds_") {
            13
        } else if symbol.starts_with("nf_") {
            18
        } else if symbol.starts_with("fx_") {
            18
        } else {
            return None;
        };
        if fields.len() < min_fields {
            return None;
        }
        let mut quote = RawQuote {
            source_symbol: symbol.to_string(),
            raw: body.to_string(),
            ..Default::default()
        };

        if let Some(rest) = symbol.strip_prefix("hf_") {
            // hf_: 0 price, 2 bid, 3 ask, 4 high, 5 low, 6 time, 7 prev_close,
            //      8 open, 12 date
            quote.price = parse_decimal(fields[0]);
            quote.bid = parse_decimal(fields[2]).filter(|d| *d > Decimal::ZERO);
            quote.ask = parse_decimal(fields[3]).filter(|d| *d > Decimal::ZERO);
            quote.high = parse_decimal(fields[4]);
            quote.low = parse_decimal(fields[5]);
            quote.prev_close = parse_decimal(fields[7]);
            quote.prev_close_type = Some("close".into());
            quote.open = parse_decimal(fields[8]).filter(|d| *d > Decimal::ZERO);
            quote.market_time_ms = compose_time(
                fields.get(12).copied(),
                Some(fields[6]),
            );
            let _ = rest;
        } else if symbol.starts_with("gds_") {
            // gds_: 0 price, 2 bid, 3 ask, 4 high, 5 low, 6 time, 7 prev_close,
            //       8 open, 9 volume, 12 date
            quote.price = parse_decimal(fields[0]);
            quote.bid = parse_decimal(fields[2]).filter(|d| *d > Decimal::ZERO);
            quote.ask = parse_decimal(fields[3]).filter(|d| *d > Decimal::ZERO);
            quote.high = parse_decimal(fields[4]);
            quote.low = parse_decimal(fields[5]);
            quote.prev_close = parse_decimal(fields[7]);
            quote.prev_close_type = Some("close".into());
            quote.volume = parse_decimal(fields[9]);
            quote.open = parse_decimal(fields[8]).filter(|d| *d > Decimal::ZERO);
            quote.market_time_ms = compose_time(fields.get(12).copied(), Some(fields[6]));
        } else if symbol.starts_with("nf_") {
            // nf_: 0 name, 1 HHMMSS, 2 open, 3 high, 4 low, 5 prev_close(?),
            //      6 bid, 7 ask, 8 price, 10 prev_settle, 14 volume, 17 date
            quote.price = parse_decimal(fields[8]);
            quote.bid = parse_decimal(fields[6]).filter(|d| *d > Decimal::ZERO);
            quote.ask = parse_decimal(fields[7]).filter(|d| *d > Decimal::ZERO);
            quote.open = parse_decimal(fields[2]).filter(|d| *d > Decimal::ZERO);
            quote.high = parse_decimal(fields[3]);
            quote.low = parse_decimal(fields[4]);
            quote.prev_close = parse_decimal(fields[10]);
            quote.prev_close_type = Some("settlement".into());
            quote.volume = parse_decimal(fields[14]);
            quote.market_time_ms = compose_nf_time(fields.get(17).copied(), fields[1]);
        } else if symbol.starts_with("fx_") {
            // fx_: 0 HH:MM:SS, 1 bid, 2 ask, 3 prev_close, 5 open, 6 high,
            //      7 low, 8 price, 9 name, 10 change_pct, 17 date
            quote.price = parse_decimal(fields[8]);
            quote.bid = parse_decimal(fields[1]);
            quote.ask = parse_decimal(fields[2]);
            quote.prev_close = parse_decimal(fields[3]);
            quote.prev_close_type = Some("close".into());
            quote.open = parse_decimal(fields[5]).filter(|d| *d > Decimal::ZERO);
            quote.high = parse_decimal(fields[6]);
            quote.low = parse_decimal(fields[7]);
            quote.market_time_ms = compose_time(fields.get(17).copied(), Some(fields[0]));
        } else {
            return None;
        }

        if quote.price.is_none() || quote.price == Some(Decimal::ZERO) {
            return None;
        }
        Some(quote)
    }
}

#[async_trait]
impl MarketDataAdapter for SinaAdapter {
    fn source_id(&self) -> &'static str {
        "sina"
    }
    fn min_poll_interval_secs(&self) -> u64 {
        5
    }
    fn freshness_ttl_secs(&self) -> i64 {
        90
    }

    async fn fetch_quotes(
        &self,
        client: &reqwest::Client,
        requests: &[SourceRequest],
    ) -> Result<Vec<RawQuote>, AdapterError> {
        if requests.is_empty() {
            return Ok(Vec::new());
        }
        let symbols: Vec<&str> = requests.iter().map(|r| r.source_symbol.as_str()).collect();
        let url = Self::endpoint(&symbols);
        let response = client
            .get(&url)
            .header("Referer", self.client_referer)
            .header("Accept", "*/*")
            .send()
            .await
            .map_err(|e| AdapterError::Transport(e.to_string()))?;

        let status = response.status();
        if !status.is_success() {
            return Err(AdapterError::Http {
                status: status.as_u16(),
                detail: format!("GET {url}"),
            });
        }
        if response
            .content_length()
            .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
        {
            return Err(AdapterError::Parse("响应过大，已拒绝".into()));
        }

        let bytes = response
            .bytes()
            .await
            .map_err(|e| AdapterError::Transport(e.to_string()))?;
        if bytes.len() > MAX_RESPONSE_BYTES {
            return Err(AdapterError::Parse("响应过大，已拒绝".into()));
        }
        let (text, _, _) = encoding_rs::GBK.decode(&bytes);

        let mut out = Vec::new();
        for chunk in text.split(';') {
            let chunk = chunk.trim();
            let Some((head, rest)) = chunk.split_once('=') else {
                continue;
            };
            let Some(symbol) = head.trim().strip_prefix("var hq_str_") else {
                continue;
            };
            let body = rest.trim();
            let body = body.strip_prefix('"').unwrap_or(body);
            let body = body.strip_suffix('"').unwrap_or(body);
            if body.is_empty() {
                continue;
            }
            if let Some(quote) = Self::parse_line(symbol, body) {
                out.push(quote);
            }
        }

        if out.is_empty() {
            return Err(AdapterError::Empty);
        }
        Ok(out)
    }
}

fn date_time_local(date: &str, time: &str) -> Option<i64> {
    let date = NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d").ok()?;
    let time = time.trim();
    let (h, m, s) = if time.len() == 6 && time.bytes().all(|b| b.is_ascii_digit()) {
        (
            time[0..2].parse::<u32>().ok()?,
            time[2..4].parse::<u32>().ok()?,
            time[4..6].parse::<u32>().ok()?,
        )
    } else {
        let mut parts = time.split(':');
        (
            parts.next()?.parse::<u32>().ok()?,
            parts.next()?.parse::<u32>().ok()?,
            parts.next()?.parse::<u32>().ok()?,
        )
    };
    let naive = NaiveDateTime::new(date, chrono::NaiveTime::from_hms_opt(h, m, s)?);
    Local
        .from_local_datetime(&naive)
        .single()
        .map(|d| d.timestamp_millis())
}

fn compose_time(date: Option<&str>, time: Option<&str>) -> Option<i64> {
    match (date, time) {
        (Some(d), Some(t)) => date_time_local(d, t),
        _ => None,
    }
}

fn compose_nf_time(date: Option<&str>, hhmmss: &str) -> Option<i64> {
    compose_time(date, Some(hhmmss))
}

// ---------------------------------------------------------------------------
// Normalization: RawQuote -> NormalizedQuote
// ---------------------------------------------------------------------------

pub fn normalize(
    request: &SourceRequest,
    source_id: &str,
    raw: RawQuote,
    fetched_at_ms: i64,
    freshness_ttl: i64,
) -> Option<NormalizedQuote> {
    let price = raw.price.or(raw.bid)?;
    if price <= Decimal::ZERO {
        return None;
    }
    // A missing timestamp used to be replaced by `fetched_at_ms`, which made the
    // UI and the alert engine believe an undated snapshot was just observed.
    // Refusing it keeps "market time unknown" from becoming "fresh now".
    let market_time_ms = raw.market_time_ms?;
    // Tolerate small clock skew, reject a date that is clearly in the future.
    if market_time_ms > fetched_at_ms + 300_000 {
        return None;
    }
    let age = (fetched_at_ms - market_time_ms).max(0);
    // The source declares a TTL; after it, the row is stale. The previous
    // 20x multiplier made `staleAfterSecs` disagree with this check.
    let status = if age > freshness_ttl.max(1) * 1000 {
        "STALE"
    } else {
        "UPDATED_UNVERIFIED"
    };
    let payload_hash = sha_like(&format!(
        "{}|{}|{}|{}",
        request.instrument_id,
        market_time_ms,
        price,
        raw.raw
    ));
    Some(NormalizedQuote {
        instrument_id: request.instrument_id.clone(),
        source_id: source_id.to_string(),
        market_time_ms,
        fetched_at_ms,
        price_text: price.normalize().to_string(),
        currency: request.currency.clone(),
        unit: request.unit.clone(),
        bid_text: raw.bid.map(|d| d.normalize().to_string()),
        ask_text: raw.ask.map(|d| d.normalize().to_string()),
        volume_text: raw.volume.map(|d| d.normalize().to_string()),
        open_text: raw.open.map(|d| d.normalize().to_string()),
        high_text: raw.high.map(|d| d.normalize().to_string()),
        low_text: raw.low.map(|d| d.normalize().to_string()),
        quote_type: request.quote_type.clone(),
        data_status: status.to_string(),
        declared_delay_secs: None,
        raw_hash: payload_hash,
        raw_payload: Some(raw.raw.clone()),
        prev_close_text: raw.prev_close.map(|d| d.normalize().to_string()),
        prev_close_type: raw.prev_close_type.clone(),
        source_name: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Real responses captured on 2026-11-30, see tests/fixtures/sina-live-2026-11-30.json.
    #[test]
    fn parses_hf_gold() {
        let body = "3644.02,3654.150,3644.02,3644.37,3704.27,3608.49,23:57:00,3654.15,3654.39,0,0,0,2026-11-30,伦敦金（现货黄金）";
        let quote = SinaAdapter::parse_line("hf_XAU", body).expect("parsed");
        assert_eq!(quote.price, parse_decimal("3644.02"));
        assert_eq!(quote.prev_close, parse_decimal("3654.15"));
        assert_eq!(quote.prev_close_type.as_deref(), Some("close"));
        assert_eq!(quote.open, parse_decimal("3654.39"));
        assert_eq!(quote.high, parse_decimal("3704.27"));
        assert_eq!(quote.low, parse_decimal("3608.49"));
        assert!(quote.market_time_ms.is_some());
    }

    #[test]
    fn parses_nf_with_settlement_reference() {
        let body = "铜连续,235817,91800.000,91950.000,91250.000,0.000,91660.000,91670.000,91660.000,0.000,92380.000,2,1,199136.000,68163,沪,铜,2026-11-30,1";
        let quote = SinaAdapter::parse_line("nf_CU0", body).expect("parsed");
        assert_eq!(quote.price, parse_decimal("91660.000"));
        assert_eq!(quote.prev_close, parse_decimal("92380.000"));
        // The 10th field is the previous settlement, never a close.
        assert_eq!(quote.prev_close_type.as_deref(), Some("settlement"));
        assert_eq!(quote.bid, parse_decimal("91660.000"));
        assert_eq!(quote.ask, parse_decimal("91670.000"));
        // The day range comes from the snapshot; field 2 is the open.
        assert_eq!(quote.open, parse_decimal("91800.000"));
        assert_eq!(quote.high, parse_decimal("91950.000"));
        assert_eq!(quote.low, parse_decimal("91250.000"));
    }

    #[test]
    fn parses_fx_layout() {
        let body = "23:57:00,6.6523000000,6.6527000000,6.6541000000,48.0000000000,6.6550000000,6.6565000000,6.6517000000,6.6523000000,在岸人民币,-0.0271,-0.0018,0.0048,此行情由新浪财经计算得出,0.0000,0.0000,,2026-11-30";
        let quote = SinaAdapter::parse_line("fx_susdcny", body).expect("parsed");
        assert_eq!(quote.price, parse_decimal("6.6523000000"));
        assert_eq!(quote.prev_close, parse_decimal("6.6541000000"));
        assert_eq!(quote.bid, parse_decimal("6.6523000000"));
        assert_eq!(quote.ask, parse_decimal("6.6527000000"));
        assert_eq!(quote.open, parse_decimal("6.6550000000"));
        assert_eq!(quote.high, parse_decimal("6.6565000000"));
        assert_eq!(quote.low, parse_decimal("6.6517000000"));
    }

    #[test]
    fn rejects_zero_or_missing_price() {
        let body = "0.000,0,0,0,0,0,23:57:00,0,0,0,0,0,2026-11-30,无";
        assert!(SinaAdapter::parse_line("hf_XAU", body).is_none());
    }

    #[test]
    fn t09_short_rows_and_bad_fields_never_panic() {
        // Required length per family; every shorter row must be rejected
        // without indexing past the end.
        let families = [
            ("hf_XAU", 13usize),
            ("gds_AU9999", 13),
            ("nf_CU0", 18),
            ("fx_susdcny", 18),
        ];
        for (symbol, minimum) in families {
            for len in 0..minimum {
                let body = vec![""; len].join(",");
                assert!(
                    SinaAdapter::parse_line(symbol, &body).is_none(),
                    "{symbol} with {len} fields must be rejected"
                );
            }
        }

        // The 14/15/17-field rows used to reach fields[14]/fields[17].
        for (symbol, len) in [
            ("nf_CU0", 14),
            ("nf_CU0", 15),
            ("nf_CU0", 17),
            ("fx_susdcny", 14),
            ("fx_susdcny", 17),
        ] {
            let body = (0..len).map(|i| i.to_string()).collect::<Vec<_>>().join(",");
            assert!(SinaAdapter::parse_line(symbol, &body).is_none());
        }

        // Full length but empty/illegal numbers: rejected, not panicked.
        let empty = vec![""; 18].join(",");
        assert!(SinaAdapter::parse_line("nf_CU0", &empty).is_none());
        let junk = (0..18)
            .map(|i| if i == 8 { "not-a-number" } else { "1" })
            .collect::<Vec<_>>()
            .join(",");
        assert!(SinaAdapter::parse_line("nf_CU0", &junk).is_none());
    }

    #[test]
    fn t09_missing_or_future_market_time_is_rejected() {
        let request = SourceRequest {
            instrument_id: "xauusd".into(),
            source_symbol: "hf_XAU".into(),
            currency: "USD".into(),
            unit: "oz".into(),
            quote_type: "spot".into(),
        };
        let base = RawQuote {
            source_symbol: "hf_XAU".into(),
            price: parse_decimal("2000"),
            raw: "2000".into(),
            ..Default::default()
        };
        let now = 1_700_000_000_000;

        let mut missing = base.clone();
        missing.market_time_ms = None;
        assert!(
            normalize(&request, "sina", missing, now, 90).is_none(),
            "an undated quote must not borrow the fetch time"
        );

        let mut future = base.clone();
        future.market_time_ms = Some(now + 3_600_000);
        assert!(
            normalize(&request, "sina", future, now, 90).is_none(),
            "a quote dated an hour ahead is not usable"
        );
    }

    #[test]
    fn normalize_marks_unverified_and_hashes_payload() {
        let request = SourceRequest {
            instrument_id: "xauusd".into(),
            source_symbol: "hf_XAU".into(),
            currency: "USD".into(),
            unit: "金衡盎司".into(),
            quote_type: "spot".into(),
        };
        let raw = RawQuote {
            source_symbol: "hf_XAU".into(),
            market_time_ms: Some(1_700_000_000_000),
            price: parse_decimal("3644.02"),
            prev_close: parse_decimal("3654.15"),
            prev_close_type: Some("close".into()),
            raw: "3644.02,...".into(),
            ..Default::default()
        };
        let quote = normalize(&request, "sina", raw, 1_700_000_010_000, 90).expect("normalized");
        assert_eq!(quote.data_status, "UPDATED_UNVERIFIED");
        assert_eq!(quote.price_text, "3644.02");
        assert_eq!(quote.prev_close_text.as_deref(), Some("3654.15"));
        assert!(!quote.raw_hash.is_empty());
    }

    #[test]
    fn normalize_marks_stale_after_many_ttls() {
        let request = SourceRequest {
            instrument_id: "xauusd".into(),
            source_symbol: "hf_XAU".into(),
            currency: "USD".into(),
            unit: "oz".into(),
            quote_type: "spot".into(),
        };
        let raw = RawQuote {
            source_symbol: "hf_XAU".into(),
            market_time_ms: Some(1_000_000),
            price: parse_decimal("1"),
            raw: "1".into(),
            ..Default::default()
        };
        let quote = normalize(&request, "sina", raw, 1_000_000 + 90_000 * 30, 90).expect("normalized");
        assert_eq!(quote.data_status, "STALE");
    }
}
