BEGIN;

-- MT-P3-03: settlement retry metadata (no independent settlement spool).
-- settlement_id remains opaque; production writes stay disabled until HA-007 POC-3.
ALTER TABLE settlements
    ADD COLUMN attempt_count INTEGER NOT NULL DEFAULT 0,
    ADD COLUMN next_attempt_at TIMESTAMPTZ,
    ADD COLUMN last_error TEXT NOT NULL DEFAULT '';

ALTER TABLE settlements
    ADD CONSTRAINT chk_settlements_attempt_count_nonnegative
        CHECK (attempt_count >= 0);

CREATE INDEX idx_settlements_retry_due
    ON settlements (next_attempt_at)
    WHERE status IN ('PENDING', 'RETRYABLE');

-- MT-P3-04: durable halt latch per account (risk projection, not order state).
CREATE TABLE settlement_gate_state (
    account_id TEXT PRIMARY KEY DEFAULT 'default',
    halted BOOLEAN NOT NULL DEFAULT false,
    reason TEXT NOT NULL DEFAULT '',
    source TEXT NOT NULL DEFAULT '',
    halted_at TIMESTAMPTZ,
    cleared_at TIMESTAMPTZ,
    cleared_by TEXT NOT NULL DEFAULT '',
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT chk_settlement_gate_halt_metadata
        CHECK (NOT halted OR (reason <> '' AND halted_at IS NOT NULL))
);

INSERT INTO schema_migrations (version, name, checksum)
VALUES (2, 'm2_settlement_d1', 'sha256:see-db/migrations/CHECKSUMS.txt');

COMMIT;
