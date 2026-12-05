# Phase 3 / MT-P3-03 实施报告：Settlement D1 持久化事务

- **报告日期**：2026-10-29
- **分支 / HEAD**：`feature/trading-database` / `fe53960d232ac9b1738d68a75f48ccf31cc8708c`（本次未新增提交）
- **任务**：MT-P3-03（Settlement D1 事务、`apply_settlement` 错误传播、DB / FillLedger / 日 PnL 一致性）
- **实施者状态声明**：`MT-P3-03 = FIXED — PENDING INDEPENDENT REVIEW`
- **整体上线状态**：🔴 **`LIVE NO-GO` 不变**；`P0-RISK-001 = PARTIAL`；`P0-RISK-004` 未 `VERIFIED/CLOSED`
- **报告性质**：**实施者自证**，不构成独立验收；本报告**未**将任何 Finding 标记为 `VERIFIED` / `CLOSED`

> 审阅提示：本报告刻意区分「代码级已实现」「真实 PG 已验证」「运行期已接线」「仍未完成」四类事实。
> 其中 **生产 `settlement_id` 未定**、**FillProjectionRepo 未接线**、**启动恢复门禁未实现** 三项使本任务**不能**被表述为生产闭环。

> **2026-10-30 复审更新（重要）**：独立审查已登记两套清单 —— 任务级 4 项 P0 / 7 项 P1（`BUG_TRACKER.md` **§二-K**，归档 `docs/PHASE3_CODE_REVIEW_2026-10-30.md`）与文件级 39 项（P0 **8** / P1 **22** / P2 **9**，`§二-L`，归档 `docs/PHASE3_FOUR_FILE_FINDINGS_2026-10-30.md`）。
> 本报告的 `FIXED` 仅为实施者声明，**禁止据此验收或关闭**；§11.2 中多项“已知局限”已被审查升级为正式条目（如并发隔离 → `RV-003`/`FR-002`、日 PnL 未接运行期 → `RV-004`/`RV-011`、`warn!` 后返回成功 → `SVC-01`）。

---

## 1. 结论摘要

| 项 | 结果 |
|---|---|
| D1 原子事务（`settlements` + `accounting_effects` + `fills`） | 已实现，真实 PG 17.11 集成测试通过（10 项） |
| `(account_id, settlement_id)` 幂等 / 冲突 | 已实现；重复请求 `AlreadyApplied`，内容冲突 `Conflict` 且不覆盖 |
| Preview → COMMIT → 内存 commit → `report_pnl` | 已实现；COMMIT 前无不可逆内存修改 |
| COMMIT 结果不确定 | 查询 `(account_id, settlement_id)` 判定；无法判定 → Halt + `Uncertain` |
| `apply_settlement` 错误传播 | 改为 `Result<SettlementOutcome, SettlementError>`；消费者显式处理 `Err`，不再丢弃 |
| 持久化 Halt | `settlement_gate_state` 读写 + 启动恢复（读取失败 fail-closed） |
| 新增独立 Settlement spool | **未新增**；重试复用 `settlements(PENDING/RETRYABLE)` |
| `0001_init.up.sql` | **未修改** |
| 生产 D1 结算 | **仍 fail-closed**：无生产 `settlement_id` 即 Halt，不落库 |
| 全量测试 | **455 passed / 1 ignored**，exit 0 |
| `clippy` | exit 0（21 lib warnings + 19 duplicates，均为既有基线） |
| `fmt --check` | exit 1，**73 hunk**（与基线一致，无新增） |

---

## 2. 基线与范围

### 2.1 实测基线（2026-10-29）

| 项 | 实测值 |
|---|---|
| 分支 | `feature/trading-database` |
| HEAD | `fe53960d232ac9b1738d68a75f48ccf31cc8708c` |
| 暂存区 | 空 |
| 已修改（未提交，跟踪文件） | 14 个，`+2600 / −192` |
| 未跟踪 | 迁移 0002/0003 四件、`fill_wal.rs`、`fill_projection.rs`、`settlement_repo.rs`、`pg_test_support.rs`、三份 Phase 3 文档（含本报告） |
| 提交 / 推送 | **未执行** |
| 工作区清理 | **未执行**（保留本轮及此前所有未提交草稿） |

### 2.2 硬性约束遵守情况

