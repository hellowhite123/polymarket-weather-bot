-- ============================================================================
-- 生产库迁移预检：migration 0004（accounting_effects 唯一索引）+ 0005（orders 换唯一键）
-- 编制：WorkBuddy（旺财，独立审计方）2026-11-26
-- 性质：全程只读，无副作用
-- 判读标准：所有查询结果必须为 0 行 / 0 计数；任何非零 → 停止迁移，先回报审计方
-- ============================================================================

-- ── 0004 预检：同 (account_id, token_id) 多条结算生效（唯一索引会建失败）──
SELECT account_id, token_id, count(*)
FROM accounting_effects
GROUP BY 1, 2
HAVING count(*) > 1;

-- ── 0005 预检 1：现有 (platform, client_order_id) 重复（说明存量已违反旧键假设）──
SELECT platform, client_order_id, count(*)
FROM orders
GROUP BY 1, 2
HAVING count(*) > 1;

-- ── 0005 预检 2：跨账户同 client_order_id（新唯一键下不允许；非零即历史上已错挂或迁移必失败）──
SELECT platform, client_order_id, count(DISTINCT account_id) AS accounts
FROM orders
GROUP BY 1, 2
HAVING count(DISTINCT account_id) > 1;

-- ── 0005 预检 3：NULL / 空 client_order_id
-- （注意：PG 唯一索引把 NULL 视为互不相同，多个 NULL 不会挡迁移，但应用层 ensure_fill_settled
--   已前置拒绝空 client_order_id——非零说明有绕过路径的数据，必须回报）──
SELECT count(*) FILTER (WHERE client_order_id IS NULL) AS n_null,
       count(*) FILTER (WHERE client_order_id = '')  AS n_empty,
       count(*)                                       AS total_orders
FROM orders;

-- ── 0005 预检 4：已错挂成交（fills.account ≠ orders.account，T-08 调查的结构后果实证）──
SELECT count(*) AS mismatched_fills
FROM fills f
JOIN orders o ON o.order_id = f.order_id
WHERE f.account_id <> o.account_id;

-- ── 0005 预检 5：孤儿成交（fills 挂不上任何订单行）──
SELECT count(*) AS orphan_fills
FROM fills f
LEFT JOIN orders o ON o.order_id = f.order_id
WHERE o.order_id IS NULL;

-- ── 参考：迁移前基线行数（便于迁移后核对）──
SELECT (SELECT count(*) FROM orders)            AS orders,
       (SELECT count(*) FROM fills)             AS fills,
       (SELECT count(*) FROM accounting_effects) AS effects;
