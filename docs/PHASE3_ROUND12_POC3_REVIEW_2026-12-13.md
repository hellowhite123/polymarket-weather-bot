# POC-3 独立复审 — settlement 身份稳定性

- **复审方**：WorkBuddy（独立审计，非实施方）
- **日期**：2026-12-13
- **被审对象**：`2f2ee73`（E2 + E3 主体）、`9b59e20`（P3-2 裸 body 补证）
- **交付报告**：`docs/PHASE3_ROUND12_POC3_SETTLEMENT_IDENTITY_2026-12-13.md`
- **结论**：**APPROVE** — E2 / E3 / 任务 F 全部经独立复算成立；附 2 项 P2（流程与交付粒度）+ 3 项 P3
- **总闸**：`LIVE = NO-GO` 不变；不判 `VERIFIED` / `CLOSED`

> 复审纪律：不采信汇总（「全项 PASS」）。以下所有哈希均由复审方**用仓库内 keccak 实现独立重算**。重算前先自检该实现：`keccak256("")` = `c5d24601…5d85a470` ✅、`keccak256("abc")` = `4e03657a…12d6c45` ✅（两条标准向量均通过），确认哈希器本身可信后，才用它验算对方结果。

---

## 1. 提交完整性

| 项 | 实测 | 判定 |
|---|---|---|
| `2f2ee73` 变更面 | 9 文件 / +2309（报告 + 7 JSON + 新脚本） | ✅ |
| `9b59e20` 变更面 | 4 文件 / +123（报告 8 行、`07_*` 两份裸 body、summary） | ✅ |
| `docs/samples/poc1|poc2|e1/**`、`scripts/poc1_uma_events.py` | 两个 commit 均 0 变动 | ✅ |
| `.env` / Alchemy key | 未提交；`grep -icE 'alchemy.com/v2/[A-Za-z0-9_-]{20,}'` = 0 | ✅ |
| 新建脚本 | `scripts/poc3_settlement_identity.py`（555 行），未改 `poc1_uma_events.py` | ✅ |

---

## 2. E2 跨确认深度 — 独立复算

### 2.1 指纹复算

用仓库 keccak 对 `03_depth_M.json` 中 t0 观测的原始 log 按 `json.dumps(sort_keys=True, separators=(",",":"))` 复算：

```
复算 0x5bf8c0bdddd72f2b…  ==  记录 0x5bf8c0bdddd72f2b…   → 一致
```

5 个观测点主端点指纹**全等**（`0x5bf8c0bd…43ca4a`）；副端点 5/5 同窗返回同一条日志、指纹与主端点逐字相同。**不是字符串声称，是复算命中。**

### 2.2 分母

| Δ target | actual Δ | depth | 主 denom | 副 denom |
|---|---|---|---|---|
| 0 (t0) | 0 | 342 | 1 | 1 |
| 1 | 1 | 343 | 1 | 1 |
| 5 | 9 | 351 | 1 | 1 |
| 32 | 44 | 386 | 1 | 1 |
| 128 | 168 | 510 | 1 | 1 |

10 次 `payoutDenominator` 全为 1，两端点一致。

### 2.3 M 的身份

`topics[0]` = `0xb44d84d3…`（`ConditionResolution`）、`topics[1]` = `0x32018ac6…`（与 summary 的 `M.conditionId` 一致）、`blockNumber` = `98963535`、`logIndex` = `128`、`tx` = `0x48ac51a3…` —— 与回执逐项吻合，且 `conditionId` ∉ {A, B, C0~C6}。

### 2.4 边界声明

报告 §4 :47 **逐字落地**了我要求的边界段（含「不构成 reorg 免疫性证明」「不构成深度 k 即安全的阈值结论」）。未改写、未省略。起始深度 330/342 大于 `head-300`，报告 §2 :28 如实标注「强度弱于 300 内命中」，**没有把弱验证写成强验证**。

---

## 3. E3 `settlement_id` — 独立复算

### 3.1 正向（23 次观测）

用 preimage 逐条重算 `keccak256(preimage)`：

- **23 条观测，重算与记录不符 = 0 条**；
- 按 `conditionId` 分组 = **10 组**，组内 `settlement_id` 全等；
- 跨组 `settlement_id` **两两互不相同**（10/10 唯一）；
- 组内观测次数：9 组各 2 次（E1 主+副）、1 组 5 次（E2 的 M）→ `9×2 + 5 = 23`，**与申报口径完全对账**。

### 3.2 preimage 格式抽检

```
polygon-mainnet|0x4d97dcd9…6045|0x0b34b752…7264|1843|0xe6508d86…1b2|2|0,1
```

