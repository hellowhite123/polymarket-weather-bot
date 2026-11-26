BEGIN;

DELETE FROM schema_migrations WHERE version = 2;
DROP TABLE IF EXISTS settlement_gate_state;
DROP INDEX IF EXISTS idx_settlements_retry_due;
ALTER TABLE settlements
    DROP CONSTRAINT IF EXISTS chk_settlements_attempt_count_nonnegative,
    DROP COLUMN IF EXISTS last_error,
    DROP COLUMN IF EXISTS next_attempt_at,
    DROP COLUMN IF EXISTS attempt_count;

COMMIT;
