# Round 10 T12-06 一手采样报告 — 独立复审（2026-12-04）

- **复审方**：WorkBuddy（旺财，独立审计方）
- **被复审**：`docs/PHASE3_ROUND10_T12_FIRSTHAND_2026-12-04.md`（OpenCode，HEAD `56d5733`）
- **方法**：不采信原文；本机独立重跑 curl（经代理 `127.0.0.1:7897`）+ 逐项核对 `docs/samples/*.json` 字段 + `git show` 核对 T12-05 提交 + 源码核对 state_sync 调用链。
- **总体结论**：🟢 **报告属实，一手证据成立**；`T12-07` 独立确认成立；另发现 1 项设计正确性风险（负风险 winner 映射）+ 1 项 P1-02 口径升级。

---

## 1. 独立 curl 复跑（本机，代理 127.0.0.1:7897）

| 端点 | 预期 | 实测 | 结论 |
|---|---|---|---|
| `GET data-api.polymarket.com/v2/status` | 200 | **200** | v2 存活 ✓ |
| `GET data-api.polymarket.com/trades?limit=2`（v1） | 410 | **410** `{"error":"Data API v1 has been retired",...}` | v1 退役 ✓ |
| `GET data-api.polymarket.com/positions?user=…&limit=1`（v1） | 410 | **410**（同上） | **T12-07 风险端点确认失效** ✓ |
| `GET data-api.polymarket.com/v2/positions?user=…&limit=1` | 200+envelope | **200** `{"data":[…],"pagination":{…next_cursor…}}` | v2 信封 + snake_case ✓ |
| `GET clob.polymarket.com/markets/{condition_id}` | 200 | **200**（`closed:true, neg_risk:true`；`tokens[]` → Yes `winner=false`、No `winner=true`） | CLOB winner 公开 ✓ |

> 四条 v1/v2 关键结论全部独立复现，与报告 §1/§2 一致。

## 2. 采样字段逐项核对（`docs/samples/`）

| 报告声称 | 样本实证 | 判定 |
|---|---|---|
| v2 信封 `{data, pagination}` | `v2_positions.json` / `v2_trades.json` 均 `{"data":[...],"pagination":{...}}` | ✓ |
| v2 字段 snake_case | `proxy_wallet`/`condition_id`/`avg_price`/`current_size`/`transaction_hash` | ✓ |
| 游标分页 `next_cursor`（不靠 offset） | `pagination.next_cursor` 为 opaque base64；响应含 `offset:0` 回显但迁移文档明确"v2 用 cursor，无 offset 运算" | ✓（措辞略需精确，见 §4） |
| CLOB `tokens[].winner` | Yes=`false`、No=`true` | ✓ |
| CLOB `maker_base_fee`/`taker_base_fee`=1000 | 样本实测 1000 | ✓（语义未证实，见 §4） |
| v2 `/tokens` `final_price`（1=winner/0=loser） | Yes=`0.0`、No=`1.0` | ✓ |
| v2 `/resolutions` 含 `status/tx_hash/log_index`，**无 winning_asset_id** | `status:"resolved"`、`transaction_hash`、`log_index:"34"`；无 winner 字段 | ✓ |
| v2 `/trades` **无手续费字段** | 行内无 `fee_rate_bps`（`v2_positions` 仅有 `entry_fees_usdc` 累计口径） | ✓ |
| 手续费公式 `fee=C×feeRate×p×(1-p)`，仅 taker | `fees.md` 一手原文确认；费率表 0/0.01/0.05 | ✓ |

**关键交叉验证（一致）**：同一 `condition_id=0x7ba05d…076d6` 下，
- CLOB `tokens[].winner`：No=`true`、Yes=`false`
- v2 `tokens[].final_price`：No=`1.0`、Yes=`0.0`
- 同 token_id（No=`6833…77615`），`winner=true` ↔ `final_price=1.0`，二者严格一致 ✓

## 3. T12-05 独立复核（`require_settlement_identity`，commit `1250970`）

- `server.rs`：`TRADING_REQUIRE_SETTLEMENT_IDENTITY` 解析（默认 false；`1/true` 开、`0/false/空` 关、其余值 → `halt + Err` 启动失败）。
- `service.rs:745`：开关开启且 `condition_id/winning_asset_id` 任一缺失 → `halt_persisted` + `SettlementError::IdentityUnavailable`（fail-closed）。
- bin 单测 `require_settlement_identity_flag_semantics` 覆盖 8 分支。
- **结论**：🟢 交付属实；语义、默认值、fail-closed 均符合 T12-05 要求。顺序约束（先生产者接线，再开此开关）已在 MASTER_TASKS §7.12.12 记录。

## 4. 独立发现（审计方新增）

### Finding A — 负风险（neg-risk）市场：`v2/resolutions.price` ≠ 赢家 outcome（P1，设计正确性）

