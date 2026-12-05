# 交易数据库接入计划 — Rust / Python（本轮仅计划，不实施）

- **状态**：**v2 APPROVED BY HUMAN（2026-10-19）** — v1（2026-10-14）保持不变；v2 增补「M2 结算持久化架构评审 + 分阶段实施计划」（见文末 **§V2**）。**HD-1 ~ HD-11 已由伯森先生正式裁决冻结**（见 §V2.9）；分批编码仍须逐批授权（Phase 0 已授权提交、Phase 1 已授权启动）。
- **Human 裁决日**：2026-10-19。含 2 项规划修正：① FillLedger 采用「Preview → PG D1 COMMIT → Commit」两阶段；② Phase 5（P0-RISK-002）与 HA-007 POC-2 解绑，改用内部市场注册源。
- **作者**：旺财（WorkBuddy）
- **日期**：v1 2026-10-14；v2 2026-10-19
- **v2 证据基线**：HEAD `789b3f036f0a5ed9338c2f885d1863adaf11eda5`（`file:line` 已实读核对；未独立第三方复核）。
- **上游文档**：`trading_database_design.md`（Schema）、`trading_database_field_mapping.md`（映射）、`settlement_pnl_risk_wiring.md`（v7 结算风控冻结设计）、`DCR-001-B2-durable-persistence.md`。
- **红线（v1，仅适用审计通道）**：接入不得改动 RiskConfig 阈值 / 交易语义 / gRPC 合约 / 下单关键路径；**订单/成交审计事件**写入异步、fail-open。
- **红线（v2，适用结算风控通道）**：结算会计 + PnL 风控 + 闸门恢复**必须 durable、fail-closed、可重放**；**不得**沿用审计通道的异步 fail-open Writer（详见 §V2.A.1 / HD-1）。

---

## 1. 总原则

1. **DB 是审计/分析副本，不是交易状态权威**。权威排序：远端 CLOB（对账）> Rust 内存（运行时）> DB（回放/分析）。
2. **同步下单热路径零 DB I/O**（设计要求 9）。事件先入进程内有界队列，专职 writer 协程落库。
3. **持久化 fail-open，风控 fail-closed**。DB 故障只降级（spill + 告警），绝不阻塞或失败下单。
4. **消费端幂等**：所有写入用 `INSERT ... ON CONFLICT` 或唯一约束兜底，重放安全（设计要求 10）。

## 2. 事件模型（新增设计，不改 gRPC 合约）

```
┌─ Rust ────────────────────────────────────────────────┐
│ executor / order_state / market_events / risk_engine  │
│        │  (1) 发事件（非阻塞 try_send）                 │
│        ▼                                              │
│ DbEventBus (tokio mpsc, cap=4096, 溢出→spill JSONL)   │
│        │  (2) 批量 drain                               │
│        ▼                                              │
│ DbWriter task (tokio spawn) ──sqlx──→ PostgreSQL      │
│        │  失败：指数退避重试 N 次 → dead letter        │
│        ▼                                              │
│ spill/*.jsonl（DB 恢复后回放，回放走同一幂等写入）      │
└───────────────────────────────────────────────────────┘
┌─ Python ──────────────────────────────────────────────┐
│ pipeline / aggregator / market_discovery              │
│        │  asyncio.Queue → DbWriter 协程（asyncpg）     │
│        ▼                                              │
│ 写入：forecast_runs / signals / signal_order_links    │
└───────────────────────────────────────────────────────┘
```

| 事件 | 生产者 | 落表 |
|------|--------|------|
| MarketDiscovered / MarketUpdated | Python market_discovery | markets / market_tokens |
| ForecastIngested | Python weather_data_ingestion | forecast_runs |
| SignalGenerated | Python pipeline | signals |
| OrderPlaced / StatusChanged | Rust executor / OrderStore 钩子 | orders / order_events |
| FillRecorded | Rust `on_market_trade` / `apply_recovery` | fills |
| PositionSnapshot | Rust `post_check` / `sync_position` | positions |
| SettlementReceived / Accounted | Rust settlement 链路（**G1-001 闭环后才有生产者**） | settlements / accounting_effects |
| PnlRecorded | Rust settle 路径 | pnl_records |
| RiskBlocked / CircuitBreaker | Rust RiskEngine / Python risk_gate 镜像 | risk_events |
| ReconcileReport | Rust StateSync | reconciliation_runs / system_events |

## 3. 分阶段实施路线

| 阶段 | 内容 | 前置条件 | 验收 |
|------|------|---------|------|
| **I-0 迁移执行器** | 选定 runner（建议 Rust `sqlx migrate`；或独立 Python alembic 仅管 DDL），接入 `schema_migrations` 校验 | 无 | 空库→0001→down→再 up 幂等 |
| **I-1 只写影子库（Python 侧）** | weather_data_ingestion / market_discovery / pipeline 增加**可选** DB sink（开关默认 off） | 伯森先生授权 + DSN 环境变量 | 文件产物与 DB 内容一致（抽样比对） |
| **I-2 Rust 事件总线** | DbEventBus + DbWriter + spill；挂 `OrderStore`/`FillLedger` 只读钩子（**不改业务逻辑**，仅追加事件） | I-1 + 授权 | 压测：下单 P99 延迟增量 < 1ms（对比 `latency_bench`） |
| **I-3 风控/持仓事件** | risk_events / positions 快照（低频，秒级） | I-2 | 与 RiskState 抽样一致 |
| **I-4 结算链路** | settlements / accounting_effects / pnl_records | **G1-001（P0-RISK-001）+ POC-1/2/3 闭环后** | v7 §14 测试在 PG 上复跑 |
| **I-5 对账与回放** | reconciliation_runs 比对 DB vs 远端；spill 回放工具 | I-2 | 断库 10 分钟恢复后零丢失、零重复 |

> ⚠️ I-4 被 v7 §4.5 前置依赖链阻塞（POC BLOCKED，HA-007），本计划不提前实施。

## 4. 关键场景处理（设计要求 10）

### 4.1 持久化失败
- writer 捕获错误 → 退避重试（0.5s→2s→8s→30s，max 5 次）→ 进 `dead_letter`：事件转存 spill + `system_events(severity=critical)`。
- **不反压热路径**：队列满 → 直接写 spill（`try_send` 失败即落盘），不阻塞 `execute_fast`。

### 4.2 重复事件
- 所有写入路径幂等（D-4 唯一约束 + `ON CONFLICT`）。回放 spill 与实时流并发也安全（同一约束）。

### 4.3 进程重启
- Rust 内存态按现状冷启动（DCR-001 方案 A 不变）；远端对账恢复（现有 `StateSync`/`RecoveryPlan`）。
- DB writer 启动先回放 spill（按时间序），再接管实时事件。
- **DB 不回灌交易状态机**；若未来要（方案 B），先提 DCR 修订（对应设计文档 C-4）。

### 4.4 状态对账
- 周期任务：拉 CLOB open orders / positions / trades → 与 DB `orders/fills/positions` 比对 → 差异写 `reconciliation_runs.report` + `system_events`（critical 差异告警）。
- 与现有 `ReconciliationReport` 复用同一 JSON 结构。

## 5. 技术选型（建议，待批准）

| 项 | 建议 | 备选 | 说明 |
|----|------|------|------|
| Rust DB 驱动 | `sqlx`（编译期 SQL 校验可关闭） | tokio-postgres | sqlx 生态成熟，支持 NUMERIC/TIMESTAMPTZ |
| Python DB 驱动 | `asyncpg` | psycopg3 | 与 asyncio pipeline 天然契合 |
| 迁移执行器 | `sqlx migrate`（Rust 侧权威） | alembic | 选其一，禁止双写 schema_migrations |
| 队列 | tokio mpsc / asyncio.Queue | 外部 MQ（过度设计，暂不需要） | 进程内即可 |
| 连接串 | `TRADING_DATABASE_URL` 环境变量 | — | 不入库、不入 git（安全规则沿用） |

## 6. 验收标准（接入时）

1. 下单热路径 P99 延迟增量 < 1ms（对拍 `latency_benchmark_report.md` 基线）。
2. 停库 10 分钟：下单不失败、不阻塞；恢复后事件零丢失零重复。
3. 全量重放 spill：与实时写入结果完全一致（幂等）。
4. `pytest db/tests/` + `cargo test` 全绿（不借接入之名改既有测试语义）。
5. 每类事件有端到端样例记录可展示。

