# T13-01 Data API v1 全仓核查与 v2 迁移设计（2026-12-04）

- **性质**：AUDIT / DESIGN ONLY（本轮不修改生产代码）
- **基线**：`feature/trading-database` / HEAD `56d5733`
- **结论**：Data API v1 **确已退役（410）**；仓库中仅有 **1 处** Data API 调用（`state_sync::fetch_positions`），当前会返回 `Err`（fail-closed，不会静默清仓）。v2 迁移存在 **DTO、信封、分页、默认过滤** 四处必须同时修改。
- **Finding 归属**：v1 退役 = `T12-07`（**P1 / CONFIRMED**，本文件）；仓位完整性 = `T12-10`（**P1 / PROPOSED**，见 `T13-04`）。

---

## 1. 全仓 Data API v1 调用清单

检索命令（可复跑）：

```bash
rg -n "data-api|data_api|/positions|/trades|/activity|/holders" .
```

| # | 文件:行 | 方法 | URL | DTO | 分页 | 调用者 |
|---|---|---|---|---|---|---|
| 1 | `src/fast/state_sync.rs:418-424` | GET | `{data_api_host}/positions?user={wallet}`（可选 `&next_cursor=`） | `RemotePosition`（camelCase：`conditionId`/`avgPrice`/`currentValue`/`cashPnl`/`asset`） | 顶层 `next_cursor`；最多 100 页；重复 cursor → Err | `fetch_positions` ← `full_reconcile_with_recovery`（`state_sync.rs:772`）← `server.rs:331`（启动）与 `server.rs:532`（30s 循环） |
| 2 | `src/fast/state_sync.rs:547` | GET | `{clob_host}/data/trades?user=…` | `RemoteTrade`（camel + snake alias） | 顶层 `next_cursor` | `fetch_trades`（CLOB，**不是** Data API） |
| 3 | `src/fast/market_events.rs:358` | GET | `{clob_host}/data/trades?token_id=…` | `TradeApiResponse` | 顶层 `next_cursor` | `MarketEventPoller::poll_trades`（CLOB，L2 认证） |
| 4 | `src/fast/state_sync.rs:474` | GET | `{clob_host}/data/orders` | 原始 JSON | 顶层 `next_cursor` | `fetch_open_orders`（CLOB，L2 认证） |

- **只有 #1 属于 Data API**；#2–#4 是 CLOB 未版本化 `/data/*`，不受 data-api v1 退役影响，但需单独关注其生命周期。
- 无 Python/脚本层 Data API 调用（`rg` 仅命中 Rust 与测试 mock）。

## 2. `data_api_host` 初始化与运行配置

- `server.rs:321`：**硬编码** `"https://data-api.polymarket.com"`，无环境变量覆盖。
- `StateSync::new(clob_host, data_api_host, wallet, creds)`（`state_sync.rs:332-348`）保存字符串，后续直接字符串拼接 URL。
- 测试 mock：`tests/p0_production_validation/state_sync_startup.rs:67/105/150` 以 `/positions` 路径模拟。

## 3. `state_sync` 完整调用链（源码）

```text
server.rs:327  snapshot_positions()
server.rs:328  snapshot_pending_exchange_order_ids()
server.rs:331  state_sync.full_reconcile_with_recovery(...)   // 启动
  └─ state_sync.rs:772  fetch_positions() → GET /positions（v1）
  └─ state_sync.rs:773  fetch_open_orders() → GET /data/orders（CLOB）
  └─ state_sync.rs:785  fetch_trades()（仅当 pending 消失时；CLOB）
  └─ state_sync.rs:799  reconcile_positions()
  └─ state_sync.rs:801  build_recovery_plan()
server.rs:338  service.apply_recovery(&recovery)              // 启动
server.rs:532  full_reconcile_with_recovery(...)              // 每 30s
server.rs:586  svc.apply_recovery(&recovery)                  // 每 30s（有差异时）
```

`build_recovery_plan` 的仓位行为（`state_sync.rs:1082-1104`）：

1. 远端有、与本地差 > `DEFAULT_POSITION_TOLERANCE=1.0` → `RebuildPosition(qty=remote.size)`；
2. **本地有、远端没有且 `local_qty != 0` → `RebuildPosition(qty=0, notional=0)`（本地清零）**。

`apply_recovery` 对 `RebuildPosition(qty=0)`：`risk_state.positions.remove(token)` + `RiskEngine.sync_position(token, 0, 0)`（`service.rs:1512-1529`）。

## 4. v1 vs v2 差异（一手样本 + openapi）

