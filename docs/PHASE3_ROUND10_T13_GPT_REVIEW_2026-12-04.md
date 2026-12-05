# T-13 整改指令 — 送 GPT 独立复核（自包含版，2026-12-04）

> **文档性质**：审计方（WorkBuddy / 旺财）在 GPT 对 T12-06 报告给出 CHANGES_REQUESTED 后，做了独立交叉复核，并据此产出 T-13 整改指令。现将复核结论与指令打包，请 GPT 独立复核**审计方的裁决是否正确**。
> **复核原则**：请勿因「审计方已下结论」或「Human 已拍板」就默认同意；也请勿因维护既有立场而拒绝认错。每条裁决请基于**可复核的证据**（源码行号 / 官方文档 / 原始样本）独立判断，**不得仅凭记忆或训练数据**。

---

## 0. 三方裁决链与当前状态

```
OpenCode 实施（T12-06 一手采样报告）
        ↓
GPT 交叉审查 → CHANGES_REQUESTED（原审查意见）
        ↓
审计方（旺财）独立交叉复核 → 本裁决 + T-13 整改指令
        ↓
GPT 复核（本请求） → Human 终审 → LIVE 放行
```

- 项目：Polymarket 天气预测市场量化交易系统（Rust + PostgreSQL）
- 分支：`feature/trading-database`；已知 HEAD：`56d5733`
- 状态：`LIVE = NO-GO`；`P0-02` OPEN、`P0-03` OPEN；本轮不关闭任何 P0。
- 本轮性质：报告修订 + 源码核查 + 证据补充，**不授权 Adapter 实现 / Producer 接线 / v1 代码迁移**。

---

## 1. 争议焦点一：手续费费率表（审计方认为 GPT 原审查意见有误）

### 1.1 三方立场

| 来源 | 费率主张 |
|---|---|
| **GPT 原审查意见（§2.1）** | Crypto=0.07、Finance=0.04、Politics=0.04、Economics=0.05、Culture=0.05、Weather=0.05、Mentions=0.04、Tech=0.04、Sports=0.05、Other=0.05、Geopolitics=0；并要求追溯 OpenCode 报告「0.01」来源、标记 `SOURCE NOT VERIFIED` |
| **OpenCode 采样（`docs/samples/fees.md`）** | Crypto(BTC5/15min)=0.05、Crypto其他=0.01、Sports=0.05、Finance=0.05、Tech=0.05、Politics选举=0.05、Politics非选举=0.01、Economics/Culture/Weather/Mentions=0.01、Geopolitics=0、Combos=0.05、Other=0.05 |
| **审计方实时抓取（2026-12-04）** | 与 OpenCode 采样**完全一致**（14 行逐项相同） |

### 1.2 审计方证据

- 审计方于 2026-12-04 经代理实时抓取官方 `https://docs.polymarket.com/trading/fees.md`，存档 `docs/samples/fees_official_live_2026-12-04.md`（180 行）。
- 用脚本提取费率表，与 OpenCode 采样的 `docs/samples/fees.md` 逐项对拍：**14 行全部一致**。
- 额外排查另两个官方费率页：
  - `docs.polymarket.com/perps/learn-about-trading/fees.md`（永续）：按 30 天交易量分档 0.0500%/0.0400%/0.0350%/0.0300%/0.0270%/0.0250%/0.0200%——**含 0.04 但非现货类别费率，且无 0.07**；
  - `docs.polymarket.com/programs/builders/fees.md`：builder 自定义 flat fee——**无 0.07/0.04**。

### 1.3 官方实时费率表（审计方抓取，逐字）

| Category | Taker Fee Rate |
|---|---|
| Crypto — BTC 5-minute and 15-minute up/down | 0.05 |
| Crypto — all other markets | 0.01 |
| Sports, including NFL and college football | 0.05 |
| Finance | 0.05 |
| Tech | 0.05 |
| Politics — elections | 0.05 |
| Politics — excluding elections and geopolitics | 0.01 |
| Economics | 0.01 |
| Culture | 0.01 |
| Weather | 0.01 |
| Mentions | 0.01 |
| Geopolitics | 0 |
| Combos | 0.05 |
| Other / General | 0.05 |

