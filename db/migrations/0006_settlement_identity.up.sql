BEGIN;

-- DEC-0012 v4.1 / Round 09 T-11：结算逻辑身份 (account_id, condition_id)。
-- expand-contract 第一步：先加可空列。
ALTER TABLE settlements
    ADD COLUMN condition_id TEXT,
    ADD COLUMN winning_asset_id TEXT,
    ADD COLUMN id_algo_version BIGINT;

-- 回填门禁：生产预检为零行（G2 已清零）。非零时必须人工回填可验证映射，
-- 禁止按 token 猜测 condition_id / winner（DEC12-006）。
DO $$
DECLARE n BIGINT;
BEGIN
    SELECT count(*) INTO n FROM settlements;
    IF n > 0 THEN
        RAISE EXCEPTION
            '0006 回填门禁：settlements 非空（% 行）。请先按可验证来源人工回填 condition_id/winning_asset_id/id_algo_version 后重跑；禁止猜测填充。',
            n;
    END IF;
END $$;

-- 预检断言：三列非空、无重复 (account_id, condition_id)、无同键不同 winner。
DO $$
DECLARE n_null BIGINT; n_dup BIGINT; n_winner BIGINT;
BEGIN
    SELECT count(*) INTO n_null FROM settlements
     WHERE condition_id IS NULL OR winning_asset_id IS NULL OR id_algo_version IS NULL;
    IF n_null > 0 THEN
        RAISE EXCEPTION '0006 预检失败：% 行身份列仍为空', n_null;
    END IF;

    SELECT count(*) INTO n_dup FROM (
        SELECT account_id, condition_id FROM settlements
         GROUP BY account_id, condition_id HAVING count(*) > 1
    ) d;
    IF n_dup > 0 THEN
        RAISE EXCEPTION '0006 预检失败：% 组 (account_id, condition_id) 重复', n_dup;
    END IF;

    SELECT count(*) INTO n_winner FROM (
        SELECT account_id, condition_id, count(DISTINCT winning_asset_id)
          FROM settlements GROUP BY account_id, condition_id
        HAVING count(DISTINCT winning_asset_id) > 1
    ) w;
    IF n_winner > 0 THEN
        RAISE EXCEPTION '0006 预检失败：% 组 (account_id, condition_id) 存在不同 winner', n_winner;
    END IF;
END $$;

ALTER TABLE settlements
    ALTER COLUMN condition_id SET NOT NULL,
    ALTER COLUMN winning_asset_id SET NOT NULL,
    ALTER COLUMN id_algo_version SET NOT NULL;

CREATE UNIQUE INDEX uq_settlements_account_condition
    ON settlements (account_id, condition_id);

-- condition 级最终性：全局唯一（跨账户），winner 不可覆盖。
CREATE TABLE condition_resolutions (
    chain_id          BIGINT       NOT NULL DEFAULT 137,
    protocol          TEXT         NOT NULL DEFAULT 'polymarket-clob',
    condition_id      TEXT         NOT NULL,
    winning_asset_id  TEXT         NOT NULL,
    finality_source   TEXT         NOT NULL,
    finalized_at      TIMESTAMPTZ  NOT NULL,
    raw_evidence      JSONB        NOT NULL,
    PRIMARY KEY (chain_id, protocol, condition_id)
);

-- 追加式证据表：只插不改（candidate / finalized / winner_conflict ...）。
CREATE TABLE condition_resolution_events (
    seq                BIGSERIAL PRIMARY KEY,
    chain_id           BIGINT      NOT NULL,
    protocol           TEXT        NOT NULL,
    condition_id       TEXT        NOT NULL,
    event_kind         TEXT        NOT NULL,
    verified_at        TIMESTAMPTZ NOT NULL,
    finality_basis     TEXT,
    clob_source        TEXT,
    clob_raw           JSONB,
    clob_fetched_at    TIMESTAMPTZ,
    gamma_source       TEXT,
    gamma_raw          JSONB,
    gamma_fetched_at   TIMESTAMPTZ,
    contract_addr      TEXT,
    tx_hash            TEXT,
    block_number       BIGINT,
    block_hash         TEXT,
    log_index          INT,
    chain_verified_at  TIMESTAMPTZ,
    finality_rule_ver  TEXT,
    normalized_result  JSONB
);

-- T11-GPT-003：追加式属性落到权限层 + 触发器兜底。
CREATE OR REPLACE FUNCTION abort_mutation() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION '追加式表 %.% 被拒绝（不允许 UPDATE/DELETE）', TG_TABLE_SCHEMA, TG_TABLE_NAME;
END $$;

CREATE TRIGGER condition_resolutions_no_mutate
    BEFORE UPDATE OR DELETE ON condition_resolutions
    FOR EACH ROW EXECUTE FUNCTION abort_mutation();

CREATE TRIGGER condition_resolution_events_no_mutate
    BEFORE UPDATE OR DELETE ON condition_resolution_events
    FOR EACH ROW EXECUTE FUNCTION abort_mutation();

-- 应用角色：生产应以 app_role 连接；此处仅落地最小权限并 REVOKE 改写权限。
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'app_role') THEN
        CREATE ROLE app_role NOLOGIN;
    END IF;
END $$;

GRANT USAGE ON SCHEMA public TO app_role;
GRANT SELECT, INSERT ON condition_resolutions TO app_role;
GRANT SELECT, INSERT ON condition_resolution_events TO app_role;
GRANT USAGE, SELECT ON SEQUENCE condition_resolution_events_seq_seq TO app_role;
REVOKE UPDATE, DELETE ON condition_resolutions FROM app_role;
REVOKE UPDATE, DELETE ON condition_resolution_events FROM app_role;

INSERT INTO schema_migrations (version, name, checksum)
VALUES (6, 'settlement_identity', 'sha256:see-db/migrations/CHECKSUMS.txt');

COMMIT;