| 维度 | v1（当前代码假设） | v2（官方） | 代码现状 |
|---|---|---|---|
| 路由 | `/positions` | `/v2/positions` | 仍 v1；实测 410 |
| 信封 | 裸数组或 `{data,next_cursor}` | `{data,pagination:{limit,offset,has_more,next_cursor}}` | `PaginatedResponse` 只读**顶层** `next_cursor`；v2 嵌套会被忽略 → **只取第一页且不报错**（若 DTO 能解析） |
| 字段 | camelCase：`asset`/`conditionId`/`avgPrice`/`currentValue`/`cashPnl` | snake_case：`token_id`/`condition_id`/`avg_price`/`current_value`/`realized_pnl` | `RemotePosition` 无 alias → v2 反序列化失败（**Err**，非空仓） |
| 分页参数 | `next_cursor` | `cursor` | 需改参数名 |
| 默认过滤 | 未证明 | 文档：`status` 默认 OPEN；`include_archived` 可选；`filter_type/filter_amount` | 现有代码不传过滤参数 → 迁移后仍受默认值影响 |
| 错误 | - | 非 2xx 返回错误体；`data:null` 表示已记录的空结果 | 现有代码非 2xx → `Err`（已实证 410 → Err） |

**关键结论**：v1 410 的当前行为是 **`fetch_positions` 返回 Err**；启动路径 `?` 直接失败，30s 路径进入错误分支（不调用 `apply_recovery`）。因此**当前不会因 410 静默清仓**；风险在“迁移 v2 时若 DTO 修好但分页/过滤未修”，会变成“只看到第一页/默认 OPEN”的**不完整远端集合**，再叠加本地清零逻辑 → 可能误清仓。

## 5. v2 迁移设计（仅设计）

### 5.1 配置
- 新增 `DATA_API_HOST`（默认 `https://data-api.polymarket.com`）+ 代码固定 `/v2` 前缀；禁止在路径中混用 v1。
- 启动日志打印实际 host/路径，便于审计。

### 5.2 DTO（示例，不改代码）

```rust
#[derive(Deserialize)]
struct V2Position {
    #[serde(rename = "token_id")] token_id: String,
    #[serde(rename = "condition_id")] condition_id: String,
    #[serde(rename = "current_size")] current_size: f64,
    #[serde(rename = "avg_price")] avg_price: f64,
    #[serde(rename = "current_value")] current_value: f64,
    #[serde(rename = "realized_pnl")] realized_pnl: f64,
    status: String,
    redeemable: bool,
    mergeable: bool,
    archived: bool,
}
```

### 5.3 信封与分页
- 新增 `V2Envelope<T> { data: Vec<T>, pagination: V2Pagination }`，读取 `pagination.next_cursor`；
- 请求参数 `cursor=`；保留重复 cursor 检测与 `MAX_PAGINATION_PAGES`；
- 禁止使用 `offset`（v2 会 400）。

### 5.4 完整性过滤（必须显式）
- `status`：至少覆盖 `OPEN` + `REDEEMABLE`（按官方枚举；`REDEEMABLE_LOST`、`MERGEABLE` 是否纳入需与对账语义一起裁决）；
- `include_archived=true`（或显式决定排除并记录为已知缺口）；
- `filter_type/filter_amount`：若用于 dust，必须证明“远端不返回 = 真实零仓位”，否则不得触发本地清零；
- 分页必须走到 `next_cursor=null`；任何一页失败 → 整体 Err，不返回部分集合。
- **dust floor（0.1 token）**：`filter_type/filter_amount` 的默认值与语义必须先证明“远端不返回 = 真实零仓位”，否则不得用于清零。
- **HTTP 429/503 与超时**：按可重试处理（退避），不得映射为空集合；持久失败 → Err + 不 READY。
- **同步水位/补漏**：记录最后一次完整快照时间/游标；若窗口不连续（`start/end`）或游标无法续接，必须做全量快照，不得增量拼接。
- **`entry_fees_usdc`**：v2 归集披露字段，**不是**逐笔 fee；不得用于逐笔手续费或成本基础回填。
- **`include_archived=true` 的代价**：若包含 archived，需在模型层标记 `archived` 并参与完整性判断（是否清零需裁决），不能静默丢弃。

### 5.5 对账语义（设计红线）
- **不完整快照不得用于清零**：只有当远端集合被证明完整（过滤条件 + 游标终止）才允许 `RebuildPosition(qty=0)`；
- 否则保持本地仓位 + `unresolved` / `Reconciling`，不得进入 READY；
- 本地清零动作需单独审计日志（token/旧值/证据来源）。

## 6. 兼容性测试计划（无网络、fixture 回放）

1. v2 envelope + snake_case 解析（含 `pagination.next_cursor`）；
2. 两页 cursor 拼接、重复 cursor → Err、超过 100 页 → Err；
3. 非 2xx（410/400/500）→ Err，**不得**返回空集合；
4. `data:null` 与空数组的区分；
5. `include_archived` / `status=REDEEMABLE` fixture：本地有仓位时不得误清零；
6. dust fixture（`filter_amount`）证明过滤语义后再决定是否清零；
7. 与旧 v1 fixture 的差分测试：同语义输入下仓位集合一致；
8. 启动/30s 调用链注入 v2 mock：失败时 TradingGate 不 READY、零清零动作。

## 7. 非目标

- 本轮**不**修改 `state_sync`、**不**切 v2、**不**启用生产者；仅交付本设计与测试计划。
- `T12-07` = **P1 / CONFIRMED**（v1 410，迁移实施 NOT AUTHORIZED）。
- `T12-10` = **P1 / PROPOSED**，直到仓位完整性获得调用链与实测证据（见 `T13-04`）。
