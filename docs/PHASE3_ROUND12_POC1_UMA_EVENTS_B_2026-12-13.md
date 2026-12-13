# POC-1（样本 B）— UMA/CTF 已结算天气市场事件抓取与解码（只读）

- **日期**：2026-12-13
- **状态**：`FIXED_PENDING_REVIEW`（不判定 VERIFIED / CLOSED）
- **总闸**：`LIVE = NO-GO`（不变）
- **样本**：`will-it-snow-in-dc-on-inauguration-day`
- **conditionId**：`0x3d246ca4f2f932241bcd82d1e07cfd326c8b856af83cdb37c0ddb79edc20243c`
- **Resolution 锚点**：`closedTime` / `umaEndDate` = `2025-01-21T08:25:32Z`
- **Preparation 锚点**：`startDate` = `2025-01-18T01:28:25Z`；兜底 `createdAt` = `2025-01-18T00:38:26Z`
- **未使用**：`endDate` = `2025-01-20T12:00:00Z`（仅名义到期）

## 1. 结果摘要

- 执行状态：**partial**
- RPC host：`https://polygon-mainnet.g.alchemy.com`（不含密钥）
- 公共 fallback 允许：`False`（B 全程 Alchemy，禁止 fallback）
- 当前块高：`98960412`
- `eth_blockNumber` 延迟：`961.2` ms
- CTF `eth_getCode` 字节长度：`15007`
- `startDate` 二分块 `S`：`66830200`
- `closedTime` 二分块 `C`：`66960333`
- `createdAt` 二分块：`66828788`
- Preparation 命中块 `P`：`66830131`
- Resolution 命中块 `R`：`66960333`
- Preparation 请求数：`14`
- Resolution 请求数：`1`

## 2. topic0 对照

| 事件签名（输入） | keccak256 topic0 |
|---|---|
| `ConditionPreparation(bytes32,address,uint256,uint256)` | `0x74376a344d48f302508348abe0eb386fa0132a83f3a0a78d87b24bb268df3fcc` |
| `ConditionResolution(bytes32,address,uint256,uint256[],uint256[])` | `0xbd1e11fcb46c289a5fa30abae12bf6c889b607b0696596168744c2eed15a8b5e` |
| `ConditionPreparation(bytes32,address,uint256)` | `0x920881be61172e5e2a5c5358b7fbfcf232c0143e6c930006de91e8b31f497774` |
| `ConditionResolution(bytes32,address,uint256,uint256[])` | `0x369f4bc21885c999c29adc16bbe51f731ec6b3c4abd229b802f3a31797615bde` |
| `ConditionPreparation(bytes32,address,bytes32,uint256)` | `0xab3760c3bd2bb38b5bcf54dc79802ed67338b4cf29f3054ded67ed24661e4177` |
| `ConditionResolution(bytes32,address,bytes32,uint256,uint256[])` | `0xb44d84d3289691f71497564b85d4233648d9dbae8cbdbb4329f301c3a0185894` |

> 扫描使用「指令签名 + 3 参数 ABI + CTF 4 参数签名」OR 集合，由链上日志实际命中决定。
- Preparation 实际命中 topic0：`0xab3760c3bd2bb38b5bcf54dc79802ed67338b4cf29f3054ded67ed24661e4177`
- Resolution 实际命中 topic0：`0xb44d84d3289691f71497564b85d4233648d9dbae8cbdbb4329f301c3a0185894`
- 说明：实际 CTF 事件为 4 参数（含 `questionId`）；指令给定的 4 组签名均未命中，属指令侧错误。

## 3. ConditionPreparation

| 阶段 | from | to | requests | hit | hit_window |
|---|---|---|---|---|---|
| `05_prep_stage1` | 66830000 | 66830199 | 14 | True | (66830130, 66830139) |

> stage1 命中后停止扩窗；stage2–5（S-400/S-800/S-1600/S-2000）未执行（无需扩窗）。

- block：`66830131`
- tx：`0xf878bee7d1273c8a7226d2408a0fd004f27c3c33d76b69895c88eddc5c86761c`
- logIndex：`162`
- topic0：`0xab3760c3bd2bb38b5bcf54dc79802ed67338b4cf29f3054ded67ed24661e4177`
- 解码：`{"data_words": 1, "outcome_slot_count": 2, "extra_word": null, "oracle": "0x0000000000000000000000006a9d222616c90fca5754cd1333cfd9b7fb6a4f74", "question_id": "0x156526fa2e6d3d9890e725d10ddfc30f27d6675cc7e82d4028cb0171d3442ca6"}`