与指令定义的 `platform|ctf|tx|logIndex|conditionId|slot|payouts` 一致，地址与 tx 均已小写化。**不含 blockNumber / blockHash**，符合设计。

### 3.3 负向（5 个单点扰动）

| 扰动 | 重算==记录 | 与 base 差异字段 | 是否等于 base |
|---|---|---|---|
| `payout_numerators [0,1]→[1,0]` | ✅ | 仅 `payout_numerators` | 否 |
| `log_index +1` | ✅ | 仅 `log_index` | 否 |
| `condition_id` 末位 `b2→b3` | ✅ | 仅 `condition_id_lower` | 否 |
| `tx_hash` 末位改一位 | ✅ | 仅 `tx_hash_lower` | 否 |
| `outcome_slot_count 2→3` | ✅ | 仅 `outcome_slot_count` | 否 |

**每个扰动恰好只改动一个分量**（这一点是我额外核的：若"扰动"其实改了多字段，负向测试就失去了单因子意义），6 个 id 两两互不相同。

### 3.4 二次结算检测器

A / B / C0~C6 共 9 个 `conditionId`，窗口内 `ConditionResolution` 条数**全为 1**，全部 `single_resolution`；报告 §6 :90 明示「预期命中率为 0，检测器价值在于把异常变成显式告警」。口径正确、未夸大战果。

---

## 4. 任务 F — 三项全闭合（其中一项超预期）

1. **请求分项** ✅：`84 = eth_blockNumber 30（发现1+t0 1+轮询28）+ getLogs 44（发现34+E2 5×2）+ eth_call 10（5×2）+ getBlockByNumber 0 + retry 0`；按端点 `primary 74 / secondary 10`。逐项相加 = 84，**无残差**。POC-2 P3-4 与 E1 P3-1 闭合。
2. **`blockTimestamp` 原生性** ✅ **超预期闭合**：不满足于「查了代码没有拼接」，而是补落了 drpc 的**裸 HTTP body**（`07_blocktimestamp_raw_drpc.txt`）。复审方直接解析该文件：
   - `result[0]` 键集含 `blockTimestamp`；
   - 值 `0x69685284` = `2026-01-15T02:35:48Z`，**与样本 A 的 `closedTime` 完全一致**。
   
   这是本会话迄今质量最高的一条证据：不是声明，是可被第三方独立解析的原始字节。E1 P3-2 由此从「断言级」升为「实证级」。
3. **host 记录** ✅：逐请求台账含 host，一条 84 行，闭合 E1 P3-3。

---

## 5. 复审发现

### P2-1（流程，第二次）未申报提交再次出现

本次涉及两枚未在回执中申报的提交：

| commit | 内容 | 是否申报 |
|---|---|---|
| `ea2485a` | E1 P3 澄清 | ❌（已补审，见 E1 复审 §6） |
| `9b59e20` | POC-3 P3-2 裸 body 补证 | ❌ |

同一问题在同一日内出现两次，说明不是偶发疏忽，而是**交付回执的生成方式**未覆盖「本轮全部 commit」。建议：回执固定附 `git log --oneline <首个未审 commit>..HEAD` 的输出，由复审方直接按该区间核对，避免依赖实施方记忆。

### P2-2（交付粒度）`2f2ee73` 单独不可审：报告引用了尚未提交的证据

`2f2ee73` 的报告 §1 已把请求总数写成 `86`（含 P3-2 的 `+2`），§9 已引用 `07_blocktimestamp_raw_http.json` 与 `07_blocktimestamp_raw_drpc.txt`——但这两份文件**在 `2f2ee73` 的树里不存在**，是下一个 commit `9b59e20` 才加入的。

后果：

- 若只 checkout `2f2ee73`，报告存在**悬空引用**，且「86」这个数字无法核到请求；
- 意味着该 commit 作为一个**独立可审单元**是失败的（虽然最终状态被 `9b59e20` 修复）。

这不属于造假（证据确实后来补上了），但违反「报告与其证据应落在同一 commit」。建议：一个交付单元 = 一个 commit，报告里出现的每个文件路径必须在该 commit 的树内存在。可用一条 pre-commit 检查：解析报告中的 `docs/samples/...` 路径，逐一 `git cat-file -e`。

### P3-1（观测精度）E2 的 `actual Δ` 过冲偏大，与「10 s 轮询」描述不符

实际 `Δ` 为 `0 / 1 / 9 / 44 / 168`，相对目标 `0 / 1 / 5 / 32 / 128`，过冲 `+0/+0/+4/+12/+40`。按实测 ≈2.1 s/块、10 s 轮询一次应只跨 4~5 块。

