# Round 10 / T-14 样本采集指令（第一批：OpenCode 可独立项，2026-12-05）

- **执行者**：OpenCode
- **编制方**：WorkBuddy（旺财，独立审计方）
- **性质**：只读样本采集 + 证据登记。**不改生产代码，不授权 Adapter/Producer/迁移。**
- **本轮授权范围**：仅以下 8 项 OpenCode 可独立完成的采集（A4/A5、B2/B3/B5、C1/C2/C4）。
- **待外部输入（本轮不授权）**：A1/A2/A3、B1/B4（待伯森先生账户）、C3（`market_resolved` WS 挂机，待拍板）。
- **目标**：为 T12-10 升级、P1-02 关闭、T12-08 落库验收补齐可独立获取的决定性证据。

---

## 0. 总原则

1. 全部**只读**，不制造仓位/成交，不触碰 `cold_wallet`。
2. 原始响应逐份落 `docs/samples/`，附采集命令 + 时间戳，**不得删改历史样本**。
3. 每条结论区分「HTTP 200」与「数据完整」，不得把 200 当完整。
4. 每条结论区分「已证实 / 未证实 / 仍待样本」，不得自我 `VERIFIED`。
5. 网络经代理 `127.0.0.1:7897`（本机 DNS 对 Polymarket 污染，直连 TLS 被重置）。

---

## 1. A 组 — T12-10 漏报实证（可独立侧）

### T14-A4：EOA vs proxy 地址语义对拍

- **验证假设**：`/v2/positions` 的 `user` 参数语义是 proxy wallet；若用 EOA 查询会返回空集合。
- **做法**：取样本中已知地址 `0x53dd3be0a0d863fa5dbe9a5bdd006e33d19a7db2`（proxy），再通过链上/CLOB 查其 EOA（funding 来源），分别跑：
  - `GET /v2/positions?user=<proxy>`
  - `GET /v2/positions?user=<EOA>`
- **判定**：EOA 查询空、proxy 查询非空 → 地址错配风险成立；两者相同 → 该账户 EOA=proxy，风险不触发。
- **输出**：两地址三方对拍表 + 原始 JSON。

### T14-A5：链上真相基准

- **验证假设**：为 A4（及后续 A1–A3）提供「真实仓位」的独立基准，排除「真实已平仓」假阳性。
- **做法**：对 A4 地址，用 Polygon RPC（`1rpc.io/matic` / `publicnode` 近期块）或 CLOB `/markets` 查该地址的实际持仓/余额。
- **判定**：链上/CLOB 证实某仓位存在 → 该仓位可作为「远端缺失=漏报」的判定基准。
- **输出**：链上余额/持仓查询结果 + 与 `/v2/positions` 返回的对拍。

---

## 2. B 组 — P1-02 手续费对账（可独立侧）

### T14-B2：`base_fee` ↔ `feeSchedule.rate` 换算

> 🔴 **已否证（2026-12-05，见 `PHASE3_ROUND10_T14_REVIEW_2026-12-05.md` 发现 1）**：审计方原「疑似 `1000 = rate × 1e5`」假设**不成立**——OpenCode 实证 rate=0.01/0.05/0.25 三档 `maker_base_fee=taker_base_fee=1000` 恒等，`base_fee` 是**废弃固定字段**，不能反推 rate。**权威费率在 CLOB `feeSchedule.fd`（`fd.r`/`fd.e`/`fd.to`）**，P1-02 实现应废弃 `maker/taker_base_fee`，改读 `fd`。

- **验证假设（原始，已否证）**：~~CLOB `maker_base_fee/taker_base_fee=1000` 与 `feeSchedule.rate`（0.01/0.05）存在确定换算（疑似 `1000 = rate × 1e5`）。~~
- **做法（原始）**：取多个不同类别的市场（Crypto 0.01、Sports 0.05、Weather 0.01），对拍同一市场的：
  - CLOB `/markets/{condition_id}` 的 `maker_base_fee/taker_base_fee`；
  - 该市场 `feeSchedule.rate`（若可得，Gamma `/markets` 或 SDK）。
- **判定（原始）**：~~若多市场 `base_fee = rate × 100000` 恒成立 → 换算确定；否则标「无统一换算」。~~
- **结论（已更新）**：`base_fee↔rate` 无统一换算，`base_fee=1000` 是废弃固定字段；费率来源改为 CLOB `fd` 字段。P1-02 另新增「费率表非穷尽（逐市场读 `fd`）」+「exponent=2 公式」两项（见发现 2/3）。
- **输出**：多市场对照表 + 结论（已交付，30 样本 `t14-*`）。

