BEGIN;

-- NEX-003: trade lifecycle projection state (independent of confirmed `fills`).
--
-- Every observed trade lifecycle status is projected here (`matched` / `confirmed`
-- / `failed`). Confirmed trades still write the legacy `fills` table; pending
-- (`matched`) and `failed` trades MUST NOT write `fills` or accumulate orders.
CREATE TABLE fill_lifecycle (
    platform     TEXT        NOT NULL DEFAULT 'polymarket',
    account_id   TEXT        NOT NULL,
    trade_id     TEXT        NOT NULL,
    status       TEXT        NOT NULL
        CONSTRAINT chk_fill_lifecycle_status
        CHECK (status IN ('matched', 'confirmed', 'failed')),
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT pk_fill_lifecycle PRIMARY KEY (platform, account_id, trade_id)
);

CREATE INDEX idx_fill_lifecycle_account
    ON fill_lifecycle (platform, account_id);

INSERT INTO schema_migrations (version, name, checksum)
VALUES (8, 'fill_lifecycle', 'sha256:see-db/migrations/CHECKSUMS.txt');

COMMIT;