| 约束 | 遵守 | 证据 |
|---|---|---|
| 不修改 `0001_init.up.sql` | ✅ | `git hash-object` = `git rev-parse HEAD:…`，文件自初始提交后未变 |
| 仅新增迁移 | ✅ | 只新增 `0002_*`、`0003_*` |
| 不新增独立 Settlement spool | ✅ | 仅使用 `settlements` 的 `PENDING/RETRYABLE` + retry 字段 |
| 不硬编码/推导生产 `settlement_id` | ✅ | `SettlementEvent.settlement_id: Option<String>`；缺失即 fail-closed，未生成任何默认值 |
| 结算同步等待 PG COMMIT | ✅ | `apply_settlement_pg` 在 `commit_settlement().await` 返回后才提交内存 |
| `accounting_effects` 为日 PnL 唯一权威 | ⚠️ 部分 | 查询实现并测试（`daily_pnl_utc`）；**运行期 `RiskEngine` 仍为内存累加，尚未由 DB 重建**（见 §11） |
| `pnl_records` 仅审计 | ✅ | 结算路径不写 `pnl_records` |
| 不改 `RiskConfig` / Aggregator / proto / 交易语义 | ✅ | 无相关文件改动；`apply_settlement` 仅改返回类型与内部顺序 |
| 不覆盖用户未提交变更 | ✅ | 未 reset / checkout / 删除任何既有草稿 |
| 不自动关闭 Finding | ✅ | `BUG_TRACKER.md` 仅登记「代码级 FIXED，待独立核验」 |

---

## 3. 文件清单

### 3.1 新增文件

| 文件 | 行数 | 作用 |
|---|---|---|
| `polymarket-rust/polymarket-rust/src/fast/settlement_repo.rs` | 1290（实现 814 / 测试 476） | `SettlementRepo`：D1 事务、幂等/冲突、COMMIT 歧义查询、重试/死信、日 PnL 聚合、持久 Halt |
| `polymarket-rust/polymarket-rust/src/fast/pg_test_support.rs` | 39 | PG 集成测试共享 schema 初始化（单 `OnceCell`，避免并发 `DROP SCHEMA` 互毁） |
| `db/migrations/0002_m2_settlement_d1.up.sql` | 35 | settlement 重试字段 + `settlement_gate_state` |
| `db/migrations/0002_m2_settlement_d1.down.sql` | 12 | 对应回滚 |
| `db/migrations/0003_m3_fill_projection.up.sql` | 20 | `fills.source/exchange_trade_ts/fee_rate_bps` + CHECK |
| `db/migrations/0003_m3_fill_projection.down.sql` | 10 | 对应回滚 |
| `docs/PHASE3_MT-P3-03_IMPLEMENTATION_REPORT_2026-10-29.md` | 本文件 | 实施报告 |

> `0002` / `0003` 与 `fill_wal.rs` / `fill_projection.rs` 的初始版本来自 MT-P3-01/02；本轮仅做 MT-P3-03 所需增量（`settlement_gate_state`、`settlement_repo`、共享测试 schema）。

### 3.2 修改文件（跟踪）

> 下表 `+/−` 为**相对 HEAD 的累计差异**，包含 MT-P3-01/02 已存在但未提交的草稿；MT-P3-03 仅在其上增量修改。

| 文件 | 变更 | 说明 |
|---|---|---|
| `src/grpc/service.rs` | +832 / −63 | `SettlementOutcome`/`SettlementError`、PG 路径、Halt、消费者错误处理、6 项新测试 |
| `src/fast/fill_records.rs` | +167 | `preview_settlement_fills`（只读）、`FillLedgerCommitError: Display` |
| `src/fast/market_events.rs` | +427 / −60 | `SettlementEvent.settlement_id`、`mark_settled_with_identity`（其余为 MT-P3-01 分页增量） |
| `src/bin/server.rs` | +38 | 可选挂载 `SettlementRepo`；启动读取持久 Halt |
| `src/fast/mod.rs` | +5 | 模块导出 |
| `src/fast/order_state.rs` | +103 | MT-P3-02 的方向持久化（前序轮） |
| `Cargo.toml` / `Cargo.lock` | +2 / +338−51 | `deadpool-postgres` 等依赖（前序轮） |
| `db/tests/test_trading_schema.py` | +87 / −8 | 应用 0002/0003 的 schema 测试（前序轮） |
| `db/migrations/CHECKSUMS.txt` | +4 | 登记 0002/0003 真实 SHA-256 |
| `BUG_TRACKER.md` / `MASTER_TASKS.md` | +297 / +272 | 状态与实施记录（不关闭 Finding） |
| `docs/design/*.md` | +28 / −9 | DCR / 集成计划约束同步（前序轮） |

---

## 4. 设计决策

### D1. 单一事务，`COMMIT` 是唯一持久化边界

