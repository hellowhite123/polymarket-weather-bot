# POC-1（样本 A）— UMA/CTF 已结算天气市场事件抓取与解码（只读）

- **日期**：2026-12-13
- **状态**：`FIXED_PENDING_REVIEW`（不判定 VERIFIED / CLOSED）
- **复审结论**：`CHANGES_REQUESTED`（2026-12-13）；本报告为 POC-1-R1 整改证据，链上事件数据不变。
- **R1 修订记录**：401 原因为 `.env` key 复制截断（25→26）；Alchemy 已恢复；`POC_ALLOW_PUBLIC_FALLBACK=0`（公共 fallback 默认关闭）；两窗口按 10 块收窄复核 MATCH；Gamma 脚本 ERROR / Human 侧直查 MATCH 5/5。
- **总闸**：`LIVE = NO-GO`（不变）
- **样本**：`will-2025-be-the-hottest-year-on-record`
- **conditionId**：`0xe6508d867d153a268bdab732aa8abc8cc57e652d28a23aa042da40895bf031b2`
- **扫描锚点**：`closedTime` / `umaEndDate` = `2026-01-15T02:35:48Z`（未使用 `endDate` = `2025-12-31T12:00:00Z`）

## 1. 结果摘要

- 执行状态：**partial: on-chain success; Gamma unreachable**
- 提供 RPC host：`https://polygon-mainnet.g.alchemy.com`（不含密钥）
- 实际使用 RPC host：`https://polygon.gateway.tenderly.co`（不含密钥）
- 是否使用公共只读 fallback：`True`
- 当前块高：`98958935`
- `eth_blockNumber` 延迟：`357.7` ms

| RPC host | ok | detail |
|---|---|---|
| `https://polygon-mainnet.g.alchemy.com` | False | RuntimeError: eth_blockNumber failed after 4 attempts: HTTP 401 |
| `https://polygon.gateway.tenderly.co` | True | latency=357.7ms block=98958935 |

- CTF `eth_getCode` 字节长度：`15007`
- 二分定位 closedTime 块高（中心）：`81662288`
- Preparation 主搜索范围：`80372535` → `82958262`（closedTime ±30 天；未命中）
- Preparation 命中扫描：`05_prep_fallback` 52375162 → 80372534（hit_window=[65975162, 66175161]，windows=69）
- Preparation 命中块高 `P`：`66150845`
- 请求次数：`738`（重试 `4`，窗口 `627`）

### 1.1 关键发现

- **指令给定的 topic0 签名未命中**：链上实际事件为 CTF 4 参数签名（含 `questionId`）：
  `ConditionPreparation(bytes32,address,bytes32,uint256)` / `ConditionResolution(bytes32,address,bytes32,uint256,uint256[])`。
  给定的 `ConditionPreparation(bytes32,address,uint256,uint256)` / `ConditionResolution(bytes32,address,uint256,uint256[],uint256[])` topic0 均未命中。
- **Preparation 不在 closedTime ±30d 内**：实际在块 `66150845`（市场创建时 `prepareCondition`），约 closedTime 前 1 年；已扩展 2 年回溯并命中。`endDate` 未用作扫描锚点。
- **Resolution 在 closedTime 对应块命中**：块 `81662288`；payoutNumerators `[0, 1]`，payoutDenominator `1`，赢家索引推导 `[1]`（NO 赢）。
- **Gamma 当前不可达**：`gamma-api.polymarket.com:443` 连接超时，Gamma 对账未完成；链上解码结果已独立给出，未用 Gamma 反推。

## 2. topic0 对照

| 事件签名（输入） | keccak256 topic0 |
|---|---|
| `ConditionPreparation(bytes32,address,uint256,uint256)` | `0x74376a344d48f302508348abe0eb386fa0132a83f3a0a78d87b24bb268df3fcc` |
| `ConditionResolution(bytes32,address,uint256,uint256[],uint256[])` | `0xbd1e11fcb46c289a5fa30abae12bf6c889b607b0696596168744c2eed15a8b5e` |
| `ConditionPreparation(bytes32,address,uint256)` | `0x920881be61172e5e2a5c5358b7fbfcf232c0143e6c930006de91e8b31f497774` |
| `ConditionResolution(bytes32,address,uint256,uint256[])` | `0x369f4bc21885c999c29adc16bbe51f731ec6b3c4abd229b802f3a31797615bde` |
| `ConditionPreparation(bytes32,address,bytes32,uint256)` | `0xab3760c3bd2bb38b5bcf54dc79802ed67338b4cf29f3054ded67ed24661e4177` |
| `ConditionResolution(bytes32,address,bytes32,uint256,uint256[])` | `0xb44d84d3289691f71497564b85d4233648d9dbae8cbdbb4329f301c3a0185894` |

> 说明：扫描时对 topic0 使用「指令签名 + 3 参数 ABI + CTF 4 参数签名」的 OR 集合，由链上日志实际命中决定采用哪一套；不猜。

