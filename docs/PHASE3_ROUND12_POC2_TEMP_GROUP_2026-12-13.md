# POC-2 — NYC 最高温组 outcome 映射（A 方案，单组先跑通）

- **日期**：2026-12-13
- **状态**：`CLOSED`（审计方 2026-12-13 签发 `PASS / APPROVED`；本报告仅记录签发结论，不自行改判）
- **总闸**：`LIVE = NO-GO`（不变）
- **event slug**：`highest-temperature-in-nyc-on-august-19`
- **event startDate**：`2025-08-15T09:04:19Z`
- **event closedTime**：`2025-08-20T08:00:11Z`
- **negRiskMarketID**：`0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3000`

## 1. 结果摘要

- 执行状态：**success (Gamma script PASS; Human table PASS)**
- 定稿状态：**已签发**（审计方 2026-12-13，`PASS / APPROVED`，POC-2 结项）。
- **POC-2-R1（2026-12-13）**：脚本侧 Gamma 已 PASS（count=7，逐条 `closed=true`，本地代理 `127.0.0.1:7897`）；questionID 三值 7/7；新增链上请求 0；`negRisk` 差异已由签发更正（P3-6）：样本表 `false` 为笔误，应为 `true`；判据见 §6.2 / §11。
- RPC host：`https://polygon-mainnet.g.alchemy.com`（不含密钥）
- 公共 fallback 允许：`False`（POC-2 全程 Alchemy）
- 当前块高：`98961346`
- `eth_blockNumber` 延迟：`1501.3` ms
- CTF `eth_getCode` 字节长度：`15007`
- event `startDate` 块 `S`：`75229300`
- 请求总数：`286`（Preparation `50`，Resolution `14`）
- 请求口径：`286 = eth_getLogs 64（Preparation 50 + Resolution 14）+ 222（S 与 7 个子市场 closedTime 的时间戳二分定位、health、getCode）。222 未留逐条台账，属定位/健康检查类，非扫描。`

## 2. 样本表（7 个子市场）

| # | 区间 | conditionId | Gamma outcomePrices | 自身 closedTime |
|---|---|---|---|---|
| 0 | 70°F or below | `0x258093b2a8f64a0ca643d559df8cdabdb8c38d0af655b8c0e8db6c4b1f4d06b5` | `['0', '1']` | `2025-08-19T17:58:27Z` |
| 1 | 71-72°F | `0xc86b87e156cc3c89c71aa5fec5753e1699a2027bd46fac988d8b74f16fa4fc36` | `['0', '1']` | `2025-08-19T19:01:33Z` |
| 2 | 73-74°F | `0xa41f469d3d53fd4d014c85ef169e08c39a07acd7b40e33d203729630f9483fb3` | `['0', '1']` | `2025-08-19T19:58:03Z` |
| 3 | 75-76°F | `0x7ed96f3a7d743b4f9f852b960941d70ba5eaf2583973bd3ccb9dbddd2bb74dc3` | `['1', '0']` | `2025-08-20T07:59:15Z` |
| 4 | 77-78°F | `0x721620ff5535692a071079899e6cd63a62eb82a51e08a94c9f018644643baf39` | `['0', '1']` | `2025-08-20T07:58:13Z` |
| 5 | 79-80°F | `0x206e720d2b061087c939039a47be99e7b70592ad6a42a1796d5e500c5fca863a` | `['0', '1']` | `2025-08-20T07:59:15Z` |
| 6 | 81°F or higher | `0x312e97e44170266917ba169109bc825a3e427b46ead3e53c50d7b4d83fe96d79` | `['0', '1']` | `2025-08-20T08:00:11Z` |

> 表中 Gamma outcomePrices 为指令给定样本值，用于对照；脚本直查结果见 §6，未将其当作脚本输出，也未用链上结果反推 Gamma。

## 3. 每子市场 Resolution 证据