`settlements`、`accounting_effects`、`fills` 在同一 `deadpool_postgres` 事务内写入；任一步失败整笔回滚。COMMIT 成功之前，内存 `FillLedger` 与 `RiskEngine` 不得发生不可逆变化。

### D2. 幂等身份 = `(account_id, settlement_id)`

- 首次：`INSERT settlements … ON CONFLICT DO NOTHING` → 写 `accounting_effects` → `settlements` 置 `ACCOUNTED` → 结算 `fills` → COMMIT。
- 重复且内容一致：返回 `AlreadyApplied`，**不写第二笔 effect**。
- 内容冲突（`token_id`/`outcome`/`settlement_ts`/`pnl_delta` 任一不一致）：返回 `Conflict`，**不覆盖**既有 effect。
- 并发重复：依赖唯一约束与事务隔离，测试验证只有一次 `Applied`。

### D3. 不猜测生产身份

`settlement_id` 作为 Rust 内部字段 `SettlementEvent.settlement_id: Option<String>` 传入；`mark_settled()` 以 `None` 委托新方法 `mark_settled_with_identity()`。
PG 模式要求非空 `settlement_id`，缺失 → `IdentityUnavailable` + 持久化 Halt + **不写 DB**。在 POC-3 确定生产身份前，这是**故意的 fail-closed**，不是缺陷。

### D4. Preview 只读，Commit 校验一致性

`FillLedger` 新增：

- `preview_settlement_pnl(token_id, outcome)`：只读计算待结算笔数与 PnL；
- `preview_settlement_fills(token_id)`：只读返回待结算 `FillRecord`（顺序不保证）；
- `commit_settlement(..., expected_count, expected_pnl)`：若 Preview 与 Commit 间集合/PnL 变化 → `PreviewMismatch`，不局部修改内存。

### D5. `AlreadyApplied` 不重复计 PnL

DB 已 `ACCOUNTED` 时（典型：COMMIT 成功但响应丢失、进程重启后重放），只补齐内存 `Settled` 状态，**不再调用 `report_pnl`**，避免日 PnL 双计。返回值标记 `already_applied = true`。

### D6. COMMIT 歧义必须“查”而不是“重记账”

`CommitPolicy::AmbiguousOnce`（测试注入）模拟“服务端已 COMMIT、客户端收到错误”。调用方必须：

1. `query_state(account_id, settlement_id)`；
2. `Accounted` → 按 DB 的 `pnl_delta` 幂等恢复内存，不重复 `report_pnl`；
3. 非 `Accounted` → 尽力 `mark_retryable` + Halt + `Persistence{retryable:true}`；
4. 查询本身失败 → Halt + `Uncertain`。

### D7. 持久化 Halt 与 `TradingGate` 单向映射

- `persist_halt(account, reason, source)`：`settlement_gate_state` UPSERT，`halted=true`，清空 `cleared_*`。
- `load_gate_state(account)`：启动读取；`halted=true` → `TradingGate::halt(...)`。
- `clear_halt(account, actor)`：**必须**非空 actor，记录 `cleared_by/cleared_at`，且只清除 `halted=true` 的行。
- `TradingGate::reconcile_complete` 在 `Halted` 时早退，因此普通对账**不会**把持久化 Halt 恢复成 Ready。

### D8. 错误分类而非“统一告警”

`SettlementError` 分为 `InvalidInput` / `IdentityUnavailable` / `UnresolvedFillIdentity` / `Conflict` / `Persistence{retryable}` / `Uncertain` / `LedgerCommit`。`is_fatal()` 仅对 `InvalidInput` 返回 `false`（输入错误不改风控状态），其余一律 fail-closed。

### D9. 测试故障注入限于仓储层

`CommitPolicy` 是 `SettlementRepo` 的进程内策略（生产默认 `Os`）。它使“已提交但客户端报错”可被确定性测试，但也意味着**测试接缝存在于生产二进制**（见 §11 残留风险）。

### D10. 共享 PG 测试 schema

所有 PG 测试通过 `pg_test_support::ensure_schema(pool)` 单次初始化（`DROP SCHEMA public CASCADE` + 应用 0001/0002/0003）。此前各模块各自 `DROP SCHEMA` 会导致并行测试互毁。

---

## 5. D1 结算流程

### 5.1 正常路径

