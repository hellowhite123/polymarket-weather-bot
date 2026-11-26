# Phase 3 Fill 事实源与恢复协议评审（只读）

- **分支**：`feature/trading-database`
- **HEAD**：`fe53960d232ac9b1738d68a75f48ccf31cc8708c`
- **日期**：2026-10-20
- **性质**：只读审计与设计；未修改代码、未提交、未 push、未执行迁移、未运行测试。
- **Phase 3 状态**：**PAUSED**
- **全局状态**：`P0-RISK-001 = PARTIAL`；`P0-RISK-004` 未 `VERIFIED/CLOSED`；**LIVE NO-GO**。

---

## 0. 基线、工作区与审计范围

### 0.1 工作区

| 项 | 值 |
|---|---|
| 分支 | `feature/trading-database` |
| HEAD | `fe53960d232ac9b1738d68a75f48ccf31cc8708c`（未变） |
| `git diff --check` | 退出码 0 |
| 提交 / Push | 无 |

**已修改（未提交）**

- `docs/design/DCR-001-B2-durable-persistence.md`
- `docs/design/trading_database_integration_plan.md`
- `polymarket-rust/polymarket-rust/Cargo.toml`
- `polymarket-rust/polymarket-rust/src/fast/fill_records.rs`
- `polymarket-rust/polymarket-rust/src/fast/market_events.rs`
- `polymarket-rust/polymarket-rust/src/grpc/service.rs`

**未跟踪**

- `db/migrations/0002_m2_settlement_d1.up.sql`
- `db/migrations/0002_m2_settlement_d1.down.sql`

### 0.2 实际检查的文件

- Rust：`market_events.rs`、`state_sync.rs`、`service.rs`、`fill_records.rs`、`order_state.rs`、`server.rs`、`risk_engine.rs`、`trading_gate.rs`、`Cargo.toml`
- SQL：`db/migrations/0001_init.up.sql`、现有未提交 `0002` 草稿
- 测试/文档：`db/tests/test_trading_schema.py`、`DCR-001`、集成计划、`docs/state_sync_json_decode_investigation.md`

### 0.3 未验证事项

- 真实 CLOB / Data API 响应
- 成交 ID 的全局唯一性与永久稳定性
- 历史成交查询窗口与保留期限
- 生产 PostgreSQL 可用性与延迟

---

## 1. 真实 Fill 生命周期（源码证据）

### 1.1 链路总表

| 步骤 | 文件 / 函数 | 持久化 |
|---|---|---|
| 下单响应 | `service.rs:940-1294` `place_order`；`types/clob_types.rs:94-113` `OrderResponse` | 否 |
| 下单路径记账 | `service.rs:1212-1214` 注释：成交只走 `on_market_trade` | 否 |
| 成交轮询 | `market_events.rs:283-416` `poll_trades` | 否 |
| 成交广播 | `market_events.rs:511-521` | 否 |
| 成交消费 | `service.rs:900-935` `consume_trade_events` | 否 |
| 成交入账 | `service.rs:594-678` `on_market_trade` | 否 |
| FillLedger 写入 | `fill_records.rs:353-368` `record` | 否 |
| 手续费 | `service.rs:668` `mark_filled(price, 0.0)` | 否 |
| 订单状态 | `order_state.rs:229-234` `upsert`；`:385+` `claim_or_retry` | 否 |
| 结算入口 | `service.rs:476-585` `apply_settlement` | 否 |
| 内存结算 | `fill_records.rs:409-457` `settle_by_token_with_pnl` | 否 |
| 风险上报 | `service.rs:537-559` → `report_pnl` | 否 |
| 启动对账 | `server.rs:147-274` `StateSync` | 远端状态，非 Fill |
| 成交重取 | `state_sync.rs:537-590` `fetch_trades` | 否 |
| PG 运行时 | `src/` 无 `tokio_postgres` / `sqlx` / `deadpool` | **不存在** |

### 1.2 逐步说明

**1) 下单**

- `place_order` 调用 FastExecutor，返回 `orderID`、`status`、`makingAmount`、`takingAmount`。
- 成交记账明确不在下单路径完成（`service.rs:1212-1214`）。
- `OrderStore` 仅内存保存订单状态。

**2) 成交轮询**