## 7. 本轮明确不做

- 不改 `Cargo.toml` / `requirements*.txt` 增加 DB 依赖。
- 不改任何 Rust/Python 业务文件。
- 不创建真实数据库、不执行 migration 于任何持久库。
- 不实现 Web Dashboard（后续项目，复用本 Schema 只读视图）。

---
---

# §V2 — M2 结算持久化架构评审与分阶段实施计划（2026-10-19）

> **评审轮性质**：只读评审 + 计划。基线 HEAD `789b3f036f0a5ed9338c2f885d1863adaf11eda5`（评审轮**未改任何 `.rs`/`.py`/`.sql`、未改 Finding 状态**）。
> **Phase 0 收尾（2026-10-19）**：按 Human 裁决写入 HD-1~HD-11 与 2 项修正后，**仅提交本文档与 `settlement_pnl_risk_wiring.md`**（无代码 / SQL 变更）。
> **证据标签**：`[SOURCE]` 代码/DDL 实读（含 `file:line`）｜`[TEST]` 实际测试运行｜`[DESIGN]` 既有设计文档｜`[INFERENCE]` 由证据推导（未验证）｜`[OPEN DECISION]` 待 Human/独立审查批准（**v2.0 评审轮标签；v2.1 起 HD-1~11 已全部裁决，正文不再保留 OPEN DECISION**）。**禁止把 [DESIGN]/[INFERENCE] 当作已实现。**

## V2.0 与 v1 的关系（避免重复维护）

- **v1（上文 §1–§7）** 冻结的是**订单/成交审计事件总线**：fail-open、异步、DB = 审计副本。**该结论对 order/fill 审计通道继续有效，不回退。**
- **v2（本节）** 针对**风控关键通道**：结算事实 → 会计 effect → 当日 PnL → 闸门。此通道**必须 fail-closed + durable + 可重放**。
- 故 v1 的「总原则 3：持久化 fail-open」与「红线：DB 写入一律异步」**仅适用审计通道**；结算通道**不得**复用（§V2.A.1）。**此分歧为 v2 首要 Human 决策 —— HD-1 已批准（见 §V2.9）。**
- 完整结算语义以 `settlement_pnl_risk_wiring.md` v7（§5/§5.4/§5.6/§6/§9/§10/§11/§14）为准；本计划**只做落地编排**，不重定义语义。若冲突，以 v7 冻结语义 + Human 裁决为准。

## V2.1 现状核实清单（IMPLEMENTED / TEST / DESIGN / ABSENT）

| 项 | 状态 | 证据 |
|---|---|---|
| Rust 运行时 DB 代码 | **ABSENT** | `Cargo.toml:8-59` 无 `sqlx`/`tokio-postgres`/`rusqlite`；dev 依赖 `wiremock` 传递引入 `deadpool` 未用于 DB `[SOURCE]` |
| Python 应用 DB 写入 | **ABSENT** | `requirements*.txt` 无 `asyncpg`/`psycopg2`（`psycopg2` 仅 `db/tests` 用，未入 requirements）`[SOURCE]` |
| 结算/会计 DDL（v3.1） | **DDL 已定稿** | `db/migrations/0001_init.up.sql:306-395`（settlements/accounting_effects/pnl_records）`[SOURCE]` |
| Schema 测试 | **TEST（一次性 PG）** | `db/tests/test_trading_schema.py`（47 例，`testing.postgresql`，非生产库）`[TEST]` |
| M1 进程内闭环 | **IMPLEMENTED + TEST** | `service.rs:483-592`；全量 **415 passed / 0 failed / 1 ignored**（`87560c5` 后）`[TEST]` |
| `mark_settled` 预结算旁路 | **IMPLEMENTED（潜在，无生产调用者）** | `market_events.rs:600-625`；P0-RISK-004 `[SOURCE]` |
| 死代码 `settle_token` / `settle_fill` | **DEAD CODE** | `service.rs:456-464`，全仓无调用者（除测试）`[SOURCE]` |
| TradingGate / RiskEngine / FillLedger / OrderStore 持久化 | **ABSENT（纯内存）** | `trading_gate.rs:13-16`、`risk_engine.rs:597-611`、`fill_records.rs:318-326`、`order_state.rs:6-9` `[SOURCE]` |
| 启动可恢复性 | **无（冷启动）** | `server.rs:52-53`(new+Initializing) → `:255`(reconcile) → `:263-264`(Ready)；`state_sync.rs:1119`「重启不恢复」`[SOURCE]` |
| durable-restart 测试 | **DEFERRED（`#[ignore]`）** | `service.rs:3065-3072` `[SOURCE]` |
| DCR-001 方案 A | **APPROVED**，禁止新增持久化文件、不支持跨重启 | `DCR-001:44-45` `[DESIGN]` |
| Crash-Safe D1 协议 / report_pnl 幂等 | **DESIGN 冻结** | `settlement_pnl_risk_wiring.md` §5/§5.4/§5.6/§6 `[DESIGN]` |
| UMA POC-1/2/3 | **BLOCKED（HA-007）** | `settlement_pnl_risk_wiring.md` §4.2、§18.1 `[DESIGN]` |
| HA-006 持久化选型 | **未冻结**（倾向 D1 SQLite / PG） | 设计 §16 HA-006；`1a689f9` 已冻结 PostgreSQL Schema `[DESIGN]` |

> 关键澄清（防伪报）：**Schema DDL ≠ 运行时集成**；**M1 内存闭环 ≠ 生产结算源**；**`mark_settled` 潜在旁路 ≠ 已发生生产事故**。

---

## V2.2 议题 A：PostgreSQL 事务边界与幂等契约

### V2.2.0 现有 Schema 契约核实（`[SOURCE]` `0001_init.up.sql`）

- `settlements`：`PRIMARY KEY (account_id, settlement_id)`（`:327`）；`status CHECK IN ('PENDING','ACCOUNTING','ACCOUNTED','RETRYABLE','FAILED')`（`:314-316`）；`CHECK pnl_delta IS NULL OR status='ACCOUNTED'`（`:331-332`）与 `CHECK accounting_effect_id IS NULL OR status='ACCOUNTED'`（`:333-334`）；部分索引 `idx_settlements_open ... WHERE status<>'ACCOUNTED'`（`:336`）。
- `accounting_effects`：`PRIMARY KEY (account_id, settlement_id)`（`:352`）；`FK (account_id,settlement_id) → settlements ON DELETE RESTRICT`（`:353-355`）；`pnl_delta NUMERIC(20,6) NOT NULL`（`:348`）；`settlement_ts TIMESTAMPTZ NOT NULL`（`:349`）；`idx_effects_day ON (((settlement_ts AT TIME ZONE 'UTC')::date))`（`:360-361`）。
- `pnl_records`：`pnl_type IN ('realized_fill','realized_order','daily_snapshot','unrealized_snapshot')`（`:371-373`）；幂等键 `uq_pnl_fill (platform,account_id,pnl_type,fill_id) WHERE fill_id IS NOT NULL`（`:388-389`）、`uq_pnl_order ... pnl_type='realized_order'`（`:390-391`）、`uq_pnl_daily ... pnl_type='daily_snapshot'`（`:392-393`）；`accounting_day DATE NOT NULL`（`:380`）。
- `fills`：`uq_fills_platform_account_trade WHERE trade_id<>''`（`:270-272`）；`status IN ('filled','settled','cancelled')`、`settled_at TIMESTAMPTZ`（`:255-259`）。
- **D1 双表同事务要求**（`[DESIGN]` `trading_database_design.md:102` / `:505` / `:598`）：`BEGIN → INSERT accounting_effects → UPDATE settlements(...ACCOUNTED) → COMMIT`；「accounting_effects 只能随 settlements.status 在同一事务写入（D1 单事务，§5.6 语义不变）」。
- 与 v7 D1 差异：v7 用单表 `effects(settlement_id PK)`；**PG 落地为 `accounting_effects` + `settlements` 复合主键**（多账户），映射等价 `[INFERENCE]`。

### V2.2.1 `apply_settlement` 的持久化通道选择（问题 1）

**结论**：**不得**沿用普通订单/成交的 fail-open 异步 Writer。结算会计必须走**专用、同步等待 COMMIT** 的持久化服务。`[INFERENCE]` 依据：v7 §5.6 Q1/Q3/Q4（COMMIT 是唯一 durable boundary）+ `trading_database_design.md:92`（审计通道 fail-open）+ 设计 §10（迟到结算无法正确入桶 → FAIL-CLOSED 停新单）。