```
MarketEvent::Settlement(evt)
   │  evt.settlement_id = Some(sid)          ← 生产接线缺失（见 §10）
   ▼
ExecutionService::apply_settlement_with_id (入口校验)
   │  非法 outcome / ts=0 / 未来 ts → Err(InvalidInput)，不 Halt
   ▼  settlement_repo 存在
apply_settlement_pg
   │
   ├─ 1. settlement_id 缺失 → persist_halt + Err(IdentityUnavailable)
   ├─ 2. PREVIEW（只读）
   │      preview_settlement_pnl(token)
   │      preview_settlement_fills(token)
   │      → 逐笔补齐 client_order_id + direction；缺失 → Halt + Err(UnresolvedFillIdentity)
   │         （此前不写任何 DB 行）
   ├─ 3. D1 事务
   │      BEGIN
   │        INSERT settlements(...) ON CONFLICT DO NOTHING
   │        SELECT accounting_effects 冲突检查（不一致 → Conflict，回滚）
   │        INSERT accounting_effects(...)
   │        UPDATE settlements SET status='ACCOUNTED', pnl_delta, accounting_effect_id
   │        INSERT fills ... ON CONFLICT DO NOTHING（首次插入才累加 orders 聚合）
   │        UPDATE fills SET status='settled', settled_at
   │      COMMIT  ← 唯一 durable 边界
   ├─ 4. FillLedger::commit_settlement(expected_count, expected_pnl)
   │      失败 → Halt + Err(LedgerCommit)（DB 已提交，需人工/恢复处置）
   └─ 5. report_settlement_pnl(...)
          同 UTC 日 → RiskEngine::report_pnl；跨日迟到 → warn 跳过；
          日期转换失败/未来日 → Halt（保持既有语义）
```

### 5.2 幂等重放

| DB 状态 | 内存状态 | 行为 |
|---|---|---|
| `ACCOUNTED`，内容一致 | 已 `Settled` | `AlreadyApplied`；幂等更新内存失败仅 `warn`；**不重复** `report_pnl` |
| `ACCOUNTED`，内容冲突 | 任意 | `Conflict` + Halt；不覆盖 |
| `Missing` | 有 `Filled` | 正常 D1 写入 |
| `Missing` | 无 `Filled` | `noop`（不写 DB） |
| `PENDING/RETRYABLE/FAILED` | 有 `Filled` | 继续走 D1；`UPDATE ... WHERE status <> 'ACCOUNTED'` 允许推进 |

### 5.3 COMMIT 歧义

| 查询结果 | 行为 |
|---|---|
| `Accounted{pnl}` | 内存幂等恢复；返回 `already_applied=true`，PnL 取 DB 值 |
| `Pending/Retryable/Failed/Missing` | `mark_retryable`（尽力）+ Halt + `Persistence{retryable:true}` |
| 查询失败 | Halt + `Uncertain` |

---

## 6. 错误与 Halt 处理矩阵

| 场景 | 返回 | Halt | DB 状态 |
|---|---|---|---|
| `outcome` NaN/越界、`ts=0`、未来 `ts` | `InvalidInput` | ❌ | 不触碰 |
| 非有限 `pnl_delta` | `InvalidInput` | ❌ | 内存路径已结算，属既有语义 |
| PG 模式缺 `settlement_id` | `IdentityUnavailable` | ✅（持久化） | 不写 |
| 成交缺 `client_order_id` / 方向非 `BUY_YES|BUY_NO` | `UnresolvedFillIdentity` | ✅（持久化） | 不写 |
| 同身份内容冲突 | `Conflict` | ✅（持久化） | 事务回滚，保留原值 |
| PG 不可达 / DB 错误 | `Persistence{retryable:true}` | ✅（持久化） | 事务回滚；`mark_retryable` 尽力 |
| COMMIT 不确定 + 查询未 `ACCOUNTED` | `Persistence{retryable:true}` | ✅ | 可能已提交（由查询判定） |
| COMMIT 不确定 + 查询失败 | `Uncertain` | ✅ | 未知 |
| DB 已 COMMIT、内存提交失败 | `LedgerCommit` | ✅ | **已提交**（需恢复） |
| 消费者收到 `Err` | 记录 `error!`（含 token / settlement_id） | 已由上层 Halt | — |

**Halt 持久化失败**时：内存仍 Halt，仅 `error!` 记录“重启可能丢失”。这是 best-effort，见 §11。

---

## 7. 持久化 Halt 与启动恢复

`src/bin/server.rs`：

1. `TRADING_DATABASE_URL` 非空 → 构建 `SettlementRepo` 并 `service.set_settlement_repo(...)`；
2. 读取 `settlement_gate_state`（`account_id = wallet_address.to_lowercase()`）：
   - `halted=true` → `trading_gate.halt("持久化 Halt 恢复: <reason> (source=…)")`；
   - 读取失败 → `trading_gate.halt("读取持久化 Halt 失败（FAIL-CLOSED）")`；
