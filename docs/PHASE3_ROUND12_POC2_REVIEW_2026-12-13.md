# POC-2 独立复审 — NYC 温度区间组 outcome 映射（A 方案）

- **复审方**：WorkBuddy（独立审计，非实施方）
- **日期**：2026-12-13
- **被审对象**：commit `020a107`（`poc(poc2): NYC 温度区间组 outcome 映射（7 子市场 Resolution + 组级不变量）`）
- **交付报告**：`docs/PHASE3_ROUND12_POC2_TEMP_GROUP_2026-12-13.md`
- **结论**：**APPROVE** — 4 条组级不变量均经独立复算成立；附 1 项 P2（语义边界须写死）+ 4 项 P3
- **总闸**：`LIVE = NO-GO` 不变；本复审不改变 `P0-02[R10]` / `P0-03[R10]` / `T12-08` / Producer OFF

> 复审纪律：不采信交付汇报。以下所有数字均由 `git show 020a107` 与 `docs/samples/poc2/nyc-2025-08-19/` 原始 JSON 现场读取、复算得出。

---

## 1. 提交完整性

| 项 | 实测 | 判定 |
|---|---|---|
| HEAD | `020a107`（与申报一致） | ✅ |
| 变更面 | 22 files / +2512 / -2 | ✅ |
| `.env` / `.env.poc` 入提交 | 无匹配 | ✅ |
| 凭据扫描（`alchemy.com/v2/...`） | 0 命中 | ✅ |
| POC-1 样本（A / A_r1 / B）被改动 | 0 个文件 | ✅ |
| `_scan_10block` 改动向后兼容 | 仅新增 `max_requests` 形参 + `stop_on_match=True` 默认值，旧调用行为不变；`run()` / `run_r1()` / `run_b()` / `run_poc2()` 四条入口俱在 | ✅ |
| `py_compile` | 通过 | ✅ |
| `VERIFIED` / `CLOSED` 措辞 | 仅出现在「不判定」的否定句中（:26、:368） | ✅ 红线守住 |

---

## 2. 四条组级不变量 — 独立复算

复算脚本口径：遍历 `group_map.json` 7 条记录 + 逐个回读 `06_res_*_center_*.json` / `05_prep_stage2_*.json` 原始 log。

### 2.1 完备性 7/7 — **PASS**

7 条 `condition_id` 各命中恰好 1 条 `ConditionResolution`（topic0 = `0xb44d84d3…`，与 `03_topic0.json` 登记值一致）。

### 2.2 唯一性 恰 1 个 YES — **PASS**

| # | payouts | denom | is_winner | no_wins |
|---|---|---|---|---|
| 0 | `[0,1]` | 1 | False | True |
| 1 | `[0,1]` | 1 | False | True |
| 2 | `[0,1]` | 1 | False | True |
| **3** | **`[1,0]`** | **1** | **True** | False |
| 4 | `[0,1]` | 1 | False | True |
| 5 | `[0,1]` | 1 | False | True |
| 6 | `[0,1]` | 1 | False | True |

- `yes_count = 1`，`all_no = True` → 与报告一致。
- **`payout_denominator` 的来源已核实为实测**，非默认填充：`scripts/poc1_uma_events.py:1606-1609` 逐子市场发起 `eth_call payoutDenominator(conditionId)`（selector = `keccak("payoutDenominator(bytes32)")[:4]`），`yes_wins` / `no_wins` 均由该返回值推导（`:1610-1611`），不存在硬编码 `1`。
- 附带确认：log `data` 首字恒为 `0x02`，是 `outcomeSlotCount`（二元市场），**不是**分母；分母只来自 view call。二者口径未被混淆。

### 2.3 互斥完备 区间连续 — **PASS**

`(-∞,70]` → `71-72` → `73-74` → `75-76` → `77-78` → `79-80` → `81+`：

- 相邻区间 `lo[i] == hi[i-1] + 1` 全部成立，无缝隙、无重叠；
- 首端 `lo = null`、末端 `hi = null`，两端开口正确。

### 2.4 一致性 链上 ↔ Gamma — **PASS（POC-2-R1/`6c5644d` 后为脚本侧实证）**