- ✅ **HD-2（2026-10-19；2026-10-21 Round 06 校准）**：`apply_settlement` 在异步协程内**同步等待 PG D1 `COMMIT`**，**暂不新增独立 Settlement spool**（Round 06 裁决 11）。Fill 事实源采用 **Fill WAL（append + fsync）+ PG `fills` 投影 + 交易所对账（B + A + C）**。实现：新增 `SettlementAccountingRepo`（专用），`apply_settlement` 走：
  `derive/attach settlement_id → BEGIN → canonical conflict check → INSERT accounting_effects → UPDATE settlements(status=ACCOUNTED, pnl_delta, accounting_effect_id) → UPSERT fills → COMMIT → 返回 committed pnl_delta`。
- 与「同步下单热路径零 DB I/O」不冲突：结算事件频率远低于下单，且**正确性优先于延迟** `[INFERENCE]`。
- **不得**以普通订单/成交 fail-open Writer 替代 Settlement D1；Fill WAL 必须按 `DCR-001-B2-durable-persistence.md` §11 满足每笔 Fill `append + fsync`、启动严格校验回放与对账完整性 fail-closed。

### V2.2.2 durable boundary = PostgreSQL `COMMIT`（问题 2）

`[DESIGN]` v7 §5.6 Q3/Q4 + `trading_database_design.md:102/505/598`：唯一 durable accounting boundary = **D1 事务 `COMMIT` 成功**（effects 行 + settlements 行同事务生效）。PG 术语下即 `COMMIT`，非 `received_at/processed_at`（`[DESIGN]` v7 §9：`received_at/processed_at` 仅观测）。

### V2.2.3 COMMIT 前后的内存投影（问题 3）

| 阶段 | 允许修改 | 禁止 |
|---|---|---|
| **COMMIT 前** | 仅**内存**：计算权威 `pnl_delta`（v7 §5.4 S3）；可选持久化 S1/S2（`settlements.status=PENDING/ACCOUNTING`） | 更新 `DailyLossLimit.daily_pnl`；置 `quantities`/gate 因 PnL 而 Ready；产生**第二本账** |
| **COMMIT 成功后** | 内存 `DailyLossLimit.daily_pnl`（cache）、`RiskStateInternal` 投影、`FillLedger` 结算标记（派生）、TradingGate 复核 | 不得在 COMMIT 前把这些当权威；内存非权威（v7 §5.6 Q2-A） |
| **顺序冻结** | **先 durable COMMIT，再更新内存投影**（v7 §5.6 L289） | 反序（会破坏 I1 恢复性） |

- ✅ **HD-3（APPROVED BY HUMAN，2026-10-19）**：采用「**内存 Preview 试算 → PG D1 COMMIT（同事务 `accounting_effects` + `settlements` + `fills`）→ 内存 Commit**」两阶段；详见 §V2.2.3.1。
- ✅ **HD-4（APPROVED BY HUMAN，2026-10-19）**：COMMIT 后崩溃由启动恢复重算当日有效 PnL；**不产生第二笔 effect**。

### V2.2.3.1 HD-3 落地设计（冻结）：FillLedger Preview → PG COMMIT → Commit

**问题根因**：现有 `FillLedger::settle_by_token_with_pnl(token_id, outcome, settled_at)`（`fill_records.rs:421`）在**计算 PnL 的同时不可逆地将内存 Fill 置为 `Settled`**。若其后 PG D1 事务回滚，内存账本已被锁死，无法重试 → 直接违反「先 durable 后内存」。故 **Phase 3 接入 PG 时必须**将结算拆为「只读试算」与「提交」两阶段。

| 阶段 | 接口（冻结命名） | 行为 | 内存副作用 | 顺序 |
|---|---|---|---|---|
| **Preview** | `FillLedger::preview_settlement_pnl(token_id, outcome) -> (usize, f64)` | **纯只读**：统计该 token 未结算 Fill，按现有 `compute_pnl`（`fill_records.rs:290-302`）算 `(fill_count, pnl_delta)` | **无**（不改 `Settled`、不写 `settled_at`） | PG 事务**前** |
| **PG D1** | `SettlementAccountingRepo::commit_settlement(...)` | `BEGIN → INSERT accounting_effects → UPDATE settlements(status='ACCOUNTED', pnl_delta, accounting_effect_id) → UPDATE fills(settled_at=:settlement_ts, status='settled') → COMMIT` | 无 | **durable boundary** |
| **Commit** | `FillLedger::commit_settlement(token_id, settled_at) -> ...` | **仅 COMMIT 成功后**：将对应 Fill 置 `Settled`、写 `settled_at`；随后 `RiskEngine::report_pnl(pnl_delta)` | 有（不可逆，但此时已 durable） | PG COMMIT **后** |

- **回滚安全**：PG 事务失败 → 仅 Preview 结果被丢弃，内存**未**变更 → 可安全重试（配合 §V2.2.4 的 `RETRYABLE`）。
- **幂等**：`commit_settlement` 依据 `(account_id, settlement_id)` 已 ACCOUNTED 判定；重复调用 no-op。
- **权威时间**：`settled_at` 一律取自事件权威 `settlement_ts`；**禁止** `now_secs()`（§V2.3 B-2）。
- **Phase 1 边界（防范围蔓延）**：Phase 1 **不引入 PG**，仅**消除预结算旁路** + 结算路径不再用 `now_secs()`；Preview/Commit 拆分**随 Phase 3 落地**。Phase 1 保持现有单阶段内存 `settle_by_token_with_pnl` 语义，但改由**唯一入口**调用、且 **Poller 不再触达**。

### V2.2.4 COMMIT 失败 / DB 不可用时的可重试性（问题 4、7）

**✅ HD-5（APPROVED BY HUMAN，2026-10-19）：复用 `settlements` 表（`PENDING`/`RETRYABLE` + `idx_settlements_open`）作为持久化重试队列；超限转 `FAILED` + 写 `system_events(critical)` + 触发 `TradingGate::halt`。** 细则：

1. 事件到达即 **S1 持久化** `settlements(status='PENDING')`（需 `settlement_id` → 受 POC-3 限制，见 §V2.2.5）；
2. 处理失败 → `status='RETRYABLE'`（**持久化状态**，`[SOURCE]` DDL `:314-316` 支持）；
3. **重试所有权**：唯一 worker/`SettlementRecovery` 扫描 `settlements WHERE status<>'ACCOUNTED'`（`idx_settlements_open` 已备 `[SOURCE]` `:336`）→ 重放 accounting；
4. **退避**：需 `next_attempt_at` 列（**当前 Schema 无 → DDL 建议 A-1**）；`[INFERENCE]` 也可暂用 `updated_at` + 固定退避；
5. **死信**：超过 N 次 → `status='FAILED'`（终态）+ `risk_events`/`system_events`(critical) + **TradingGate FAIL-CLOSED**（`[DESIGN]` v7 §10 L368-372）。
6. **`RETRYABLE` 语义（问题 7 明确）**：它是 **`settlements.status` 的持久化状态**，同时该行**充当队列工作项**（持久状态 + 队列身份合一）。retry owner = 结算 worker/SettlementRecovery；dead letter = `FAILED` 行 + critical 告警；告警去向 = `risk_events`(event_type) + `system_events`(severity=critical) `[SOURCE]` DDL `:400-453`。

### V2.2.5 上游无关接口契约（问题 6，关键）

**必须区分三类 ID（✅ HD-6 已批准）**：

| 类别 | 定义 | 当前状态 | 约束 |
|---|---|---|---|
| **业务事件 ID** (`event_id`) | 传输/去重身份（如 `tx_hash + log_index`，或 ingestion 生成的稳定串） | 未定义（`SettlementEvent` 无此字段 `[SOURCE]` `market_events.rs:110-115`） | 仅用于事件去重，**不得**当会计键 |
| **结算实体 ID** (`settlement_id`) | 市场级结算身份（**POC-3** 派生算法） | **BLOCKED** | **不得**未经依据认定最终值 |
| **会计幂等键** | PG 复合键 `(account_id, settlement_id)`（settlements/effects）；`realized_fill` = `(platform,account_id,'realized_fill',fill_id)` | DDL 已定 `[SOURCE]` | 由持久层唯一约束兜底 |

