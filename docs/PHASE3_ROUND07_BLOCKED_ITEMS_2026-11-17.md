# Phase 3 — Round 07 阻断项调查报告（2026-11-17）

- **分支 / HEAD**：`feature/trading-database` / `fe53960`
- **结论**：`P0-03`、`P1-02` **完全阻断**；`P0-02` **部分阻断**（交易所对账 + 进程级崩溃注入）；`P1-13` 为前序遗留阻断。
- **处置原则**：无权威上游事实时**不猜测、不硬编码、不推导**；宁可 fail-closed。
- **影响**：`LIVE NO-GO` 不变；本文件**不**申请任何 Schema/API 变更，仅给出“若决策批准后的建议方案”。

---

## 1. `P0-03` — 生产 `settlement_id` 来源不可证明

### 1.1 事实证据（源码）

| # | 位置 | 事实 |
|---|---|---|
| 1 | `src/fast/market_events.rs:172-180` | `SettlementEvent` 含 `token_id` / `outcome` / `settled_at` / `uma_proposal` / `settlement_id: Option<String>`；注释明确“`None` 时 D1 模式必须 fail-closed；POC-3 前不得硬编码/推导”。 |
| 2 | `src/fast/market_events.rs:706-713` | `mark_settled(...)` 是 `mark_settled_with_identity(..., None)` 的薄包装——**固定传 `None`**。 |
| 3 | 全仓检索 | `mark_settled*` 除定义外**只出现在测试**（`market_events.rs` 单测、`service.rs` 单测）。**生产代码无任何调用方**：没有组件把“市场已结算”转换为 `SettlementEvent`。 |
| 4 | `src/grpc/service.rs:1565-1598` | `consume_trade_events` 会消费 `MarketEvent::Settlement` 并调用 `apply_settlement_with_id(..., evt.settlement_id.as_deref())`——**消费端已就绪**，瓶颈在**生产端**。 |
| 5 | `src/grpc/service.rs:893-901` | 缺少 `settlement_id` 时直接 `Err("缺少生产 settlement_id（POC-3 前禁止推导/硬编码）")`。 |
| 6 | `src/fast/market_events.rs:348/518/553` | Poller 只有 `poll_trades` / `poll_order_book` / `poll_open_orders`，**没有结算/结果查询方法**。 |

### 1.2 为什么不能自行生成

| 候选方案 | 否决理由 |
|---|---|
| `format!("{token_id}:{settled_at}")` | `settled_at` 来自本地观测时刻，重放/重启可能不同；同一结算可能产生多个 ID → 二次入账。 |
| `format!("{token_id}:{outcome}")` | 同一 token 若发生争议改判，会与旧结算撞 ID → 漏计新结算。 |
| 用 DB 自增/UUID | 重放会生成新 ID，幂等彻底失效。 |
| 用 `condition_id` | 一个 condition 可能对应多 token（YES/NO），且仍需结算时间/轮次区分。 |

### 1.3 需要的上游输入（解除阻断的最小集合）

1. **权威字段**：结算事件中稳定、唯一、可重放的标识（例如 Polymarket 的 `resolution_id` / `market_id + resolution_timestamp`，以实际 API 为准）。
2. **唯一性范围**：`(account_id, settlement_id)` 唯一即可，还是必须全局唯一？跨账户是否共享？
3. **稳定性保证**：同一结算重复下发时 ID 不变；不同结算周期 ID 不同。
4. **真实样本**：至少 1 条原始 payload（含字段名、类型、时区/精度）+ 1 条重复下发样本。
5. **重放语义**：服务重启后重新拉取历史结算，是否返回相同 ID。

### 1.4 建议契约（待批准，不实施）

```text
SettlementEvent.settlement_id:
  type: string (非空, ASCII, ≤ 128)
  source: 上游结算事件的稳定标识（禁止本地时间/UUID/自增）
  uniqueness: (account_id, settlement_id) 唯一
  immutability: 同一结算事件重放必须逐字节相同
  missing: fail-closed（保持现状）
```

### 1.5 若批准变更 Schema 的建议（**未执行**）

当前 `fills` 无 `settlement_id`，身份关联暂由 `pnl_records` 承载（方案 A，已获准用于本轮）。

若复审要求强关联，建议（需单独审批 + 冻结 Schema 例外）：

```sql
-- 建议：0004_fills_settlement_link.up.sql（未创建）
ALTER TABLE fills ADD COLUMN settlement_id TEXT;
CREATE INDEX idx_fills_account_settlement
  ON fills (account_id, settlement_id) WHERE settlement_id IS NOT NULL;
-- 回填来源：pnl_records(pnl_type='realized_fill', settlement_id, fill_id)
```