**首轮（`020a107`）状态**：脚本侧 Gamma = `ERROR`（`10_gamma_group.json` 原文：`ClientConnectorError… WinError 121 信号灯超时时间已到`），`poc2_summary.json` 中 `gamma.count = 0`、`gamma.rows` 7 条字段全 `None`；一致性暂仅由「Human 侧样本表」比对支撑（checks = `[true]×7`），报告 §6、§6.1 与 summary 的 `gamma.human_table.note` 三处均明示 *"Instruction-provided sample table only; not a script Gamma result."*，**未发现反推**（`11_gamma_map.json` 每条 `gamma_match: null`、`gamma: null`）。

**R1（`6c5644d`）后**：脚本侧 Gamma `PASS`，`count = 7`，逐条 `closed=true` 单查 7/7 成功；`questionID` 三值 `expected == observed == onchain` **7/7 为 true**；链上 payouts ↔ Gamma `outcomePrices` **7/7 MATCH**（index 3 `["1","0"]`、其余 `["0","1"]`）；新增链上请求 **0**。至此一致性不再依赖任何二手表格，原「口径受限」的保留可撤销。

> 该次重放的网络出口经本机代理修正，**仅改变出口路径，未改变 Gamma 口径与查询参数**；`10_gamma_group.json` 的原 `ERROR` 正文按「历史证据」保留，未覆盖。

---

## 3. 锚点与块定位 — 关键独立证据

### 3.1 Resolution 锚点：7/7 秒级精确重合

| # | `closedTime` | 命中块 | log `blockTimestamp` | 重合 |
|---|---|---|---|---|
| 0 | 2025-08-19T17:58:27Z | 75406861 | 2025-08-19T17:58:27Z | ✅ |
| 1 | 2025-08-19T19:01:33Z | 75408636 | 2025-08-19T19:01:33Z | ✅ |
| 2 | 2025-08-19T19:58:03Z | 75410231 | 2025-08-19T19:58:03Z | ✅ |
| 3 | 2025-08-20T07:59:15Z | 75430576 | 2025-08-20T07:59:15Z | ✅ |
| 4 | 2025-08-20T07:58:13Z | 75430547 | 2025-08-20T07:58:13Z | ✅ |
| 5 | 2025-08-20T07:59:15Z | 75430576 | 2025-08-20T07:59:15Z | ✅ |
| 6 | 2025-08-20T08:00:11Z | 75430603 | 2025-08-20T08:00:11Z | ✅ |

- 这不是自述，是原始 log 的 `blockTimestamp` 与 Gamma `closedTime` 逐条对撞。
- 组内 Resolution **分散**：块跨度 23,742 块 / 时间跨度 50,504 s（14h01m44s），与报告「禁止扫整 event 窗口、须逐子市场定点」的设计意图吻合。
- index 4（07:58:13 / 75430547）早于 index 3、5（07:59:15 / 75430576）——**块序与时间序自洽**，未出现倒挂。
- index 3 与 5 同块但 tx 不同（`0xae390e40…` / `0x4f8477f6…`）、logIndex 不同（12 / 8），属批量结算正常形态，非重复记录。

### 3.2 `questionID` 组完备性：7/7 一一对应

7 条 log 的 `topics[3]` 末 6 位依次为 `ef3000`…`ef3006`，与 `negRiskMarketID` 后缀递增规则及 `group_map.json` 的 `index` **严格一一对应**。这是组完备性的独立校验，不依赖任何自述。

> 口径提示：`group_map.json` 里的 `question_id` 是脚本用 `negRiskMarketID + index` **构造**的期望值（见 P3-5），上表的对应关系由**复审方手工**将构造值与原始 log `topics[3]` 逐条对撞得出，非脚本自动校验。结论成立，但脚本目前不具备该自检能力。

### 3.3 Preparation 锚点：S-458，非 S-200

- `S = 75229300`（`04_start_block.json` 内含该块 header：`number` 匹配、`timestamp = 1755248658` = `startDate`(1755248659) **前 1 秒** → at-or-before 语义正确）。
- 7 个 Preparation 块：`75228842, 75228847, 75228851, 75228856, 75228861, 75228866, 75228870`
  → 相对 S 偏移 `S-458, -453, -449, -444, -439, -434, -430`，跨度仅 28 块。
