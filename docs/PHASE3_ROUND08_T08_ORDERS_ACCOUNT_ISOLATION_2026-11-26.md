# T-08 只读调查：orders 账户隔离（R7-REV-010，P2）

- **日期**：2026-11-26
- **基线**：`feature/trading-database` / HEAD `cbf3ca9`
- **性质**：**只读调查，零代码修改**；migration 0005 **仅设计草案，未实施**
- **证据声明**：源码为直读；数据库实测仅针对**本地测试库**（PostgreSQL 17.11，`127.0.0.1:55433`，由测试用例数据填充），**不代表生产数据**。生产库不可达，相关结论一律标注“未验证”。

---

## 1. 检查项 1：历史重复数据

- **检查项目**：`orders` 是否存在重复 `(platform, client_order_id)` / `(platform, account_id, client_order_id)`
- **证据来源**：本地测试库（只读会话）
- **源码位置**：`db/migrations/0001_init.up.sql:182`
- **SQL**：

```sql
SELECT platform, account_id, client_order_id, count(*) FROM orders
 GROUP BY 1,2,3 HAVING count(*) > 1;

SELECT platform, client_order_id, count(*) FROM orders
 GROUP BY 1,2 HAVING count(*) > 1;
```

- **实际结果**：两条均为 **0 行**（本地测试库）。`(platform, client_order_id)` 为空是必然——现有唯一约束更强。
- **未验证项目**：生产库重复检查（无生产连接）。
- **风险判断**：由于现约束比目标约束更严，**迁移不会因“重复”而失败**；真正风险是“已被约束挡住的合法跨账户订单”在现网表现为数据缺失/错挂，而非重复行。

## 2. 检查项 2：唯一索引与约束

- **证据来源**：本地测试库 `pg_constraint` / `pg_indexes`（只读）
- **实际结果**：

| 约束 / 索引 | 定义 |
|---|---|
| `uq_orders_platform_client` | `UNIQUE (platform, client_order_id)` ← **缺少 account_id** |
| `uq_orders_platform_exchange` | `UNIQUE (platform, exchange_order_id) WHERE exchange_order_id IS NOT NULL` |
| `orders_pkey` | `PRIMARY KEY (order_id)` |

- **未验证项目**：无。
- **风险判断**：A、B 两账户使用同一 `client_order_id` 时，第二条订单**无法独立存在**。

## 3. 检查项 3：外键关系

- **证据来源**：`pg_constraint`（只读）
- **实际结果**：

| 约束 | 方向 | 定义 |
|---|---|---|
| `fills_order_id_fkey` | fills → orders | `FOREIGN KEY (order_id) REFERENCES orders(order_id) ON DELETE RESTRICT` |
| `order_events_order_id_fkey` | order_events → orders | `ON DELETE CASCADE` |
| `pnl_records_order_id_fkey` | pnl_records → orders | `ON DELETE SET NULL` |
| `risk_events_order_id_fkey` | risk_events → orders | `ON DELETE SET NULL` |
| `signal_order_links_order_id_fkey` | links → orders | `ON DELETE CASCADE` |
| `orders_market_id_fkey` | orders → markets | `ON DELETE SET NULL` |

- **关键发现**：**没有任何外键约束 `fills.account_id = orders.account_id`**；`fills.order_id` 单列即可指向任意账户订单。
- **未验证项目**：无。
- **风险判断**：即使修正唯一键，仍需额外机制（复合外键/校验）才能保证成交不跨账户挂接。

## 4. 检查项 4：所有 UPSERT 路径

- **证据来源**：源码直读
- **实际结果**（生产代码仅 2 处写 `orders`）：

| 位置 | 语句 | 冲突目标 | 是否校验 account |
|---|---|---|---|
| `fill_projection.rs:186-213` | `INSERT ... ON CONFLICT (platform, client_order_id) DO UPDATE SET updated_at=now() RETURNING order_id, token_id, side, direction` | `(platform, client_order_id)` | **否**（只比较 token/side/direction） |
| `settlement_repo.rs:1106-1138` | 同上 + `exchange_order_id` 补空 | `(platform, client_order_id)` | **否**（只比较 token/side/direction/exchange） |

- **后果**：账户 B 的成交会 **UPDATE 账户 A 的订单行并返回 A 的 `order_id`**，随后：
  - `fills` 以 B 的 `account_id` + A 的 `order_id` 插入；
  - `UPDATE orders ... WHERE order_id=$1` 把 B 的成交量累加到 A 的订单聚合；
  - 无任何错误返回。
- **未验证项目**：无（逻辑直读可证）。
- **风险判断**：多账户部署下为 **P0 级账务污染**；单账户（当前）风险低。

## 5. 检查项 5：按 `client_order_id` 的查询/更新路径

- **证据来源**：源码直读 + 全仓检索
- **实际结果**：

| 路径 | 位置 | 是否带 account 限定 |
|---|---|---|
| 订单聚合 UPSERT | `fill_projection.rs:186`、`settlement_repo.rs:1106` | **否** |
| `UPDATE orders ... WHERE order_id = $1` | `fill_projection.rs:273`、`settlement_repo.rs:1207` | 仅 order_id（上游已可能错挂） |
| 订单查询（测试/审计 SQL） | 测试内 `WHERE account_id=$1 AND client_order_id=...` | 是（仅测试） |
| `OrderStore`（内存） | `order_state.rs:195/250` | **否**——以 `client_order_id` 为键，进程内单账户假设 |