**契约（✅ HD-6 / HD-6b APPROVED BY HUMAN，2026-10-19；POC-3 前可定义、不可生产写）**：
- 引入不透明类型 `SettlementId`（newtype）+ trait `SettlementIdDeriver { fn derive(&SettlementFact) -> Result<SettlementId, DeriveError> }`；
- **明确禁止**：把 `(account_id, token_id)` 或任何时间戳直接当 `settlement_id`（无 POC-3 依据）；
- POC-3 落地前：deriver 用 **test-only** 实现（固定/参数化），**生产路径 flag 关闭**，`settlements`/`accounting_effects` 写入禁止（`[DESIGN]` `trading_database_design.md:104/508`）。
- ✅ **HD-6b 已批准**：允许扩展 **Rust 内部** `SettlementEvent` 结构体（携带 `event_id` + 权威 `settlement_ts` + 原始结算事实供 POC-3 派生）；**不改 Proto / gRPC 合约**（若未来确需触及 Proto，须另行授权）。

### V2.2.6 需要的 DDL 变更建议（本轮**不修改** SQL）

| # | 建议 | 理由 | 影响 |
|---|---|---|---|
| A-1 | `settlements` 增 `next_attempt_at TIMESTAMPTZ`、`attempt_count INT NOT NULL DEFAULT 0` | 退避/死信可观测 | 新迁移文件（需授权） |
| A-2 | `settlements` 增 `event_id TEXT`（+ 可选 `UNIQUE(platform, event_id)`） | 业务事件去重与实体身份分离（§V2.2.5） | 新迁移 |
| A-3 | 明确 `pnl_delta` 符号约定文档（signed，含 `-fee`）并加测试 | 防双重记账/符号错误（§V2.4） | 文档/测试 |
| A-4 | 评估 `accounting_effects` 作为**唯一 PnL 权威**、`pnl_records` 降级为审计 | 防 `pnl_records` 与 effects 双计（§V2.6.4） | 文档 + 测试 |
| A-5 | `fills` 结算字段纳入 D1 事务（若 HD-3 选 (a)） | 恢复 FillLedger | 代码 + 测试 |

> ✅ **HD-11 已批准**：以上 DDL 变更**通过新增 `0002_*.up.sql` / `0002_*.down.sql` 演进**（**严禁修改**已封版 `0001_init.up.sql`）。本轮（Phase 0/1）**不修改任何 `.sql`**；迁移在 Phase 3/4/7 按批实施。

---

## V2.3 议题 B：唯一结算消费入口与 P0-RISK-004

### V2.3.1 全仓核实结果（`[SOURCE]`，独立复核）

- `MarketEventPoller` 对 FillLedger 依赖：字段 `fill_ledger: Option<Arc<FillLedger>>`（`market_events.rs:227-228`）、`with_fill_ledger`（`:261-265`，生产唯一使用 `server.rs:489`）、唯一 `.settle*` 调用 `:605`；**其余无**。
- `mark_settled`：定义 `market_events.rs:600`；**无生产调用者**（全仓仅测试 `:1122/:1144` + 文档）→ **潜在旁路**。
- `SettlementEvent` 生产端唯一构造/发送：`market_events.rs:616-622`（在 `mark_settled` 内，故当前**不可达**）；测试用例 `service.rs:2058/3320`。
- `consume_trade_events`（`service.rs:907-942`）：`Trade`→`on_market_trade`；`Settlement`→`apply_settlement(&token_id,&outcome,&settled_at)`；其余忽略；`Lagged`→error+continue；`Closed`→error+return。
- `apply_settlement`（`:483`）/`apply_settlement_at`（`:494`）：**生产活路径**（唯一），内部 `:528` `settle_by_token_with_pnl` → `:548` `report_pnl`（**全仓唯一生产 `report_pnl` 调用点**）。当前**无**安达 durable 化（仅内存）。
- `settle_token`（`:456`）/`settle_fill`（`:462`）：**死代码**（除测试）。
- 结论：**生产实际无结算事件源**（`mark_settled` 不可达 + HA-007 未接入）⇒ `report_pnl` 生产**当前亦不可达**；故「M1 In-Memory Wired」= 单测层面成立、**生产未触发**（与 PARTIAL 一致）。

### V2.3.2 唯一合法数据流（冻结提案）

```
[Polymarket CLOB poller / MarketEventPoller]      ─┐
[未来 UMA Monitor]                                ─┼─►  生产者：纯事件（严禁碰 FillLedger）
                                                    │      携带：token_id, outcome, settlement_ts(权威), event_id, 原始事实(POC-3)
                                                    ▼
                            MarketEvent::Settlement（broadcast）
                                                    ▼
                     consume_trade_events（唯一消费者；仅转发，不做会计）
                                                    ▼
        ExecutionService::apply_settlement  ◄── 唯一业务结算消费入口（DUPLICATE-SAFE, SINGLE-FLIGHT）
          1 validate(event)  2 derive settlement_id(POC-3)
          3 D1 COMMIT（accounting_effects + settlements=ACCOUNTED）   ★durable boundary
          4 after COMMIT：FillLedger 结算标记 / 投影
          5 RiskEngine::report_pnl（每 effect 恰一次）
          6 RiskStateInternal 投影  7 TradingGate 复核或 halt
```

| # | 规则 | 现状 | 处置 |
|---|---|---|---|
| B-1 | Poller / UMA Monitor 为**纯生产者** | Poller 持有 `fill_ledger` 且有 `settle_by_token` 调用（死路径） | **移除** poller 的 FillLedger 依赖（P0-RISK-004 修复） |
| B-2 | 事件必须携带**权威** `settlement_ts` | `mark_settled` 用 `now_secs()`（`:619`） | 生产者只用权威 ts；禁用 `now_secs()` |
| B-3 | 生产者**严禁**修改 FillLedger | `:605` 违反 | 删除该调用 |
| B-4 | `apply_settlement` **唯一**消费入口 | 是（但另有死代码 `settle_token/settle_fill`） | 删除死代码，防旁路 |
| B-5 | 统一入口串联 PG/FillLedger/RiskEngine/TradingGate | 仅内存 M1 | M2 按 §V2.2 接入 |

### V2.3.3 唯一入口状态机（事务前/后顺序，覆盖异常）

| 输入/故障 | 检测点 | 动作 | 落库状态 | 闸门 |
|---|---|---|---|---|
| 非法事件（outcome ∉[0,1]/NaN、`ts=0`、未来>容差） | 入口校验 | 拒绝 + `error!` | 不写（或写 FAILED） | 现值不变；若属可疑→halt `[DESIGN]` §18.3 |
| 重复事件（同 id 同 canonical） | D1 conflict check | no-op | 保持 `ACCOUNTED` | 不变 |
| 冲突事件（同 id 异 payload） | D1 conflict check | reject + alert | 不覆盖/不累加 | FAIL-CLOSED（若已 halt 保持） |
| DB 不可用 | 事务 begin/commit | 退避重试 | `RETRYABLE`（若 S1 已写） | **降级停新单**（风控 fail-closed） |
| COMMIT 后崩溃（投影未更新） | 启动恢复 | rebuild 投影，no-op effect | `ACCOUNTED` | 恢复后才 Ready |
| 投影更新失败（内存） | after-commit | 重放投影 | `ACCOUNTED` 不变 | 未恢复前不得 Ready |
| 死信（重试超限） | worker | `FAILED` + critical 告警 | `FAILED` | 停新单 + 人工处置 |

### V2.3.4 P0-RISK-004 最小安全修复批次（**R4-0/R4-1/R4-2 = Phase 1，已授权**）

| 批次 | 范围 | 允许文件类别 | 授权 | 测试 | 回滚 |
|---|---|---|---|---|---|
| **R4-0** | 加「Poller 不得改 FillLedger」静态约束说明 + `#[deprecated]` 标注 | 文档 / 注释 | 否 | 无（文档） | 删注释 |
| **R4-1** | 删除 `MarketEventPoller` 的 `fill_ledger` 字段/`with_fill_ledger`/`mark_settled` 预结算；改为 `emit_settlement(...)` 仅发事件；改 `server.rs:489`；清理/封禁死代码 `settle_token`/`settle_fill` | `market_events.rs`/`service.rs`/`bin/server.rs`/测试 | **已授权（Phase 1）** | Poller 只发事件；事件到达后事实落账；PnL 入 RiskEngine；重复/重启不双重计 | revert 提交 |
| **R4-2** | 唯一性/幂等测试补齐（§V2.3.3 全表 + §V2.5 测试项） | 测试文件 | **已授权（Phase 1）** | 见 §V2.8 Phase 1 | revert |

