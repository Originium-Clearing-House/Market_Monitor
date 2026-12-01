-- revision 0003: alert acknowledgement and notification outcome
--
-- Why: `notified = 1` used to mean "the OS accepted our request", which is not
-- delivery and not even acceptance when Focus Assist suppresses the toast. The
-- UI and the event DTO now carry an outcome, and unread state survives restarts.
--
-- Existing rows are deliberately marked acknowledged: upgrading must not turn a
-- year of history into a burst of unread alerts.

ALTER TABLE alert_events ADD COLUMN acknowledged INTEGER NOT NULL DEFAULT 1
  CHECK (acknowledged IN (0,1));
ALTER TABLE alert_events ADD COLUMN notify_result TEXT
  CHECK (notify_result IS NULL OR notify_result IN ('accepted','failed','suppressed','unknown'));
ALTER TABLE alert_events ADD COLUMN notify_requested_at_ms INTEGER;

CREATE INDEX IF NOT EXISTS idx_alert_events_unread
  ON alert_events(acknowledged, trigger_time_ms DESC);

INSERT OR IGNORE INTO schema_migrations (version, applied_at_ms, description)
VALUES ('0003', 0, 'alert acknowledgement and notification outcome');
