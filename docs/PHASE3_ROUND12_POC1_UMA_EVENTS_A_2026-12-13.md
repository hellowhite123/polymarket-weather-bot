# POC-1（样本 A）— UMA/CTF 已结算天气市场事件抓取与解码（只读）

- **日期**：2026-12-13
- **状态**：`FIXED_PENDING_REVIEW`（不判定 VERIFIED / CLOSED）
- **复审结论**：`CHANGES_REQUESTED`（2026-12-13）；本报告为 POC-1-R1 整改证据，链上事件数据不变。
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

- HTTP：`ERROR`
- 返回条数：`None`
- `closed`：`None`
- `outcomePrices`：`None`
- `umaResolutionStatus`：`None`
- `negRisk`：`None`
- `questionID`：`None`
- 与链上 payouts 对账：**Gamma request failed: gamma-api.polymarket.com:443 connection timeout**
- DNS：`157.240.9.36`（A）/ `2a03:2880:f117:83:face:b00c:0:25de`（AAAA）——Meta/Facebook 段，异常
- TCP 443：`False`；`curl --noproxy '*'` 与 aiohttp（`trust_env=False`/`True`）均失败
- 结论：Gamma 未取得，上述字段保持 `None`；未用预期值填充，未用链上 payouts 反推。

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

## 10. POC-1-R1 复审整改（CHANGES_REQUESTED，2026-12-13）

1. **401 根因定位**：已用 POST `eth_blockNumber` 诊断；`trust_env=False` / `True` 与 `urllib` no-proxy 均返回 401 `Must be authenticated!`，代理环境为空。结论：提供的 `.env` 值本身未授权/疑似截断，不是 aiohttp/system-proxy 问题。有效 RPC 上的两窗口复核**暂 blocked**，待 Human 重新提供完整 URL/key；未用未授权 fallback 冒充有效 RPC 复核。
2. **Gamma 对账**：本机 DNS 将 `gamma-api.polymarket.com` 解析为 Meta/Facebook 地址（`157.240.9.36` / `2a03:2880:...:face:b00c`），TCP 443 不可达；`curl --noproxy '*'` 与 aiohttp 均失败。Gamma 对账**暂 blocked**，需在 DNS 正常的网络或由 Human 执行；未用链上 payouts 反推 Gamma 值。
3. **措辞修正**：`两次拉取一致性` 已限定为「同一窗口、同一 RPC、同一时段可重现」，重复仅补拉 2 个已命中窗口、非全量重扫；明确不构成 POC-3 settlement_id 稳定性结论。

**边界**：T12-08 红线不变；赢家映射唯一合法来源仍是 CLOB `winner` / v2 `final_price`；链上 payouts 与 `resolutions.price` 不升格为新的赢家权威。POC-2 只做一致性验证；POC-3 须独立设计（跨 RPC / 跨确认深度 / 争议改判样本）。B/C 段暂缓，待 401 定位与有效 RPC 确认后统一出 R1 指令，避免三个样本都在未授权 fallback 上重跑。