3. 之后才进入 `FastExecutor` 初始化与启动对账；
4. `TradingGate::reconcile_complete` 在 `Halted` 时早退 → 普通对账不会清除 Halt。

未配置 `TRADING_DATABASE_URL` 时：仅 `warn!` 并保持内存模式（**非生产路径**）。

---

## 8. 迁移与回滚风险

### 8.1 `0002_m2_settlement_d1`

- `settlements` 增加 `attempt_count`（`NOT NULL DEFAULT 0`）、`next_attempt_at`、`last_error`（`NOT NULL DEFAULT ''`）+ 非负 CHECK + 部分索引 `(next_attempt_at) WHERE status IN ('PENDING','RETRYABLE')`。
- 新建 `settlement_gate_state`（`account_id` 主键；`halted` 时要求 `reason <> '' AND halted_at IS NOT NULL`）。
- 风险：`ALTER TABLE … ADD COLUMN … DEFAULT` 需 `ACCESS EXCLUSIVE` 锁；PG 11+ 常量默认不重写表，但**仍会短暂阻塞**写入。生产执行需窗口与锁超时策略。

### 8.2 `0003_m3_fill_projection`

- `fills` 增加 `source`（`NOT NULL DEFAULT 'wal_projection'`）、`exchange_trade_ts`、`fee_rate_bps` + `source` CHECK。
- 风险：既有历史行会被统一标为 `wal_projection`，**可能语义失真**（历史来源可能是 `exchange_poll`）。当前 `fills` 生产未启用，影响有限，但迁移前应确认无历史数据。

### 8.3 回滚风险

| Down 迁移 | 数据/状态影响 |
|---|---|
| `0002.down` | 删除 `settlement_gate_state` → **丢失持久化 Halt 闩锁**；删除 retry 字段 → 丢失重试元数据。回滚前必须确认无 `halted=true`，否则回滚即“静默解除 Halt” |
| `0003.down` | 删除 `source/exchange_trade_ts/fee_rate_bps` → 丢失成交来源与费用审计信息，不可恢复 |

### 8.4 本轮发现的迁移登记问题（**既有问题，未修改**）

1. `db/migrations/CHECKSUMS.txt` 中 `0001_init.up.sql` 的登记值 `7aacb4…` 与工作区实际 SHA-256 `e1402c…` **不一致**；`git hash-object` 证明 `0001` 自初始提交以来未变。即：**登记值本身是错的**，非本轮引入。
2. `0002/0003` 在 `schema_migrations` 中写入的 `checksum` 为占位字符串 `sha256:see-db/migrations/CHECKSUMS.txt`，而非真实哈希。

两项均属迁移完整性校验范畴，**建议由 MT-P3-05 / 迁移审查裁决**；本轮未擅自修正 `0001` 相关登记，也未改变迁移内容。

---

## 9. 测试证据

### 9.1 环境

| 项 | 值 |
|---|---|
| OS | Windows（win32），`x86_64-pc-windows-msvc` |
| PostgreSQL | 17.11（嵌入式发行包），`127.0.0.1:55433`，`initdb --locale=C --encoding=UTF8 -A trust` |
| DSN | `postgresql://postgres@127.0.0.1:55433/postgres`（经 `TRADING_DATABASE_URL` 注入） |
| 备注 | `testing.postgresql` 在本机因中文 locale / 临时目录问题 `initdb` 失败；`postgres.exe` 拒绝以管理员令牌运行，故用受限令牌（`runas /trustlevel:0x20000`）启动 |
| `PROTOC` | `C:/Users/32389/tools/protoc/bin/protoc.exe` |

### 9.2 定向测试（均 exit 0）

```powershell
$env:TRADING_DATABASE_URL="postgresql://postgres@127.0.0.1:55433/postgres"
cargo test --target x86_64-pc-windows-msvc settlement_repo -- --nocapture
```

`test result: ok. 10 passed; 0 failed; 0 ignored`（2.03s）