- **风险**：`fills.settlement_id` 一旦写入即不可变；部分结算/争议回滚需要额外状态机，不能只靠该列。
- **影响面**：`0001_init.up.sql` 不可改；新增 migration 需批准；`settlement_repo` 查询与 `AlreadyApplied` 路径需同步改造。
- **本轮决定**：**不新增 migration**，保持方案 A。

### 1.6 结论

`P0-03` = **BLOCKED**。在提供 §1.3 的最小集合之前，任何“实现”都等于猜测，会把“可检测的 fail-closed”换成“不可检测的错账”。

---

## 2. `P1-02` — 手续费权威口径缺失

### 2.1 事实证据（源码）

| # | 位置 | 事实 |
|---|---|---|
| 1 | `src/grpc/service.rs:1168-1180` | `on_market_trade` 构造 `FillFact` 时 `fee: 0.0`、`fee_rate_bps: None`。 |
| 2 | `src/grpc/service.rs:1320-1341` | `apply_recovery` 的 `MarkOrderFilled` 同样 `fee: 0.0`、`fee_rate_bps: None`。 |
| 3 | `src/grpc/service.rs:974-977` | `fee_rate_bps` 仅从 **canonical fill 字段**解析（用于结算请求的 digest 输入），**不是**从交易所费率计算出的应收手续费。 |
| 4 | `src/fast/order_state.rs` / `fills` 表 | `fee` 字段存在且可持久化，**缺的是取值来源**，不是存储能力。 |
| 5 | 全仓 | 无任何 `taker_fee` / `maker_rebate` / `fee_rate` 配置或 API 解析。 |

### 2.2 对资金的影响

- 已实现 PnL = 毛 PnL；若真实存在手续费，**净 PnL 被系统性高估**。
- 由 PnL 派生的日亏损阈值、仓位限制、熔断判断会**低估**风险。
- 结算时 `pnl_records` / `accounting_effects` 记录的是同一高估值，且**不可事后自动纠正**（需人工对账）。

### 2.3 需要的上游输入

1. **费率来源**：CLOB trade payload 是否直接返回 `fee`？还是需要按市场费率表计算？
2. **口径**：maker/taker 区分；按 notional（USDC）还是按 shares；是否含返佣/rebate。
3. **精度与舍入**：小数位、舍入方向（half-up / half-even）、最小计费单位。
4. **缺失策略**：字段缺失时应 fail-closed 还是标记 `Unknown` 并禁止结算。
5. **真实样本**：≥3 条含手续费的成交流水（含 0 费与收费各一）+ 对应市场费率表。
6. **币种**：手续费是否以 USDC 结算、是否从成交额中扣减。

### 2.4 建议契约（待批准，不实施）

```text
FillFact.fee:
  semantics: 该笔成交实际产生的手续费（正数=支出）
  unit: USDC
  precision: 6 dp, round half-up
  source: 上游 trade payload 的 fee 字段；缺失 → 记录 fee_rate_bps=None 并 fail-closed（禁止进入 ACCOUNTED）
FillFact.fee_rate_bps:
  来源：市场费率表或 payload；与 fee 必须自洽（|fee - notional*bps/10000| ≤ 1e-6）
```

### 2.5 影响面

- **Schema**：无需变更（`fills.fee` 已存在）。
- **API**：若 fee 由上游 payload 提供，无需改 proto；若需本地按费率表计算，需要新增“市场费率”数据源与配置（非 proto 变更）。
- **Digest/WAL**：字段已在身份内，接入后历史 `fee=0` 记录会因事实不同而 `Conflict`（预期，可检测）。

### 2.6 结论

`P1-02` = **BLOCKED**。当前 `fee=0` 是**未验证假设**，不得以“暂未观察到收费”替代权威口径。

---

## 3. `P0-02` — 部分阻断（已完成部分见实施报告 §3）

### 3.1 已完成（可验证）

| 能力 | 证据 |
|---|---|
| WAL 幂等追加 / 冲突拒绝 | `fill_wal.rs:503 append_fill` + 事实索引；`fill_wal` 7 项测试 |
| 恢复统一事实构造 | `fill_records.rs:527 rebuild_from_wal_facts` → `FillRecord::from_fact` |
| WAL ↔ Ledger 集合核对 | `fill_records.rs:752 verify_matches_wal`；启动接线 `server.rs`（不一致 → Halt；production 拒绝启动） |
| 恢复冲突语义 | `service.rs:1298 apply_recovery` → `Some(false)` ⇒ Failed + `halt_persisted` |
| 门禁顺序 | `startup_gate.rs` Early/Recovery 拆分；`REQUIRED_STEPS` 5 项含 `state_sync` |

### 3.2 阻断 A — 交易所成交 **completeness reconciliation**

**证据**

