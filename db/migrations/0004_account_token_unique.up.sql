BEGIN;

-- R7-REV-001 / T-01：同一 `(account_id, token_id)` 只允许一条结算生效。
-- 依据 DEC-0010（Human 确认业务不变量）。
-- 三层防御：commit_settlement token 守卫（语义）+ advisory lock（并发）
--          + 本唯一索引（最终防线）。
-- 写入 semantics：accounting_effects 仅在结算生效时写入（全表语义）。
CREATE UNIQUE INDEX uq_accounting_effects_account_token
    ON accounting_effects (account_id, token_id);

INSERT INTO schema_migrations (version, name, checksum)
VALUES (4, 'account_token_unique', 'sha256:see-db/migrations/CHECKSUMS.txt');

COMMIT;
