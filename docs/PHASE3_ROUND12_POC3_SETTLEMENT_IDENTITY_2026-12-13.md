# POC-3 — settlement 身份稳定性（E2 跨确认深度 + E3 chain_settlement_event_id (cse_id) 规范）

- **日期**：2026-12-13
- **规范状态**：`APPROVED`（2026-12-13 签发，见 §11）
- **状态**：`FIXED_PENDING_REVIEW`（不判定 VERIFIED / CLOSED）
- **总闸**：`LIVE = NO-GO`（不变）
- **前置**：E1 `511349d` APPROVE；本轮不重跑 E1，§3 直接引用。

## 1. 结论摘要

- E2 深度观测：**PASS**（5 个观测点）
- E3 正向稳定性：**PASS**（23 次观测 / 10 个 conditionId 组）
- E3 负向敏感性：**PASS**（5 个单点扰动）
- 二次结算检测器：**single_resolution**（A/B/C0~C6）
- `chain_settlement_event_id`（`cse_id`）范围：**结算动作身份（per-log）**，非市场结算结果身份；`settlement_id` 专指 DEC-0012 账本标识（PMSET1，`stl-…`），二者不得混用。
- 请求总数：实验 `84`（E2/E3）+ P3-2 裸 body 补证 `2` = **`86`**；实验分项 `{'eth_blockNumber': 30, 'getLogs': 44, 'eth_call': 10, 'getBlockByNumber': 0, 'retry': 0}`；按端点 `primary 74 / secondary 10`。

## 2. 样本 M 的识别

- conditionId：`0x32018ac6e226dbcf3154e78f6f834e381077a23bb412dc9d28f480613e34b21e`
- 块 `N`：`98963535`；tx：`0x48ac51a3521bc55fcad96ff7da3cbaed93f0eabc0df851f4373f7f5155140a17`；logIndex：`128`
- 发现时 head：`98963865`；起始 depth：`330`
- t0 观测 head：`98963877`；t0 depth：`342`
- 发现请求数：`34`；阶段：`[{'stage': 'head-300', 'from': 98963565, 'to': 98963865, 'windows': 31, 'hits': 0, 'hit_window': None}, {'stage': 'head-1000', 'from': 98962865, 'to': 98963564, 'windows': 3, 'hits': 1, 'hit_window': [98963535, 98963544]}]`

> M **不是气象市场**。E2 验证的是「结算日志随链推进的成熟度行为」，属链层机制，与市场类别无关。
> 起始深度越大，结论强度越弱；若 M 只能在 `head-3000` 之外找到，E2 降级为弱验证，须明示实际起始深度。

- 扩窗过程：`head-300` 阶段 31 个 10 块窗口、命中 `0`；`head-1000` 阶段第 3 个窗口（`[98963535, 98963544]`）命中 `1` 条并即停，未进入 `head-3000`。
- 结论强度：M 在 `head-1000` 内命中，**不触发降级**；但起始深度 `330`（t0 `342`）大于 `head-300`，强度弱于 300 内命中，按实际深度明示。

## 3. E1 结果引用（不重跑）

- 来源：`511349d`，E1 报告 `docs/PHASE3_ROUND12_E1_ENDPOINT_PROBE_2026-12-13.md`。
- E1：Resolution 9/9 PASS、Preparation 3/3 PASS，12/12；本报告 §5 的 18 次 E1 观测直接读取其落盘 raw。

## 4. E2 深度观测（真实时间推进）

| Δ target | actual Δ | head_polls | head | depth | primary fp | primary denom | secondary fp / denom |
|---|---|---|---|---|---|---|---|
| 0 (t0) | 0 | 1 | 98963877 | 342 | `0x5bf8c0bdddd72f2bfaba1978cf24a215cd36e1a0bc186e6040251abe4443ca4a` | 1 | `0x5bf8…ca4a` / 1 |
| 1 | 1 | 1 | 98963878 | 343 | `0x5bf8c0bdddd72f2bfaba1978cf24a215cd36e1a0bc186e6040251abe4443ca4a` | 1 | `0x5bf8…ca4a` / 1 |
| 5 | 9 | 2 | 98963886 | 351 | `0x5bf8c0bdddd72f2bfaba1978cf24a215cd36e1a0bc186e6040251abe4443ca4a` | 1 | `0x5bf8…ca4a` / 1 |
| 32 | 44 | 6 | 98963921 | 386 | `0x5bf8c0bdddd72f2bfaba1978cf24a215cd36e1a0bc186e6040251abe4443ca4a` | 1 | `0x5bf8…ca4a` / 1 |
| 128 | 168 | 19 | 98964045 | 510 | `0x5bf8c0bdddd72f2bfaba1978cf24a215cd36e1a0bc186e6040251abe4443ca4a` | 1 | `0x5bf8…ca4a` / 1 |