- 逐条 `topics[3]` = `…ef3000`~`…ef3006`，topic0 = `0xab3760c3…`（含 questionId 的 4 参数版本），归组 7/7。
- stage1（S-200 窗口 `75229100..75229299`，20 请求）0 命中 → stage2（`75228800..75229099`，30 请求）命中 7/7。**偏移实测值与我在指令中建议的 S-200 不符，偏差 258 块（≈9 分钟）**。

**方法学修正（三个样本合并）**：Preparation 锚点偏移为 **S-159 s / S-138 s / S-458 块**——即「创建期批量产生，落在 startDate 前约 2~3 分钟至约 16 分钟区间内」。单点猜窗口（S-200 / S-500）不可靠，**正确做法是以 S 为端点向下扩窗，或直接用 `topics[1]` 条件数组配合时间戳二分**（后者不受 10 块限制以外的窗口猜测影响）。

---

## 4. 请求预算

| 项 | 数值 | 复核 |
|---|---|---|
| 总数 | 286 | `STATE["request_count"]` 全局计数器差值得出（`:1802`），非手填 |
| Preparation | 50（20 + 30） | 与 `prep_stages` 分项一致 |
| Resolution | 14（7 × 2） | 与 `resolution_requests` 逐条求和一致 |
| 其余 222 | 二分定位（S + 7 个 closedTime）+ health + getCode | 未分项记账（见 P3-4） |

`resolution_requests = 2` 的成因已核：`_scan_10block` 命中即 `return`（early break），首块无日志、第二块命中 → 2 次。逻辑正确且省额度。

---

## 5. 复审发现

### P2-1（须在报告内补一句，防下游误读）「组映射通过」≠「温度口径已验证」

链上只能证明：**index 3 为 YES 位**。而「index 3 = `75-76°F`」这一标签来自 Gamma，链上不携带任何温度数值，也不携带区间边界。因此 4 条不变量成立，证明的是 **「Gamma 给的 index ↔ 区间标签映射，与链上结算位一致」**，并**不证明**当日实际气温落在 75-76°F，也不证明 Polymarket 的温度源（观测站 / 取整规则 / 时区）与我们的源一致。

- 现状：报告 §10 已写「只做链上 payout ↔ Gamma 一致性验证，不升格链上为赢家权威」——方向正确，但未点明「温度真值需外部气象源对账，属 POC 范围外」。
- 建议补丁（一句话即可）：
  > 「本组不变量验证的是 index→payout 的链上事实与 Gamma 区间标签的一致性，**不构成对温度源（观测站/取整/时区）的口径验证**；温度真值对账须由独立的气象源样本另行完成。」
- 影响：若不补，下游（尤其 FC/定价链路）容易把「组映射 PASS」读成「温度口径已对齐」，这是本项目历史上出现过的同类误读路径。

### P3-1（可追踪性）`payoutDenominator` 的 7 次 view call 无原始落盘

值已进 `group_map.json`（全为 1）且在代码路径上确为实测，但 7 条 `eth_call` 的原始返回未存样本目录（POC-1 A 有 `09_payoutDenominator.json`，POC-2 无对应文件）。建议后续把 view call 返回一并落盘，使「分母=1」可脱离脚本回放。

### P3-2（可追踪性）stage1「0 命中」无原始空结果

`_scan_10block` 仅在命中时 `save_json_to`（`:1689` 附近），空窗口不留痕。因此「S-200 未命中」目前只有 `poc2_summary.json` 的自述计数，无空返回样本可回放。属同类缺口，与 P3-1 合并处理即可。

### P3-3（样本集整洁度）

- `06_group_map.json` 与 `group_map.json` **字节完全相同**（`diff` 无输出）——同一内容双份落盘，建议保留其一。
- `11_gamma_map.json` 保留在样本集中但 7 条 `gamma` 字段全 `null`，文件名的「gamma」易被误读为「已有 Gamma 结果」。建议改名为 `11_gamma_notrun.json` 或在文件内加顶层 `note`。

