# Round 10 / T-13 整改指令 — GPT 审查意见经审计方交叉复核后下发（2026-12-04）

- **执行者**：OpenCode
- **编制方**：WorkBuddy（旺财，独立审计方）
- **上游**：GPT 对 T12-06 采样报告的 CHANGES_REQUESTED 审查意见 + 审计方独立交叉复核裁决
- **当前分支**：`feature/trading-database`
- **已知 HEAD**：`56d5733`
- **本轮性质**：报告修订、源码核查、证据补充。**不授权代码迁移 / Adapter 实现 / Producer 接线。**

---

## 0. 重要更正（必须先读）

GPT 审查意见中有一条**错误指令**，审计方已独立确证，OpenCode **不得执行**：

> ❌ **GPT 指令 2.1「修正官方费率表」——整条作废。**
>
> GPT 声称官方费率 `Crypto=0.07 / Finance=0.04 / Politics=0.04 / Mentions=0.04 / Tech=0.04 / Economics·Culture·Weather=0.05`，并要求追溯 OpenCode 报告的 `0.01` 来源、标记 `SOURCE NOT VERIFIED`。
>
> **审计方已实时抓取官方 `docs.polymarket.com/trading/fees.md`（2026-12-04），存档 `docs/samples/fees_official_live_2026-12-04.md`。逐项对拍：官方 14 行费率与 OpenCode 采样 `docs/samples/fees.md` 完全一致；GPT 声称的 11 项中 8 项错误，`0.07` 官方无任何出处，`0.04` 仅出现在永续（Perps）按 30 天量分档、非现货类别费率。**
>
> **正确费率表（以官方为准，勿改）：**

| 类别 | Taker 费率 |
|---|---|
| Crypto — BTC 5/15min up/down | 0.05 |
| Crypto — 其他 | 0.01 |
| Sports | 0.05 |
| Finance / Tech / Politics-选举 / Combos / Other | 0.05 |
| Politics-非选举 / Economics / Culture / Weather / Mentions | 0.01 |
| Geopolitics | 0 |

> `0.01` 来源已确证 = 官方 `trading/fees.md` 原文，**不标记 `SOURCE NOT VERIFIED`**。

---

## 1. 本轮任务

| # | 任务 | 严重度 | 是否授权实施 |
|---|---|---|---|
| T13-01 | T12-07：Data API v1 全仓调用清单 + state_sync 调用链分析 + v2 迁移方案 | P1 | ❌ 仅核查+方案，**不迁移** |
| T13-02 | T12-08：T12-03 适配器赢家源设计红线（负风险） | P1（Human 2026-12-04 拍板） | ❌ 仅记录红线，不实现 adapter |
| T13-03 | T12-09 / P1-02：手续费章节修订（用正确费率表） | P2 / P1 | 仅文档 |
| T13-04 | T12-10：Positions 完整性风险分析 | P1（候选，PROPOSED） | ❌ 仅分析，不升级不关闭 |
| T13-05 | T12-06 报告修订（除费率表外，采纳 GPT 其余合理意见） | — | 仅文档 |

---

## 2. T13-01（T12-07，P1）：Data API v1 调用路径核查

**审计方已固化的源码事实（OpenCode 须逐条独立复核确认，不得直接照抄落账）：**

| 项 | 源码位置 | 内容 |
|---|---|---|
| v1 `/positions` 调用 | `state_sync.rs:419` | `"{}/positions?user={}"`，无 `/v2` 前缀 |
| `data_api_host` 默认 | `server.rs:321` | `https://data-api.polymarket.com`（无 `/v2`） |
| 响应模型 | `state_sync.rs:37-52` | `RemotePosition` 用 `#[serde(rename="conditionId"/"avgPrice"/"currentValue"/"cashPnl")]`（camelCase） |
| 410 处理 | `state_sync.rs:430-437` | `!status().is_success()` → `Err`（fail-closed，非空仓） |
| 分页 | `state_sync.rs:417`、`:148` | cursor 循环，`MAX_PAGINATION_PAGES=100` |
| 去重字段 | `state_sync.rs:449` | 用 v1 `asset`，v2 为 `token_id` |