> `actual Δ` 由 10 s 轮询 `eth_blockNumber` 判定，按实测 ≈2.1 s/块一次轮询会跨 4–5 块，故 `5/32/128` 三点实际为 `9/44/168`（均 ≥ 目标）。`head_polls` 为该观测点前的 `eth_blockNumber` 次数：`1/1/2/6/19`，4 个 Δ 合计 **28** 次轮询（加 t0 头采样 1 次、发现头 1 次，共 30 次 `eth_blockNumber`），与 `poc3_summary.json` 台账一致。观测窗始终为 `[N-1, N+1]`，未用 `toBlock` 模拟。

> 只读 PoC 无法诱发 reorg。E2 证明的是「链在 N 之后继续推进 1 / 5 / 32 / 128 块的过程中，块 N 内该结算日志的内容不发生变化」；**这不构成 reorg 免疫性证明**，也不构成「深度 k 即安全」的阈值结论。真实 reorg 免疫需见证回滚事件或使用归档节点的 finality 接口，属 POC-3 范围外。

## 5. chain_settlement_event_id (cse_id) 规范

> **命名（2026-12-13 签发）**：链上事件标识的落地名为 `chain_settlement_event_id`（短名 `cse_id`）。算法、字段序、规范化规则与 POC-3 实测值一字未改，仅改名。`settlement_id` 一词此后**仅指 DEC-0012 账本标识**（PMSET1，`stl-…`），二者永久不得混用。历史样本 `04_settlement_id.json` 的 `settlement_id` 键为旧名，读取时按 `cse_id` 别名处理；新代码一律使用 `cse_id`。

```
cse_id = keccak256("polygon-mainnet|" + ctf_lower + "|" + tx_lower + "|" + str(log_index) + "|" + condition_id_lower + "|" + str(outcome_slot_count) + "|" + ",".join(str(x) for x in payout_numerators))
```

> reorg 后同一交易可被重打包进不同块，块号与块哈希不稳定；而 `txHash` 内容寻址（同内容同哈希）、`logIndex` 在 tx 内有序稳定，二者足以定位。故不含 `blockNumber` / `blockHash`。

### 5.1 正向稳定性

- 观测：E1 9 条 × 2 端点 = 18 + E2 5 = `23` 次。
- 按 conditionId 分组：`10` 组；同组 `cse_id` 全等 → **PASS**。

### 5.2 负向敏感性

- A 的 5 个单点扰动（payout_numerators / log_index / condition_id / tx_hash / outcome_slot_count）结果见 `05_negative_tests.json`；
- 判定：**PASS**（与基准及两两均不同）。

| # | 扰动 | cse_id | 与基准 |
|---|---|---|---|
| 0 | 基准 A | `0xda62e698d23aa894671748ce4e2fc9c00df46d197bc8b64626b6f9ff4cdeac14` | — |
| 1 | `payout_numerators [0,1]→[1,0]` | `0x73c678cb8efbe7b9466998030d66185cdf5371a6d2f7f899a75147aa61303b36` | 不同 |
| 2 | `log_index +1` | `0x40e6566fbcd63cc1238bf7ac876890119b98dc8843ff2b1dff87913e6e6ec911` | 不同 |
| 3 | `condition_id 末位 b2→b3` | `0x5e0c8ddf340c6ed0125daff0eae782b60966b5a9c9ea13b3019380927a959e83` | 不同 |
| 4 | `tx_hash 末位改一位` | `0xa3d361433abd525b2d4e79f044fff8239c7cf257d6586befdbebb0fcff61213b` | 不同 |
| 5 | `outcome_slot_count 2→3` | `0xe607346200f6135eb6b8171760b549684bdf984e7b1e9594d07effa416202ebf` | 不同 |

