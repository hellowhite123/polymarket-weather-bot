# Phase 3 / MT-P3-02 实施报告（Fill 事实源 → PG 投影）

- **分支**：`feature/trading-database`
- **HEAD**：`fe53960d232ac9b1738d68a75f48ccf31cc8708c`
- **日期**：2026-10-23
- **性质**：**实施者证据**，不是独立验收
- **提交状态**：未 commit、未 push
- **数据库**：未执行生产迁移；未启用生产 Settlement 写入
- **总体状态**：🔴 `LIVE NO-GO` 维持

> 本报告只描述本次实际实现与实跑结果。任何 Finding 均**未**标记 `VERIFIED` / `CLOSED`。

---

## 1. 修改文件清单

| 文件 | 状态 | 说明 |
|---|---|---|
| `polymarket-rust/.../src/fast/fill_wal.rs` | 新增 | WAL 格式、`append+fsync`、校验/重放/冲突、轮转、受控清理、对账完整性 |
| `polymarket-rust/.../src/fast/fill_projection.rs` | 新增 | WAL → PG `orders`/`fills` 单事务幂等 UPSERT |
| `polymarket-rust/.../src/fast/order_state.rs` | 修改 | `OrderState.direction`、`set_direction`、`require_direction` |
| `polymarket-rust/.../src/fast/market_events.rs` | 修改 | `poll_trades` 分页/包装/游标/500 边界修复 |
| `polymarket-rust/.../src/fast/fill_records.rs` | 修改 | `has_trade`、`rebuild_from_wal_facts`、Preview/Commit |
| `polymarket-rust/.../src/grpc/service.rs` | 修改 | 下单持久化权威方向；成交先 WAL 后内存 |
| `polymarket-rust/.../src/fast/mod.rs` | 修改 | 导出新模块 |
| `polymarket-rust/.../Cargo.toml` / `Cargo.lock` | 修改 | `deadpool-postgres` + `tokio-postgres`（chrono） |
| `db/migrations/0002_m2_settlement_d1.{up,down}.sql` | 重写 | 移除未批准 `spool_entry_id`；retry 字段 + gate state |
| `db/migrations/0003_m3_fill_projection.{up,down}.sql` | 新增 | `fills` 投影审计字段 + source CHECK |
| `db/migrations/CHECKSUMS.txt` | 修改 | 登记 0002/0003 真实 SHA-256 |
| `db/tests/test_trading_schema.py` | 修改 | 应用 0002/0003；版本/正反向迁移测试 |
| `docs/design/DCR-001-B2-durable-persistence.md` | 修改 | 校准“不新增 Settlement spool” |
| `docs/design/trading_database_integration_plan.md` | 修改 | 同步 Phase 3 范围与 WAL 运维规范 |
| `MASTER_TASKS.md` | 修改 | MT-P3-01/02 = FIXED（待独立审查）+ 实施记录 |

### 1.1 Git 状态

```text
HEAD = fe53960d232ac9b1738d68a75f48ccf31cc8708c
git diff --check 退出码 = 0
```

`git diff --stat`（13 个跟踪文件，`+1514 / -142`）：

```text
 BUG_TRACKER.md                          | 105 ++++-
 MASTER_TASKS.md                         |  96 +++++
 db/migrations/CHECKSUMS.txt             |   6 +-
 db/tests/test_trading_schema.py         |  95 ++++-
 docs/design/DCR-001-...                 |   9 +
 docs/design/trading_database_...md      |  28 +-
 Cargo.lock                              | 389 +++++++---
 Cargo.toml                              |   2 +
 fast/fill_records.rs                    | 145 +++++++
 fast/market_events.rs                   | 469 ++++++++++++++---
 fast/mod.rs                             |   2 +
 fast/order_state.rs                     | 103 +++++
 grpc/service.rs                         | 207 +++++++-
```

> 新增文件在本次为未跟踪（`??`），不包含在 `git diff` 中；完整 diff 请用 `git diff` + 直接查看新增文件。

---

## 2. 迁移内容与回滚风险（MT-P3-02-02）

### 2.1 `0002_m2_settlement_d1`

**up**

- `settlements` 新增：`attempt_count`、`next_attempt_at`、`last_error`
- 约束：`attempt_count >= 0`
- 索引：`idx_settlements_retry_due (next_attempt_at) WHERE status IN ('PENDING','RETRYABLE')`
- 新表 `settlement_gate_state`：
  - 字段：`account_id`、`halted`、`reason`、`source`、`halted_at`、`cleared_at`、`cleared_by`、`updated_at`
  - CHECK：`NOT halted OR (reason <> '' AND halted_at IS NOT NULL)`
- 登记 `schema_migrations (2, 'm2_settlement_d1')`

**关键清理**：删除未经批准的 `spool_entry_id`。
依据：Round 06 裁决 11「暂不新增独立 Settlement spool」，重试统一复用 PG `settlements` 状态表。

**down**：删表、索引、约束、列，并删除 `schema_migrations` v2。