## 4. ConditionResolution

| 阶段 | from | to | requests | hit | hit_window |
|---|---|---|---|---|---|
| `07_res_center` | 66960324 | 66960342 | 1 | True | (66960324, 66960333) |

> 中心窗口命中；未扩圈（C-100~C+100 未执行）。

- block：`66960333`
- tx：`0x97900375ed9bea9b9ebf43ff513ffc2f7628a999df2cf0db8130b681216e2500`
- logIndex：`15`
- topic0：`0xb44d84d3289691f71497564b85d4233648d9dbae8cbdbb4329f301c3a0185894`
- 解码：`{"data_words": 5, "outcome_slot_count": 2, "payout_numerators": [0, 1], "payout_denominator_from_event": null, "matched_signature": "ConditionResolution(bytes32,address,bytes32,uint256,uint256[])"}`
- `payoutDenominator(conditionId)`：`1`
- 赢家索引推导（仅推导，非最终权威）：`[1]`

## 5. Gamma 对账

- 脚本状态：`ERROR`
- 错误：ClientConnectorError: Cannot connect to host gamma-api.polymarket.com:443 ssl:default [不能访问网络位置。有关网络排除故障的信息，请参阅 Windows 帮助。]
- 说明：脚本未取得；未用链上结果反推，未填占位值。Human 侧可另用 `closed=true` 直查补证。

## 6. 同窗口可重现性（非全量重扫；不构成 POC-3 结论）

- 结果：**True**
- 说明：`prep=('0xf878bee7d1273c8a7226d2408a0fd004f27c3c33d76b69895c88eddc5c86761c', 66830131, 162) vs ('0xf878bee7d1273c8a7226d2408a0fd004f27c3c33d76b69895c88eddc5c86761c', 66830131, 162); res=('0x97900375ed9bea9b9ebf43ff513ffc2f7628a999df2cf0db8130b681216e2500', 66960333, 15) vs ('0x97900375ed9bea9b9ebf43ff513ffc2f7628a999df2cf0db8130b681216e2500', 66960333, 15)`
- 限定：同一窗口、同一 RPC、同一时段可重现；不构成 POC-3 settlement_id 稳定性结论。

## 7. 与样本 A 的差异

- A Preparation 块 `66150845`，Resolution 块 `81662288`，间距 `15511443` 块；A 使用公共 fallback + 200k 窗口 + 2 年回溯。
- B Preparation 块 `66830131`，Resolution 块 `66960333`，间距 `130202` 块；B 全程 Alchemy + 10 块窗口，Preparation 以 `startDate` 为锚点扩窗。
- B Preparation 锚点：startDate block S=66830200; 10-block expansion; createdAt fallback block=66828788
- B Resolution 锚点：closedTime block C=66960333
- A 扩窗：2 年回溯 / 200k 窗口 / 69 窗口；B 扩窗：stage1 14 请求即命中（S-200 区间）。
- B Preparation 在 startDate 前 69 块（约 2 分钟），符合 startDate 锚点；未使用 createdAt 兜底。

## 8. 原始样本

- `docs/samples/poc1/B/`（按步骤命名；A/A_r1 未改动）

## 9. 边界

- 只读 RPC / Gamma；无交易、无签名、无私钥、无 PG 写入。
- 不含 RPC key 或任何凭据原文。
- T12-08 红线不变：赢家唯一合法来源仍是 CLOB `winner` / v2 `final_price`；链上 payouts 不升格为赢家权威。
- POC-2 只做一致性验证；POC-3 须独立设计（跨 RPC / 跨确认深度 / 争议改判样本）。
- `LIVE = NO-GO` 不变；本报告不判定 `VERIFIED` / `CLOSED`。

## 10. 签署（实施者不填）

| 角色 | 姓名 / Agent | 结论 | 日期 |
|---|---|---|---|
| 实施 | OpenCode | 仅执行并报告，不判定达标；`FIXED_PENDING_REVIEW` | 2026-12-13 |
| 独立复审 | WorkBuddy |  |  |
