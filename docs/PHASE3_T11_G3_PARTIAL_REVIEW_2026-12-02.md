# Round 09 T-11 G3 部分复审 + 0006 回滚演练（2026-12-02）

- **审查方**：WorkBuddy（旺财，独立审计方）
- **交付方**：OpenCode（G3 部分交付：`8fe2410` 0005、`68de85b` 0006 迁移）
- **性质**：**部分复审 + 迁移回滚演练**，不产生最终 G5 结论，不关闭任何 Finding，`LIVE = NO-GO` 不变。
- **未复审范围**：Rust 身份改造（settlement_repo 显式锁定流程）、`condition_resolution.rs`、生产者、0006 接入 `ensure_schema` —— 均未交付。

---

## 一、0005 复审结论

| Finding | 严重度 | 结论 |
|---|---|---|
| 0005-01 三列化是否遗漏两列 `ON CONFLICT (platform, client_order_id)` | P1 | **通过**。全仓 grep `ON CONFLICT (platform, client_order_id)` 与 `(platform, trade_id)` 两列形式 = 0 命中；实际为 `fill_projection.rs:198/247`、`settlement_repo.rs:1118/1180` 均三列 `(platform, account_id, client_order_id/trade_id)` |
| 0005-02 唯一键 `(platform, account_id, client_order_id)` | P1 | **通过**。`0005_orders_platform_account_client.up.sql:9-10` `CREATE UNIQUE INDEX uq_orders_platform_account_client (platform, account_id, client_order_id)`，与 DEC-0011 一致 |
| 0005-03 多账户测试覆盖 | P1 | **通过**。`test_projection_same_client_order_id_across_accounts_isolated`（fill_projection.rs:735）+ `test_settlement_same_client_order_id_across_accounts_isolated`（settlement_repo.rs:1769）；实施方报 2 passed |
| 0005-04 down 在跨账户同 client 时 23505 语义 | P1 | **通过**。`down.sql:3-9` 恢复两列约束，注释明确"须先人工合并，不得删单/改写历史"——DEC-0011 演练已验证该模式 |
| 0005-05 exchange_order_id 测试 helper 改为进程内唯一 | P2 | **通过（留注）**。helper 改动仅测试数据；`service.rs:183` 等为业务读取路径未见放宽。建议 OpenCode 附一句确认"产品校验未放宽"，非阻塞 |

**0005 总判定：可进入 G5 候选（代码 + 迁移一致，多账户测试在真实 PG 通过）。**

## 二、0006 迁移复审 + 回滚演练结论

**复审（文件级）**：`0006_settlement_identity.up/down.sql` 与 T-11 v4.1 §1 逐项吻合——
- up：可空列 → 回填门禁（settlements 非零即 RAISE，禁猜测）→ 预检断言（null/dup/winner 三项）→ `SET NOT NULL` → `uq_settlements_account_condition(account_id, condition_id)` → `condition_resolutions`（PK `chain_id, protocol, condition_id`）→ `condition_resolution_events`（三层证据列齐全）→ `abort_mutation()` 触发器（**两表均挂**，强于最低要求）→ `app_role` 建 + `SELECT/INSERT` + `REVOKE UPDATE/DELETE` + 序列授权 → schema_migrations。
- down：数据保护门禁（events/resolutions/identity 任一行非零即 RAISE）→ 逆序 DROP。

**回滚演练（审计方在 `dbname=trading` 空库执行，非 OpenCode）**：

| 步骤 | 结果 |
|---|---|
| 应用 0005+0006 | ✅ |
| 三列 NOT NULL（`is_nullable=NO`×3） | ✅ |
| `uq_settlements_account_condition` 存在 | ✅ |
| 两表 + 两触发器存在 | ✅ |
| app_role 权限 = INSERT+SELECT（无 UPDATE/DELETE） | ✅ |
| 空表 `down.sql` | ✅ 成功，condition_id 列消失 |
| 造 1 行 events 后 `down.sql` | ✅ 正确 RAISE「0006 down 被拒绝」，数据完好（events=1，表仍存） |
| 触发器拦 UPDATE/DELETE（events + resolutions 各用真实行验证） | ✅ 均 RaiseException |
| `python db/tests/test_migration_checksums.py` | ✅ match manifest（0005/0006 已入） |

**演练后状态**：0006 已回退（`trading` 现为 migration 1–5、零数据），**0006 未留在库上**——因 0006 尚未接入 `ensure_schema`，旧代码写 NOT NULL 列会失败，须与 Rust 改造同批启用（与 OpenCode §4 判断一致）。

## 三、新登记 Finding（阻塞后续 Rust 改造，不阻塞本次迁移复审）

| Finding | 严重度 | 说明 |
|---|---|---|
| **T11-G3-001** | P1 | `src/fast/settlement_identity.rs` 工作副本 **DACL 损坏**（os error 5，拒绝访问），sandbox-cli 二次发作；文件已 commit（`e36c54e`）且 `git show HEAD:` 可读，但工作树需 takeown/icacls 修复后 OpenCode 方可继续编辑。**修复前阻塞 settlement_repo 引用该模块的后续开发** |

## 四、结论与边界

- 0005：**通过**（迁移 + 代码 + 测试一致）。
- 0006 迁移 + 回滚演练：**通过**（schema 正确、门禁 fail-closed 实测有效、checksum 一致）。
- **不产生 G5 终结论**：Rust 主体未交付；**不关闭 P0-03 / 任何 Finding**；`LIVE = NO-GO` 不变。
- 建议：OpenCode 继续 G3 剩余交付（settlement_repo 显式锁定、condition_resolution、生产者、0006 接线 + §3 全表测试）；提交后审计方做 G4 复跑 + G5 全量复审。