- `tick` 对每个 token 调用 `poll_trades`。
- 请求：`GET /data/trades?token_id=<id>`，带 L2 HMAC 头。
- 响应按 `Vec<TradeApiResponse>` 解析（`market_events.rs:313`）。
- `trade_id` 取 API 字段 `id`（`market_events.rs:130, 383`）。
- 缺 `id`、无法归属订单、价格/数量/时间非法 → 跳过并告警。
- **无分页参数**。
- 每个 token 的已知 ID 缓存上限 500，超过后 `clear()`（`market_events.rs:400-413`）。

**3) 广播与消费**

- 无 receiver 时：`warn!` 后丢弃（`market_events.rs:514-517`）。
- `consume_trade_events`：
  - `Lagged(n)`：告警后继续；
  - `Closed`：告警后退出；
  - Settlement 分支调用 `apply_settlement`，**丢弃返回值**（`service.rs:911-915`）。

**4) 成交入账**

- `claim_trade(trade_id)` 做进程内去重（`fill_records.rs:345-350`）。
- `RiskEngine::on_fill` 更新仓位。
- `risk_state.positions` 更新。
- `FillLedger::record` 写入内存。
- `mark_filled(trade.price, 0.0)`：**fee 固定 0**。
- `OrderStore.apply_fill_by_exchange_order_id` 更新订单累计成交。

**5) 结算**

- `apply_settlement` 先校验 outcome / ts。
- 直接调用 `settle_by_token_with_pnl`：**同时计算 PnL 并不可逆改内存状态**。
- 然后 `report_pnl` + 投影。
- 返回 `(usize, f64)`，没有错误类型。

**6) 启动恢复**

- `server.rs:155-156` 从内存 `OrderStore` 取 `local_pending_orders`，冷启动为空。
- `full_reconcile_with_recovery` 仅遍历 `local_pending_order_ids`（`state_sync.rs:1009`）。
- 只有存在“消失订单”时才 `fetch_trades`（`state_sync.rs:780-786`）。
- 持仓按远端重建，但**逐笔 Fill 不恢复**。

### 1.3 关键事实

1. **Fill 事实只存在内存**：`FillLedger.fills: RwLock<HashMap>`（`fill_records.rs:319-326`）。
2. **重启后 FillLedger 为空**：没有本地/PG Fill 回放。
3. **启动恢复无法补 Fill**：pending 集合空 → 不触发 `MarkOrderFilled` → 不拉 trades。
4. **两条成交读取路径不一致**：
   - `state_sync.fetch_trades`：分页、`next_cursor`、最多 100 页、游标不前进 fail-closed；
   - `poll_trades`：无分页、裸数组解析、500 条缓存清空。
5. **手续费丢失**：`feeRateBps` 未使用，成交入账 fee=0。
6. **结算无错误通道**：消费者丢弃结果，无法传播持久化失败。
7. **SettlementEvent 无 settlement_id**，POC-3 前禁止生产 D1 写入。

---

## 2. 三种 Fill 事实源方案比较

### 2.1 方案定义

- **A. PostgreSQL fills 为本地事实源**
  - 成交路径直接写 PG `fills`，重启从 PG 重建 FillLedger。
- **B. 独立耐久 Fill 事件日志（WAL）**
  - 成交先 append+fsync 到本地 WAL，再更新内存；重启回放。
- **C. PG + 交易所成交重取/对账**
  - 以交易所历史成交补齐本地缺口。

### 2.2 对比

| 维度 | A. PG fills | B. 本地 WAL | C. 交易所重取 |
|---|---|---|---|
| 已成交未落库崩溃 | 可能丢 | 可恢复 | 依赖历史窗口 |
| 热路径开销 | DB I/O | append + fsync | 仅恢复期 |
| 新增组件 | 无（复用 PG） | WAL/回放/校验 | 无 |
| 幂等键 | `trade_id` 唯一索引 | WAL + `trade_id` | `trade_id` |
| 与 D1 关系 | 可直接更新/插入 | D1 需 UPSERT | 仅补缺/校验 |
| 主要风险 | PG 故障、DB 压力 | 双权威、损坏、磁盘满 | 窗口/权限盲区 |

### 2.3 推荐

**B 作为耐久接纳权威 + A 作为 D1 结算投影 + C 作为对账/补缺后端。**

理由：

- 只有 B 能覆盖“交易所已成交、进程在 PG/内存写入前崩溃”。
- D1 仍是唯一会计 durable boundary。
- C 不能作为唯一来源：重启后不知道要查哪些订单，历史窗口未知，fee 缺失。

**需要配套的设计变更**：

- D1 事务内对 `fills` 做 **UPSERT**；或
- 先由独立 fill writer 落 PG，D1 再 `UPDATE`。

