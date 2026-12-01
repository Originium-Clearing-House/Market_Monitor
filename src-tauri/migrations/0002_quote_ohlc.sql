-- BT Market Monitor V1.0 - revision 0002
--
-- Adds the day's open / high / low that the upstream snapshot already carries.
-- Previously only the last price, bid, ask and volume were stored, so the
-- professional view (B mode) had to approximate the day range from locally
-- aggregated bars. These columns keep the *source-provided* values instead of
-- inventing them; a source that does not publish a field leaves it NULL and the
-- UI shows "来源未提供".
--
-- Columns are nullable on purpose: the ~1k rows collected before this revision
-- legitimately have no recorded open/high/low, and backfilling them from local
-- bars would be fabrication.

ALTER TABLE quotes ADD COLUMN open_price TEXT;
ALTER TABLE quotes ADD COLUMN high_price TEXT;
ALTER TABLE quotes ADD COLUMN low_price TEXT;

INSERT OR IGNORE INTO schema_migrations VALUES ('0002','0','quote open/high/low from source snapshot');
