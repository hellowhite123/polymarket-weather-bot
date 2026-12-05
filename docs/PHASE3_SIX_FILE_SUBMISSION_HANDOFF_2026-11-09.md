# Phase 3 六文件整改 — 提交与送审交接单

- **日期**：2026-11-09
- **分支 / HEAD**：`feature/trading-database` / `fe53960`
- **提交状态**：**未提交**（本交接单生成时）
- **总体状态**：🔴 **LIVE NO-GO**
- **口径**：实施者自证；未标记 `VERIFIED` / `CLOSED`

> 用途：统一提交与送审前的范围确认、证据引用、状态口径与复审重点。
> 提交后请把 commit hash 回填到本单与三份 Batch 报告。

---

## 1. 提交范围

### 1.1 代码（新增）

| 文件 | 说明 |
|---|---|
| `polymarket-rust/polymarket-rust/src/fast/fill_identity.rs` | 成交身份规范化、字段级精度、Fill Set Digest（P0-01 基础） |
| `polymarket-rust/polymarket-rust/src/fast/settlement_repo.rs` | Settlement D1 事务、AlreadyApplied 校验、Halt 持久化、重试/死信 |
| `polymarket-rust/polymarket-rust/src/fast/startup_gate.rs` | 部署环境、必需步骤、WAL 装配与启动门禁 |
| `polymarket-rust/polymarket-rust/src/fast/fill_wal.rs` | Fill WAL（append+fsync、校验、replay、完整性） |
| `polymarket-rust/polymarket-rust/src/fast/fill_projection.rs` | WAL → PG 投影 |
| `polymarket-rust/polymarket-rust/src/fast/pg_test_support.rs` | 真实 PG 测试共享 schema 初始化 |

### 1.2 代码（修改）

```text
src/bin/server.rs
src/fast/executor.rs
src/fast/fill_records.rs
src/fast/market_events.rs
src/fast/mod.rs
src/fast/order_state.rs
src/fast/state_sync.rs
src/grpc/service.rs
Cargo.toml
Cargo.lock
```

### 1.3 迁移与 DB 测试

```text
db/migrations/0002_m2_settlement_d1.up.sql
db/migrations/0002_m2_settlement_d1.down.sql
db/migrations/0003_m3_fill_projection.up.sql
db/migrations/0003_m3_fill_projection.down.sql
db/migrations/CHECKSUMS.txt
db/tests/test_trading_schema.py
```

> `0001_init.up.sql` **未修改**。

### 1.4 文档

```text
docs/PHASE3_SIX_FILE_BATCH_A_REPORT_2026-11-07.md
docs/PHASE3_SIX_FILE_BATCH_B_REPORT_2026-11-07.md
docs/PHASE3_SIX_FILE_BATCH_C_REPORT_2026-11-07.md
docs/PHASE3_MT-P3-03_BATCH1_REMEDIATION_2026-10-30.md
docs/PHASE3_MT-P3-03_IMPLEMENTATION_REPORT_2026-10-29.md

# 审查证据（归档）
docs/PHASE3_CODE_REVIEW_2026-10-30.md
docs/PHASE3_FOUR_FILE_FINDINGS_2026-10-30.md
docs/PHASE3_FILL_FACT_SOURCE_REVIEW_2026-10-20.md
docs/PHASE3_MT-P3-02_IMPLEMENTATION_REPORT_2026-10-23.md

# 台账
BUG_TRACKER.md
MASTER_TASKS.md
docs/design/DCR-001-B2-durable-persistence.md
docs/design/trading_database_integration_plan.md
```

### 1.5 工作区统计（生成时）

```text
已修改（跟踪） : 16
未跟踪         : 19
```

---

## 2. 验证证据（提交说明可直接引用）

| 命令 | 退出码 | 结果 |
|---|---|---|
| `cargo test --target x86_64-pc-windows-msvc`（真实 PG 17.11） | **0** | **508 passed / 1 ignored / 0 failed**（lib 484 + bin 5 + p0 18 + doctest 1） |
| `cargo test ... fill_records` | 0 | 33 passed |
| `cargo test ... settlement_repo` | 0 | 21 passed |
| `cargo test ... startup_gate` | 0 | 15 passed |
| `cargo clippy --all-targets` | 0 | 21 lib + 19 duplicates（**既有基线，无新增**） |
| `cargo clippy --all-targets -- -D warnings` | 101 | 仅 21 项既有 warning，无新增 |
| `cargo fmt --check` | 1 | **72 hunk**（与 Batch A 结束态逐文件一致，**无新增**） |
| `git diff --check` | 0 | 通过 |
| `python -m pytest -q` | 1 | **BLOCKED / ERROR**：`testing.postgresql` 的 `initdb` 中文 locale/临时目录失败（fixture ERROR），**未记为 PASS** |

`fmt` 逐文件基线（合计 72）：

```text
enums=1  fast_executor_init=1  fill_records=6  market_events=6  mempool=4
mod=1  nonce_manager=1  order_dedup=1  order_state=9  p0_production_validation=2
risk_engine=2  server=5  service=21  state_sync=10  state_sync_startup=2
```

**环境**：Windows / `x86_64-pc-windows-msvc`；PostgreSQL 17.11 `127.0.0.1:55433`（`TRADING_DATABASE_URL` 注入）。

---

## 3. 状态口径（26 项）

