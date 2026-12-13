# E1 独立复审 — 双端点可复现性

- **复审方**：WorkBuddy（独立审计，非实施方）
- **日期**：2026-12-13
- **被审对象**：commit `511349d`（`poc(e1): 双端点可复现性（12/12 PASS，114 请求）`）
- **交付报告**：`docs/PHASE3_ROUND12_E1_ENDPOINT_PROBE_2026-12-13.md`
- **结论**：**APPROVE** — 12/12 内容一致经复审方独立重算成立；附 3 项 P3（均不阻断）
- **总闸**：`LIVE = NO-GO` 不变；不判 `VERIFIED` / `CLOSED`

> 复审纪律：不采信「12/12 PASS」汇总。以下一致性由复审方用 **canonical JSON + SHA-256** 独立重算，不依赖实施方 keccak 实现，也不采信其自报指纹。

---

## 1. 提交完整性

| 项 | 实测 | 判定 |
|---|---|---|
| HEAD | `511349d` | ✅ |
| 变更面 | 5 文件 / +7573（报告 + `docs/samples/e1/` 4 JSON） | ✅ |
| `docs/samples/poc1/**`、`poc2/**`、`scripts/poc1_uma_events.py` | 0 变动 | ✅ |
| `.env` / 凭据 | 未提交；drpc 与 Alchemy 均无 key 泄漏（`00_endpoint_probe.json` 只记 `POLYGON_RPC_URL` 变量名，不落值） | ✅ |
| `00_endpoint_probe.json` 溯源标注 | `source = "Human-side probe; NOT script-probed"`，`proven_archive_point = 75000000`，`probe_note` 明示 `span=1000` 的 400 属结果条数上限而非归档证明 | ✅ 未伪造成脚本探针 |

---

## 2. 一致性 —— 复审方独立重算

方法：取两端点 JSON 中每个样本全部 `logs_requests[].body[]`，逐条 `json.dumps(sort_keys=True, separators=(",",":"))` 后 SHA-256，比对两端点集合。

| 样本 | 主条数 | 副条数 | 内容一致 |
|---|---|---|---|
| A / B / C0~C6（9） | 各 1 | 各 1 | ✅ 9/9 |
| A-Prep / B-Prep | 各 1 | 各 1 | ✅ |
| C-Prep | 7 | 7 | ✅ |
| **合计** | **18 条** | **18 条** | **12/12 样本一致** |

- 18 条日志的指纹**两两互不相同**（唯一数 18）——排除「把同一条日志复制成多条」造成的假一致；同时说明指纹对内容变化敏感（C3 与 C5 同块不同题，指纹分别为 `0xd321728f…` / `0x932be287…`，正确区分）。
- 两端点每条 `primary.fingerprints == secondary.fingerprints`（脚本层断言）与复审方 SHA-256 结论一致。
- `field_compare` 覆盖 8 项：`topics` / `data` / `blockNumber` / `transactionHash` / `logIndex` / `blockTimestamp` / `removed` / `checks` —— 已包含 `data`（payouts），即我在指令中要求加固的「不能只比 tx/block/logIndex」已落实。

**判定成立：E1 Resolution 层 9/9、Preparation 层 3/3 全部 PASS。**

---

## 3. 归档深度风险的实际结果（比我预判的好）

我事前分层认为 `A-Prep = 66,150,845`（低于已证归档点 `75,000,000` 约 884 万块 ≈ 218 天）风险最高，`B` / `B-Prep` 次之。**实测全部返回 1/1 条一致日志，未触发 5.2 的任何 `unverified` 分支。**

这说明 drpc 的归档深度优于「已证点」——已证点只是**下界**，不是边界。报告 §5 把它标为「事前分层，不代表本轮实际剪枝」，措辞准确，未把「实测可查」倒推成「该端点保证可查」。这点处理正确。

**报告 §5 同时修正了我此前「A、B 都早于 75,000,000」的错误表述**：A = 81,622,288 在基准之后，只有 B 与两个 Prep 在之前。修正正确。

---

## 4. 复审发现（3 项 P3，均不阻断）

### P3-1（申报准确性）请求数 114 与产物可核 100 不符

- 报告 §1 申报：主 `57` + 副 `57` = `114`。
- 产物实测：每端点 `logs_requests` **38** 条 + `headers`（`eth_getBlockByNumber`）**12** 条 = **50**，两端点合计 **100**。差额 **14（每端点 7）** 无产物归因。
- 方向上是**多报**（申报数大于实际可核数），**不构成证据虚增**，故不阻断。
- 但「请求数须可归因」是 POC-2 复审 P3-4 的整改项，本轮仍未闭合。建议下一轮把 `requests_by_category`（`getLogs` / `getBlockByNumber` / `retry`）写进 summary，并说明 114 的计算口径。若差额来自重试，请如实标注为 `retry` 类。

### P3-2（"raw" 语义）副端点日志中的 `blockTimestamp` 是否为原生字段

两端点返回的 log 字段集完全相同，均含 `blockTimestamp`。该字段**不是**以太坊标准 `eth_getLogs` 返回项（标准为 address/topics/data/blockNumber/transactionHash/transactionIndex/blockHash/logIndex/removed）。

因此有两种可能：

1. drpc 原生支持 `blockTimestamp` 扩展 → 文件确为 raw，结论不受影响；
2. 脚本对副端点响应做了归一化补齐 → 文件名为 `02_raw_responses_副.json` 但内容已非原生，「逐字节一致」部分来自归一化，须在报告中声明归一化范围。

