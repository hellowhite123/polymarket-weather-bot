# Migration 0005 评估报告：orders 唯一键加 account_id（一页）

- **日期**：2026-11-26
- **决策**：DEC-0011（Human 批准）／Finding：R7-REV-010（P2，OPEN → 实施后可复审关闭）
- **变更**：`uq_orders_platform_client (platform, client_order_id)` → `uq_orders_platform_account_client (platform, account_id, client_order_id)`；两处 `ON CONFLICT` 同步三列化
- **编制**：WorkBuddy（旺财，独立审计方）；实施：OpenCode（按 `PHASE3_ROUND08_TASKS §7`）
- **结论**：预检 0 冲突、演练全绿、锁窗口约 2 秒/百万行——**维持原子单事务版本，低活跃窗口执行即可**

---

## 1. 预检结果（测试库 127.0.0.1:55433，只读）

| 检查项 | 结果 | 含义 |
|---|---|---|
| `(platform, client_order_id)` 重复组 | **0**（47 行） | 存量不违反旧键假设 |
| 跨账户同 client_order_id | **0** | 无历史错挂 |
| NULL / 空 client_order_id | 0 / 0 | 无绕过路径数据 |

生产库执行前必须用 `db/production_precheck_0004_0005.sql` 重跑同组查询并全部归零（生产门禁）。

## 2. 回滚演练（单事务，ROLLBACK 收尾）

| 步骤 | 结果 |
|---|---|
| 事务内 `DROP CONSTRAINT` + `CREATE UNIQUE INDEX(3列)` | ✅ 原子换约束成功 |
| 新索引放行跨账户同 client_order_id | ✅ 两行并存 |
| 新索引拒绝同账户重复（SQLSTATE 23505） | ✅ 约束名正确 |
| ROLLBACK 后旧约束恢复、数据零残留 | ✅ |

## 3. 锁窗口实测（同构 100 万行基准）

| 步骤 | 耗时 | 锁级别 | 阻塞 |
|---|---|---|---|
| `DROP CONSTRAINT` | ~0s（元数据） | ACCESS EXCLUSIVE（持有至 COMMIT） | 读写全阻塞 |
| `CREATE UNIQUE INDEX` | 1.94s | SHARE | 写阻塞 |
| **单事务合计锁窗口** | **1.94s** | 以 ACCESS EXCLUSIVE 为准 | **读写全阻塞 ~2s** |
| （对照）`CONCURRENTLY` | 2.69s | ShareUpdateExclusive | 不阻塞 |

时长近似线性（约 2s/百万行）。阻塞期间新下单排队，释放后 flush——下单幂等键在，重试安全。

## 4. 方案取舍

**维持原子单事务版本**，不采用 CONCURRENTLY：不能跑在迁移事务内（schema_migrations 记账无法原子）、中断遗留 INVALID 索引、编排复杂——不值得为秒级窗口付出。

## 5. 执行 Runbook（生产）

1. 前置：跑 `db/production_precheck_0004_0005.sql` 六项全 0；记录基线行数。
2. 时机：低活跃窗口（无持仓调整、无结算到达）；无需停进程。
3. 执行 migration 0005（框架自动单事务）；观察应用日志确认无写入超时堆积。
4. 验证：新约束存在；基线行数核对；跨账户同 client_order_id 冒烟插入成功。
5. 回滚预案：`0005 down.sql` 单事务还原（模式同演练，已验证）。

## 6. 门禁与例外

- 预检任何非零 → 停止，回报审计方定数据修复方案。
- orders 超 **1000 万行** → 改做 CONCURRENTLY 两步编排（重新评估）。
- 迁移后 R7-REV-010 由审计方复审（独立复跑 + 生产预检复核）方可 VERIFIED。