| # | C 块 | 命中块 | tx | logIndex | payouts | denom | YES win | is_winner |
|---|---|---|---|---|---|---|---|---|
| 0 | 75406861 | 75406861 | `0xbc2ef37a4f3d05439073c83d757997d2f231d637e3c5bb68fb82482cfb5c12db` | 2 | `[0, 1]` | 1 | False | False |
| 1 | 75408636 | 75408636 | `0xb1a95e1626c6d0d3a15d14a598317c21f4e09f8ed52bc56d2e89cbf7127f1d05` | 16 | `[0, 1]` | 1 | False | False |
| 2 | 75410231 | 75410231 | `0x755ea8cd61877ed2c0261bdbd4be54679f482d1a2384c3637252a912f9c82a56` | 18 | `[0, 1]` | 1 | False | False |
| 3 | 75430576 | 75430576 | `0xae390e409af32b751fcc447b7fed72849c017c5378993a47f0d8c47c21ed5ccc` | 12 | `[1, 0]` | 1 | True | True |
| 4 | 75430547 | 75430547 | `0x09ef9f41800508b51b3876ef9cef831bd3771110f61fcc9f546e9ee1a605d170` | 2 | `[0, 1]` | 1 | False | False |
| 5 | 75430576 | 75430576 | `0x4f8477f6d7d342a511244d7bdb51b2f31d93fe4c3d1d67ba5b2c349444f41080` | 8 | `[0, 1]` | 1 | False | False |
| 6 | 75430603 | 75430603 | `0x3cab38cc61e036f9bdf6bd090d3c3c013c376660d7ee17a98e617becd5295efb` | 0 | `[0, 1]` | 1 | False | False |

> 7 个分母值原始调用见 `09_payoutDenominator.json`（本轮 7 次 eth_call）。

## 4. group_map.json