> P0-RISK-004 **不得**因计划完成而关闭；修复后仍由独立审查定级。

---

## V2.4 议题 C：跨重启恢复与 DCR-001 修订

### V2.4.1 持久化现状与启动路径（`[SOURCE]`，实读）

- 全部运行时状态**纯内存**：`TradingGate{state,reason}`（`trading_gate.rs:13-16`）、`DailyLossLimit{daily_pnl,daily_peak,breach_level,last_reset}`（`risk_engine.rs:597-611`）、`FillLedger{fills,orders,seen_trade_ids}`（`fill_records.rs:318-326`）、`OrderStore`（`order_state.rs:6-9`）；**无任何 snapshot/restore**（`FillLedger::to_json` `:503` 无调用者）。
- 启动链（`server.rs`）：`:52` new(Starting) → `:53` Initializing → 可能 `:88/94/117/124` halt → `:255` `reconcile_complete`（经 `gate_after_reconcile`）→ `:263-264` Ready → `:524` serve。
- `gate_after_reconcile`（`service.rs:86-99`）：`reserve_rebuild_ok=false`→(false,false)；`unresolved>0`→(pos,false)；否则透传。
- `reconcile_complete`（`trading_gate.rs:92-101`）：**Halted 直接 return（闩锁不覆盖）**；但**重启=新 gate**⇒ 闩锁与 `daily_pnl` 丢失（`state_sync.rs:1119` 明示「重启不恢复」）。

### V2.4.2 DCR-001 方案 A 与 M2 安全目标的冲突

- DCR-001 方案 A（`DCR-001:44-45`）：维持「不支持跨重启」；**不新增持久化文件**。
- 但 M2 安全目标要求跨重启存活：**当日 PnL 投影**、**未 ACCOUNTED 结算**、**Halt 状态**、**未完成 effects**——否则重启即「未追回 PnL 即放行」。
- **冲突判定（`[INFERENCE]`）**：DCR-001 方案 A 与 M2 **直接冲突**；✅ **HD-7 已正式批准 DCR-001-A1 修订**（本文件仅记录裁决，DCR 文件本身在 Phase 4 落地修订）。

**DCR-001-A1 修订文本（✅ HD-7 已批准；本文档为裁决记录，DCR 文件落地在 Phase 4）**：
> **DCR-001-A1（新增，待批准）**：批准新增**独立结算持久层**（PostgreSQL，Schema v3.1）用于：(a) 结算会计 effects、(b) 当日 PnL 投影重建、(c) Halt 状态持久化、(d) 未完成结算重试。启动时必须先完成 `SettlementRecovery` 才能由 `Initializing→Ready`。**订单/成交审计事件通道仍不回灌交易状态机**（DCR-001 方案 A 对 `OrderStore`/in-doubt 继续有效）。「不支持跨重启」的**旧措辞仅适用于订单 in-doubt 状态机**，**不适用于结算风控状态**。

**决策影响**：引入 DB 为**风控状态权威**（局部）⇒ 覆盖 DCR-001 原范围；需 HA-006 + 本修订 + Human 批准；`trading_database_design.md:97` 与 `MASTER_TASKS.md:666` 的「DB 参与恢复须先 DCR 修订」正是此路径。

### V2.4.3 Ready 前必须恢复的最小状态集

| 状态 | 是否 Ready 前置 | 来源/重建 | 证据 |
|---|---|---|---|
| 当日 UTC PnL 投影 | **是** | `Σ accounting_effects.pnl_delta GROUP BY (settlement_ts AT TIME ZONE 'UTC')::date` | `[DESIGN]` v7 §5.6 I1；`[SOURCE]` DDL `:360-361` |
| 未完成/未 ACCOUNTED 结算 | **是**（否则停新单或重试） | `settlements WHERE status<>'ACCOUNTED'` | `[SOURCE]` DDL `:336` |
| 持久化 Halt（原因/时间/来源/人工清除态） | **是** | **需新增持久 Halt 状态存储**（Schema 无显式表 → DDL 建议 C-1） | `[INFERENCE]` |
| 未完成 accounting effects | **是** | 同上 effects 表 | `[DESIGN]` v7 §11 |
| 持仓/订单状态 | **否（属其他机制）** | 远端 CLOB 权威 + 现有 `StateSync`/`RecoveryPlan`；OrderStore in-doubt 仍按 DCR-001 方案 A | `[SOURCE]` `state_sync.rs:1119` |

### V2.4.4 由 `accounting_effects`/`pnl_records` 重建当日 PnL 的可行性

- **可行（推荐）**：I1 = `Σ pnl_delta`（committed effects）按 **UTC 日**；须**显式 UTC**（`settlement_ts AT TIME ZONE 'UTC'`），**不得**依赖 PG 会话时区（`[SOURCE]` DDL `:359-360` 注释；`[DESIGN]` §10）。
- **符号/单位**：`pnl_delta` 为 **signed NUMERIC(20,6)**（`:348`），口径 = 现有 `compute_pnl`（net 含 `-fee`，**冻结**，§3.3/§9）；重建取 `SUM`，须确保**单一符号约定**。
- **双重记账风险（`[INFERENCE]`）**：`pnl_records` 同时支持 `realized_fill`/`realized_order`/`daily_snapshot`；若把 `pnl_records` 与 `accounting_effects` **同时**求和 → **重复计**。**建议：gate 投影只认 `accounting_effects`；`pnl_records` 仅审计**（DDL 建议 A-4）。
- **时区**：明确「业务日 = UTC 日」；`accounting_day DATE` 存 UTC 日（v7 §10）。

### V2.4.5 恢复失败 / 门禁 / 人工清除

- **恢复失败 fail-closed**：DB 不可用或重建失败 → `TradingGate` 保持 `Initializing/Reconciling`（**永不 Ready**），新单拒（`ensure_ready` `trading_gate.rs:75-86`）。
- **`Initializing→Ready` 持久化恢复门禁**：Ready 前置 `SettlementRecovery` 完成（HD-7/DDL C-1）。
- **`reconcile_complete` 不得覆盖未解决 Halt**：既有闩锁已保证（`trading_gate.rs:93-94`）；但需扩展为**不覆盖「未恢复的持久 Halt」**（跨重启）。
- **人工显式 clear**：仅允许 operator 显式命令（新增 admin 通道，**需授权**）在 `FAILED` 结算处置后清除；须审计（`risk_events`/`system_events`）。
- **防重启清空风险状态**：持久 Halt 标记 + 启动门禁（本条核心）。
- **DDL 建议 C-1**：新增 `gate_halt_state`（或复用 `system_events`）记录 halt（原因/时间/来源/cleared_by/cleared_at）——本轮**不修改** SQL。

---

## V2.5 议题 D：HA-007 与 P0-RISK-002 的依赖排序

### V2.5.1 依赖矩阵

| 任务 | 无 HA-007 可开发？ | 无 HA-007 可验收？ | 需 HA-007？ |
|---|---|---|---|
| 唯一结算入口 + P0-RISK-004 修复 | ✅ | ✅（单测/PG 集成用 fixture id） | 否 |
| PG 结算 D1 事务 + 幂等 repo（注入 `settlement_id`） | ✅ | ⚠️ 仅「非生产」验收；生产写禁止 | POC-3 解锁生产 |
| 启动恢复 `SettlementRecovery` + daily_pnl 重建 | ✅ | ✅（同一 trusted store 内可测） | 否 |
| 持久 Halt + Ready 门禁 | ✅ | ✅ | 否 |
| P0-RISK-003 盘中 Realized PnL | ✅ | ✅ | **否** |
| 结算事件接口契约（`event_id`/`settlement_id` trait） | ✅ | ⚠️ 接口可定义，**生产值须等 POC-3** | 部分 |
| 生产 UMA 结算源接入（含 authority/decoding/mapping） | ❌ | ❌ | **POC-1/2/3** |
| P0-RISK-002 TimeWindow **事前**风控注册源（内部市场注册源） | ✅ | ✅（Gamma/`MarketRegistry` `end_date_utc`/`settlement_time` 闭环） | **否（已解绑 POC-2）** |

### V2.5.2 POC 解锁面