- **未验证项目**：Python 侧订单关联（`db/tests` 无 `orders` 多账户用例；见 §7）。
- **风险判断**：DB 与内存两层都缺少账户维度；仅改 DB 唯一键不足以支持“同进程多账户”。

## 6. 检查项 6：订单 ↔ 成交投影一致性（实测）

- **证据来源**：本地测试库（只读）
- **SQL**：

```sql
SELECT count(*) FROM fills f JOIN orders o ON o.order_id = f.order_id
 WHERE f.account_id <> o.account_id;

SELECT f.fill_id, f.account_id, o.account_id, o.client_order_id, f.trade_id
  FROM fills f JOIN orders o ON o.order_id = f.order_id
 WHERE f.account_id <> o.account_id;
```

- **实际结果**：**1 行**：

```text
(62, 'acct-r6-empty', 'acct-svc-happy', 'cli-svc', 'tr-svc')
```

- **解释**：该行由测试辅助函数 `seed_d1_fill`（`service.rs:5429` 区域）产生——测试用 A 账户结算，但种子成交写入了 B 账户；**不是生产数据**，但**证明数据库结构不阻止跨账户挂接**。
- **未验证项目**：生产库该计数（无连接）。
- **风险判断**：结构缺陷成立；生产是否存在同样行**未知**，不得声称“为零”。

## 7. 检查项 7：多账户测试缺口

| 层次 | 现状 | 缺口 |
|---|---|---|
| Python schema | 已有 trade / settlement / positions / signal 多账户用例（`test_trading_schema.py:1055-1102`） | **无 `orders` 多账户同 `client_order_id` 用例** |
| Rust projection | 单账户用例；T-01 跨账户用例使用**不同** `client_order_id` | 无 “同 client_order_id、不同 account” 用例 |
| Rust settlement | 同上 | 同上 |
| 内存 `OrderStore` | 单账户键设计 | 无多账户隔离测试 |

## 8. 检查项 8：Migration 0005 设计草案（**未实施，需 Human 批准**）

```sql
-- 0005_orders_account_unique.up.sql（草案）
BEGIN;
ALTER TABLE orders DROP CONSTRAINT uq_orders_platform_client;
CREATE UNIQUE INDEX uq_orders_platform_account_client
    ON orders (platform, account_id, client_order_id);
INSERT INTO schema_migrations (version, name, checksum)
VALUES (5, 'orders_account_unique', 'sha256:see-db/migrations/CHECKSUMS.txt');
COMMIT;
```

```sql
-- down（草案）
BEGIN;
DROP INDEX uq_orders_platform_account_client;
ALTER TABLE orders ADD CONSTRAINT uq_orders_platform_client UNIQUE (platform, client_order_id);
-- ↑ 若已有跨账户同 client 数据，会失败：回滚前必须确认无冲突
DELETE FROM schema_migrations WHERE version = 5;
COMMIT;
```

### 8.1 实施前检查清单

- [ ] 生产 `(platform, account_id, client_order_id)` 重复查询为 0（当前约束更强，理论必为 0，仍需留证）；
- [ ] 生产 `(platform, client_order_id)` 重复查询为 0；
- [ ] 两个 UPSERT 的 `ON CONFLICT` 目标同步改为三列（否则迁移后语句直接报错）；
- [ ] 全仓搜索 `client_order_id` 单列查询/更新（生产代码当前仅上述两处 UPSERT + 内存 OrderStore）；
- [ ] 评估 `ALTER TABLE DROP CONSTRAINT` 的 ACCESS EXCLUSIVE 锁窗口；
- [ ] 迁移后：A/B 两账户同 `client_order_id` 各自插入成功、成交各挂各单；
- [ ] 回滚演练（含“回滚因跨账户数据失败”的预案）。

### 8.2 建议的附加防线（超出 0005，单独决策）

```sql
-- 让成交不能挂到别的账户订单（需先有 orders(order_id, account_id) 唯一）
CREATE UNIQUE INDEX uq_orders_order_account ON orders (order_id, account_id);
ALTER TABLE fills ADD CONSTRAINT fk_fills_order_account
    FOREIGN KEY (order_id, account_id) REFERENCES orders (order_id, account_id)
    ON DELETE RESTRICT;
```

> 该约束会拒绝历史跨账户行（如测试库那条），实施前需清理/评估；本轮**不实施**。

## 9. 结论

| 问题 | 结论 |
|---|---|
| R7-REV-010 是否成立 | **成立**（源码 + 测试库结构双重证据）；仅限多账户场景 |
| 当前单账户部署风险 | 低（`account_id` 恒为钱包地址/default） |
| 生产是否已有跨账户数据 | **未验证**（无生产连接）；不得声称零 |
| 是否可关闭 | **否**：0005 未实施、无多账户测试、missing 外键防线 |
| 本轮状态 | `R7-REV-010` 保持 **OPEN**；T-08 调查完成，交审计/ Human 决定 0005 |
