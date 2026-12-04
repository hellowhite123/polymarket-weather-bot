# Round 10 T-12 一手采样结果（2026-12-04）

- **执行**：OpenCode（经系统代理 `127.0.0.1:7897`；本机 DNS 对 Polymarket 被污染，直连 TLS 被重置）
- **样本目录**：`docs/samples/`
- **状态**：T12-06 已完成采样；证据由“二手文档”升级为“一手响应”。
- **边界**：不关闭 `P0-03`；`LIVE = NO-GO`。

---

## 1. 采样清单（全部 HTTP 200，除标注）

| 文件 | 端点 | 结果 |
|---|---|---|
| `gamma_resolved.json` | `GET gamma-api/markets?closed=true&resolved=true&limit=5` | 200（含 `conditionId`/`clobTokenIds`/`outcomePrices`/`umaResolutionStatuses`） |
| `clob_market_detail.json` | `GET clob.polymarket.com/markets/{condition_id}`（公开） | 200（含 `tokens[].winner`、`maker_base_fee`/`taker_base_fee`） |
| `v2_resolutions.json` | `GET data-api/v2/resolutions?condition=…` | 200 |
| `v2_tokens.json` | `GET data-api/v2/tokens?condition=…` | 200 |
| `v2_trades.json` | `GET data-api/v2/trades?limit=2` | 200（游标分页） |
| `v2_trades_by_user.json` | `…/v2/trades?user=0x53dd…&limit=2` | 200（账户过滤可用） |
| `v2_positions.json` | `…/v2/positions?user=0x53dd…&limit=2` | 200 |
| `v2_status.json` | `…/v2/status` | 200 |
| `data_api_trades.json` | `GET data-api/trades?limit=2`（v1） | **410 Gone**（v1 已退役） |
| `fees.md` / `market-details.md` / `data-api-v2-migration.md` | 官方文档 | 200 |

---

## 2. 关键一手事实

### 2.1 Data API v1 已退役（2026-11-02）

- `GET /trades`、`/positions`、`/activity` 等 v1 路由返回 **410 Gone**（已实测 `/trades`）。
- v2 路由前缀 `/v2`；响应统一 `{data, pagination}`；字段改为 **snake_case**；分页用 `next_cursor`，**拒绝 `offset`**。
- **新问题（T12-07，P1）**：`state_sync.rs` 仍调用 v1 `data-api/positions` → 生产对账会失败；必须迁移到 `/v2/positions`（解析 envelope + snake_case）。
- 同一风险适用于任何 v1 `/trades` 调用点。

### 2.2 CLOB 市场详情（公开可读，无需 L2）

`GET https://clob.polymarket.com/markets/{condition_id}` 返回：

- `condition_id`、`question_id`、`closed`、`active`、`end_date_iso`；
- `tokens[]`：`token_id`、`outcome`、`price`、**`winner`**（已结算市场为 `true/false`）；
- `maker_base_fee` / `taker_base_fee`（样本 = 1000；**语义待确认**，见 §2.4）。

> 这是目前最直接的 condition→winning_asset 公开来源，可作为 T12-03 的 CLOB 侧字段源。

### 2.3 data-api v2：resolution / token / trade

- `/v2/resolutions?condition=…`：
  `status="resolved"`、`condition_id`、`transaction_hash`、`log_index`、`was_disputed`、`proposed_price`、`reproposed_price`、`price`、`last_update_timestamp`。
  **不含 winning_asset_id**，需与 tokens 联接。
- `/v2/tokens?condition=…`：
  `token_id`、`condition_id`、`outcome`、`outcome_index`、`resolved`、**`final_price`**（1=winner，0=loser）、`opposite_token_id`。
- `/v2/trades?user=…`：
  `proxy_wallet`、`side`、`token_id`、`condition_id`、`size`、`price`、`timestamp`、`transaction_hash`、`outcome`、`outcome_index`。
  **无手续费字段**（`fee_rate_bps` 不在 v2 trade 行中）。
  `next_cursor` 游标分页；可按 `user` / `condition` / `event_id` 过滤。

**P0-03 可行路径**：`condition_id → /v2/tokens` 取 `final_price==1` 的 token + `/v2/resolutions` 的 `status/tx/log` + CLOB `tokens[].winner` 三方交叉；链上用 `transaction_hash/log_index` 复核。

### 2.4 手续费（P1-02 的重大进展）

官方文档（`fees.md`）一手确认：

```text
fee = C × feeRate × p × (1 - p)
```

- **只向 taker 收费；maker 为 0**；
- 按类别费率：0 / 0.01 / 0.05（Geopolitics=0；多数 Crypto=0.01；Sports/Finance/Tech/部分 Politics/Combos=0.05）；
- 市场级参数（新版市场对象）：`feesEnabled` + `feeSchedule{ rate, exponent, takerOnly, rebateRate }`；
- 手续费以 USDC 计，随价格对称（0.3 与 0.7 同额）。

**仍未确认**：`exponent` 的完整公式（文档示例 `exponent=1` 对应 `p(1-p)`）、舍入/最小单位、`maker_base_fee/taker_base_fee` 与 `rate` 的换算（样本 1000 需核实是否 bps×1e5 或旧字段）、返佣是否影响净额。
→ **P1-02 可从“无口径”升级为“有权威公式，待 exponent/舍入确认”**，仍需支出样本对账。

### 2.5 RPC 可用性

- `polygon-rpc.com`：401（"API key disabled"）。
- 可用（经代理）：`https://1rpc.io/matic`、`https://polygon-bor-rpc.publicnode.com`、`https://polygon.drpc.org`（`eth_blockNumber` 正常）。
- 历史交易回执：1rpc 对旧 tx 返回 `null`；publicnode 要求 archive token；**历史回填需要付费 archive 节点**，实时/近期块核验可用公共节点。

---

## 3. 对 T12-03 / T12-04 的影响

1. **适配器数据源可落地**：
   - 主源：CLOB `/markets/{condition}`（winner、fee 字段，公开）；
   - 交叉源：Gamma `markets`（condition/token/outcomePrices）+ data-api `/v2/resolutions` + `/v2/tokens`；
   - 权威核验：Polygon RPC（近期块；历史需 archive）。
2. **实时性**：CLOB `market_resolved` WebSocket 仍未采样（需实时挂机），但 CLOB 轮询 + v2 resolutions 可作为候选/终态输入；WS 接入可后补。
3. **新任务 T12-07（P1）**：迁移 `state_sync`（及任何 v1 调用）到 Data API v2。
4. **P1-02**：公式与费率已一手确认；实现前需确认 exponent/舍入与旧字段换算。

---

## 4. 未验证 / 风险

- `maker_base_fee/taker_base_fee=1000` 与 `feeSchedule.rate` 的映射未证实；
- `v2/resolutions` 的 `price` 与 token `final_price` 的优先级/冲突处理未验证；
- 负风险（neg-risk）市场 winner 解析需多 token 聚合（样本已见 `neg_risk=true`）；
- 公共 RPC 的 `eth_getLogs` 区块跨度限制未系统测试；
- 采样仅覆盖少量市场，需扩样（争议、改判、分批、重放）。