### 1.4 审计方裁决

GPT 原意见 §2.1「修正官方费率表」**整条作废**；OpenCode 的 `0.01` 来源可确证，不标记 `SOURCE NOT VERIFIED`。

> **请 GPT 复核**：请独立核验官方 `https://docs.polymarket.com/trading/fees.md`（或提供你认为正确的费率表的**可复核来源 URL + 原文摘录**），然后判定：(a) 审计方纠错是否成立；(b) 若你认为 0.07/0.04 仍正确，请给出确切出处，否则请确认撤回原费率主张。

---

## 2. 争议焦点二：T12-08 定级（审计方/Human = P1，GPT 原 = P2）

### 2.1 问题本质

`v2/resolutions` 的 `price` 字段对负风险（neg-risk）市场是 **UMA 链上原始价格（组内索引编码）**，不是 0/1 赢家结果。若 T12-03 适配器直接采信它判赢家，会**判错赢家 → 错误结算 → 资金损失**。

### 2.2 证据

- 样本 `docs/samples/v2_resolutions.json`：`price:"0"`、`reproposed_price:"69"`（同一 condition）。
- 样本 `docs/samples/clob_market_detail.json` + `docs/samples/v2_tokens.json`：真正赢家 = `tokens[].winner=true` / `final_price=1.0` 的 token（`6833…77615`），与 `price:"0"` 不相等。
- 5 个 gamma 已结算样本（`docs/samples/gamma_resolved.json`）全为 neg_risk 输家（`outcomePrices=["0","1"]`）。
- 审计方独立重跑 gamma `?closed=true&resolved=true` 出现 `outcomePrices=["0","0"]` 且 `umaResolutionStatus=None` 的已结算市场 → gamma 单源不可靠。

### 2.3 审计方裁决

T12-08 = **P1（实盘阻断）**。理由：错误结算直接资金损失（P1 判据）；风险已由样本实证、非臆测；把它后置等于默认 adapter 可先产出可能判错的赢家，与 fail-closed 总原则相悖。Human 已于 2026-12-04 拍板 P1。

> **请 GPT 复核**：T12-08 定 P1 是否合理？若坚持 P2，请给出「错误赢家不导致资金损失」或「该风险不会在 T12-03 首版触发」的可复核理由。

---

## 3. 争议焦点三：T12-10 Positions 完整性（GPT 提出，审计方判「情况 B」）

### 3.1 GPT 原担忧

系统是否把 `/v2/positions` 当完整账户持仓唯一来源；是否只读第一页、是否误把 410 当空仓、是否遗漏 <0.1 token / archived / inactive / resolved-but-unredeemed。

### 3.2 审计方源码核查事实（`polymarket-rust/polymarket-rust/src/fast/state_sync.rs`）

| GPT 担忧 | 源码事实 | 行号 | 判定 |
|---|---|---|---|
| 只读第一页 | `fetch_positions` 已实现 cursor 分页循环，`MAX_PAGINATION_PAGES=100` | :412、:417、:148 | 不成立 |
| 410 误解释为空仓 | `!resp.status().is_success()` → 返回 `Err`（fail-closed） | :430-437 | 不成立 |
| cursor 未推进 / 超页 | `seen` HashSet 检测 + 超页返回 Err | :446-454 | 有保护 |
| dust(<0.1)/archived/inactive/resolved-but-unredeemed | 源码**无处理**，依赖 API 端默认过滤 | — | ⚠️ 设计风险 |
| 去重字段 | 用 v1 `asset`，v2 为 `token_id`，迁移必须改 | :449 | 隐患 |
| 链上余额校验 | 无（已知 P0-02 缺口） | — | 已知 |

### 3.3 审计方裁决

