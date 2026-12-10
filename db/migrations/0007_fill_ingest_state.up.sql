BEGIN;

-- MT-P3-04 / T-22-01: WAL -> PostgreSQL fill projection watermark.
--
-- 只新增表，不改动 orders / fills / settlements / accounting_effects 既有结构。
-- 水位按 (account_id, token_id) 记录 WAL replay 中该 token 的最大 source seq，
-- 启动恢复据此判断是否需要对该组 facts 执行幂等 project()。
CREATE TABLE fill_ingest_state (
    account_id              TEXT        NOT NULL,
    token_id                TEXT        NOT NULL,
    last_ingested_source_seq BIGINT     NOT NULL DEFAULT 0
        CHECK (last_ingested_source_seq >= 0),
    last_ingested_trade_id  TEXT        NOT NULL DEFAULT '',
    updated_at              TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT pk_fill_ingest_state PRIMARY KEY (account_id, token_id)
);

INSERT INTO schema_migrations (version, name, checksum)
VALUES (7, 'fill_ingest_state', 'sha256:see-db/migrations/CHECKSUMS.txt');

COMMIT;