### 2.2 `0003_m3_fill_projection`

**up**

- `fills` 新增：
  - `source TEXT NOT NULL DEFAULT 'wal_projection'`
  - `exchange_trade_ts TIMESTAMPTZ`
  - `fee_rate_bps NUMERIC(10,4)`
- CHECK：`source IN ('exchange_poll','exchange_recovery','wal_projection','manual')`
- 登记 `schema_migrations (3, 'm3_fill_projection')`

**down**：删约束、列，并删除 `schema_migrations` v3。

### 2.3 回滚风险与备份要求

| 风险 | 说明 |
|---|---|
| `0002` down | 删除 retry 与 gate 状态；生产一旦写入，回滚前必须备份 |
| `0003` down | 删除 fill 来源/时间/费率审计列；不影响 `trade_id` 唯一性 |
| 顺序 | `0001` down 必须在 `0003 → 0002` 之后执行 |
| WAL | 删列不删 WAL；回滚前须确认未投影事实已取证或已完成投影 |
| `0001_init` | **未修改**，符合冻结约束 |

---

## 3. 订单方向持久化（MT-P3-02-01）

### 3.1 数据来源与传递路径

```text
gRPC AggregatedOrder.direction (BUY_YES / BUY_NO)
        │
        ▼
direction_to_db_direction()  ← 未知方向 → Err（fail-closed）
        │
        ▼
OrderStore::set_direction(client_order_id, direction)
        │  └─ 订单不存在 / 方向冲突 → Err（不覆盖、不默认）
        ▼
on_market_trade → FillFact.direction
        │  └─ 缺失保持 None
        ▼
FillProjectionRepo::project → 缺失 → MissingDirection（拒绝投影）
```

### 3.2 行为约束

- 下单时写入方向；写入失败 → 订单标记 `Rejected` 并返回失败，**不继续下单**。
- 同一 `client_order_id` 已有不同方向 → `Err`，**不覆盖**。
- 重启后 `OrderStore` 冷启动，方向缺失 → `require_direction` 返回 `Err`。
- 全链路**没有** `unwrap_or("BUY_YES")` 一类默认值。

### 3.3 测试

| 测试 | 覆盖 |
|---|---|
| `test_order_direction_set_and_require_strict` | 缺失报错；写入；幂等；冲突拒绝覆盖 |
| `test_order_direction_rejects_invalid_missing_order_and_restart_loss` | 非法值 / 订单不存在 / 重启后缺失 |
| `test_order_state_direction_serde_default_is_none` | 旧 JSON 缺字段 → `None` → 报错 |

---

## 4. WAL → PostgreSQL 幂等 UPSERT（MT-P3-02-03）

### 4.1 事务结构

```text
BEGIN
  for each fact:
    1) 校验 fact
    2) 要求 client_order_id + direction（缺失 → Err，整批回滚）
    3) INSERT orders ... ON CONFLICT (platform, client_order_id) DO UPDATE
       RETURNING order_id, token_id, side, direction
       └─ 既有订单 token/side/direction 不一致 → ConflictingOrder
    4) INSERT fills ... ON CONFLICT (platform, account_id, trade_id)
         WHERE trade_id <> '' DO NOTHING
       RETURNING fill_id
       ├─ 插入成功：累加 orders.filled_size（仅此一次）
       └─ 已存在：逐字段比较；不一致 → ConflictingFill
COMMIT
```

### 4.2 幂等与冲突语义

- **幂等键**：`(platform, account_id, trade_id)`（与 0001 部分唯一索引一致）。
- **订单聚合**：只在 fill 首次插入成功时累加，重复投影不重复计数。
- **冲突不覆盖**：`order_id`、`client_order_id`、`exchange_order_id`、`side`、`token_id`、`filled_price`、`size`、`fee` 任一不同 → 拒绝。
- **数值绑定**：`$n::text::numeric`（`tokio-postgres` 对 NUMERIC 无直接 `ToSql`）。
- **批量原子性**：整批单事务；任一失败全部回滚。

### 4.3 真实 PG 集成测试

环境：嵌入式 PostgreSQL 17.11.0（`TRADING_DATABASE_URL`），测试内实际执行 `0001/0002/0003` 迁移。

| 测试 | 断言 |
|---|---|
| `test_projection_inserts_and_is_idempotent` | 首次 `inserted=2`；重复 `inserted=0 / idempotent=2`；`filled_size=15.0` 不重复累加 |
| `test_projection_conflict_rejected_and_batch_atomic` | 改价 → `ConflictingFill`；批量混入冲突 → 全部回滚；既有值不被覆盖 |
| `test_projection_requires_direction_and_client_order_id` | 缺方向 → `MissingDirection`；缺 client id → `MissingClientOrderId`；零写入 |
| `test_projection_pg_unavailable_is_reported` | PG 不可达 → `Unavailable` |
| `test_projection_concurrent_and_restart_replay_no_duplicates` | 并发仅 1 次插入；新连接池重放幂等；`filled_size=7.0` |