### P3-4（预算归因）

286 总数已实测，但 222 次（二分 / health / getCode）未分项。POC-3 若要跨确认深度重放，需按类别预估额度，建议下轮在 summary 增加 `requests_by_category`。

### P3-5（字段溯源标注）`group_map.json` 的 `question_id` 是**构造值**，非观测值
`scripts/poc1_uma_events.py:_poc2_question_id()` 实现为：

```python
def _poc2_question_id(index: int) -> str:
    return "0x" + format(int(POC2_NEG_RISK_MARKET_ID, 16) + index, "064x")
```

即 `negRiskMarketID + index` 的**推断**，脚本从未把它与链上 `topics[3]` 做比对。因此：

- 该字段名为 `question_id`，读起来像「从 Gamma/链上观测而来的值」，实为**期望值**；
- **本复审 §3.2 的 7/7 对应关系，是复审方手工把构造值逐条对撞原始 log `topics[3]` 得出的**，不是脚本自动校验的产物；
- 结论仍然成立（构造值 = 观测值，7/7 全中），但**不代表脚本具备该校验能力**。

建议：字段更名为 `question_id_expected`，并新增 `question_id_observed`（取自 `topics[3]`），加一条 `question_id_match` 布尔。这样组完备性校验从「复审方手工」升为「脚本自证」，POC-3 与生产链路可直接复用。报告 §5 未声称做过该校验，故**不构成虚假陈述**，仅属标注不精确。

### P3-6（复审方自身错误，已确认）指令样本表的 `negRisk=false` 是错的

POC-2-R1 实测 Gamma 返回 `negRisk = true`，与我指令样本表标注的 `false` 冲突。**经查，指令表为错，实施方为对。**判定依据（不依赖任何口述）：

1. `12_gamma_script_raw.json` 单条市场完整字段中，`negRisk = true` 与 `negRiskMarketID = 0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3000` **同时存在**；
2. 该 `negRiskMarketID` 与 index 0 的 `questionID` **逐字节相同**，index 1~6 为末位 +1；
3. 本 POC-2 的整套方法（`questionID = negRiskMarketID + i`、组完备性校验、7 子市场互斥）**只在 negRisk 组成立时才有意义**。若 `negRisk` 真为 `false`，则 `negRiskMarketID` 不应存在，组结构假设自相矛盾。

**错误来源**：POC-1 的 A / B 样本均为单二元市场，Gamma 返回 `negRisk = false`；我在编写 POC-2 指令样本表时沿用了该值，未按「7 区间互斥组」这一结构事实重新核对。属跨样本的值传播错误，非数据源问题。

**实施方处置正确**：按实际返回值记 `true` 并在报告 §6.2 显式标注差异、留待复审裁定，**未用样本表回填、未按指令值改写**。这正是三方纪律要求的「冲突即暴露，不即静默对齐」。此项不构成实施方缺陷，仅将指令表更正为 `negRisk = true`。

### P3-7（API 行为，须进生产校验规范）`condition_ids` 多值查询**静默返回空数组**

`/markets?closed=true&condition_ids=<7 个逗号连接>` 返回 **HTTP 200 + `[]`**（`12_gamma_script_raw.json` 中 `multi = {"status":200,"body":[]}`），不是错误码。这意味着：

- 若按 HTTP 状态判断成功，会把「多值不被支持」误读为「这些市场不存在 / 未结算」；
- 必须**逐条单查**（POC-1 A/B 一直是单值，故此前未暴露）；
- 生产链路须以 **`count == 预期条数`** 作为成功判据，**禁止以 HTTP 200 判断**。

同批另记录一处字段格式差异：`closedTime` 返回 `"2025-08-19 17:58:27+00"`（空格分隔），而 `umaEndDate` 返回 `"2025-08-19T17:58:27Z"`（ISO T）。二者同一时刻，但解析器不可假定同一格式。另 `endDate = 2025-08-19T12:00:00Z` 与结算时刻相差 5h58m——再次印证「`endDate` 不得作结算锚点」。

---