> 二者必须二选一，见 §10 决策 D2。

---

## 3. 交易所成交重取能力：证据与缺口

### 3.1 源码证据

- 端点：`/data/trades`（`market_events.rs:285`、`state_sync.rs:547`）。
- 认证：L2 HMAC（`market_events.rs:289-299`）。
- 字段：
  - `id`
  - `side`
  - `price`
  - `size`
  - `createdAt`
  - `takerOrderId`
  - `makerOrderId`
  - `traderSide`
  - `makerOrders`
  - `status`
  - `feeRateBps`
  - `transactionHash`
- `state_sync.fetch_trades`：
  - 支持 `next_cursor`；
  - 最多 100 页；
  - 游标不前进 → fail-closed。
- `RemoteTrade` 以 `id` 作为成交 identity。

### 3.2 未验证事项

1. `id` 是否全局唯一、永久稳定。
2. 历史窗口、最大回溯天数、保留期限。
3. 分页上限、默认 limit、排序稳定性。
4. L2 凭证是否允许查询任意历史成交。
5. `token_id` 查询与 `user` 查询返回是否一致。
6. `feeRateBps` 是否为实际收费。
7. `/data/trades` 真实响应是裸数组还是 `PaginatedResponse`。

### 3.3 只读验证步骤（建议）

1. 用只读凭证请求 `/data/trades?token_id=...` 与 `?user=...`。
2. 重复请求同一成交，比较 `id` 稳定性。
3. 用历史日期探测最早可查询时间。
4. 对比 `feeRateBps` 与实际扣费。
5. 记录响应包装形态，确认 `PaginatedResponse`。
6. 结果写入证据文档后，才能把 C 作为补缺来源。

---

## 4. Fill 持久化表 / 迁移草案（仅提案）

### 4.1 现有结构

`0001_init.up.sql` 的 `fills`（`:239-277`）已包含：

- `fill_id` 主键
- `order_id` FK
- `platform` / `account_id`
- `trade_id`
- `token_id`
- `side`
- `limit_price` / `filled_price`
- `size` / `fee`
- `status` / `settled_at`
- 唯一索引：`(platform, account_id, trade_id) WHERE trade_id <> ''`
- 未结算索引

**结论**：结构基本可用，但缺少恢复/审计所需字段。

### 4.2 建议的 0002 增量（不实施）

```sql
-- 提案，不实施
ALTER TABLE fills
  ADD COLUMN source TEXT NOT NULL DEFAULT 'exchange_poll'
      CHECK (source IN ('exchange_poll','exchange_recovery','manual')),
  ADD COLUMN exchange_trade_ts TIMESTAMPTZ,
  ADD COLUMN fee_rate_bps NUMERIC(10,4),
  ADD COLUMN settlement_id TEXT,
  ADD COLUMN raw_payload JSONB NOT NULL DEFAULT '{}';

CREATE INDEX idx_fills_settlement
  ON fills (account_id, settlement_id)
  WHERE settlement_id IS NOT NULL;

CREATE TABLE fill_ingest_state (
  account_id TEXT NOT NULL DEFAULT 'default',
  token_id TEXT NOT NULL,
  last_trade_ts TIMESTAMPTZ,
  last_trade_id TEXT NOT NULL DEFAULT '',
  reconciled_at TIMESTAMPTZ,
  status TEXT NOT NULL
    CHECK (status IN ('unknown','syncing','complete','gap')),
  gap_reason TEXT NOT NULL DEFAULT '',
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (account_id, token_id)
);
```

### 4.3 说明

- `settlement_id` 建议先不加 FK，避免写入顺序受限；仅建索引。
- `raw_payload` 便于取证，但需评估存储量。
- 工作区已有 `0002_m2_settlement_d1.*` 草稿（retry 字段 + `settlement_gate_state`），需与本提案合并审查。
- **不得修改 `0001_init.\*.sql`**。

### 4.4 orders 侧缺口

- `orders.direction` 必填（`0001:155`），取值 `BUY_YES` / `BUY_NO`。
- `OrderState` 只存 `side`（`order_state.rs:59-72`），没有 direction。
- 写入 fills 需要先有 orders 行；方向缺失时只能 fail-closed，不能默认 `BUY_YES`。

---

## 5. 启动恢复协议与 Ready / Halt 门禁

### 5.1 恢复顺序（fail-closed）