- **POC-1（RPC/fixture 环境 + identifier→condition_id→token_id 映射）** 解锁：监控 token 集、市场映射；**不直接**解锁 PnL/风控。
- **POC-2（结算事实与时间字段 + outcome encoding 0/0.5/1）** 解锁：**事后**权威 `settlement_ts`、outcome 语义、`accounting_day` 归属可信。（**注：P0-RISK-002 已解绑，见 §V2.5.3 修正**。）
- **POC-3（稳定 `settlement_id` 派生算法）** 解锁：`settlements`/`accounting_effects` **生产写入**（现禁止 `[DESIGN]` `trading_database_design.md:104`）。

### V2.5.3 P0-RISK-002（TimeWindowGuard 结算时间注册源）— **规划修正 ②（解绑 POC-2）**

- **性质澄清**：`TimeWindowGuard`（临近结算禁开新仓）是**事前风控（Pre-settlement）**，其数据源是**市场发现阶段** Gamma API / `MarketRegistry` 的**预计结束时间**（`end_date_utc` / `settlement_time`），**而非事后** UMA 链上裁决事件（`PriceSettledEvent`）。二者语义与阶段均不同。
- `[SOURCE]` `RiskConfig.settlement_freeze_window: Duration`（`risk_engine.rs:106-127`）存在但生产 `RiskEngine::new(RiskConfig::default())`（`server.rs:108`）**未注册结算时间**；未知时间当前 **fail-open**（`[DESIGN]` BUG_TRACKER P0-RISK-002）。
- **修正 ②（已批准）**：将 Phase 5 从 `HA-007 POC-2` 的**串行下游解绑**，作为**不依赖链上 POC 的独立批次**，**直接对接内部市场注册源即可闭环**（无需等待 UMA POC-2）。
- ✅ **HD-8（APPROVED BY HUMAN，2026-10-19）**：最小接口契约 `SettlementTimeProvider { fn settlement_time(&self, token_id) -> Option<SettlementTime> }`；`None` → **FAIL-CLOSED 拒绝开 Buy**。**生产 `settlement_time` 来源 = 内部市场注册源的预计结束时间；不得用 `now()` 伪造。**
- **测试边界**：窗口内拒 Buy / 窗口外放行 / **未知拒单**（现为放行，改为拒单）+ mutation。
- **不变项**：本修正**不**改动 `settlement_freeze_window` 阈值/窗口语义；**事后权威结算时间**（`accounting_day` 归属）仍由 Phase 6B/POC-2 提供，与 Phase 5 正交。

---

## V2.6 议题 E：独立规划 P0-RISK-003（盘中 SELL Realized PnL）— ✅ HD-9 已裁定（FIFO）

### V2.6.1 数据模型核实（`[SOURCE]`）

- `PositionEntry{qty,notional,reserved}`（`risk_engine.rs:220-224`）——**无 `avg_price`、无 FIFO 队列、无成本基**。
- `apply_fill_order` 的 `Sell` 分支（`risk_engine.rs:399-402`）仅 `qty/notional` 递减并 `max(0)` —— **不产生任何 realized PnL**。
- `compute_pnl`（`fill_records.rs:290-302`）是**结算到期**口径，非 SELL-vs-成本。
- `FillRecord` 有 `side/size/filled_price/fee`（`:73-105`）——**FIFO 匹配的原料已在 fill 级存在**。
- `realized/unrealized/cost basis/FIFO` 在 Rust `src/` **零命中**。

### V2.6.2 均价法 vs FIFO

| 维度 | 均价法（avg-cost） | FIFO（逐笔匹配） |
|---|---|---|
| 成本基 | `avg = notional/qty`（现无独立字段，可推导） | 需每 token 的 lot 队列 |
| 部分平仓 realized | `sold_qty×(sell_px−avg)` | 逐 lot 结转，更精确 |
| 幂等键映射 | `uq_pnl_order`（`realized_order`） | `uq_pnl_fill`（`realized_fill`）**[SOURCE]** `:388-390` |
| 复杂度/风险 | 低；舍入/做空边界弱 | 高；需持久 lot 队列 |
| **裁决（HD-9）** | 备选 | ✅ **采用 FIFO**（与 `realized_fill` 键对齐，可审计） |

### V2.6.3 设计要点

- **部分平仓**：SELL `qty` 从 lot（FIFO）或 avg 池结转；`qty/notional` clamp ≥ 0（沿用现语义）。
- **费用/滑点/单位**：`realized = sold_qty×sell_px − cost_of_sold − fee_alloc`（USDC，signed）；口径须与 `compute_pnl` 的 `-fee` 一致（§3.3 冻结）。
- **`pnl_records(pnl_type='realized_fill')` 契约**：幂等键 `(platform,account_id,'realized_fill',fill_id) WHERE fill_id IS NOT NULL`（`uq_pnl_fill` `[SOURCE]` `:388`）；每笔**平仓 SELL fill** 恰一行。
- **`DailyLossLimit::report_pnl` 唯一触发点**：盘中 realized 与结算 PnL **互斥**（同一 fill 只认一次）——见 §V2.6.4。
- **事务与投影顺序**：同 §V2.2.3（先 durable，后内存）。
- **测试**：重复成交、乱序成交、部分成交、重启、成交修正（correction）。

### V2.6.4 与最终结算 PnL 的边界（防重复计）

- **风险**：平仓后再持有至结算的残余，若既记 `realized_fill` 又记 settlement delta → **双计**。
- ✅ **裁定（HD-9，FIFO + 剩余敞口防双计）**：为每 fill 定义**唯一 PnL 归属**——`closed_in_play`（SELL 按 FIFO 扣减的 `open_size` 部分）→ `realized_fill`；`held_to_settlement`（**剩余未平仓份额**）→ settlement effect。需 fill 级 `open_size` / lot 归属记录。
- **effect 身份冲突（`[INFERENCE]`）**：`accounting_effects` PK = `(account_id, settlement_id)`（`:352`）**无法容纳** `realized_fill`。若统一为 effects 权威，需 **PK 增列 `effect_type`**（DDL 建议 E-1）；否则盘中 realized 用 `pnl_records` 作权威，须与 effects 的 gate 求和**分离查询**并避免双计。
- **gate 求和**：现行 I1 仅对 `accounting_effects`；P0-RISK-003 落地需定义 `daily_gate_pnl = Σ settlement effects + Σ realized effects`，并保证两集合**不相交**（HD-9 已批准防双计；DDL E-1 在 Phase 7 决策）。

---

## V2.7 依赖拓扑图

```
                          ┌─────────────────────────────┐
                          │ Phase 0 基线核实 + 证据冻结   │
                          └──────────────┬──────────────┘
   ┌───────────────┬──────────────┬──────┴───────┬──────────────┐
   ▼               ▼              ▼              ▼              ▼
┌───────────┐ ┌───────────┐ ┌────────────┐ ┌───────────┐ ┌──────────────┐
│ Phase 1    │ │ Phase 3    │ │ Phase 5     │ │ Phase 6A   │ │ Phase 7       │
│ 唯一结算入口│ │ PG D1 事务 │ │ P0-RISK-002 │ │ HA-007 POC1│ │ P0-RISK-003   │
│ +P0-RISK-004││ +幂等 repo │ │ 内部市场源  │ │ (环境)     │ │ 盘中 Realized │
└─────┬─────┘ └─────┬─────┘ └─────┬──────┘ └─────┬─────┘ └──────┬───────┘
      │             ▼             │              ▼              │
      │      ┌─────────────┐      │        ┌─────────────┐      │
      │      │ Phase 4      │      │        │ Phase 6B    │      │
      │      │ DCR-001 修订 │      │        │ POC-2 时间  │      │
      │      │ +启动恢复    │      │        │ /outcome    │      │
      │      └──────┬───────┘      │        └──────┬──────┘      │
      │             │              │               ▼             │
      │             │              │        ┌─────────────┐      │
      │             │              │        │ Phase 6C    │      │
      │             │              │        │ POC-3 id    │      │
      │             │              │        │ →生产写入   │      │
      └─────────────┴──────────────┴────────┴─────────────┴──────┘
                          ▼
                 ┌─────────────────────────────┐
                 │ Phase 8 全链路集成 + 独立审查 │
                 └─────────────────────────────┘

可并行：Phase 1 · Phase 3 · Phase 5 · Phase 6A · Phase 7（互不阻塞）
硬串行：Phase 6C(POC-3)→生产写入；Phase 0→全部
已解绑（修正②）：Phase 5 不再依赖 Phase 6B(POC-2)，直接对接内部市场注册源
汇合点：Phase 8 需 Phase 1/3/4/5(/6/7) 产出
```

