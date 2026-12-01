-- revision 0004: complete the plastic-resin catalogue
--
-- The original catalogue listed PVC/PP/LLDPE/ABS/PS/PET/PC but not HDPE, LDPE or
-- HIPS. They are added with no source binding on purpose: availability stays
-- UNAVAILABLE until a compliant free quote source is verified (spec §20.3 forbids
-- removing a product or inventing a number for it).

INSERT OR IGNORE INTO instruments
  (instrument_id, category_id, symbol, display_name, market_code, quote_type,
   quote_currency, quote_unit, price_scale, region, grade, product_family,
   is_pinned, sort_order, is_deleted, created_at_ms, updated_at_ms)
VALUES
  ('hdpe','plastic_resins','HDPE','HDPE 高密度聚乙烯（待接入）','CN-SPOT','spot','CNY','吨',0,NULL,NULL,'HDPE',0,190,0,0,0),
  ('ldpe','plastic_resins','LDPE','LDPE 低密度聚乙烯（待接入）','CN-SPOT','spot','CNY','吨',0,NULL,NULL,'LDPE',0,200,0,0,0),
  ('hips','plastic_resins','HIPS','HIPS 高抗冲聚苯乙烯（待接入）','CN-SPOT','spot','CNY','吨',0,NULL,NULL,'HIPS',0,210,0,0,0);

INSERT OR IGNORE INTO instrument_settings
  (instrument_id, collection_enabled, retention_days, display_decimals, created_at_ms, updated_at_ms)
SELECT instrument_id, 1, NULL, NULL, 0, 0
FROM instruments
WHERE instrument_id IN ('hdpe', 'ldpe', 'hips');

INSERT OR IGNORE INTO schema_migrations (version, applied_at_ms, description)
VALUES ('0004', 0, 'add HDPE/LDPE/HIPS catalogue entries');