---

## 5. 故障处理与一致性边界（MT-P3-02-04）

| 故障 | 语义 | WAL 事实 | 是否可安全重试 |
|---|---|---|---|
| PG 不可达 | `Unavailable` | 保留 | 是 |
| SQL / 约束失败 | `Db`，事务回滚 | 保留 | 是 |
| 冲突事实 | `ConflictingFill` / `ConflictingOrder` | 保留 | 否（需人工/上游纠正） |
| 缺少 client order id | `MissingClientOrderId` | 保留 | 否（需补齐身份） |
| 缺少方向 | `MissingDirection` | 保留 | 否（需补齐方向） |
| 删除 WAL | 仅 `cleanup_projected_archives(durable_projected_seq)` | 归档内 `seq` 已投影才允许 | — |

**未接线说明（如实）**：
`FillProjectionRepo` 目前是可直接调用的 Repo + 真实 PG 集成测试，**尚未接入** `server.rs` 启动/后台流程。
因此**不能声称**生产运行时已完成 WAL → PG 投影。该接线属 **MT-P3-04**。

---

## 6. 实际执行的命令、退出码与结果

| 命令 | 退出码 | 结果 |
|---|---|---|
| `cargo test --target x86_64-pc-windows-msvc --no-run` | 0 | 编译通过 |
| `cargo test ... fill_projection -- --nocapture`（真实 PG） | **0** | **5 passed / 0 failed** |
| `cargo test ... test_order_direction -- --nocapture` | **0** | 2 passed（另有 serde 用例单独命名） |
| `cargo test --target x86_64-pc-windows-msvc`（含 PG） | **0** | lib 416 + bin 4 + p0 18 + doctest 1 = **439 passed / 1 ignored** |
| `cargo clippy --all-targets --target x86_64-pc-windows-msvc` | **0** | 0 error；**21** lib warnings（与基线一致，无新增） |
| `cargo fmt --check` | **1** | **73 hunk**（与基线 73 一致，**无新增**） |
| `python -m pytest -q` | **0** | **175 passed**（DB schema 49 项，含 0002/0003 正反向迁移） |
| `git diff --check` | **0** | 无空白/冲突错误 |

> 未执行：生产数据库迁移、生产 Settlement 写入、真实 CLOB / Data API 调用（`feeRateBps` 语义仍未验证）。

### 6.1 测试过程中发现并修复的问题

| 问题 | 处理 |
|---|---|
| Windows `append(true)` 下 `set_len` 回滚被拒绝 | 改为 `read+write` + 显式 `seek`，失败时精确截断 |
| `tokio-postgres` 对 NUMERIC 参数无法序列化 `String` | 全部改为 `$n::text::numeric` |
| `direction_to_db_direction` 触发 `result_large_err` | 返回 `String` 错误，调用处映射为 `Status` |
| 新增代码 8 个 fmt hunk | 按 rustfmt 建议手工修正，回到基线 73 |

---

## 7. 未完成事项、剩余风险、下一阶段依赖

### 7.1 未完成

1. `fill_projection` 未接入 `server.rs` 启动/后台投影（**MT-P3-04**）。
2. `fill_ingest_state` 水位持久化表尚未建立（**MT-P3-04**）。
3. `SettlementAccountingRepo` / D1 事务 / `apply_settlement` 错误通道（**MT-P3-03**）。
4. `settlement_gate_state` 尚无读写代码（**MT-P3-03/04**）。
5. 真实交易所 `feeRateBps` 与实际费用关系未验证（`OBS-FILL-04` 保持候选）。

### 7.2 剩余风险

- 生产 `settlement_id` 未确定（POC-3），PG 结算写入仍禁用。
- 冷启动 Fill 恢复**仅单测层验证**（WAL 重放），启动门禁未接线，不能声称闭环。
- `poll_trades` 分页仅用 wiremock 验证，未用真实 API 确认包装与游标语义。
- 投影无运行时调用者，不得声称生产已投影。

### 7.3 下一阶段依赖

| 阶段 | 依赖本阶段产物 |
|---|---|
| MT-P3-03 | `FillProjectionRepo` 的 UPSERT 语义、`fills` 迁移 |
| MT-P3-04 | `order_state.direction`、WAL 重放、`fill_projection`、`settlement_gate_state` |

---

## 8. 状态与声明

- `MT-P3-01` / `MT-P3-02`：**FIXED（待独立审查）**，未 `VERIFIED` / `CLOSED`。
- `OBS-FILL-03`（分页）、`OBS-FILL-06`（方向）：代码级已修复，**待独立验证**后定级。
- `P0-RISK-001` 保持 **PARTIAL**。
- `P0-RISK-004` 未 `VERIFIED` / `CLOSED`。
- 整体 **LIVE NO-GO**。
- 本阶段**未提交、未 push、未执行生产迁移、未启用生产 Settlement**。

**第三阶段实施到此结束；等待独立审查与报告复核后再决定是否进入 MT-P3-03。**