1. 打开并校验 Fill WAL（若选 B）。
   - 校验版本、checksum、截断。
   - 损坏 → 不 Ready。
2. 回放 Fill 事实到 FillLedger。
   - 按 `trade_id` 幂等。
   - 校验 order / token / side / price / size。
   - 冲突 payload → Halt。
3. 连接 PG。
   - 加载 `settlements WHERE status <> 'ACCOUNTED'`。
   - 按 UTC 日从 `accounting_effects` 重建当日 PnL。
   - 加载持久 Halt 状态。
4. Fill 完整性校验。
   - 比较 WAL 水位与 `fill_ingest_state` / 交易所对账。
   - `unknown/gap` → 不 Ready。
5. 重放 settlement spool。
   - 逐条执行 D1。
   - 成功才 ACK。
   - 失败保留并重试 / 死信。
6. 全部通过后才 `reconcile_complete(true, true)` → `Ready`。
7. 任一步失败 → `Initializing/Reconciling` 或 `Halt`，禁止新单。
8. 持久 Halt 不得被普通对账覆盖。
9. 人工清除 Halt 需显式命令并审计。
10. POC-3 前生产 D1 写入保持禁用；Repo 仅接受测试注入 ID。

### 5.2 与现有启动链的关系

- 现有 `server.rs:147-274` 只做远端持仓/订单对账。
- `reconcile_complete` 驱动 Ready。
- 当前**没有** Fill / PnL / Halt 恢复。
- 新增门禁必须在其之前或并行完成；失败时不得 Ready。

---

## 6. D1 与 Fill 事实源的事务边界

```text
Fill 事实（WAL / PG）durable
        │
        ▼
Preview（只读，基于已恢复的 FillLedger）
        │
        ▼
BEGIN
  canonical conflict check (account_id, settlement_id)
  INSERT accounting_effects
  UPDATE settlements -> ACCOUNTED
  UPSERT / UPDATE fills (settled_at, status='settled', settlement_id)
COMMIT  ← durable boundary
        │
        ▼
内存 commit_settlement + report_pnl（仅一次）
```

### 6.1 约束

- COMMIT 前不得修改：
  - FillStatus
  - PnL
  - daily_pnl
- COMMIT 后崩溃：
  - 重启从 PG / WAL 重建；
  - `accounting_effects` + `fills.status` 证明已结算；
  - 内存重放不得产生第二笔 effect。
- COMMIT 结果不确定：
  - 按 `(account_id, settlement_id)` 查询；
  - 已 ACCOUNTED → 内存 commit；
  - 未提交 → 重试；
  - 无法判定 → Halt。
- 日 PnL 只认 `accounting_effects`；`pnl_records` 仅审计，禁止双计。
- POC-3 前不得派生/硬编码生产 `settlement_id`。

---

## 7. 故障恢复测试矩阵

| # | 场景 | 预期 | 持久化边界 | 幂等责任 |
|---|---|---|---|---|
| 1 | Fill 持久化成功、内存前崩溃 | 重启回放，仅一次 | WAL/PG fsync | `trade_id` |
| 2 | Fill 持久化失败 | 不更新内存；Halt/重试 | 无 durable | 调用方 |
| 3 | 交易所成交成功、本地未持久化 | 重取补回；不可用则 gap/Halt | 交易所/WAL | `trade_id` |
| 4 | 重复查询/重放 | 只入账一次 | 唯一键 | `trade_id` |
| 5 | 部分成交/多次成交 | 每笔独立，汇总正确 | 每笔 durable | `trade_id` |
| 6 | 历史不可用/分页不完整 | fail-closed，不结算 | 无完整事实 | 重取 |
| 7 | Settlement 先到、Fill 未同步 | 拒绝/挂起 | settlement PENDING | `settlement_id` |
| 8 | Preview 后、COMMIT 前崩溃 | 回滚，可重试 | D1 未提交 | `settlement_id` |
| 9 | COMMIT 后、内存前崩溃 | 重放，恰一笔 effect | PG COMMIT | `settlement_id` |
| 10 | COMMIT 结果不确定 | 查询判定，必要时 Halt | PG | `settlement_id` |
| 11 | 启动校验失败 | 不 Ready，Halt | WAL 校验 | 校验和 |
| 12 | 同一结算跨重启重放 | no-op，不重复 PnL | PG ACCOUNTED | `settlement_id` |

### 7.1 验证方法摘要