```json
[
  {
    "index": 0,
    "label": "70°F or below",
    "unit": "F",
    "lo": null,
    "hi": 70,
    "condition_id": "0x258093b2a8f64a0ca643d559df8cdabdb8c38d0af655b8c0e8db6c4b1f4d06b5",
    "question_id_expected": "0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3000",
    "payout_numerators": [
      0,
      1
    ],
    "payout_denominator": 1,
    "is_winner": false,
    "no_wins": true,
    "closed": "2025-08-19T17:58:27Z",
    "c_block": 75406861,
    "resolution_block": 75406861,
    "resolution_tx": "0xbc2ef37a4f3d05439073c83d757997d2f231d637e3c5bb68fb82482cfb5c12db",
    "resolution_log_index": 2,
    "resolution_requests": 2,
    "resolution_hit_window": [
      75406861,
      75406870
    ],
    "prep_block": 75228842,
    "gamma_prices": [
      "0",
      "1"
    ],
    "question_id_observed": "0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3000",
    "question_id_match": true
  },
  {
    "index": 1,
    "label": "71-72°F",
    "unit": "F",
    "lo": 71,
    "hi": 72,
    "condition_id": "0xc86b87e156cc3c89c71aa5fec5753e1699a2027bd46fac988d8b74f16fa4fc36",
    "question_id_expected": "0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3001",
    "payout_numerators": [
      0,
      1
    ],
    "payout_denominator": 1,
    "is_winner": false,
    "no_wins": true,
    "closed": "2025-08-19T19:01:33Z",
    "c_block": 75408636,
    "resolution_block": 75408636,
    "resolution_tx": "0xb1a95e1626c6d0d3a15d14a598317c21f4e09f8ed52bc56d2e89cbf7127f1d05",
    "resolution_log_index": 16,
    "resolution_requests": 2,
    "resolution_hit_window": [
      75408636,
      75408645
    ],
    "prep_block": 75228847,
    "gamma_prices": [
      "0",
      "1"
    ],
    "question_id_observed": "0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3001",
    "question_id_match": true
  },
  {
    "index": 2,
    "label": "73-74°F",
    "unit": "F",
    "lo": 73,
    "hi": 74,
    "condition_id": "0xa41f469d3d53fd4d014c85ef169e08c39a07acd7b40e33d203729630f9483fb3",
    "question_id_expected": "0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3002",
    "payout_numerators": [
      0,
      1
    ],
    "payout_denominator": 1,
    "is_winner": false,
    "no_wins": true,
    "closed": "2025-08-19T19:58:03Z",
    "c_block": 75410231,
    "resolution_block": 75410231,
    "resolution_tx": "0x755ea8cd61877ed2c0261bdbd4be54679f482d1a2384c3637252a912f9c82a56",
    "resolution_log_index": 18,
    "resolution_requests": 2,
    "resolution_hit_window": [
      75410231,
      75410240
    ],
    "prep_block": 75228851,
    "gamma_prices": [
      "0",
      "1"
    ],
    "question_id_observed": "0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3002",
    "question_id_match": true
  },
  {
    "index": 3,
    "label": "75-76°F",
    "unit": "F",
    "lo": 75,
    "hi": 76,
    "condition_id": "0x7ed96f3a7d743b4f9f852b960941d70ba5eaf2583973bd3ccb9dbddd2bb74dc3",
    "question_id_expected": "0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3003",
    "payout_numerators": [
      1,
      0
    ],
    "payout_denominator": 1,
    "is_winner": true,
    "no_wins": false,
    "closed": "2025-08-20T07:59:15Z",
    "c_block": 75430576,
    "resolution_block": 75430576,
    "resolution_tx": "0xae390e409af32b751fcc447b7fed72849c017c5378993a47f0d8c47c21ed5ccc",
    "resolution_log_index": 12,
    "resolution_requests": 2,
    "resolution_hit_window": [
      75430576,
      75430585
    ],
    "prep_block": 75228856,
    "gamma_prices": [
      "1",
      "0"
    ],
    "question_id_observed": "0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3003",
    "question_id_match": true
  },
  {
    "index": 4,
    "label": "77-78°F",
    "unit": "F",
    "lo": 77,
    "hi": 78,
    "condition_id": "0x721620ff5535692a071079899e6cd63a62eb82a51e08a94c9f018644643baf39",
    "question_id_expected": "0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3004",
    "payout_numerators": [
      0,
      1
    ],
    "payout_denominator": 1,
    "is_winner": false,
    "no_wins": true,
    "closed": "2025-08-20T07:58:13Z",
    "c_block": 75430547,
    "resolution_block": 75430547,
    "resolution_tx": "0x09ef9f41800508b51b3876ef9cef831bd3771110f61fcc9f546e9ee1a605d170",
    "resolution_log_index": 2,
    "resolution_requests": 2,
    "resolution_hit_window": [
      75430547,
      75430556
    ],
    "prep_block": 75228861,
    "gamma_prices": [
      "0",
      "1"
    ],
    "question_id_observed": "0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3004",
    "question_id_match": true
  },
  {
    "index": 5,
    "label": "79-80°F",
    "unit": "F",
    "lo": 79,
    "hi": 80,
    "condition_id": "0x206e720d2b061087c939039a47be99e7b70592ad6a42a1796d5e500c5fca863a",
    "question_id_expected": "0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3005",
    "payout_numerators": [
      0,
      1
    ],
    "payout_denominator": 1,
    "is_winner": false,
    "no_wins": true,
    "closed": "2025-08-20T07:59:15Z",
    "c_block": 75430576,
    "resolution_block": 75430576,
    "resolution_tx": "0x4f8477f6d7d342a511244d7bdb51b2f31d93fe4c3d1d67ba5b2c349444f41080",
    "resolution_log_index": 8,
    "resolution_requests": 2,
    "resolution_hit_window": [
      75430576,
      75430585
    ],
    "prep_block": 75228866,
    "gamma_prices": [
      "0",
      "1"
    ],
    "question_id_observed": "0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3005",
    "question_id_match": true
  },
  {
    "index": 6,
    "label": "81°F or higher",
    "unit": "F",
    "lo": 81,
    "hi": null,
    "condition_id": "0x312e97e44170266917ba169109bc825a3e427b46ead3e53c50d7b4d83fe96d79",
    "question_id_expected": "0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3006",
    "payout_numerators": [
      0,
      1
    ],
    "payout_denominator": 1,
    "is_winner": false,
    "no_wins": true,
    "closed": "2025-08-20T08:00:11Z",
    "c_block": 75430603,
    "resolution_block": 75430603,
    "resolution_tx": "0x3cab38cc61e036f9bdf6bd090d3c3c013c376660d7ee17a98e617becd5295efb",
    "resolution_log_index": 0,
    "resolution_requests": 2,
    "resolution_hit_window": [
      75430603,
      75430612
    ],
    "prep_block": 75228870,
    "gamma_prices": [
      "0",
      "1"
    ],
    "question_id_observed": "0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3006",
    "question_id_match": true
  }
]
```

## 5. 组级不变量

| 不变量 | 结果 | 详情 |
|---|---|---|
| 完备性（7 个全部找到 Resolution） | **PASS** | 7/7 resolved |
| 唯一性（恰 1 个 YES winner） | **PASS** | yes_count=1, all_no=True |
| 互斥完备（区间连续无缝隙） | **PASS** | contiguous 70..81+ |
| 一致性（链上 winner ↔ Gamma） | **PASS** | script=PASS (POC-2-R1); human_table=PASS |