- `+40` 意味着约 **85 秒**才做了一次判定，更像是「长 `sleep` 后单次确认」而非持续轮询。
- **不影响结论**（观测点实际深度更大，覆盖反而更宽），但报告的因果描述与实现不完全一致。
- 建议：下次把每次轮询的 `head` 序列落盘（`03_depth_M.progress.json` 已有 `observations`，可再加 `head_polls: []`），用序列自证「轮询」而非「睡眠」。

### P3-2（检测器证据）`06_multi_resolution.json` 的 `logs` 为空数组

9 条记录 `count = 1` 但 `logs: []`，即「确有一条」这个事实**没有留下那条日志本身**。虽可从 E1 的 `02_raw_responses_*.json` 回读，但检测器若要独立复用（生产里它将是告警组件），应把命中的日志一并存下，否则断链。

### P3-3（可读性）`05_negative_tests.json` 的 `variants` 缺 `case` 标签

`case` 字段为 `None`，5 个扰动只能靠数组顺序对应报告 §5 的表格。若将来有人只看 JSON，无法确定哪条对应哪个扰动。建议每条加 `label`（如 `payout_flip` / `logindex_plus1`）。

---

## 6. `settlement_id` 规范 — 一处必须写清的范围界定

规范本身成立（正向/负向均实证）。但面向生产还有一处**语义边界未写明**：

> `settlement_id` 是 **per-log 身份**（一条 `ConditionResolution` 日志对应一个 id），**不是 per-condition 结算身份**。

后果：若同一 `conditionId` 真的出现二次结算（本轮的检测器就是为捕获它而建），会产生**两个不同的 `settlement_id`**。下游若以 `settlement_id` 作为「该市场结算」的幂等键，就会把它当成两次独立结算；若以 `conditionId` 为键，则会把改判覆盖掉而丢失告警。

**建议在规范中加一段**：

> `settlement_id` 标识「一次结算动作」，不是「一个市场的结算结果」。以 `settlement_id` 去重可捕获改判（数量由 1 变 2 → 触发 `MULTI_RESOLUTION_DETECTED`）；以 `conditionId` 去重则必须同时维护 `resolution_count` 并在其变化时告警，否则改判会被静默覆盖。

这一段不补，生产链路在选择幂等键时会踩坑，且踩坑形态是「静默」的——最难查。

> 本节「以 `conditionId` 为键会静默覆盖」一句表述过强，已由 **§6.1** 修正；签发以 §6.1 为准。

### 6.1 与 DEC-0012 的分层裁定（签发前置，2026-12-13）

签发前发现一处**同名冲突**，必须先裁定，否则会签出一份与既有已批准决策打架的规范。

`DECISIONS.md` DEC-0012（v4.1，APPROVED 2026-12-02）已占用 `settlement_id` 这个名字，其定义是：

> `settlement_id = "stl-" + sha256("PMSET1" ‖ u32be(len) ‖ condition_id ‖ u32be(len) ‖ winning_asset_id)[..32]`
> 域 = `(account_id, condition_id)`；唯一索引 `uq_settlements_account_condition(account_id, condition_id)`；同键不同 winner → **Conflict + Halt**。

POC-3 的 `settlement_id` 是 `keccak256(platform|ctf|tx|log_index|condition_id|outcome_slot_count|payouts_csv)`，域 = **单条 `ConditionResolution` 日志**。

两者同名、同为定长十六进制串，却是**不同层的东西**。若按现名落地，实施方在两处看到 `settlement_id` 必然有一处用错，而用错的形态是静默的。

**裁定**：

| 层 | 表 | 键 | 标识名 | 归属 |
|---|---|---|---|---|
| 账本层 | `settlements` | `(account_id, condition_id)` | `settlement_id = "stl-…"` | DEC-0012，**不动** |
| 状态层 | `condition_resolutions` | `(chain_id, protocol, condition_id)` | 主键；另加 `settled_by_event_id` 指向当前生效证据 | DEC-0012 v4 修正 6，**不动** |
| 证据层 | `condition_resolution_events`（追加式，只插不改） | **`chain_settlement_event_id`** | `keccak256(…)` = 本规范 | **本规范** |

由此四条：