| 测试 | 覆盖 |
|---|---|
| `test_first_settlement_writes_effect_settlement_and_fill` | 首笔三表写入 + fill `settled` |
| `test_duplicate_settlement_is_idempotent_and_conflict_rejected` | 重复幂等；同身份异 PnL 冲突不覆盖 |
| `test_concurrent_duplicate_settlement_exactly_one_effect` | 并发重复仅一笔 effect |
| `test_mid_transaction_failure_rolls_back_everything` | 中途冲突 → effect 与 settlement 均无残留 |
| `test_ambiguous_commit_is_recoverable_by_query` | COMMIT 已成功但报错 → 查询确认 → 重试幂等 |
| `test_daily_pnl_uses_accounting_effects_only` | 按 UTC 日聚合；跨日分离 |
| `test_retryable_and_failed_are_persisted` | `ACCOUNTED` 不被 `RETRYABLE` 覆盖；`FAILED` + `system_events(critical)` |
| `test_persisted_halt_restore_and_controlled_clear` | Halt 持久化、空 actor 拒绝清除、授权清除记录 `cleared_by` |
| `test_missing_direction_rejected_before_db_write` | 缺方向 → `FillIdentity`，DB 无行 |
| `test_pg_unavailable_is_reported` | 连接失败 → `Unavailable` |

```powershell
cargo test --target x86_64-pc-windows-msvc fill_projection -- --nocapture
```
`test result: ok. 5 passed; 0 failed`（2.06s；验证共享 schema 初始化未破坏投影测试）

```powershell
cargo test --target x86_64-pc-windows-msvc mt_p3_03 -- --nocapture
```
`test result: ok. 6 passed; 0 failed`（6.13s）

| 测试 | 覆盖 |
|---|---|
| `test_mt_p3_03_invalid_input_returns_err_without_halt` | `InvalidInput` 且 Gate 保持 `Ready` |
| `test_mt_p3_03_legacy_in_memory_path_still_works` | 未挂 Repo 时旧路径不回归 |
| `test_mt_p3_03_missing_identity_fails_closed_and_persists_halt` | 缺身份 → Halt（内存 + DB） |
| `test_mt_p3_03_unresolved_direction_fails_closed` | 缺方向 → `UnresolvedFillIdentity`，DB `Missing` |
| `test_mt_p3_03_pg_happy_path_and_idempotent_replay` | COMMIT 后内存才 `Settled`；DB `ACCOUNTED`；重放不重复累计日 PnL |
| `test_mt_p3_03_pg_unavailable_propagates_and_halts` | `Persistence{retryable}` + Halt |

### 9.3 全量测试

```powershell
cargo test --target x86_64-pc-windows-msvc
```
**exit 0**：

| 目标 | 结果 |
|---|---|
| lib | 432 passed / 1 ignored |
| bin | 4 passed |
| `p0_production_validation` | 18 passed |
| doctest | 1 passed |
| **合计** | **455 passed / 1 ignored / 0 failed** |

### 9.4 静态检查

```powershell
cargo clippy --all-targets --target x86_64-pc-windows-msvc
```
**exit 0**；`lib` 21 warnings、`lib test` 19（全部为重复项）、`example latency_bench` 1 —— **均为既有基线，无新增**。
本轮曾引入 1 个 `unused_mut`（测试代码），已删除并复跑确认归零。

```powershell
cargo fmt --check
```
**exit 1**，73 个 diff hunk —— 与 2026-10-23 基线 **73 完全一致，无新增**（预存基线失败，按 §7.3 约定不借机扩大整改）。

```powershell
git diff --check
```
**exit 0**（无空白错误）。

### 9.5 未运行 / 不可替代项

| 项 | 状态 |
|---|---|
| `python -m pytest -q` | **本轮尝试失败（环境，非代码）**：`testing.postgresql` fixture 的 `initdb` 在本机报 `could not find suitable text search configuration for locale "Chinese (Simplified)_China.936"` + 临时目录 `File exists`，全部为 fixture `ERROR`，无有效用例结果。2026-10-23 的 175 passed 仅为历史参考，**不作为本轮证据**。详见 §9.6 |
| 真实进程崩溃后重启恢复 | **未验证**（仅模拟 COMMIT 歧义 + 仓储级 Halt 读取） |
| 真实 CLOB / Data API 分页与 `feeRateBps` | **未验证** |
| 生产 PG / 生产迁移 | **未执行** |
| 前端 / gRPC 端到端 | 本轮未改 proto，未回归 |

### 9.6 `pytest` 环境阻塞（原始证据）

```text
# Rust 侧不受影响（使用独立 PG 实例 127.0.0.1:55433）
python -m pytest -q   → exit 1
RuntimeError: initdb failed: b'initdb: could not find suitable text search
configuration for locale "Chinese (Simplified)_China.936"
initdb: error: could not create directory "...\tmpXXXX\data": File exists'
  at testing/postgresql.py:86
```