- 样本全部 5 个 gamma 市场均为 `neg_risk:true`，且 `outcomePrices` 均为 `["0","1"]`（即 5 个都是"输家"样本，**无一个正面对照赢家**）。
- `v2_resolutions.json` 的 `price:"0"`、`reproposed_price:"69"` 是 **UMA 链上原始价格（负风险组内索引编码）**，**不是** 0/1 结果；而真正赢家信息在 CLOB `tokens[].winner` / v2 `tokens[].final_price`。
- **含义**：T12-03 适配器若直接以 `v2/resolutions.price` 作为 winning outcome，负风险市场会**判错赢家 → 错误结算（资金风险）**。必须：
  1. 以 CLOB `winner` / v2 `final_price` 为赢家唯一解码源；
  2. `v2/resolutions` 仅用于取 `transaction_hash/log_index` 做**链上复核**；
  3. 负风险需按 `neg_risk_market_id`/`neg_risk` 分组，多 token 聚合时只允许组内**唯一** `final_price=1` 的 token。
- **定级**：P1（实盘阻断；若 T12-03 按错误口径落地即引入结算错误）。登记为 `T12-08`。

### Finding B — P1-02 手续费口径升级（P2）

- `fees.md` 一手确认的不止公式：**舍入 = 5 位小数、最小手续费 = 0.00001 USDC**、仅 taker、类别费率表（Geopolitics=0；多数 Crypto=0.01；Sports/Finance/Tech/Politics-选举/Combos=0.05；Economics/Culture/Weather/Mentions=0.01）。
- 报告 §2.4 将"舍入/最小单位"列为"仍未确认"，**与样本矛盾**——该项已被同一 `fees.md` 明确回答。
- 仍未确认（真实缺口）：① `maker_base_fee/taker_base_fee=1000` 与 `feeSchedule.rate`（0.01/0.05）的换算（疑似 `rate×1e5`，未对账证实）；② `feeSchedule.exponent` 的精确公式（文档仅言"exponent 作用于价格分量"，示例 `exponent=1`）；③ 每笔成交手续费需**按公式计算**，API 不返回逐笔 fee（仅 `v2/positions.entry_fees_usdc` 累计口径）。
- **裁决**：`P1-02` 可由"无权威口径"**升级为"有权威公式+舍入+费率表"**；但实现前仍需支出样本对账（base_fee↔rate、exponent）。登记为 `T12-09`。

## 5. 对报告 §4 的补充（报告未列但复核中显现）

- `v2/resolutions.price` 与 token `final_price` 的优先级/冲突处理——已在 Finding A 落地为"resolutions 不作赢家源"。
- `v2/trades`（匿名、无 user 过滤）`outcome_index` 可为 `999`（哨兵值）；`v2/trades?user=` 为真实 `0`。适配器解析需容忍 `999`。
- 公共 RPC 历史回执 `null`（1rpc）、archive 需付费节点——与报告一致，历史链上复核的成本前置确认。
- **gamma `?closed=true&resolved=true` 不可作赢家源**：独立重跑返回的 2 个市场出现 `outcomePrices=["0","0"]` 且 `umaResolutionStatus=None`、`negRisk=None`。即 gamma 的"已结算"过滤与结果字段存在 None/异常值，进一步佐证**赢家判定不能依赖 gamma `outcomePrices` 单源**，必须落到 CLOB `winner` / v2 `final_price` + 链上 `tx/log` 复核（与 Finding A 同源）。

## 6. 裁决汇总

| Finding | 等级 | 裁决 | 落地任务 |
|---|---|---|---|
| `T12-07` state_sync v1 `/positions` → 410 | **P1（生产阻断）** | **CONFIRMED**（独立复现） | 迁移 `/v2/positions`：URL + envelope + snake_case + `RemotePosition` 字段重映射（`asset`→`token_id`、`size`→`current_size`、`cashPnl`→`realized/unrealized/total_pnl`）+ cursor 分页 |
| `T12-08` neg_risk `resolutions.price` 非赢家源 | **P1（实盘阻断）** | **CONFIRMED**（样本佐证） | T12-03 适配器设计红线：赢家只认 CLOB winner / v2 final_price |
| `T12-09` P1-02 口径升级 | **P2** | **CONFIRMED** | P1-02 解除 BLOCKED 前置；剩余 base_fee↔rate、exponent 待样本对账 |

**T12-06 报告结论**：🟢 **一手证据成立、字段属实、v1 退役属实**；报告 §4 对负风险与手续费"未确认"的自评基本诚实，仅"舍入/最小单位"一项与样本矛盾（见 Finding B）。`P0-03` 不关闭；`LIVE = NO-GO` 不变。

## 7. 下一步（送 OpenCode 的 T-13 指令要点）

1. **T12-07（P1 优先）**：迁移 `fetch_positions` 到 v2（含 DTO 字段重映射 + 分页 cursor），附真实 PG + 真实网络 smoke 测试（v1 410 → v2 200）。
2. **T12-08（并入 T12-03 设计红线）**：适配器 winner 源约束 + 负风险组唯一赢家聚合，附 1 正面对照（赢家）+ 1 负风险输家样本。
3. **T12-09（P1-02）**：补 1 笔已知手续费成交样本，对账 base_fee↔rate、exponent，再行实现。