`T12-10` = **情况 B（设计上存在风险，但源码尚未证明实际影响）→ 维持 `PROPOSED`，不升级为已证实 Bug、不关闭**。

> **请 GPT 复核**：上述源码事实是否准确？「情况 B」判定是否恰当？是否有审计方遗漏的、能证明「实际影响」的调用路径？

---

## 4. T-13 整改指令全文（审计方已产出）

> 完整指令见 `docs/PHASE3_ROUND10_T13_REMEDIATION_2026-12-04.md`。要点如下：

| # | 任务 | 严重度 | 授权 |
|---|---|---|---|
| T13-01 | T12-07：Data API v1 全仓调用清单 + state_sync 调用链 + v2 迁移方案 | P1 | ❌ 仅核查+方案，不迁移 |
| T13-02 | T12-08：适配器赢家源设计红线（负风险） | P1 | ❌ 仅记录红线 |
| T13-03 | T12-09/P1-02：手续费章节修订（用正确费率表） | P2/P1 | 仅文档 |
| T13-04 | T12-10：Positions 完整性风险分析 | P1 候选 | ❌ 仅分析 |
| T13-05 | T12-06 报告修订（采纳 GPT 其余合理意见） | — | 仅文档 |

**已采纳 GPT 原意见的合理部分**：三层证据、链上核验字段清单、边界测试清单、区分「A/B/C」三种完整性判定、RPC Archive 措辞收窄、禁止自我 VERIFIED、保留原始样本。

**已剔除**：GPT 原意见 §2.1 错误费率表（见 §1）。

**禁止事项**：不实施 Adapter/Producer/迁移；不改交易语义/RiskConfig/contract/cold_wallet/签名；不删样本；不自我 VERIFIED；不关闭 P0-02/P0-03；不采用错误费率表。

---

## 5. 请 GPT 逐条裁决（输出格式要求）

请按下列模板逐条输出，每条给出**可复核证据**（源码行号 / 官方 URL + 原文摘录 / 样本路径），不得仅凭记忆：

```text
【焦点一 · 费率表】
裁决：同意审计方纠错 / 不同意（附出处）
证据：
结论（若不同意，给出正确费率表及 URL 原文）：

【焦点二 · T12-08 定级】
裁决：P1 合理 / 坚持 P2（附理由）
证据：

【焦点三 · T12-10 判定】
裁决：情况 B 恰当 / 应升级为已证实缺陷 / 应关闭（附理由）
证据：

【T-13 指令完整性】
裁决：完整 / 有遗漏或错误（逐条列出）
证据：

【其他意见】
（可选，任何审计方遗漏的实质问题）
```

---

## 6. 附：可核验证据清单

| 证据 | 位置 |
|---|---|
| 官方费率快照（审计方 2026-12-04 实时抓取） | `docs/samples/fees_official_live_2026-12-04.md` |
| OpenCode 采样费率 | `docs/samples/fees.md` |
| v2 resolutions（price/reproposed_price） | `docs/samples/v2_resolutions.json` |
| CLOB 市场详情（tokens[].winner） | `docs/samples/clob_market_detail.json` |
| v2 tokens（final_price） | `docs/samples/v2_tokens.json` |
| gamma 已结算样本 | `docs/samples/gamma_resolved.json` |
| state_sync 源码 | `polymarket-rust/polymarket-rust/src/fast/state_sync.rs`（:37-52、:148、:412-454） |
| server data_api_host 默认值 | `polymarket-rust/polymarket-rust/src/bin/server.rs:321` |
| 审计方复审报告 | `docs/PHASE3_ROUND10_T12_FIRSTHAND_REVIEW_2026-12-04.md` |
| T-13 整改指令全文 | `docs/PHASE3_ROUND10_T13_REMEDIATION_2026-12-04.md` |
| 审计方交叉复核登记 | `BUG_TRACKER.md` §17、`MASTER_TASKS.md` §7.12.15 |