- 原因：仓库 fixture 直接调用 `testing.postgresql.Postgresql()`，其 `initdb` 参数未包含 `--locale=C`；Windows 中文系统 locale 下 `initdb` 拒绝初始化，另有临时目录残留导致 `File exists`。
- 已尝试：`LC_ALL=C` / `LANG=C` / 全新 `TEMP` 目录，仍失败（`initdb` 在 Windows 下取系统 locale）。
- 结论：**环境阻塞**，与本轮 Rust/迁移改动无关；不修改 Python fixture（避免超范围变更）。Rust 侧 PG 集成测试改用独立实例 `127.0.0.1:55433`，不受此阻塞。
- 影响：Python 迁移正/反向测试本轮**未获得有效证据**；不得引用历史结果替代。

---

## 10. 生产接线状态

| 组件 | 代码级 | 运行期接线 | 结论 |
|---|---|---|---|
| `SettlementRepo` | ✅ | ✅ `TRADING_DATABASE_URL` 存在时挂载；缺失仅内存 | 可选接线 |
| `settlement_id` 生产来源 | ✅ 字段/入口 | ❌ **无生产者**（`mark_settled_with_identity` 无调用方，`SettlementEvent` 一律 `None`） | **生产结算必然 Halt**（POC-3 阻塞） |
| D1 写入 | ✅ | ⚠️ 仅当 `settlement_id` 存在 | 生产不写入 |
| 持久 Halt 写入 | ✅ | ✅ 结算故障路径 | 可用 |
| 持久 Halt 启动恢复 | ✅ | ✅ `server.rs` 启动读取 | 可用 |
| `clear_halt` | ✅ | ❌ 无运维/管理入口 | 需人工代码介入 |
| `mark_failed`（死信） | ✅ | ❌ 无运行时调用方（无重试守护） | 未接线 |
| `daily_pnl_utc` | ✅ | ❌ 未接入 `RiskEngine` 重建/校验 | 日 PnL 仍内存权威 |
| `FillProjectionRepo` | ✅ | ❌ 未挂载 | MT-P3-04 |
| `fill_ingest_state` 水位 | ❌ | ❌ | MT-P3-04 |
| 启动 `Ready` 门禁（WAL/PG/对账） | ❌ | ❌ | MT-P3-04 |

---

## 11. 未完成事项与剩余风险

### 11.1 阻断生产放行

1. **生产 `settlement_id` 未定**（POC-3）→ 生产 D1 结算 fail-closed，属预期行为，但使「结算持久化」在生产不可用。
2. **启动恢复门禁未实现**（MT-P3-04）：WAL 重放、PG 投影补齐、未完成 Settlement 处理、`accounting_effects` 重建日 PnL、完整性未知时禁止 `Ready`。
3. **`FillProjectionRepo` 未接线**：WAL → PG 投影未在运行时发生，D1 中的 `fills` 仅由结算路径补写。

### 11.2 已知实现局限（需审查判断是否接受）

| 编号 | 局限 | 影响 |
|---|---|---|
| R1 | `CommitOutcome::Applied.fills_updated` 统计的是**处理的成交条数**，非“新插入条数”（`ensure_fill_settled` 恒返回 1） | 仅影响日志/返回值语义，不影响 DB 幂等 |
| R2 | 同一进程内对同一 token 的并发结算**无显式串行化**；`FillLedger::commit_settlement` 的 Preview 一致性检查会失败并 Halt | fail-closed，但可能“误 Halt”；建议后续加 per-token 互斥 |
| R3 | `mark_retryable` 在“事务从未提交”时可能更新 0 行（`settlements` 行不存在），不自动生成持久重试队列 | 该场景依赖 Halt + 后续恢复/重放发现；非静默成功 |
| R4 | `halt_persisted` 写库失败仅记录日志（内存已 Halt） | 重启可能丢失 Halt；需 MT-P3-04 增加启动完整性阻断 |
| R5 | `daily_pnl_utc` 已实现但未参与运行期 PnL | `accounting_effects` 尚非**运行期**日 PnL 权威，仅持久化记录 |
| R6 | `CommitPolicy` 测试注入存在于生产二进制（非 `cfg(test)`） | 生产默认 `Os`；建议后续 `#[cfg(test)]` 化或 feature gate |
| R7 | PG 模式下 `count==0` 且 DB `Pending/Retryable` 时返回 `noop`，不主动重试 | 重试需 MT-P3-04/重试守护 |
| R8 | `orders` UPSERT 对既有订单仅 `updated_at = now()`，不校验 `requested_size`；仅校验 `token/side/direction` | 尺寸差异不会被拒绝；由 fill 聚合保持不超卖 |

