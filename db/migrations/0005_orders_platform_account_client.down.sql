BEGIN;

-- 回滚前提：不存在跨账户相同 (platform, client_order_id) 的行。
-- 若已存在，恢复两列唯一约束会失败（23505）——必须先人工合并/迁移数据，
-- 不得删单或改写历史。
DROP INDEX IF EXISTS uq_orders_platform_account_client;

ALTER TABLE orders
    ADD CONSTRAINT uq_orders_platform_client UNIQUE (platform, client_order_id);

DELETE FROM schema_migrations WHERE version = 5;

COMMIT;