### 5.3 身份层级：`cse_id` 是「结算动作」身份，不是「市场结算结果」身份

- `cse_id` 唯一标识**一条** `ConditionResolution` 日志所代表的结算动作。
- 同一 `conditionId` 若发生二次结算（UMA 改判、oracle 重报、条件重定价后重新结算），会产生**两个不同的 `cse_id`**。
- 因此**不得**把 `cse_id` 当作「该市场已结算」的布尔标识；其正确语义是「第 k 次结算的动作指纹」。
- 本 PoC 未观测到真实二次结算案例（§6 全部 `single_resolution`），故该情形属**设计期断言**，不是本 PoC 的实测结论。

### 5.4 与 DEC-0012 的分层（并存，不替代）

| 层 | 表 | 键 | 标识名 | 归属 |
|---|---|---|---|---|
| 账本层 | `settlements` | `(account_id, condition_id)` | `settlement_id = "stl-…"` | DEC-0012，**不动** |
| 状态层 | `condition_resolutions` | `(chain_id, protocol, condition_id)` | 主键；另加 `settled_by_event_id` 指向当前生效证据 | DEC-0012 v4 修正 6，**不动** |
| 证据层 | `condition_resolution_events`（追加式，只插不改） | **`chain_settlement_event_id`** | `keccak256(…)` = 本规范 | **本规范** |

由此四条：

1. **改名**：本规范的标识在落地时一律称 `chain_settlement_event_id`（短名 `cse_id`）；`settlement_id` 一词此后**仅指 DEC-0012 的账本标识**。算法、字段序、规范化规则一字不改，只改叫法。
2. **修正「静默覆盖」表述**：DEC-0012 已用「唯一索引 + Conflict + Halt」**阻断**覆盖，不是静默覆盖。真正的缺口在**证据层**——状态表被 Halt 时，第二次 resolution 若没有 per-log 键就无处落档，改判只剩一条人工处置记录，事后无法审计。故 per-log 键是**给证据表的**，不替代状态表主键。
3. **不存在二选一**：per-log 键（证据层）与 per-condition 状态键（状态层）各司其职，二者并存。
4. **改判完整链路**：证据表追加第 2 条 `cse_id` → 状态表同键比对 winner 不一致 → Conflict + Halt + 留证 → 人工冲正 → 账本层不产生第二笔。

### 5.5 覆盖边界（不得外推）

- **链**：仅 `polygon-mainnet`（`platform` 字段为字面量，不支持多链直接复用）。
- **合约**：仅 CTF `0x4D97DCd97eC945f40cF65F87097ACe5EA0476045` 的 `ConditionResolution`。
- **事件签名**：仅 `ConditionResolution(bytes32,address,bytes32,uint256,uint256[])`（topic0 `0xb44d84d3…`）。CTF 升级或出现签名变体须重新验证。
- **不覆盖**：`ConditionPreparation`（无 payouts）、UMA 侧提案/争议事件、CLOB `winner` / v2 `final_price` 的结算语义（T12-08：赢家权威不在本规范内）。
- **未证**：reorg 免疫性（E2 仅证明内容随链推进不变，见 §4 边界声明）。

> **规范状态**：`APPROVED`（2026-12-13 签发；原 `DRAFT` 经复审 POC3-REV-001 补齐后转 `APPROVED`）。
> 本规范为 `chain_settlement_event_id` 的**定义与用法约束**，不构成任何赢家判定依据。

## 6. 二次结算检测器