### 11.3 与本轮无关但影响验收

- `cargo fmt --check` 仍为 73 hunk 基线失败；`clippy -D warnings` 未启用。
- `pytest` 本轮因 `testing.postgresql` 的 `initdb` 环境问题（中文 locale / 临时目录）无法执行，全部为 fixture `ERROR`，**未获得有效 Python 证据**（见 §9.6）；不得引用 2026-10-23 的 175 passed 替代。
- 迁移登记问题见 §8.4。

---

## 12. Diff 摘要

```text
 14 files changed, 2600 insertions(+), 192 deletions(-)   # 跟踪文件，相对 HEAD 的累计差异
```

> 该累计差异包含 MT-P3-01/02 尚未提交的草稿；因此**不能**将其全部归因于 MT-P3-03。按任务归因的变更见 §3.1 / §3.2 说明。

| 文件 | +/− |
|---|---|
| `src/grpc/service.rs` | +832 / −63 |
| `src/fast/market_events.rs` | +427 / −60 |
| `Cargo.lock` | +338 / −51 |
| `BUG_TRACKER.md` | +297 / −1 |
| `MASTER_TASKS.md` | +272 / −0 |
| `src/fast/fill_records.rs` | +167 / −0 |
| `src/fast/order_state.rs` | +103 / −0 |
| `db/tests/test_trading_schema.py` | +87 / −8 |
| `src/bin/server.rs` | +38 / −0 |
| `docs/design/trading_database_integration_plan.md` | +19 / −9 |
| `docs/design/DCR-001-B2-durable-persistence.md` | +9 / −0 |
| `src/fast/mod.rs` | +5 / −0 |
| `db/migrations/CHECKSUMS.txt` | +4 / −0 |
| `Cargo.toml` | +2 / −0 |

未跟踪新增（本任务相关）：`settlement_repo.rs` 1290 行、`pg_test_support.rs` 39 行、迁移 0002/0003 四件 77 行。
`0001_init.up.sql`：未修改。

---

## 13. 建议的独立审查清单

> 以下为**待核验项**，不是“已通过”声明。

1. [ ] `commit_settlement` 的三表写入是否确实在**单事务**内；中途失败是否无残留（复核 `test_mid_transaction_failure_rolls_back_everything`）。
2. [ ] `(account_id, settlement_id)` 冲突判定字段是否足以防止“同身份不同内容”被静默接受；`pnl_delta` 比较用 NUMERIC 文本相等是否可靠。
3. [ ] `fills` 幂等键 `(platform, account_id, trade_id) WHERE trade_id <> ''` 是否覆盖空 `trade_id` 场景；空 `trade_id` 是否会重复插入。
4. [ ] `orders` 聚合更新在并发/重放下的正确性（`filled_size` 是否可能重复累加）。
5. [ ] Preview 与 Commit 之间是否真的没有任何内存可逆修改；`commit_settlement` 失败时 `FillLedger` 是否保持 `Filled`。
6. [ ] `AlreadyApplied` 是否在所有分支都不重复 `report_pnl`（含 COMMIT 歧义恢复分支）。
7. [ ] 消费者是否仍存在丢弃 `Err` 的旁路（全仓检索 `apply_settlement` 调用点）。
8. [ ] Halt 持久化失败、`mark_retryable` 0 行、`mark_failed` 无调用方 三处是否构成不可接受的“静默降级”。
9. [ ] 启动恢复是否可能在持久 Halt 之后被其它路径 `set_state(Ready)` 覆盖（全仓检索 `set_state`）。
10. [ ] `0002` 回滚删除 `settlement_gate_state` 的运维风险是否已被运行手册覆盖。
11. [ ] §8.4 的迁移校验值问题是否需在本阶段修正。
12. [ ] 本报告 §9 命令能否在当前工作区**复现**（含真实 PG 前提）。

---

## 14. 状态口径（冻结）

- `MT-P3-03`：`FIXED — PENDING INDEPENDENT REVIEW`（实施者声明）。
- `MT-P3-04`：**未批准、未实施**；启动恢复链路**未闭环**。
- `OBS-FILL-05`：代码级 `FIXED`，**待独立验证**，**不得关闭**。
- `OBS-FILL-07`（生产 `settlement_id`）：**未解决**。
- `OBS-FILL-04`（费用口径）：**仍为候选**。
- `P0-RISK-001 = PARTIAL`；`P0-RISK-004` 未 `VERIFIED/CLOSED`。
- 整体：🔴 **`LIVE NO-GO`**。