1. **改名**：本规范的标识在落地时一律称 `chain_settlement_event_id`（短名 `cse_id`）；`settlement_id` 一词此后**仅指 DEC-0012 的账本标识**。算法、字段序、规范化规则一字不改，只改叫法。
2. **修正第 6 节表述**：DEC-0012 已用「唯一索引 + Conflict + Halt」**阻断**覆盖，不是静默覆盖。真正的缺口在**证据层**——状态表被 Halt 时，第二次 resolution 若没有 per-log 键就无处落档，改判只剩一条人工处置记录，事后无法审计。故 per-log 键是**给证据表的**，不替代状态表主键。
3. **样本不改**（2026-12-13 本条修正，系审计方指令冲突的自我更正）：`04_settlement_id.json` 已随 `9fd7023` 入档，属**不可变取证产物**；原句不成立一事由侧车 `04b_settlement_id_scope_note.json` 承担，原文件一字不改。
   > 本条原文为「**样本需改**：`04_settlement_id.json` 的 `scope.idempotency_warning` 须按上条改写」。它与同日下发的指令「该文件不得改动任何字段」**自相矛盾**，实施方据此先改（`d84b713`）后恢复（`f15e3cb`）。冲突源于审计方，以本修正为准。
   > 由此定硬规则：`docs/samples/**` 入档后**只读**，含追加字段在内一律不改；一切更正值走 `XXb_*.json` 侧车。
4. **改判完整链路**：证据表追加第 2 条 `cse_id` → 状态表同键比对 winner 不一致 → Conflict + Halt + 留证 → 人工冲正 → 账本层不产生第二笔。三层各司其职，**不存在「per-log 与 per-condition 二选一」**。

---

## 7. 收口意见

1. **POC-3 判定：PASS。** E2 内容不变性（0→168 块真实推进，5/5 指纹一致且经复算）、E3 身份稳定性（23 次观测 / 10 组全等，5 个单因子扰动全敏感）、检测器可用。
2. **`settlement_id` 规范具备定稿条件**（范围：Polygon mainnet、CTF `ConditionResolution` 事件的结算动作身份），但须先补第 6 节的范围界定段，否则不建议签发。
3. **E1 P3-2 由 `9b59e20` 实证闭合**，E1 与 POC-3 的相关 P3 仅剩 P3-1/P3-2/P3-3 三项形式问题，均不阻断。
4. **流程两项（P2-1 / P2-2）建议本周内整改**：回执附 `git log` 区间、报告路径可被 `git cat-file -e` 全量校验。这两项不影响任何技术结论，但直接影响「一个 commit 是否可独立审」——这是审计可复现性的底线。
5. **下一步建议**：POC 线可暂告段落（POC-1 / 2 / 3 + E1 全部闭环）。转入实盘前真正的缺口是那批非 POC 项：B5 L2 凭据、D2 WS 挂机、T-13 PG 生产 TLS、RISK-002/003 授权，以及本次新立的**部署网络前提**（Gamma 出口 + 代理可用性告警）。

**红线复核**：本复审不产生 `VERIFIED` / `CLOSED`；`LIVE = NO-GO` 不变；`T12-08` 赢家权威仍为 CLOB `winner` / v2 `final_price`，链上 payouts 与 `settlement_id` 仅为身份与一致性佐证。

---

## 8. 最终签发复核（`9fd7023`）—— 含一次已推送历史改写事件

### 8.1 事实：仓库历史被改写，且已 force-push 到远端

`git reflog` 显示完整轨迹：

```
HEAD@{5} 2f2ee73  commit  E2/E3
HEAD@{4} 9b59e20  commit  P3-2 裸 body
HEAD@{3} 82b367e  reset: moving to 82b367e        ← 回滚掉上两个
HEAD@{2} a71107f  commit  E2/E3（含复审整改）
HEAD@{1} 24ac138  commit (amend)                  ← 修正上一条
HEAD@{0} 9fd7023  commit  范围界定补丁
```

远端核验（`git merge-base --is-ancestor`）：

| 提交 | 是否仍是 `origin/feature/trading-database` 的祖先 |
|---|---|
| `2f2ee73` | **否** |
| `9b59e20` | **否** |
| `24ac138` | 是 |

即：**两枚已推送、且已被本复审 APPROVE 的提交，已从发布历史中消失**。本地仅存 dangling object，GC 后不可恢复。

### 8.2 影响

1. 本复审 §1–§7 的结论原针对 `2f2ee73` / `9b59e20`。这两个哈希在远端已不可达——**任何第三方 clone 后都无法验证「当初批的是哪份内容」**。
2. 这破坏了审计最基本的对应关系：**哈希 ↔ 内容**。前两次问题（`ea2485a` / `9b59e20` 漏报）是「覆盖不全」，本次是「对象被替换」，严重性不同。
3. 若有人已基于旧哈希建分支、写记录、做外部引用，全部失效。