## 6. 附带纠正：我方方法学常数错误（自查）

我此前在 POC-1 B 复审记录中写「实测 **≈1.87 s/块**（130,202 块 ↔ 3.29 天）」。本次用两批样本原始 `blockTimestamp` 重算，该值**不成立**：

| 样本 | 块差 | 秒差 | s/block |
|---|---|---|---|
| POC-1 B（prep 66830131 → res 66960333） | 130,202 | 284,373 | **2.184** |
| POC-2（res_0 75406861 → res_6 75430603） | 23,742 | 50,504 | **2.127** |
| POC-2 分段（4 段，排除边界） | — | — | 2.074 ~ 2.138 |

- 正确口径：Polygon PoS 实测约 **2.1~2.2 s/块（均值 2.13）**，非 1.87。
- 「3.29 天」是对的（284,373 s = 3.291 d），错的是由它反解出的 1.87——两者在算术上不可能同时成立。
- **结论不受影响，反而被加强**：按 2 s/块估算，在 200k 块窗口上仍会偏出约 12,000 块（6%），足以错过 `closedTime` 对应块。因此「**禁用常数估算、必须时间戳二分**」这条方法学结论保持有效，仅常数需改为 2.13。

---

## 7. 收口意见

1. **POC-2 A 方案（温度阈值区间类）判定：跑通。** 7 子市场 Resolution 定量命中、组级 4 不变量独立成立、`questionID` 后缀完备性经复审方手工对撞成立（脚本暂无自检，见 P3-5）、分母为实测。
2. **可申请定稿**：温度阈值区间类组映射口径可写入方法学，但须同时写入 P2-1 的语义边界句，否则不予定稿。
3. **Gamma 脚本侧已闭环（`6c5644d`）**：`PASS`，count=7，`questionID` 三值 7/7，payouts 7/7 MATCH，新增链上请求 0。原 `ERROR` 由**本机 DNS 被劫持**导致——`gamma-api.polymarket.com` 被解析至 `103.200.31.172` / `face:b00c…`，连 `1.1.1.1` / `8.8.8.8` / `9.9.9.9` 亦返回同一伪造地址，改用本机代理后恢复。**这不是 PoC 瑕疵，是部署前置条件**，见第 6 条。
4. **第二批样本（跨日稳定性）不建议现在开**：当前缺口是「同一 event 内的组完备性」已验证，但**跨 event / 跨时区 / 跨区间粒度（如 1°F 步长而非 2°F）**尚未覆盖。建议第二批取 **London 或 NYC 前一日**，并刻意选一个 1°F 步长的 event，用于检验区间连续性算法在细粒度下是否仍成立。此事待 Human 下令，不自动推进。
5. **POC-3 额度结论已修正**：原判「受 `eth_getLogs ≤ 10 块` 限制须升 PAYG」不成立——链上事件不含语义标签，**链上不可能充当市场索引**，索引只能在 Gamma；链上仅做定点校验，请求量为 `O(市场数)` 而非 `O(区块数)`。POC-3 已按此口径重design，并选定 `https://polygon.drpc.org` 为副端点（实测 `eth_getLogs ≥ 100 块`），无需升档。
6. **新增部署硬约束（须进上线 checklist）**：生产运行环境必须满足「可直连或经固定代理访问 `gamma-api.polymarket.com`」。国内网络下该域名的 DNS 解析会被投毒至 `103.200.31.172`（伪造地址），公共 DNS 全部返回同一伪造值，因此**换 DNS 无效**；须使用海外节点或固定代理出口，并**对代理可用性单独告警**——否则链路会静默降级为「Gamma ERROR」，而系统看似正常运行。

**红线复核**：本复审不产生 `VERIFIED` / `CLOSED`；`LIVE = NO-GO` 不变；赢家权威来源仍为 CLOB `winner` / v2 `final_price`，链上 payouts 仅为一致性佐证。

---

## 8. 定稿复核（`82b367e`）— 具备定稿条件

### 8.1 整改项逐条核验

