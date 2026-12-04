# T12-08 负风险（neg-risk）赢家识别设计红线（2026-12-04）

- **ID**：`T12-08`
- **严重度**：P1
- **状态**：`OPEN`（设计红线；本轮不实施 Adapter）
- **依据**：T-13 指令 §1.2；一手样本 `docs/samples/clob_market_detail.json`、`v2_resolutions.json`、`v2_tokens.json`

---

## 1. 禁止事项（红线）

1. **禁止**把 `v2/resolutions.price` 直接当作 0/1 winner。
2. **禁止**把 `reproposed_price` 直接当作最终赢家。
3. **禁止**把 `tokens[].winner` 或 `tokens[].final_price` 单独当作链上最终性。
4. **禁止**在以下任一情况放行：赢家缺失、多个赢家、争议未解决、改判状态不明、链上证据不完整。
5. **禁止**用“两个 API 一致”替代链上终态核验。
6. **禁止**在候选（proposed/challenged/disputed）阶段产生结算事实。

## 2. 必须区分的三件事

| 层 | 含义 | 来源示例 | 能否直接作为 winner |
|---|---|---|---|
| UMA 原始价格 | 提案/复议价格（1e18 标度，`69` 表示未设置） | `v2/resolutions.proposed_price/reproposed_price/settled_price` | **否**（需解释与终态判定） |
| 市场结果 | 市场是否 resolved、payouts | `v2/resolutions.status/payouts`、`/v2/tokens.final_price` | 需与 token 映射后使用 |
| Token winner | 某 outcome token 是否为赢家 | CLOB `tokens[].winner`、`/v2/tokens.final_price==1` | **市场数据证据**，不能替代链上终态 |

一手样本（`0x7ba0…`）显示：`resolutions.price="0"`、`reproposed_price="69"`，而 `tokens` 中 `No` 的 `final_price=1.0`、`winner=true`，`Yes` 为 0/false。**若直接把 `price` 当 winner 会得到相反结论**——这是必须禁止的直接映射原因。

## 3. 识别流程（设计）

```text
condition_id
  → 取全部 outcome tokens（outcome_index, token_id, opposite_token_id）
  → 过滤/归一化：仅 ASCII 数字 token_id（复用 settlement_identity）
  → 要求 winner 集合恰好 1 个（二元）或符合 neg-risk 结构（多元）
  → 三方交叉：
       ① CLOB tokens[].winner
       ② data-api /v2/tokens final_price
       ③ /v2/resolutions status + payouts（若提供）
  → 链上核验（必需）：
       tx_hash / log_index / block_number / block_hash / contract / rule_ver
  → 全部一致且终态 → 允许进入 condition_resolutions
  → 任一缺失/冲突/争议未决 → unresolved / Halt，保留双方证据
```

## 4. 负风险（neg-risk）特殊要求

- 一个 condition 可能对应多个 outcome token（>`2`），winner 可能不是简单的 0/1 价格；
- `negative_risk=true` / `neg_risk_market_id` / `question_index` 必须记录；
- `tokens` 的 `outcome_index` 与 `opposite_token_id` 必须落库，禁止仅保留 label；
- 同一 neg-risk 结构的多个 condition 需按结构聚合判定，禁止逐 condition 独立放行；
- 争议（`was_disputed=true`）、proposal 变化（`proposed→reproposed`）、`extended_review` 均为候选，不产生终态。

## 5. 必须落库的关联证据

| 字段 | 来源 |
|---|---|
| `condition_id`（规范化） | CLOB / v2 |
| `token_id`（规范化） / `outcome_index` / `opposite_token_id` | `/v2/tokens` |
| `status` / `was_disputed` / `resolved_at` | `/v2/resolutions` |
| `proposed_price` / `reproposed_price` / `settled_price`（原值 + 解释） | `/v2/resolutions` / UMA |
| `tx_hash` / `log_index` / `block_number` / `block_hash` / `contract_addr` | 链上 |
| 三方原始响应（CLOB/Gamma/v2） | 采样/运行日志 |
| `normalized_result`（派生 winner + 依据） | 计算 |

## 6. 失败语义（必须实现为显式枚举）

| 情况 | 结果 |
|---|---|
| 链上不可用/字段不全 | `ChainUnavailable` → 仅候选，退避重试 |
| 链上与 API 不一致 | `ChainMismatch` → Halt + 双份证据 |
| 多个 winner / 无 winner | `Unresolved` → Halt，禁止猜测 |
| 争议未决 / 改判不明 | `Candidate`，不产生结算 |
| 终态后不同 winner | `WinnerConflict` → Halt + 人工冲正，不覆盖历史 |

## 7. 验收标准（未来实施时）

1. 二元正常：winner 唯一且三方一致 → 终态；
2. neg-risk 多 outcome：winner 结构正确，落库完整；
3. 争议/改判样本：候选阶段不结算；终态冲突 Halt；
4. 链上不可用：`ChainUnavailable`，无终态行；
5. 链上与 API 不一致：`ChainMismatch` + 双份证据；
6. 直接使用 `price`/`reproposed_price` 的实现用例必须失败（反例测试）；
7. 全程无 `ON CONFLICT DO UPDATE` 覆盖 winner。

## 8. 本轮边界

- **不实施 Adapter**；本文件仅为设计红线与验收清单。
- 需要补充一手样本：争议改判、neg-risk 多 outcome、UMA settled 与 payouts 对照。
- 状态维持 `OPEN`，不得标 `FIXED_PENDING_REVIEW` 之前先完成实现。
