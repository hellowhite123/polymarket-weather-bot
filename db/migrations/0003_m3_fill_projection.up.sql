BEGIN;

-- MT-P3-02: fill projection audit fields (WAL -> PostgreSQL `fills`).
-- `source` records provenance; `exchange_trade_ts` keeps the exchange event time;
-- `fee_rate_bps` preserves the raw fee basis for later fee verification.
ALTER TABLE fills
    ADD COLUMN source TEXT NOT NULL DEFAULT 'wal_projection',
    ADD COLUMN exchange_trade_ts TIMESTAMPTZ,
    ADD COLUMN fee_rate_bps NUMERIC(10,4);

ALTER TABLE fills
    ADD CONSTRAINT chk_fills_source
        CHECK (source IN (
            'exchange_poll', 'exchange_recovery', 'wal_projection', 'manual'
        ));

INSERT INTO schema_migrations (version, name, checksum)
VALUES (3, 'm3_fill_projection', 'sha256:see-db/migrations/CHECKSUMS.txt');

COMMIT;