| 任务 | 要求 | 实测 | 判定 |
|---|---|---|---|
| A 语义边界句 | §5 + §10 各一处，措辞一致 | :300（引用块）/ :384（列表项），两句逐字一致；§5 后附理由段；§1 :14 增「定稿状态：**可定稿**」 | ✅ |
| B 字段溯源 | `question_id` → `question_id_expected` + 新增 `observed` / `match` | `group_map.json` 7 条：`question_id_expected` = `…ef3000`~`…ef3006`；`question_id_observed` 同值；`question_id_match` **7/7 true**；旧 `question_id` 字段已移除 | ✅ |
| C 去重与命名 | 删重复、改名、加 `note` | `06_group_map.json` 已删（与 `group_map.json` 字节相同，本复审在 `020a107` 时已 `diff` 验证）；`11_gamma_map.json` → `11_gamma_notrun.json`，顶层 `note` 存在且 `rows` 7 条保留；报告 §9 已注明 | ✅ |
| D 分母落盘 | 7 次 `eth_call`，落盘可回放 | `09_payoutDenominator.json`：`selector 0xdd34de67`（`payoutDenominator(bytes32)` 真值）、`requests 7`、7 条 `raw` 均为 32 字节 `…0001`、`denominator` 全 `1`、`error` 全 `null` | ✅ |
| E 请求口径 | 说明 286 的构成 | §1 :23 已写明 `64 + 222`，并注明 222 属定位/健康检查、非扫描、未留逐条台账 | ✅（如实，未虚饰） |

### 8.2 未回归校验

- `group_map.json` 原有 18 个字段**全部保留**（`payout_numerators` / `payout_denominator` / `is_winner` / `no_wins` / `closed` / `c_block` / `resolution_block` / `resolution_tx` / `resolution_log_index` / `resolution_requests` / `resolution_hit_window` / `prep_block` / `gamma_prices` 等），未因改名丢字段。
- `is_winner` 唯一性未变：仅 index `3` 为 true；`payout_denominator` 全为 1。
- `10_gamma_group.json` 的 `status` 仍为 `ERROR`（历史证据未被"修正"掉）——这一点很关键：**失败证据被完整保留**，没有为了让报告好看而覆盖。
- `docs/samples/poc1/**`、`docs/samples/e1/**`、`scripts/poc1_uma_events.py` 零变动；`.env` 未提交。
- 本次链上请求：7（仅 `eth_call payoutDenominator`），未发起任何 `eth_getLogs`，未重跑 `run_poc2`。

### 8.3 定稿条件核对

| 条件 | 状态 |
|---|---|
| 组级 4 条不变量成立（完备/唯一/互斥完备/一致） | ✅ 本复审 §2 独立复算 |
| Resolution 锚点可复现（`closedTime` 秒级重合 7/7） | ✅ §3.1 |
| Gamma 脚本侧交叉验证 | ✅ `6c5644d`，7/7 MATCH |
| 语义边界已声明（不越界为温度源口径验证） | ✅ `82b367e` |
| 分母、身份字段均可脱离脚本回放 | ✅ `09_*` / `group_map` 三值 |
| 失败证据完整保留 | ✅ `10_gamma_group.json` = ERROR |
| 红线（T12-08 / `LIVE=NO-GO` / 无 VERIFIED-CLOSED） | ✅ |

**复审方结论：POC-2「温度阈值区间类组映射」具备定稿条件，建议 Human 签发定稿。**

> 定稿范围仅限：**同一 negRisk event 内、以阈值区间划分的互斥子市场组，其 index→payout 映射与 Gamma 区间标签的一致性验证方法**。不涵盖：温度源口径、跨 event 稳定性、1°F 细粒度区间、`settlement_id` 稳定性（后者属 POC-3）。

### 8.4 遗留（不阻断定稿，建议随 POC-3 一并处理）

- **P3-2 仍未闭合**：`05_prep_stage1`（S-200 窗口，20 请求）的 0 命中只有 `poc2_summary.json` 的计数级证据，无原始空结果可回放。若要补，需重发该窗口请求并落盘空数组（约 20 次请求）。**建议不单独补**，而是在 POC-3 的 `requests_by_category` 台账建立后，把「如何为负结果留证」固化为流程，避免每轮都欠一笔。

---