---

## V2.8 分阶段实施计划（Phase 0–8）

> 每批次须 Human 逐批授权；**本计划不构成实施授权**。所有代码批次先进隔离 worktree + 独立审查。

**覆盖映射（编号非人为连号；Phase 2 已并入 Phase 1，不单列）**：

| 任务要求覆盖项 | 本计划 Phase |
|---|---|
| 1 全局基线核实 | Phase 0 |
| 2 唯一结算入口与 P0-RISK-004 | Phase 1（含并入的「结算事件接口契约」原 Phase 2） |
| 3 PostgreSQL 结算事务与幂等 | Phase 3 |
| 4 DCR-001 修订及启动恢复 | Phase 4 |
| 5 P0-RISK-002 | Phase 5 |
| 6 HA-007 POC-1/2/3 与生产来源接入 | Phase 6（6A=POC-1 / 6B=POC-2 / 6C=POC-3） |
| 7 P0-RISK-003 | Phase 7 |
| 8 全链路集成与独立审查 | Phase 8 |

### Phase 0 — 全局基线核实与证据冻结（本文件）
- **目标**：冻结 HEAD `789b3f0`、证据清单、依赖拓扑、HD 清单。**非目标**：任何代码/SQL 变更。
- **前置**：无。**允许文件**：`docs/design/*.md`（仅本计划与链接）。**Human 授权**：否。
- **验收**：证据带 `file:line` 可复核；无 `.rs/.py/.sql` 变更（本报告 §最终声明）。**产物**：本 §V2。**回滚**：删文档。**退出**：Human + 独立审查批准 §V2.9 HD。
- **未解决风险**：所有结论待独立复核；HA-006 未冻结。

### Phase 1 — 唯一结算入口 + P0-RISK-004
- **目标**：Poller/UMA = 纯生产者；`apply_settlement` 唯一入口；移除旁路与死代码。**非目标**：不动 PG/账本语义/阈值。
- **前置**：Phase 0（已提交）；HD-1/HD-2/HD-6b 已裁决。**允许文件**：`fast/market_events.rs`、`grpc/service.rs`、`bin/server.rs`、对应测试。**Human 授权**：**是（已授权启动）**。
- **验收**：Poller 不改 FillLedger；事件到达后事实落账；PnL 入 RiskEngine 并影响投影；重复不双计；`cargo test` 全绿（区分基线）。**产物**：R4-1/R4-2。**回滚**：revert 提交。**退出**：独立审查 + P0-RISK-004 重新定级。
- **未解决风险**：`SettlementEvent` 扩展为 **Rust 内部结构体**（HD-6b 已批准，不改 Proto）；若未来确需触及 Proto/gRPC 则另需授权。

### Phase 3 — Fill 事实源（WAL + PG 投影 + 对账）与 PostgreSQL D1 结算事务
- **目标**：实现 `FillWal`（每笔成交 append + fsync、启动校验、幂等重放、冲突检测、轮转与受控清理）+ `poll_trades` 游标分页与去重修复（MT-P3-01）；实现订单方向持久化与 PG `fills` 幂等 UPSERT（MT-P3-02）；实现 `SettlementAccountingRepo` D1 事务与 Preview/Commit 分离（MT-P3-03）；实现启动恢复与 Ready/Halt 门禁（MT-P3-04）。**暂不新增独立 Settlement spool**；Repo 接受 opaque `settlement_id`，POC-3 前生产 D1 写入保持 fail-closed 禁用。
- **非目标**：推导/硬编码生产 `settlement_id`；接 UMA；P0-RISK-003 FIFO 实现；订单簿跨重启恢复。P0-RISK-001 仍 PARTIAL，Phase 3 完成不解封 LIVE。
- **前置**：Phase 1；HA-006/HD-10 已冻结；DCR-001 §11（2026-10-21 校准）已由 Human 批准；D1 生产接线仍依赖 POC-3。
- **允许文件（Phase 3 扩展批准）**：`Cargo.toml`/`Cargo.lock`；新增 `src/fast/fill_wal.rs`、`src/fast/settlement_repo.rs`；`src/fast/mod.rs`；`src/fast/fill_records.rs`；`src/fast/order_state.rs`（保存/校验 BUY_YES/BUY_NO 方向映射，不改订单状态机语义）；`src/fast/market_events.rs`（`poll_trades` 分页/包装/500 边界修复，不恢复 FillLedger 依赖）；`src/grpc/service.rs`；`src/bin/server.rs`；`db/migrations/0002_*.{up,down}.sql`；`db/tests/test_trading_schema.py` 与 Rust 集成测试；本 DCR 与本计划。**严禁修改 `0001_init.*.sql`、Proto/gRPC 契约、RiskConfig 阈值或交易语义。**
- **Fill WAL 运维规范（MT-P3-01 同步交付）**：
  - **格式与边界**：单行 JSONL（`v=1`、单调 `seq`、`payload`、`sha256`），记录必须以 `\n` 结尾；任何截断、非 UTF-8、版本不符、序号跳号或 SHA-256 不匹配均在启动校验时 fail-closed 拒绝。
  - **稳定身份与冲突检测**：以 `(account_id, trade_id)` 为唯一成交身份；完全相同记录重放幂等跳过，价格/数量/方向/费用/订单/标的任一不一致立即报 `ConflictingDuplicate` 并阻断恢复。
  - **权限与目录**：生产路径建议置于进程专属数据目录（如 `./data/wal/fills.wal`，Unix 权限 `0600` / 目录 `0700`，Windows 仅服务账户 ACL 可读写）。
  - **轮转、保留与安全清理**：单文件达到 `DEFAULT_WAL_MAX_BYTES`（64 MiB）时先 `sync_all` 再滚动重命名为 `.1 .. .32`；**仅当归档文件内最大 `seq <= durable_projected_seq`（已确认投影进 PG）时**，才允许 `cleanup_projected_archives(durable_projected_seq)` 清理旧归档，严禁删除尚未完成 PG 投影的归档。
  - **能力边界**：WAL 不恢复从未到达本进程的远端成交；必须由 `reconcile_token_completeness` 结合 `(account_id, token_id)` 水位与交易所分页成交比对，发现缺口或查询失败一律返回 `Gap`/`Unknown` 并 fail-closed。
- **DDL 演进**：仅新增 `0002`（按职责分阶段审查）；不得保留已废弃的 `spool_entry_id`。
- **验收**：WAL fsync/磁盘满/截断/checksum/重复重放/冲突检测与 `poll_trades` 分页/包装/游标/500 边界测试通过；真实 PostgreSQL 上并发 D1 恰一笔 effect；同 ID 同 canonical payload no-op、冲突 payload 拒绝；COMMIT 前回滚无痕迹；COMMIT 后内存投影只应用一次。
- **产物**：`fill_wal` + `settlement_repo` + Preview/Commit + `0002` migration + PG 测试/运行报告。**回滚**：逐项 revert Phase 3 提交；已写 WAL 在完成 PG 投影或人工取证备份前不得删除。**退出**：独立审查通过。
- **未解决风险**：POC-3 未完成前生产 D1 写禁用；历史/外部 fill 如无可验证订单方向或 DB 主记录则拒绝 D1 并 halt，不伪造关联。

### Phase 4 — DCR-001 修订 + 启动恢复 + 持久 Halt
- **目标**：`SettlementRecovery`（Ready 前重建 daily_pnl/未完成项）+ 持久 Halt + Ready 门禁。**非目标**：OrderStore 持久化（仍方案 A）。
- **前置**：Phase 3；HD-7 批准。**允许文件**：新增 `fast/settlement_recovery*.rs`、`fast/trading_gate.rs`、`bin/server.rs`、`docs/design/DCR-*`、测试。**Human 授权**：**是**（DCR + 关键路径）。
- **验收**：重启后 daily_pnl 重建 == Σ effects；Halt 跨重启保持；reconcile 不覆盖未解决 Halt；DB down → 永不 Ready。**产物**：恢复模块 + DCR 修订。**回滚**：revert + DCR 回退。**退出**：独立审查 + DCR 批准。
- **未解决风险**：DDL C-1（持久 Halt）需迁移；与 `reconcile_complete` 交互需 mutation。