> 本组不变量验证的是 index→payout 的链上事实与 Gamma 区间标签的一致性，**不构成对温度源（观测站/取整/时区）的口径验证**；温度真值对账须由独立气象源样本另行完成。

`ConditionResolution` 只携带 `conditionId` / `oracle` / `questionId` / `payoutNumerators`，**不含温度数值，也不含区间边界**。「index 3 = `75-76°F`」这一语义标签来自 Gamma。若不声明该边界，下游（尤其 FC / 定价链路）容易把「组映射 PASS」读成「温度口径已验证」。


## 6. Gamma 对账

- 状态：`ERROR`；返回条数：`0`
- 错误：ClientConnectorError: Cannot connect to host gamma-api.polymarket.com:443 ssl:default [Multiple exceptions: [WinError 121] 信号灯超时时间已到, [WinError 1231] 不能访问网络位置。有关网络排除故障的信息，请参阅 Windows 帮助。]
| # | closed | outcomePrices | umaResolutionStatus | negRisk | questionID | match |
|---|---|---|---|---|---|---|
| 0 | None | `None` | None | None | `None` | None |
| 1 | None | `None` | None | None | `None` | None |
| 2 | None | `None` | None | None | `None` | None |
| 3 | None | `None` | None | None | `None` | None |
| 4 | None | `None` | None | None | `None` | None |
| 5 | None | `None` | None | None | `None` | None |
| 6 | None | `None` | None | None | `None` | None |

- Human 侧样本表（指令给定，非脚本结果）：`PASS`；checks=`[True, True, True, True, True, True, True]`

### 6.1 Human 侧样本表（指令给定，非脚本结果）

| # | closed | outcomePrices | umaResolutionStatus | negRisk | questionID | match |
|---|---|---|---|---|---|---|
| 0 | true | `['0', '1']` | resolved | false | `0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3000` | True |
| 1 | true | `['0', '1']` | resolved | false | `0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3001` | True |
| 2 | true | `['0', '1']` | resolved | false | `0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3002` | True |
| 3 | true | `['1', '0']` | resolved | false | `0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3003` | True |
| 4 | true | `['0', '1']` | resolved | false | `0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3004` | True |
| 5 | true | `['0', '1']` | resolved | false | `0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3005` | True |
| 6 | true | `['0', '1']` | resolved | false | `0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3006` | True |

> Gamma 脚本失败时记 `ERROR`，未用链上结果反推；Human 侧可用同一 `closed=true` 口径补证。
>
> **签发更正（P3-6）**：上表 `negRisk=false` 系指令笔误，应为 `true`；本表保留原值以留痕，实际以 §6.2 的 `true` 为准。判据：`negRiskMarketID`（`0x69b3…3000`）与 index 0 的 `questionID` 逐字节相同。

### 6.2 脚本侧 Gamma（POC-2-R1，2026-12-13）

- 结果：`PASS`；count = **7**
- 查询方式：`closed=true` 多值（7 个逗号连接）返回 count=0；按指令改用 `closed=true` **逐条单查 7 条**，全部成功。因本机 DNS 被拦截，脚本侧通过本地 Clash 混合代理 `http://127.0.0.1:7897` 访问；仅网络出口修正，不改变 Gamma 口径。
- 新增链上请求数：**0**（未执行任何 `eth_getLogs` / `eth_call`）。
- questionID 三值：`expected == observed == onchain` **7/7 == true**。
- 与链上 payouts：**7/7 MATCH**（index 3 YES，其余 NO）。
- 原始证据：`12_gamma_script_raw.json`（multi count=0 + 7 singles）、`13_gamma_script_map.json`。
- **negRisk 更正（P3-6）**：指令样本表标 `negRisk=false`，经签发确认系笔误，正确值为 `true`（negRisk 组）。本表按 Gamma 实际返回值记录 `true`；判据为 `negRiskMarketID`（`0x69b3…3000`）与 index 0 的 `questionID` 逐字节相同。