**OpenCode 须完成：**

1. **全仓搜索**（不限于 `state_sync.rs`）：`data-api.polymarket.com`、`/positions`、`/trades`、`/closed-positions`、`/activity`、所有 API Base URL / Endpoint 常量 / 请求构造。输出完整调用清单表：`| 文件 | 函数 | Endpoint | 调用场景 | 是否生产路径 |`。
2. **调用链分析**：`fetch_positions` 的调用者（`full_reconcile` / `full_reconcile_with_recovery`，`state_sync.rs:772/822`），确认属生产持仓对账路径；失败时上层如何处理（是否 halt / 是否容忍）。
3. **v2 迁移方案**（仅文档，覆盖）：请求参数、`/v2/positions` 前缀、snake_case 字段解析、envelope 解析、cursor 分页、空 `data` vs `data:null` 区别、HTTP 429/503、超时重试、dust floor（0.1 token）、archived/inactive、resolved-but-unredeemed、`entry_fees_usdc` 成本处理、同步水位/补漏。
4. **字段重映射清单**：`asset→token_id`、`size→current_size`、`avgPrice→avg_price`、`currentValue→current_value`、`cashPnl→(realized/unrealized/total_pnl)`。

**红线**：`T12-07 Implementation: NOT AUTHORIZED`。本轮只出清单+方案，提交后等审计方批准才可实施。

---

## 3. T13-02（T12-08，P1）：适配器赢家源设计红线

**Human 2026-12-04 已拍板 P1。** 写入 T12-03 适配器设计约束：

1. **赢家唯一解码源**：CLOB `tokens[].winner` 或 v2 `tokens[].final_price`（二者已在样本中交叉一致）。
2. **`v2/resolutions.price` 不得作为赢家源**——它是 UMA 链上原始价格（负风险组内索引编码，样本 `price="0"`/`reproposed="69"`），非 0/1 结果。
3. **`v2/resolutions` 仅用于取 `transaction_hash`/`log_index` 做链上复核**。
4. **负风险组内唯一赢家**：按 `neg_risk`/`neg_risk_market_id` 分组，组内仅允许唯一 `final_price=1` 的 token；多于一个或零个 → fail-closed。
5. **gamma `outcomePrices` 不可单源**：独立重跑已见 `outcomePrices=["0","0"]` 且 `umaResolutionStatus=None` 的已结算市场。

---

## 4. T13-03（T12-09 / P1-02）：手续费章节修订

用 §0 的**正确费率表**。报告须：

1. 保留官方公式 `fee = C × feeRate × p × (1-p)`（仅 taker；maker=0）。
2. 补充**已确证**项：舍入 = 5 位小数、最小手续费 = 0.00001 USDC（`fees.md` 原文）。
3. 明确**仍未确证**（标记 OPEN）：`feeSchedule.exponent` 精确语义、`maker_base_fee/taker_base_fee=1000` 与 `feeSchedule.rate` 的换算、`feesEnabled` 控制语义、买入/卖出手续费扣除方式、Maker rebate 入账时机（返佣实际收到后才入账，不得预抵扣/预估）。
4. 区分 `Taker Fee / Maker Rebate / Net Trading Cost`。
5. 区分 SDK 接口：`get_market(condition_id)` ≠ `get_clob_market_info(condition_id)`；`/markets/{id}` ≠ `/clob-markets/{id}`。
6. 明确逐笔成交手续费**需按公式计算**——`v2/trades` 无逐笔 fee 字段，`v2/positions.entry_fees_usdc` 是归集披露口径，不得误当逐笔。

---

## 5. T13-04（T12-10，P1 候选 / PROPOSED）：Positions 完整性分析

用审计方源码事实（§2 表）做分析，输出**三种判定之一**：

```
A. 已证实存在完整性缺陷
B. 设计上存在风险，但源码尚未证明实际影响
C. 系统本身不承诺完整持仓，接口范围已有明确限制
```