### Phase 5 — P0-RISK-002 TimeWindow 注册源
- **目标**：`SettlementTimeProvider` 接入 + 未知 → FAIL-CLOSED。**非目标**：改阈值/窗口。
- **前置**：**无（已解绑 POC-2，修正②）**；HD-8 已批准。**允许文件**：`fast/risk_engine.rs`、`bin/server.rs`、测试。**Human 授权**：**是**（语义变更）。
- **验收**：三场景（窗口内拒/外放行/未知拒）+ mutation。**产物**：provider + 注册。**回滚**：revert。**退出**：独立审查。
- **未解决风险**：与 P1-RISK-UNIT-001（单位不一致）耦合。

### Phase 6 — HA-007 POC-1/2/3 与生产来源接入
- **子阶段**：**6A = POC-1**（RPC/fixture 环境 + `identifier→condition_id→token_id` 映射）；**6B = POC-2**（结算事实 + 权威 `settlement_ts` + outcome encoding 0/0.5/1；**不再解锁 Phase 5——已解绑，见修正②**）；**6C = POC-3**（稳定 `settlement_id` 派生算法 → 解锁 `settlements`/`accounting_effects` 生产写入）。
- **目标**：POC-1 映射、POC-2 outcome/时间、POC-3 `settlement_id`；再接入生产 UMA 源。**非目标**：绕过 POC 直接生产。
- **前置**：HA-007 环境（Human 提供）。**允许文件**：`uma_monitor*`、POC fixture/测试、（POC 后）生产接线。**Human 授权**：**是**。
- **验收**：POC-1/2/3 各自产出 + 测试；生产写入启封条件满足。**产物**：POC 报告 + 生产源。**回滚**：feature flag 关闭。**退出**：独立审查 + 解封 `settlements` 写入。
- **未解决风险**：无链上环境则**永久 BLOCKED**（不得伪造）。

### Phase 7 — P0-RISK-003（盘中 SELL Realized PnL）
- **目标**：先设计（均价 vs FIFO），后实现；与结算 PnL 边界不重叠。**非目标**：混入 M1/M2 结算批次。
- **前置**：HD-9；独立设计审查。**允许文件**：`fast/fill_records.rs`、`fast/risk_engine.rs`、`grpc/service.rs`、`db/`（realized_fill 落库）、测试。**Human 授权**：**是**（风险语义）。
- **验收**：§V2.6.3 测试全绿 + 双重计 mutation。**产物**：设计 + 实现。**回滚**：revert。**退出**：独立审查。
- **未解决风险**：`accounting_effects` PK 容纳 realized（DDL E-1）未决。

### Phase 8 — 全链路集成与独立审查
- **目标**：端到端 `UMA→PG→FillLedger→RiskEngine→Gate→Python`；独立审查 + mutation。**非目标**：新功能。
- **前置**：Phase 1/3/4/5（/6/7）。**允许文件**：集成测试 + 少量接线。**Human 授权**：**是**。
- **验收**：v7 §14 全绿于真 PG；跨重启 Exactly-Once；`LIVE` 仍由 Human 定。**产物**：集成报告。**回滚**：逐批 revert。**退出**：独立审查 + Human 验收。
- **未解决风险**：`P0-RISK-001` 仍 PARTIAL；`LIVE NO-GO` 不变。

---

## V2.9 Human 决策清单 — ✅ **APPROVED BY HUMAN / FROZEN（2026-10-19）**

> 伯森先生已对 HD-1 ~ HD-11 正式拍板；本清单**不再含 `[OPEN DECISION]`**。后续任何变更须新 DCR + Human 批准。另含 2 项规划修正：**① FillLedger Preview/Commit 两阶段**（§V2.2.3.1）；**② Phase 5 与 HA-007 POC-2 解绑**（§V2.5.3）。

| ID | 决策项 | 裁决结果（APPROVED BY HUMAN 2026-10-19） | 关联 |
|---|---|---|---|
| **HD-1** | 通道分离 | **批准**：结算走 fail-closed 同步持久化；订单/成交走 fail-open 异步审计 | §V2.2.1 |
| **HD-2** | 执行模型 | `apply_settlement` 异步协程内**同步等待 PG D1 COMMIT**；暂不新增独立 Settlement spool（Round 06 裁决 11）；Fill 事实采用本地 Fill WAL + PG 投影 + 对账（DCR-001 §11），普通订单/成交异步 fail-open 审计通道不变 | §V2.2.1 / DCR-001 §11 |
| **HD-3** | 账本一致性 | **裁决采用**：内存 Preview 试算 → PG D1 COMMIT（同事务 `accounting_effects` + `settlements` + `fills`）→ 内存 Commit + `report_pnl` | §V2.2.3 / §V2.2.3.1 |
| **HD-4** | 投影恢复 | **批准**：COMMIT 后崩溃靠启动恢复重算当日有效 PnL，不产生第二笔 effect | §V2.2.3 |
| **HD-5** | 重试与死信 | **批准**：复用 `settlements` 表（`PENDING`/`RETRYABLE` + `idx_settlements_open`）作持久重试队列；超限转 `FAILED` + `system_events(critical)` + `TradingGate::halt` | §V2.2.4 |
| **HD-6** | ID 隔离 | **批准**：严格区分 `event_id` / `settlement_id`；POC-3 前禁止生产写死未验证哈希算法 | §V2.2.5 |
| **HD-6b** | 事件扩展 | **批准**：允许扩展 Rust 内部 `SettlementEvent` 结构体（**不改 Proto / gRPC 合约**） | §V2.2.5 |
| **HD-7** | DCR-001-A1 | **正式批准修订**：订单簿维持方案 A；特批 `Initializing→Ready` 门禁前从 PG 恢复「当日已实现+已结算 PnL 汇总 / 未完成结算状态 / 持久 Halt 闩锁」 | §V2.4 |
| **HD-8** | P0-RISK-002 语义 | **批准改为 FAIL-CLOSED**（未知结算时间即拒单）；**并与 UMA POC 解绑**（修正②） | §V2.5.3 |
| **HD-9** | P0-RISK-003 | **裁决采用 FIFO 成本法 + 剩余敞口防双计**：盘中 SELL 按 FIFO 扣 `open_size`，落 `pnl_records('realized_fill')` + 实时 `report_pnl`；到期 Settlement 仅对**剩余未平仓份额**计到期盈亏 | §V2.6 |
| **HD-10** | HA-006 / 依赖 | **正式冻结 PG D1**；授权 Phase 3 引入 Rust PG 异步驱动 + 连接池（如 `tokio-postgres` + `deadpool-postgres`） | §V2.2 / §V2.8 |
| **HD-11** | DDL 演进纪律 | **批准**新增 `0002_*.up.sql` / `0002_*.down.sql` 演进 Schema；**严禁修改**已封版 `0001_init.up.sql` | §V2.2.6 / §V2.4 |

**未变更的全局状态**：`P0-RISK-001 = PARTIAL`；`P0-RISK-004 = OPEN`（待独立审查定级）；`P0-RISK-002` / `P0-RISK-003` 独立跟踪；整体 **LIVE NO-GO**。

---

## V2.10 修改文件、红线声明与版本记录

- **v2.0（2026-10-19，Phase 0 初稿）**：新增 §V2（本文件）+ `settlement_pnl_risk_wiring.md` 一行链接。
- **v2.1（2026-10-19，Phase 0 收尾）**：写入 HD-1~HD-11 正式裁决 + 2 项规划修正（FillLedger Preview/Commit §V2.2.3.1；Phase 5 与 HA-007 POC-2 解绑 §V2.5.3）；§V2.9 标记 **APPROVED BY HUMAN**。
- **Phase 0 收尾提交修改**：仅 `docs/design/trading_database_integration_plan.md` 与 `docs/design/settlement_pnl_risk_wiring.md` 两个 Markdown 文档。
- **明确声明**：本轮**未修改任何 `.rs` / `.py` / `.sql`**；`git diff --name-only` 仅含上述两文件；**未改变任何 Finding 状态**（`P0-RISK-001` 保持 PARTIAL；`P0-RISK-002` / `P0-RISK-003` 独立跟踪；`P0-RISK-004` 待独立审查定级）；整体 **LIVE NO-GO**。
- **下一步**：Phase 0 提交后无缝启动 **Phase 1**（唯一结算入口 + 消除 P0-RISK-004 旁路；**不**实现 PG/D1/P0-RISK-003，不解封实盘）。