| 状态 | 数量 | 条目 |
|---|---:|---|
| `FIXED_PENDING_REVIEW` | 22 | `P0-01`；`P1-01/03/04/05/06/07/08/09/10/11/12/14/15`；`P2-01` ~ `P2-08` |
| `IN_PROGRESS` | 1 | `P0-02` |
| `BLOCKED` | 3 | `P0-03`、`P1-02`、`P1-13` |
| `VERIFIED` / `CLOSED` | 0 | — |

**结论**：🔴 **`LIVE NO-GO`**；不得由本交接单推导上线许可。

### 3.1 阻塞项与证据

**`P0-03` — 生产 `settlement_id` 来源**

- `mark_settled_with_identity` 无调用方；`mark_settled` 仅测试使用且传 `None`。
- Poller 无结算事件数据源（无 UMA/结算字段抓取）。
- `settlement_id` 仅存在于消费端；DB 注释标明“POC-3 待验证”。
- 需上游提供：真实事件样本、唯一性范围、重放稳定性、不同周期唯一性。

**`P1-02` — 手续费来源**

- `fee` 仍固定 0；API 结构体有 `fee_rate_bps` 但无权威语义/样本。
- 关闭前净 PnL 可能高估。

**`P1-13` — PostgreSQL TLS**

- `docker-compose.yml` 仅 `app` + `polymorph`，**无 PostgreSQL 服务**，网络拓扑未定义。
- 代码使用 `NoTls`；仓库无 TLS 依赖/证书配置。
- 跨不可信网络需 TLS + 证书校验（不得关闭验证）。

**`P0-02` — FillWal 装配（未完成部分）**

- 已完成：open → replay/校验 → FillLedger 恢复 → 挂载 → `require_fill_wal` → 门禁。
- 未完成：completeness reconciliation（需交易所成交查询）；进程级 `main` 启动测试。

---

## 4. 建议复审重点

1. **`P0-01` 关联方式**：`fills` 无 `settlement_id` 列，按 `(account_id, token_id, status='settled', settled_at)` 关联；依赖“每 token 只结算一次”。
2. **WAL 与结算 digest 口径不一致**：`FillFact::conflicts_with` 使用 epsilon，且不比较 `limit_price` / `filled_at`；`fill_set_digest` 为严格定点文本。
3. **精度常量**：`OUTCOME_SCALE = 4`（`NUMERIC(6,4)`），其余 6；`fill_identity.rs` 顶部注释仍写“均 6 位”，需修正注释。
4. **`filled_at` 回退**：交易所时间缺失时使用首次本机接收时间，语义需确认。
5. **手续费**：`fee=0` 未解决，digest 只保证“如实的 0”。
6. **`P0-02` 测试层级**：WAL 装配有函数级集成测试，**无进程级** Server 启动测试。
7. **`quantize` 边界**：half-away-from-zero vs PG `NUMERIC` half-up，恰好 `.5` 的边界理论上差 1 LSB。
8. **Secret/Poller 行为变更**：已配置但无效 secret、启用但无 token 的 Poller 现在直接启动失败。

---

## 5. 建议提交信息

```text
feat(p3): six-file remediation batches A-C (fill identity, settlement idempotency, startup gate)

- A: canonical FillFact, fill-set digest, AlreadyApplied verification,
     field-level numeric precision, atomic FillLedger record
- B: affected-row checks, durable Halt result, required startup steps,
     secret/registry fail-closed, FillWal bootstrap + require_wal
- C: cancel terminal semantics, PnL unknown-side error, order projection
     status/exchange-id checks, WAL archive failure, recovery report, warmup observability
- tests: 508 passed / 1 ignored (real PG 17.11); clippy/fmt baseline unchanged

Status: FIXED_PENDING_REVIEW (P0-02 IN_PROGRESS; P0-03/P1-02/P1-13 BLOCKED)
LIVE NO-GO
```

若需按批次拆分提交，建议顺序：`Batch A` → `Batch B` → `Batch C`；拆分时注意 `fill_records.rs` / `service.rs` / `settlement_repo.rs` 已混入后续批次，需按 hunk 人工确认。

---

## 6. 提交后待办

- [ ] 将 commit hash 回填到本交接单与三份 Batch 报告（当前报告写“未提交 / Git commit: 无”）。
- [ ] 确认 `git status` 干净（无遗漏未跟踪文件）。
- [ ] 送独立复审；实施者不得自证 `VERIFIED`。
- [ ] `P0-03`：上游提供 `settlement_id` 字段/样本/重放规则。
- [ ] `P1-02`：提供手续费权威口径与样本。
- [ ] `P1-13`：确认 DB 网络拓扑；跨网时引入 TLS + 证书。
- [ ] `P0-02` + MT-P3-04：completeness、Projection、runtime PnL、Settlement recovery、进程级启动测试。
- [ ] 全部通过后再评估是否允许 `LIVE GO`。

---

## 7. 报告索引

| 文档 | 内容 |
|---|---|
| `docs/PHASE3_SIX_FILE_BATCH_A_REPORT_2026-11-07.md` | P0-01、FillFact、精度、effect 完整性 |
| `docs/PHASE3_SIX_FILE_BATCH_B_REPORT_2026-11-07.md` | affected rows、Halt、required steps、secret/registry、WAL 装配 |
| `docs/PHASE3_SIX_FILE_BATCH_C_REPORT_2026-11-07.md` | cancel 语义、PnL 错误、订单投影、WAL 存档、recovery 报告、warmup |
| `BUG_TRACKER.md` §二-M | 26 项状态、Batch A/B/C 执行记录（§10–§12） |
| `MASTER_TASKS.md` §7.11 | 任务分解、批次记录（§7.11.11–§7.11.13）、门禁 |