| # | closed | outcomePrices | umaResolutionStatus | negRisk | questionID | 与链上 payouts 一致 | question_id 三值一致 |
|---|---|---|---|---|---|---|---|
| 0 | true | `["0","1"]` | resolved | true | `0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3000` | MATCH | true |
| 1 | true | `["0","1"]` | resolved | true | `0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3001` | MATCH | true |
| 2 | true | `["0","1"]` | resolved | true | `0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3002` | MATCH | true |
| 3 | true | `["1","0"]` | resolved | true | `0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3003` | MATCH | true |
| 4 | true | `["0","1"]` | resolved | true | `0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3004` | MATCH | true |
| 5 | true | `["0","1"]` | resolved | true | `0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3005` | MATCH | true |
| 6 | true | `["0","1"]` | resolved | true | `0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3006` | MATCH | true |

> 本表为脚本侧实际结果，未使用 §6.1 Human 侧样本表回填；`negRisk=true` 已经签发确认（P3-6：样本表 `false` 为笔误）。questionID 三值与链上 payouts 一致性均为 7/7。

## 7. Preparation 批量

- 锚点：event `startDate` 块 `S=75229300`
- 扫描：`75228800`→`75229299`，10 块窗口，请求 `50`
- 命中：`7` 条，按 conditionId 归组 `7/7`

| 阶段 | from | to | requests | hits |
|---|---|---|---|---|
| `05_prep_stage1` | 75229100 | 75229299 | 20 | 0 |
| `05_prep_stage2` | 75228800 | 75229099 | 30 | 7 |

> 说明：stage1（S-200）未命中；按实测扩展到 stage2（S-500）命中 7/7。Preparation 为可选校验项，不阻断 Resolution 收口。

## 8. 与 POC-1 的方法差异

- POC-1 单 conditionId；POC-2 组级 7 个 conditionId，Preparation 用 `topics[1]` OR 数组批量。
- POC-1 Resolution 以单一 `closedTime` 为锚点；POC-2 每个子市场用**自身 closedTime** 分别二分，再取 10 块窗口，避免扫整个 14 小时事件窗。
- POC-1 4 条边界口径不变；POC-2 只做链上 payout ↔ Gamma 一致性验证，不升格链上为权威。

## 9. 原始样本

- `docs/samples/poc2/nyc-2025-08-19/`（按步骤命名）
- 原 `06_group_map.json` 与 `group_map.json` 字节相同，已去重保留后者；`11_gamma_map.json` 已重命名为 `11_gamma_notrun.json`（含首轮 ERROR 占位说明）。
- 分母原始调用：`09_payoutDenominator.json`（7 次 eth_call，全为 1）。

## 10. 边界

- 本组不变量验证的是 index→payout 的链上事实与 Gamma 区间标签的一致性，**不构成对温度源（观测站/取整/时区）的口径验证**；温度真值对账须由独立气象源样本另行完成。
- 只读 RPC / Gamma；无交易、无签名、无私钥、无 PG 写入；不含凭据。
- T12-08 红线不变：赢家唯一合法来源仍是 CLOB `winner` / v2 `final_price`；链上 payouts 不升格为赢家权威。
- POC-3 须独立设计；本报告一致性不构成 POC-3 结论。
- `LIVE = NO-GO` 不变；POC-2 已由审计方签发 `PASS / APPROVED`（2026-12-13），本报告不再自行判定状态。

## 11. 签发记录

- 签发日：2026-12-13
- 签发人：审计方（WorkBuddy）
- 依据：`020a107` / `6c5644d` / `82b367e`
- 复审记录：审计方 POC-2 复审 §8（`docs/PHASE3_ROUND12_POC2_REVIEW_2026-12-13.md`；审计记录，未纳入本提交）
- 结论：**PASS / APPROVED，POC-2 结项**

有效范围（原样引用，不得扩写）：

> 仅限同一 negRisk event 内、以阈值区间划分的互斥子市场组，
> 　其 index→payout 映射与 Gamma 区间标签的一致性验证方法。

四条限定：

1. 链 Polygon mainnet（chain_id=137）；协议仅 Polymarket CTF。
2. 样本仅 NYC 2025-08-19 温度区间组（7 子市场），不外推到单市场 / 其他城市 / 其他品类。
3. 不验证温度源：不构成对观测站 / 取整 / 时区口径的验证；温度真值对账须独立气象源样本另做。
4. 不裁定赢家：赢家权威仍为 CLOB winner / v2 final_price（T12-08），index→payout 仅为一致性佐证。

同步更正（P3-6）：样本表 `negRisk` 应为 `true`，指令原给 `false` 为笔误；判据为 `negRiskMarketID` 与 index 0 的 `questionID` 逐字节相同。