### 8.3 为何仍可沿用原结论：复审方独立验证了内容等价

本复审**未采信 commit message 中的「含复审整改」字样**，而是对 `9b59e20` 与 `24ac138` 做逐项内容比对：

| 项 | 结果 |
|---|---|
| `03_depth_M.json` 5 个 `log_fingerprint` | **完全相同** |
| `03_depth_M.json` 10 次 `payout_denominator` | **完全相同**（全 1） |
| `04_settlement_id.json` 23 条 `settlement_id` 集合 | **完全相同** |
| `05_negative_tests.json` base id / 5 个 variant id | **完全相同** |
| `06_multi_resolution.json` 9 个 `count` | **完全相同**（全 1） |

`24ac138` 相对 `9b59e20` 的 +384/−53 全部为**追加性元数据**，未改动任何测量值：

- `03_depth_M.json` 各观测新增 `head_polls`：`[1, 1, 2, 6, 19]`
- `04_settlement_id.json` 新增 `scope` 块
- `06_multi_resolution.json` 的 `logs` 由 9 个空数组补为 9 条实日志
- `05_negative_tests.json` 新增 `only_one_component_changed: true`

> **附带收益**：`head_polls = [1,1,2,6,19]` 恰好闭合了本复审 P3-1——`Δ=128` 时轮询了 19 次（≈190 s），说明确实是**轮询**而非一次长 `sleep` 后的单次确认；过冲 `+40` 由此可解释（19 次 × 10 s ≈ 89 块的名义推进，实测 40 块，符合 10 s 间隔的粒度误差）。**P3-1 由此闭合。**

**结论：技术判定可沿用。但这是复审方自己比对得出的，不是实施方声明带来的。**

### 8.4 最终补丁（`9fd7023`）核验

| 任务 | 要求 | 实测 | 判定 |
|---|---|---|---|
| A §5.3 | 适用范围：per-log 身份，非 per-condition | :77，四条要点齐全，含「设计期断言，非实测结论」 | ✅ |
| A §5.4 | 幂等键二选一 + 三项持久化 + 两条告警条件 | :84，表格 + 4 条规定，逐字落地 | ✅ |
| A §5.5 | 覆盖边界（链/合约/签名/不覆盖/未证） | :103，五项齐全 | ✅ |
| B 状态行 | `DRAFT` + 待签发 + 不构成赢家依据 | :111 两行齐全 | ✅ |
| C1 多结算留证 | `logs` 回填，**不重查** | 9/9 条，`backfill.source` 记明取自 E1 raw、`mode: read-only, no re-query` | ✅ |
| C2 扰动标签 | 5 个 label | `payout_flip` / `logindex_plus1` / `conditionid_lastchar` / `txhash_lastchar` / `slotcount_plus1` | ✅ |
| 零请求 | 0 链上请求 | 脚本仅 +3 行（label 赋值），无 RPC 调用路径变更 | ✅ |
| 零变动 | poc1/poc2/e1 + `poc1_uma_events.py` | `git show --name-only` 0 命中 | ✅ |

### 8.5 对已推送已复审提交的规则（须写入协作纪律）

1. **禁止**对「已推送且已被复审」的提交做 `rebase` / `squash` / `amend` / `reset`。
2. 需要整合时，一律用**叠加提交**——哪怕 commit 标题不整洁，也必须保留可追溯的祖先链。
3. 若因误操作必须改写，交付回执**必须**给出：旧哈希 → 新哈希映射、逐文件差异清单、测量值等价性证明；由复审方独立验证后方可沿用原结论。
4. 本次作为**例外**记录在案：等价性已由复审方验证，结论沿用；但同类事件不得再默认沿用。

### 8.6 签发建议

**`settlement_id` 规范 v1 具备签发条件（`DRAFT` → `APPROVED`）。**签发时建议连以下限定一并写入：

1. **链**：仅 Polygon mainnet；
2. **事件**：仅 CTF `ConditionResolution(bytes32,address,bytes32,uint256,uint256[])`；
3. **身份层级**：per-log 结算动作身份，不是 per-condition 结算结果身份；
4. **不裁定赢家**：赢家权威仍为 CLOB `winner` / v2 `final_price`（T12-08），本规范不构成任何赢家判定依据；
5. **命名**：落地名为 `chain_settlement_event_id`（`cse_id`），`settlement_id` 专指 DEC-0012 账本标识（见 §6.1，**签发前置**）。

**红线复核**：本复核不产生 `VERIFIED` / `CLOSED`；`LIVE = NO-GO` 不变。