| 代号 | conditionId | block | Resolution 条数 | status |
|---|---|---|---|---|
| A | `0xe6508d867d153a268bdab732aa8abc8cc57e652d28a23aa042da40895bf031b2` | 81662288 | 1 | single_resolution |
| B | `0x3d246ca4f2f932241bcd82d1e07cfd326c8b856af83cdb37c0ddb79edc20243c` | 66960333 | 1 | single_resolution |
| C0 | `0x258093b2a8f64a0ca643d559df8cdabdb8c38d0af655b8c0e8db6c4b1f4d06b5` | 75406861 | 1 | single_resolution |
| C1 | `0xc86b87e156cc3c89c71aa5fec5753e1699a2027bd46fac988d8b74f16fa4fc36` | 75408636 | 1 | single_resolution |
| C2 | `0xa41f469d3d53fd4d014c85ef169e08c39a07acd7b40e33d203729630f9483fb3` | 75410231 | 1 | single_resolution |
| C3 | `0x7ed96f3a7d743b4f9f852b960941d70ba5eaf2583973bd3ccb9dbddd2bb74dc3` | 75430576 | 1 | single_resolution |
| C4 | `0x721620ff5535692a071079899e6cd63a62eb82a51e08a94c9f018644643baf39` | 75430547 | 1 | single_resolution |
| C5 | `0x206e720d2b061087c939039a47be99e7b70592ad6a42a1796d5e500c5fca863a` | 75430576 | 1 | single_resolution |
| C6 | `0x312e97e44170266917ba169109bc825a3e427b46ead3e53c50d7b4d83fe96d79` | 75430603 | 1 | single_resolution |

> CTF 正常路径下同一 condition 只结算一次，预期命中率为 0；该检测器把「异常」变成显式可告警判断。本轮未发现真实多结算案例。每行 `logs` 均已填充（单条也保留原始日志与 `log_fingerprint`），不再出现空数组，异常命中时无需重查即可审计。

## 7. 与 POC-1/2 的方法关系

- 链上事件不含语义标签；E1/E2 只做定点校验，索引来自 Gamma（本轮未使用 Gamma）。
- 全部实验为 `O(市场数)` 定点查询，无按区块跨度线性扫描。
- E1 的端点身份一致性 + E2 的时间推进内容不变性，共同支撑 `cse_id` 的稳定性假设；但均不构成赢家权威。

## 8. 边界

- 只读；无交易 / 签名 / 私钥 / PG 写入；本轮未用 Gamma。
- E2 未证 reorg 免疫；M 为链层机制样本，不是气象市场。
- 赢家权威仍为 CLOB `winner` / v2 `final_price`（T12-08）；链上 payouts 与 `cse_id` 只用于身份与一致性。
- 副端点无 SLA，仅作交叉校验；不外推生产可用性。
- `poc1_uma_events.py` 与 poc1/poc2/e1 样本零变动；`.env` 未提交。
- `LIVE = NO-GO`；不判 `VERIFIED` / `CLOSED`。

## 9. 任务 F（E1 复审 P3 整改）

- **请求分项**：`poc3_summary.json` 的 `requests_by_category` = `{'eth_blockNumber': 30, 'getLogs': 44, 'eth_call': 10, 'getBlockByNumber': 0, 'retry': 0}`；实验 `requests_total` = `84`，P3-2 补证 `+2`，本轮合计 `86`；按端点 `primary 74 / secondary 10`（实验）。口径：`84 = eth_blockNumber 30（发现 1 + t0 1 + 轮询 28）+ getLogs 44（发现 34 + E2 5×2）+ eth_call 10（E2 5×2）+ getBlockByNumber 0 + retry 0`，闭合 POC-2 P3-4 与 E1 P3-1。
- **E1 `blockTimestamp` 溯源**：已查 `scripts/poc1_uma_events.py` 与 E1 原始响应；脚本仅原样保存 `eth_getLogs` 返回的 log，无任何字段补齐。本轮另落**裸 HTTP body**：`docs/samples/poc3/07_blocktimestamp_raw_http.json`（主/副各 1 次 `eth_getLogs`，窗口 `81662288–81662297`）与 `07_blocktimestamp_raw_drpc.txt`（drpc 原始 body 字节）。两端点均返回 `blockTimestamp=0x69685284`，证明其为**原生字段**，非脚本归一化。故 E1 报告 §7 无需追加归一化清单；其 §7 已写明「归一化字段：无」。
- **host 记录**：本次每个请求都记录 `host`（主 `polygon-mainnet.g.alchemy.com` / 副 `polygon.drpc.org`），完整台账见 `poc3_summary.json` 的 `requests`。
- **断点续跑**：t0 完成后立即落 `03_depth_M.progress.json`（含 `M` / `N` / `head0` / `depth0` / `completed_deltas` / `observations`），之后每完成一个 Δ 即更新；本轮 5 个观测点全部落盘，进程未中断。
- **负结果留证**：发现阶段按 10 块窗口记录 `windows` / `hits`，未命中窗口记 `hit_window: null`（`head-300` 共 31 窗、0 命中）；空窗口以阶段聚合计数留证，对应 POC-2 P3-2（stage1 空窗口无原始落盘），后续按同一口径扩展。
- **P3-① 轮询自证**：`03_depth_M.json` / `03_depth_M.progress.json` / `poc3_summary.json` 的每个观测点均含 `head_polls`（`1/1/2/6/19`），并汇总 `head_polling`；数值由有序 `eth_blockNumber` 台账逐段点算，4 个 Δ 合计 28 次轮询。
- **P3-② 多结算日志**：`06_multi_resolution.json` 每行 `logs` 均填充（单条也保留），含 block/tx/logIndex/topics/data/`log_fingerprint` 与 `window`；不再出现空数组。
- **P3-③ 负向标签**：`05_negative_tests.json` 为 5 个扰动加 `case_id`、`changed_components`、`only_one_component_changed`，并校验每个 case 仅改动一个分量。

