BEGIN;

DELETE FROM schema_migrations WHERE version = 3;
ALTER TABLE fills
    DROP CONSTRAINT IF EXISTS chk_fills_source,
    DROP COLUMN IF EXISTS fee_rate_bps,
    DROP COLUMN IF EXISTS exchange_trade_ts,
    DROP COLUMN IF EXISTS source;

COMMIT;