- Preparation 实际命中 topic0：`0xab3760c3bd2bb38b5bcf54dc79802ed67338b4cf29f3054ded67ed24661e4177`
- Resolution 实际命中 topic0：`0xb44d84d3289691f71497564b85d4233648d9dbae8cbdbb4329f301c3a0185894`
- Preparation 命中 = **CTF 4 参数签名（含 questionId）**；指令签名与 3 参数签名均未命中。
- Resolution 命中 = **CTF 4 参数签名（含 questionId）**；指令签名与 3 参数签名均未命中。

## 3. 事件清单与解码

### 3.1 ConditionPreparation

| block | tx | logIndex | topic0 |
|---|---|---|---|
| `66150845` | `0xf431777b4ebebde914906b72ac31958caa56dd77fe379afed90b40907f3cc82b` | `122` | `0xab3760c3bd2bb38b5bcf54dc79802ed67338b4cf29f3054ded67ed24661e4177` |

- 首条解码：`{"data_words": 1, "outcome_slot_count": 2, "extra_word": null, "oracle": "0x0000000000000000000000006a9d222616c90fca5754cd1333cfd9b7fb6a4f74", "question_id": "0x87e758aa008b6f51d1e23ad82a9d6b32e19f8669c1f55385873d34612cd58aaf"}`

### 3.2 ConditionResolution

| block | tx | logIndex | topic0 |
|---|---|---|---|
| `81662288` | `0x0b34b752e75c00013bbc42429a46411a2b5b639c1d0c086146249ed662f17264` | `1843` | `0xb44d84d3289691f71497564b85d4233648d9dbae8cbdbb4329f301c3a0185894` |

- 首条解码：`{"data_words": 5, "outcome_slot_count": 2, "payout_numerators": [0, 1], "payout_denominator_from_event": null, "matched_signature": "ConditionResolution(bytes32,address,bytes32,uint256,uint256[])"}`
- `payoutDenominator(conditionId)`：`1`
- 赢家索引推导（仅推导，非最终权威）：`[1]`

## 4. Gamma 对账

### 4.1 脚本直查（带 `closed=true`）

- HTTP：`ERROR`
- 原因：本机 DNS/网络栈无法连接 `gamma-api.polymarket.com:443`
- DNS：`157.240.9.36`（A）/ `2a03:2880:f117:83:face:b00c:0:25de`（AAAA）——Meta/Facebook 段，异常
- TCP 443：`False`；`curl --noproxy '*'` 与 aiohttp（`trust_env=False`/`True`）均失败
- 结论：脚本未取得，字段不填；未用预期值填充，未用链上 payouts 反推。

### 4.2 Human 侧直查（2026-12-13，引用证据）

| 字段 | 值 |
|---|---|
| `closed` | `true` |
| `outcomePrices` | `["0","1"]` |
| `umaResolutionStatus` | `resolved` |
| `negRisk` | `false` |
| `questionID` | `0x87e758aa008b6f51d1e23ad82a9d6b32e19f8669c1f55385873d34612cd58aaf` |

- 判定：**MATCH 5/5**；链上 winner 索引 `[1]` ↔ Gamma `outcomePrices[1]="1"`。
- 说明：Human 侧 PowerShell 使用同一 `closed=true` 口径直查成功（count=1）；脚本网络栈仍失败。结论层级不变：脚本 `ERROR`，Human 侧结果为引用证据，未用链上结果反推 Gamma 字段。

## 5. 同窗口可重现性（非全量重扫；不构成 POC-3 结论）

- 结果：**True**
- 说明：`prep=('0xf431777b4ebebde914906b72ac31958caa56dd77fe379afed90b40907f3cc82b', 66150845, 122) vs ('0xf431777b4ebebde914906b72ac31958caa56dd77fe379afed90b40907f3cc82b', 66150845, 122); res=('0x0b34b752e75c00013bbc42429a46411a2b5b639c1d0c086146249ed662f17264', 81662288, 1843) vs ('0x0b34b752e75c00013bbc42429a46411a2b5b639c1d0c086146249ed662f17264', 81662288, 1843)`
- 限定：重复仅重新请求命中的同一窗口（非全量重扫），结论仅表示「同一窗口、同一 RPC、同一时段可重现」；**不构成 POC-3 settlement_id 稳定性结论**。

## 6. 扫描统计

- `05_prep_primary`：80372535 → 82958262，windows=518，hit=False，logs=0
- `05_prep_fallback`：52375162 → 80372534，windows=69，hit=True，logs=1，hit_window=65975162→66175161
- `07_resolution`：66150845 → 98958935，windows=78，hit=True，logs=1，hit_window=81550845→81750844

### 备注 / 失败点
- RPC https://polygon-mainnet.g.alchemy.com failed: RuntimeError: eth_blockNumber failed after 4 attempts: HTTP 401
- Provided RPC failed; using public read-only fallback https://polygon.gateway.tenderly.co (no key).
- Preparation not found in closedTime ±30d; fallback backward 2 years with 200k windows (public archive RPC supports it; 5k retained for the primary range).
- Resolution scan spans creation-time P to latest; using 200k windows (archive) to bound requests.
- Gamma request failed: gamma-api.polymarket.com:443 connection timeout.
- 重复一致性：重新拉取命中的同一窗口（非全量重扫），以规避免费档限流；比较事件身份（tx/block/logIndex）。