复审方无法从产物分辨（沙箱外网被封，无法直接对 drpc 复测）。**请实施方确认是 1 还是 2**，并在报告 §7 增加一句说明。若是 2，不必删文件，只需标注「归一化字段清单」。

### P3-3（可回放性）`endpoint` 仅为自述标签

`02_raw_responses_*.json` 顶层 `endpoint` 字段只有 `"primary"` / `"secondary"` 字符串，单次请求未记录实际 URL host。这使得「两端点独立发起」无法仅凭产物回放验证。

现有间接证据支持独立性（可接受）：`01_e1_results.json` 中同一样本两端点 `latency_ms` 不同（如 A：`232.3` vs `200.3`），`00_endpoint_probe.json` 的 `health` 两端点块高与延迟亦不同（`98962939 / 623.7ms` vs `98962940 / 1679.7ms`）。

建议后续在每次请求记录中写入 `host`（不含路径与 key），使独立性可回放，而不依赖脚本自述。

---

## 5. 收口意见

1. **E1 判定：PASS（12/12）**，Resolution 层为主体结论，Preparation 层为附加结论，两者分层成立、互未污染。
2. **该结果可直接供 POC-3 §3 引用，不重跑**——已按指令约定固化。
3. **POC-3 可自 E2 起跑**（E2 发现 → 深度观测 → E3 `settlement_id`），无需等待 E1 整改。
4. 三项 P3 建议在 POC-3 交付时一并处理 P3-1（请求分项）与 P3-2（raw 语义声明），P3-3 可延后到生产链路设计阶段。
5. **副端点不得升格为生产依赖**：drpc 无 SLA、限频与策略可变（同日 `publicnode` 即封禁 `eth_getLogs`）。E1 证明的是「两个独立来源当前给出同一答案」，不是「副端点可长期依赖」。

**红线复核**：本复审不产生 `VERIFIED` / `CLOSED`；`LIVE = NO-GO` 不变；`T12-08` 赢家权威来源未受本轮影响。

---

## 6. 追补复审 `ea2485a` — 并撤回本复审方 P3-1

### 6.1 漏审说明

`ea2485a poc(e1): P3 澄清（请求分类/blockTimestamp 原生/host）` 于 `511349d` 之后、`82b367e` 之前提交并推送，但**未在交付回执中申报**，导致本复审首轮未覆盖该 commit。现已补审，结论如下。

**流程问题（记入，不追责）**：交付回执须列全本轮所有 commit，包括「顺手整改」型小提交。漏报会使复审范围与实际推送状态脱节——本次是复审方自己后续读 git log 才发现，若未发现，E1 的现行证据将长期处于「已批准但实为未审版本」状态。

### 6.2 撤回 P3-1（复审方计数错误）

`ea2485a` 在 `00_endpoint_probe.json` 增加 `requests_by_category`：

```json
"primary":   {"eth_blockNumber":1, "eth_getLogs":38, "eth_getBlockByNumber":18, "total":57}
"secondary": {"eth_blockNumber":1, "eth_getLogs":38, "eth_getBlockByNumber":18, "total":57}
"combined":  {"eth_blockNumber":2, "eth_getLogs":76, "eth_getBlockByNumber":36, "total":114}
```

复审方复核：`headers` 为**字典**（键=块号），`C-Prep` 的 7 条日志跨 7 个不同块 → 该样本有 **7** 个 header 键，其余 11 个样本各 1 个 → 每端点 `11 + 7 = 18` 个 header，加 `1` 次 health 与 `38` 次 `getLogs` = **57**；两端点 **114**。

我在 §4 P3-1 中把 header 数按「每样本 1 个」计（`12`），得出「可核 100、差额 14 无归因」——**该计数是错的**，实际 114 已完全归因，全部为 header 与 health，无重试。

**裁定：P3-1 撤回，实施方申报无误。** 此项属复审方核算错误，非实施方缺陷。

### 6.3 P3-2（`blockTimestamp` 原生性）— 降级为「断言级」，不阻断

`ea2485a` 在报告声明「`blockTimestamp` 是 Alchemy 与 drpc 的 `eth_getLogs` 原生返回字段（已用两端点原始请求复核）」，并在 `00_endpoint_probe.json` 写入 `log_schema_note`。

问题：`02_raw_responses_*.json` **未随本次提交更新**，因此「原生」这一结论**没有留下可回放的独立证据**，目前是实施方的现场断言。复审方无法从产物分辨（沙箱外网被封，不能直接对 drpc 复测）。

**处置：不阻断。** 但建议在 POC-3 的首次 `eth_getLogs` 中，把**一条 drpc 裸响应**（未经任何处理的 HTTP body）原样落盘一次，即可一次性闭环该项；或在报告注明「依据为实施方现场复核，未留独立证据」。

### 6.4 P3-3（host 记录）— 已部分闭合

`00_endpoint_probe.json` 的 `primary.host` / `secondary.host` 已补（`polygon-mainnet.g.alchemy.com` / `polygon.drpc.org`）。为**端点级**记录而非**逐请求**记录，但足以消除「哪两个端点在比」的歧义。**判定：闭合。**

### 6.5 追补结论

`ea2485a` 本身为**纯澄清型提交**（仅报告 +`00_endpoint_probe.json`，未改 `01_*` / `02_*` / 任何日志证据），未污染已复审的数据面。**追补 APPROVE。** E1 现行状态：12/12 PASS 成立，P3-1 撤回、P3-3 闭合、P3-2 降级为断言级待补一条裸响应。