### T14-B3：`exponent` 语义

- **验证假设**：`feeSchedule.exponent` 如何进入 `p(1-p)`（示例 `exponent=1`）。
- **做法**：找 `exponent=1` 与 `exponent≠1`（若存在）的市场，对照官方公式与市场费率参数。
- **判定**：能确定 exponent 的精确公式 → 确认；找不到 `exponent≠1` 样本 → 如实记录「仅 exponent=1 可确证，≠1 待样本」。
- **输出**：exponent 样本对照 + 结论（不推导未验证公式）。

### T14-B5：逐笔 fee 字段来源

- **验证假设**：认证 CLOB `/data/trades` 是否含逐笔 fee 字段（`fee_rate_bps`/`fee` 等）。
- **做法**：用 L2 认证查一次真实成交的 `/data/trades`，检查响应字段。
- **判定**：有逐笔 fee 字段 → 定为权威来源；无 → 走「市场 `feeSchedule` + 公式计算」兜底（记录该事实）。
- **输出**：`/data/trades` 逐笔字段清单 + 是否含 fee。

---

## 3. C 组 — T12-08 负风险/争议边界样本（可独立侧）

### T14-C1：负风险多 outcome 正面对照（唯一赢家）

- **验证假设**：现有 5 个 gamma 样本全是 neg_risk 输家（`outcomePrices=["0","1"]`）；需补一个「组内唯一赢家」正面对照，验证 winner 映射正确。
- **做法**：gamma `?closed=true&resolved=true` 翻页，找一个 neg_risk 组内 `final_price=1` 的市场，对拍 CLOB `tokens[].winner` / v2 `tokens.final_price` / v2 `resolutions.price`。
- **判定**：`final_price==1` 唯一 + CLOB winner 一致 + `resolutions.price` 需解释（非 0/1）。
- **输出**：正面对照三方表 + 原始 JSON。

### T14-C2：争议/改判样本

- **验证假设**：`was_disputed=true` 或 `proposed→reproposed` 的市场，候选阶段不得结算。
- **做法**：查 v2 `/resolutions` 或 gamma，找 `was_disputed=true` / `reproposed_price` 有值且≠`price` 的市场。
- **判定**：采集到争议/改判样本 → 记录原始字段 + 状态时序。
- **输出**：争议样本字段 + 状态时序描述（不判结算）。

### T14-C4：UMA settled 与 payouts 对照

- **验证假设**：`/v2/resolutions` 的 `payouts`/`settled_price` 与 token `final_price` 是否一致，能否作链上复核字段。
- **做法**：对已结算市场，对拍 `resolutions.payouts`/`settled_price` vs `tokens.final_price`。
- **判定**：字段齐全且一致 → 可作链上复核；缺失/不一致 → 记录缺口。
- **输出**：payouts vs final_price 对照表。

---

## 4. 交付要求

1. 每项产出「采集命令 + 原始响应路径 + 对拍表 + 结论（已证实/未证实/待样本）」。
2. 原始样本落 `docs/samples/`，命名含 `t14-<编号>-` 前缀。
3. 更新 `BUG_TRACKER.md` / `MASTER_TASKS.md`（仅登记有证据支撑的判定，不得自我 VERIFIED）。
4. 交付报告含：`Files Added / Findings / Unverified / Remaining Risks / Open Findings`。
5. 本轮无代码改动 → 不运行 cargo/pytest（不伪造结果）；`git diff --check` = 0。

## 5. 禁止事项

1. 实施 T12-03 Adapter / T12-04 Producer / v1 迁移 / `SETTLEMENT_PRODUCER_ENABLED`。
2. 制造仓位/成交；触碰 `cold_wallet`。
3. 删除/覆盖历史样本。
4. 把任何「待验证」写成「已确认」；把 `FIXED_PENDING_REVIEW` 改 VERIFIED；关闭 P0-02/P0-03。
5. 采纳任何「官方费率 0.07/0.04」或「maker rebate 以 USDC 支付」「BUY 收 shares/SELL 收 USDC」等未经官方原文确认的说法（见 BUG_TRACKER §21）。

## 6. 待外部输入（本轮不授权，仅登记）

| 项 | 依赖 | 状态 |
|---|---|---|
| T14-A1/A2/A3 | 伯森先生提供 dust/archived/redeemable 账户 | 待账户 |
| T14-B1/B4 | 收费成交样本 + BUY/SELL 资金流水 | 待账户 |
| T14-C3 | `market_resolved` WS 挂机（BTC 5min 市场，`custom_feature_enabled=true`） | 待拍板 |
