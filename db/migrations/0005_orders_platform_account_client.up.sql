BEGIN;

-- DEC-0011 / Round 08 T-08 / R7-REV-010：
-- 订单身份加入 account_id，允许不同账户使用相同 client_order_id。
-- 旧约束较新约束更严，迁移不会因既有重复失败；若已存在跨账户同 client 数据
-- （旧约束下不可能），需人工核对。
ALTER TABLE orders DROP CONSTRAINT uq_orders_platform_client;

CREATE UNIQUE INDEX uq_orders_platform_account_client
    ON orders (platform, account_id, client_order_id);

INSERT INTO schema_migrations (version, name, checksum)
VALUES (5, 'orders_account_unique', 'sha256:see-db/migrations/CHECKSUMS.txt');

COMMIT;