## 10. 交付校验

本报告与全部 POC-3 样本位于**同一交付 commit**；`2f2ee73` / `9b59e20` 为历史中间提交，已由该 commit 取代（内容一致，仅修正跨 commit 引用）。报告引用的路径如下，交付时以 `git cat-file -e HEAD:<path>` 逐条校验存在性：

- `docs/PHASE3_ROUND12_POC3_SETTLEMENT_IDENTITY_2026-12-13.md`
- `scripts/poc3_settlement_identity.py`
- `docs/samples/poc3/02_recent_discovery.json`
- `docs/samples/poc3/03_depth_M.json`
- `docs/samples/poc3/03_depth_M.progress.json`
- `docs/samples/poc3/04_settlement_id.json`
- `docs/samples/poc3/05_negative_tests.json`
- `docs/samples/poc3/06_multi_resolution.json`
- `docs/samples/poc3/07_blocktimestamp_raw_http.json`
- `docs/samples/poc3/07_blocktimestamp_raw_drpc.txt`
- `docs/samples/poc3/poc3_summary.json`
- `docs/PHASE3_ROUND12_E1_ENDPOINT_PROBE_2026-12-13.md`（E1 引用，`511349d`）
- `scripts/poc1_uma_events.py`（只读 import，未改动）

## 11. 签发记录

- 签发日：2026-12-13
- 依据：`2f2ee73` / `9b59e20` / `9fd7023`
- 复审记录：`docs/PHASE3_ROUND12_POC3_REVIEW_2026-12-13.md` §6.1 / §8（审计记录，未纳入本提交）
- 规范状态：`APPROVED`（`DRAFT` → `APPROVED`）
- 本签发仅针对 `cse_id` 规范；POC-3 整体状态仍按复审记录，不产生 `VERIFIED` / `CLOSED`。

标识（算法一字不改，仅改名）：

```
chain_settlement_event_id (cse_id) =
  keccak256( platform | ctf_lower | tx_lower | log_index
             | condition_id_lower | outcome_slot_count | payouts_csv )
platform = "polygon-mainnet"
ctf      = 0x4D97DCd97eC945f40cF65F87097ACe5EA0476045
```

不含 `blockNumber` / `blockHash`（reorg 后块号不稳定；`txHash` 内容寻址 + `logIndex` 稳定）。

五条限定：

1. 链：仅 Polygon mainnet。
2. 事件：仅 CTF `ConditionResolution(bytes32,address,bytes32,uint256,uint256[])`（`0xb44d84d3…`）。
3. 身份层级：per-log 结算动作身份，不是 per-condition 结算结果身份。
4. 不裁定赢家：T12-08 不变。
5. 命名：落地名 `chain_settlement_event_id`（`cse_id`）；`settlement_id` 专指 DEC-0012 账本标识（PMSET1），二者永久不得混用。

与 DEC-0012 的分层（并存，不替代）：

- 账本层 `settlements(account_id, condition_id)` → `settlement_id "stl-…"`
- 状态层 `condition_resolutions(chain_id, protocol, condition_id)` → 另加 `settled_by_event_id`
- 证据层 `condition_resolution_events`（追加式） → `chain_settlement_event_id`

改判链路：证据追加第 2 条 `cse_id` → 状态层同键比对 winner 不一致 → Conflict + Halt + 留证 → 人工冲正 → 账本层不产生第二笔。