1. 在 fsync 后、内存 record 前注入崩溃。
2. 注入磁盘写失败 / 权限错误。
3. 崩溃后执行交易所对账。
4. 重复投递同一页 / 同一事件。
5. 构造 3 笔 partial fill，重复其中 1 笔。
6. 注入 500 / 空页 / 游标重复 / 超页。
7. 先发 Settlement，后发 Fill。
8. D1 事务内 kill。
9. D1 commit 后 kill。
10. 注入 commit 超时。
11. 篡改 / 删除 WAL 条目。
12. 重启后重发同一 Settlement。

---

## 8. 状态建议（不自行核准）

### 8.1 既有 Finding

| ID | 建议状态 | 说明 |
|---|---|---|
| `P0-RISK-001` | **PARTIAL** | 无生产结算源/持久化证据 |
| `P0-RISK-004` | 未 `VERIFIED/CLOSED` | 广播补强不等于可靠送达/消费 |

### 8.2 新候选观察（建议登记，待独立定级）

| 候选 ID | 严重性建议 | 问题 |
|---|---|---|
| `OBS-FILL-01` | P0 候选 | Fill 事实无持久化，重启无法重建逐笔 PnL |
| `OBS-FILL-02` | P0 候选 | 启动恢复依赖空 pending，`fetch_trades` 通常不执行 |
| `OBS-FILL-03` | P1 候选 | `poll_trades` 无分页、裸数组、500 条清空 |
| `OBS-FILL-04` | P1 候选 | fee 固定 0，`feeRateBps` 未使用，PnL 可能偏差 |
| `OBS-FILL-05` | P0 候选 | `apply_settlement` 无错误返回，消费者丢弃结果 |
| `OBS-FILL-06` | P0/P1 候选 | OrderStore 不存 `BUY_YES/BUY_NO`，PG 方向无来源 |
| `OBS-FILL-07` | 既有阻塞 | SettlementEvent 无 `settlement_id` |

- 整体 **LIVE NO-GO** 不变。

---

## 9. 实施依赖顺序与回滚风险

### 9.1 依赖顺序

1. 裁决事实源与耐久边界（§10）。
2. 更新 DCR / 实施计划。
3. 审查并合并 `0002` 迁移。
4. 实现 Fill WAL + 回放 + 校验 + 故障注入。
5. 订单方向持久化 + PG 订单/Fill 投影。
6. FillLedger Preview/Commit + 单测。
7. `SettlementAccountingRepo` D1 + 幂等。
8. `service.rs` 接入错误通道；消费者处理失败。
9. 启动恢复 + Ready/Halt 门禁。
10. 真实 PG 集成/并发/崩溃测试。
11. 独立审查。

### 9.2 回滚风险

- WAL 写入后不得直接删除；需先回放或迁移。
- `0002` down 会删除 retry/gate/fill 字段。
- 生产已写入后回滚需数据备份。
- 同时保留 WAL 与 PG fills 时，必须明确唯一权威。
- fail-closed 改动可能阻止 Ready，需明确人工恢复路径。

---

## 10. 需要批准的明确设计决策

| 编号 | 决策 |
|---|---|
| D1 | 事实源：B（WAL）+ A（D1 投影）+ C（对账），还是 A-first？ |
| D2 | fills 写入：D1 内 UPSERT，还是独立 fill writer 先落 PG？ |
| D3 | 耐久时延：每笔 fsync，还是批量 fsync？最大未持久化窗口？ |
| D4 | 失败范围：Halt 全部交易，还是仅暂停结算/新开仓？ |
| D5 | 完整性判定：token 水位/对账标准；历史不可用是否允许人工放行？ |
| D6 | 费用来源：`feeRateBps` / 对账单；0 fee 是否仅限特定市场？ |
| D7 | 方向来源：下单时持久化 `BUY_YES/BUY_NO`，还是从 token 元数据反推？ |
| D8 | WAL 运维：路径、权限、轮转、保留、加密、损坏处理。 |
| D9 | `0002` 内容：fills 扩展 + `fill_ingest_state` + retry + gate state 是否同批。 |
| D10 | 新 Finding 登记与定级：`OBS-FILL-01..06` 是否登记为正式 P0/P1。 |

---

## 最终状态

- Phase 3 保持 **PAUSED**。
- 本轮只读：未改代码、未提交、未 push、未执行迁移、未运行测试。
- `P0-RISK-001` 保持 **PARTIAL**。
- `P0-RISK-004` 未标 `VERIFIED / CLOSED`。
- 整体 **LIVE NO-GO** 继续成立。