- 启动流程仅有 WAL replay + 集合摘要核对；**没有**“向交易所查询区间成交并与本地集合比对”的步骤。
- `fill_wal_replay` 步骤被显式标记 `Unavailable("... completeness reconciliation BLOCKED（缺交易所成交数据源）")`，production 因 required step 未 `Ok` 而**继续拒绝 READY**（正确的 fail-closed）。
- `service.rs:1602-1607`：broadcast `Lagged(n)` 会**丢弃事件**，日志写明“可能含成交，依赖 StateSync 对账兜底”。而 `StateSync` 只对账**订单/持仓**（`server.rs:300-433`），**不还原逐笔成交事实**。
- 结论：**WAL 自洽 ≠ 与交易所一致**。若订阅丢消息或进程在成交到达前崩溃，WAL 与 Ledger 完全一致但都**少于**真实成交 → 仓位低估、结算少算。

**需要的外部条件**

1. 只读成交流水接口（如 `/data/trades` 或等价）与认证方式；
2. 分页/时间窗口语义、历史保留期、最终一致性延迟；
3. 可持久化的 `since` 水位（按 `(account_id, token_id, timestamp)`）；
4. 允许在测试环境拉取一个已知区间的样本用于比对。

**建议实现契约（待批准）**

```text
启动时：
  remote = fetch_trades(window=[watermark, now])
  missing_local  = remote - wal_facts      → 必须补写 WAL 后恢复
  extra_local    = wal_facts - remote      → Conflict + Halt
  watermark      = max(remote.timestamp)
只有 missing_local.is_empty() && extra_local.is_empty() 才允许 fill_wal_replay=Ok
```

> 注意：该步骤需要**新的外部 IO 与持久化水位**，属于新增能力；在获得数据源前不得用“WAL 自洽”冒充通过。

### 3.3 阻断 B — 真实 OS 级进程 kill 注入

**证据**

- `main` 依赖钱包私钥、CLOB 凭证、链上 RPC（`server.rs:291-300` 解锁钱包/认证），测试环境无法启动生产二进制。
- 现有崩溃场景为“写入后直接退出 / 故障注入策略”，**不是** OS 级 `kill -9`。
- 需要证明的三个时间点未被真实覆盖：
  1. WAL `fsync` 后、Ledger 入账前；
  2. Ledger 入账后、Settlement Preview 前；
  3. PG `COMMIT` 发出后、响应到达前（不确定窗口）。

**需要的外部条件**

- 可注入的钱包/交易所 stub（或用测试网络凭证）以启动真实二进制；
- 允许在 Windows 上强制终止进程（当前环境可做，但缺少可启动的目标）；
- 或批准容器化/进程隔离测试方案。

### 3.4 结论

`P0-02` = **IN_PROGRESS**，不得关闭。已完成的集合核对显著降低了“恢复不完整”的风险，但**不能**替代交易所侧完整性证明。

---

## 4. `P1-13`（前序遗留）— DB 拓扑与 TLS

| 项 | 事实 |
|---|---|
| 现状 | PG pool 使用 `NoTls`；`docker-compose.yml` 无 PostgreSQL 服务，生产网络拓扑未定义。 |
| 影响 | 跨不可信网络时明文传输凭证与账务数据；中间人可篡改结算/Q 状态。 |
| 解除条件 | 明确部署拓扑（同机 / 私网 / 跨网）+ 证书与依赖批准。 |
| 本轮 | 未改动，维持 `BLOCKED`。 |

---

## 5. 阻断项汇总

| ID | 状态 | 阻断原因 | 解除所需 | 需谁决策 |
|---|---|---|---|---|
| `P0-03` | **BLOCKED** | 无生产 `settlement_id` 字段/样本/生产者 | 上游字段 + 样本 + 唯一性/重放语义 | 上游数据方 + 架构 |
| `P1-02` | **BLOCKED** | 无手续费权威口径与样本 | 费率来源 + 口径 + 样本 + 缺失策略 | 业务/财务 + 上游 |
| `P0-02` | **部分 BLOCKED** | 无交易所成交流水；无法启动真实进程做 kill 测试 | 只读 API + 历史窗口保证；可启动的测试二进制/容器 | 基础设施 + 交易所接入 |
| `P1-13` | **BLOCKED**（前序） | DB 拓扑未定义、`NoTls` | 拓扑 + 证书 + 依赖批准 | 基础设施 |

---

## 6. 明确不做的事（防止“为了通过而妥协”）

1. 不生成、推导或硬编码 `settlement_id`。
2. 不把 `fee` 设为任何“估计费率”。
3. 不把 WAL replay 成功标记为 completeness 通过。
4. 不把 `Unavailable` 改为 `Ok` 以让 production READY。
5. 不修改 `0001_init.up.sql`、Schema v3.1、`RiskConfig`、proto、聚合器或交易语义。
6. 不在缺少证据时标记 `VERIFIED` / `LIVE GO`。
