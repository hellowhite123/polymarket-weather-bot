BEGIN;

-- T11-GPT-002：数据保护门禁。0006 一旦产生身份行/终态行/事件行，回滚永久拒绝；
-- 回退策略为前向修复（新 migration），不得删表掩盖。
DO $$
DECLARE n_events BIGINT; n_res BIGINT; n_identity BIGINT;
BEGIN
    SELECT count(*) INTO n_events FROM condition_resolution_events;
    SELECT count(*) INTO n_res    FROM condition_resolutions;
    SELECT count(*) INTO n_identity FROM settlements
     WHERE condition_id IS NOT NULL
        OR winning_asset_id IS NOT NULL
        OR id_algo_version IS NOT NULL;

    IF n_events > 0 OR n_res > 0 OR n_identity > 0 THEN
        RAISE EXCEPTION
            '0006 down 被拒绝：存在业务数据（events=%, resolutions=%, settlement identity rows=%）。0006 在写入数据后不可逆，请使用前向修复。',
            n_events, n_res, n_identity;
    END IF;
END $$;

DROP TRIGGER IF EXISTS condition_resolution_events_no_mutate ON condition_resolution_events;
DROP TRIGGER IF EXISTS condition_resolutions_no_mutate ON condition_resolutions;
DROP FUNCTION IF EXISTS abort_mutation();

DROP TABLE IF EXISTS condition_resolution_events;
DROP TABLE IF EXISTS condition_resolutions;

DROP INDEX IF EXISTS uq_settlements_account_condition;

ALTER TABLE settlements
    DROP COLUMN IF EXISTS id_algo_version,
    DROP COLUMN IF EXISTS winning_asset_id,
    DROP COLUMN IF EXISTS condition_id;

DELETE FROM schema_migrations WHERE version = 6;

COMMIT;