审计方预判为 **B**（cursor 分页已实现、410 fail-closed，但 dust/archived/inactive/resolved-but-unredeemed 无处理、去重字段仍 v1 `asset`、无链上余额校验）。OpenCode 需独立复核后给出判定；**不得擅自升级为已证实 Bug 或关闭**。若无法证明实际缺陷，保持 `T12-10: PROPOSED`。

---

## 6. T13-05：T12-06 报告修订

- 修订文件：`PHASE3_ROUND10_T12_06_SAMPLING_REPORT_2026-12-04.md`（如当前名为 `PHASE3_ROUND10_T12_FIRSTHAND_2026-12-04.md` 则改该文件）。
- 手续费章节：按 §0 正确费率表 + §4 修订（**不采用 GPT 错误费率**）。
- 增加独立小节 `Positions Data Completeness and Filtering Risks`。
- 链上 Winner 章节：补三层证据（CLOB Market State / Data API+Gamma / Polygon 链上核验）、链上核验字段清单（`chain_id/transaction_hash/receipt/log_index/event_signature/topics/payout_vector/block_number/finality_status/reorg_check` 等）、边界测试清单（disputed/reproposal/neg-risk/resolution 缺失/winner 不唯一/CLOB 与链上冲突/RPC 失败/历史回执不可用）。
- RPC Archive 章节：收窄绝对措辞（见 GPT 意见 §七，合理，采纳）。
- 明确 `transaction_hash + log_index` 本身不足以证明 Winner。
- **保留全部原始采样文件，不得删除或覆盖。**

---

## 7. 交付要求

1. 修订后的 T12-06 报告
2. T12-07 Data API v1 全仓调用清单
3. T12-07 state_sync 源码调用链分析
4. T12-07 v2 迁移方案
5. T12-10 Positions 完整性风险分析
6. 更新后的 `BUG_TRACKER.md` / `MASTER_TASKS.md`（仅登记有证据支撑的变更）
7. Git Diff（分项 commit，禁 `git add .`）

交付报告须含：`Branch / HEAD Before / HEAD After / Files Changed / Files Added / Files Deleted / Code Changes / Documentation Changes / Tests / Test Results / Unresolved Questions / Remaining Risks / Open Findings / Blocked Findings`。附可核验源码位置 + 样本路径 + Git Diff。

> 本轮为报告/核查任务，**如无代码修改，不得为凑测试结果做无关改动**；若改代码，须跑 `cargo fmt --check / cargo clippy --all-targets / cargo test（真实 PG，禁 SKIP/禁 SQLite 替代）/ python -m pytest -q（不可用须明示"未执行"）/ git diff --check`。

---

## 8. 禁止事项

1. 实施 T12-03 Adapter、T12-04 Producer Wiring、`SETTLEMENT_PRODUCER_ENABLED`。
2. 迁移/改动 v1 生产调用路径（T12-07 仅出方案）。
3. 修改交易语义、RiskConfig 阈值、aggregator/gRPC contract、`cold_wallet`、标准签名实现。
4. 删除或覆盖原始 API 样本。
5. 把任何 `FIXED_PENDING_REVIEW` 改为 VERIFIED；关闭 `P0-02`/`P0-03`。
6. 采用 GPT 的错误费率表（§0）。

---

## 9. 验收门禁（本轮结束时预期）

```text
Round 10 / T12-06:  DOCUMENTATION REVISION COMPLETED
                    SOURCE AUDIT COMPLETED
                    INDEPENDENT REVIEW PENDING
T12-07: P1 / OPEN（清单+方案已出，实施 NOT AUTHORIZED）
T12-08: P1 / OPEN（设计红线已入 T12-03 约束）
T12-09: P2 / OPEN
T12-10: P1 / PROPOSED（或仅在有实证时 OPEN）
P0-02:  OPEN / COMPLETENESS NOT PROVEN
P0-03:  OPEN
LIVE:   NO-GO
```

**最终：OpenCode 只负责报告修订、源码核查、证据整理。提交后由 WorkBuddy / GPT 独立复审；OpenCode 不得自我宣布 VERIFIED。**