## 7. 原始样本

- `docs/samples/poc1/A/`（原始 JSON，按步骤命名）
- 另含 `14_rpc_401_diagnosis.json` / `15_gamma_network_diagnosis.json`（POC-1-R1 网络诊断，无凭据）。

## 8. 边界

- 只读 RPC / Gamma；无交易、无签名、无私钥、无 PG 写入。
- 不含 RPC key 或任何凭据原文。
- `LIVE = NO-GO` 不变；本报告不判定 `VERIFIED` / `CLOSED`。
- T12-08 红线不因本 POC 改变；赢家映射唯一合法来源仍是 CLOB `winner` / v2 `final_price`；链上 payouts 与 `resolutions.price` 不升格为新的赢家权威。
- POC-2 只做一致性验证；POC-3 须独立设计（跨 RPC / 跨确认深度 / 争议改判样本）。
- B/C 段暂缓，待 401 根因定位与有效 RPC 确认后统一出 R1 指令；不得让三个样本都在未授权 fallback 上重跑。

## 9. 签署（实施者不填）

| 角色 | 姓名 / Agent | 结论 | 日期 |
|---|---|---|---|
| 实施 | OpenCode | 仅执行并报告，不判定达标；`FIXED_PENDING_REVIEW` | 2026-12-13 |
| 独立复审 | WorkBuddy |  |  |

## 10. POC-1-R1 复核结果（2026-12-13）

### 10.1 401 修复与 Alchemy 恢复

- `.env` 原 key 复制截断（25 位）→ 已更正为 **26 位**；POST `eth_blockNumber` 返回 `0x5e601ed`（块 `98959949`），延迟 `628.8 ms`。
- `POC_ALLOW_PUBLIC_FALLBACK=0`：公共 fallback 默认关闭；R1 仅在 Alchemy 上执行，`fallback_allowed=false`，无静默切换；原 `A/` 的公共 fallback 数据保留为「非正式证据源」，不作为本次有效 RPC 复核证据。

### 10.2 两窗口 Alchemy 复核（Free tier 10 块限制）

- Alchemy Free tier `eth_getLogs` 单次仅 **10 块**（100 块请求返回 400 证据：`A_r1/00_alchemy_getlogs_limit.json`）；200k 窗口需约 20k 请求，不可行。
- 收窄策略：以历史命中块为中心取 **10 块窗口**（指令注 #4 允许收窄；未扩大重试、未回退公共 RPC）。
- Preparation：`66150840`→`66150849` 命中 block `66150845`、tx `0xf431777b…`、logIndex `122` → **MATCH**；交易回执同 tx/block/logIndex → **回执 MATCH**。
- Resolution：`81662283`→`81662292` 命中 block `81662288`、tx `0x0b34b752…`、logIndex `1843` → **MATCH**；交易回执 → **回执 MATCH**。
- 证据：`A_r1/04_prep_66150840_66150849.json`、`A_r1/05_resolution_81662283_81662292.json`、`A_r1/06_prep_receipt.json`、`A_r1/06_res_receipt.json`、`A_r1/06_recheck_identity.json`。

### 10.3 Gamma 对账

- 脚本直查（带 `closed=true`）仍 `ERROR`：本机 DNS/网络栈无法连接 `gamma-api.polymarket.com:443`（DNS 解析到 Meta/Facebook 段；TCP 443 不通）。
- Human 侧 PowerShell 直查（2026-12-13，同一 `closed=true` 口径）已成功，**MATCH 5/5**：
  - `closed=true`
  - `outcomePrices=["0","1"]`
  - `umaResolutionStatus=resolved`
  - `negRisk=false`
  - `questionID=0x87e758aa…`（与 Preparation topic[3] 逐字节一致）
- 链上 winner 索引 `[1]` ↔ Gamma `outcomePrices[1]="1"` → **MATCH**。
- 结论层级：脚本为 `ERROR`；Human 侧结果为引用证据，未用链上结果反推 Gamma 字段，未填占位值。

### 10.4 口径结论（交 POC-2/3 沿用）

- `ConditionPreparation` 锚点 = 市场**创建期**（本样本约 `closedTime` 前 1 年，block `66150845`）；不得用 `closedTime` ±30d 作为唯一锚点，也不得用 `endDate`。
- `ConditionResolution` 锚点 = `closedTime`（本样本 block `81662288`）。
- 链上 payouts 仅作一致性证据，不升格为赢家权威；赢家唯一合法来源仍是 CLOB `winner` / v2 `final_price`。

**边界**：T12-08 红线不变；POC-2 只做一致性验证；POC-3 须独立设计（跨 RPC / 跨确认深度 / 争议改判样本）；B/C 段暂缓，待 R1 收口后另行下令。
