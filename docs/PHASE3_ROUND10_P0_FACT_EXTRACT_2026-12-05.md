# Phase 3 / Round 10 — 历史 P0 事实摘录表（排期底稿）

> **编号勘误（2026-12-27）**：本文为历史记录；其中指代「Gas 费保护被硬编码 0 绕过」的 `P0-RISK-003` 现编号为 `P0-GAS-001`（历史别名 P0-RISK-003(Gas)）；`P0-RISK-003` 现仅指「盘中平仓 SELL Realized PnL 缺失」。
> **出具方**：OpenCode（实施者侧事实整理，**不是审计结论**）。
> **性质**：只读摘录，**不是**独立验证，**不是**状态裁决。所有状态均照抄台账原文，未升级、未关闭。
> **用途**：供 WorkBuddy 制作「历史 P0 清零排期表」的事实底稿；最终排期、独立审查结论与终审由 WorkBuddy / Human 填写。
> **基线**：分支 `feature/trading-database`；本文件原提交 `83d8829`；T-15 修订时 HEAD `9c727e5`（2026-12-08）。
> **代码基线**：最后一个代码提交 `1250970`；`1250970..9c727e5` 共 9 个提交，`*.rs / *.py / *.sql` 改动数 = **0**。
> **本轮状态**：T-15 文档修订，`FIXED_PENDING_REVIEW`（2026-12-08）；未改变任何 Finding 状态。
> **总闸**：`LIVE = NO-GO`（不变）。

---

## 0. 使用前必读：三个口径问题

### 0.1 三套 P0 编号并存（排期表必须写全限定名）

台账里存在三套编号，且有三个编号被复用。直接写 `P0-02` / `P0-03` / `P0-RISK-003` 会产生歧义：

| 冲突键 | 旧 P0 清单（2 位，2026-08/09） | 重映射新编号（3 位） | Round 08 §二-M（2 位，2026-11） | 冲突后果 |
|---|---|---|---|---|
| `P0-02` | `P0-02` Docker Secret → **VERIFIED** | `P0-831` | `P0-02` Server 接入 FillWal → **IN_PROGRESS** | 可能把未完成项误记为已关闭 |
| `P0-03` | `P0-03` RiskEngine 超仓 → **VERIFIED** | `P0-003` | `P0-03` 生产 `settlement_id` 来源 → **BLOCKED** | 同上 |
| `P0-RISK-003` | Gas 费保护硬编码 `0` → **FIXED（待 VERIFIED）** | — | 盘中平仓 Realized PnL 缺失 → **OPEN** | 两个完全不同的问题 |

> 🔴 **禁止写 `P0-002`**：该编号不存在于台账。旧清单 `P0-02` 的重映射新编号是 `P0-831`，不是 `P0-002`。
> 旧 P0 清单为 2 位（`P0-01~07`）→ 重映射新编号为 3 位（`P0-001`、`P0-831`、`P0-003~007`）。
> Round 08 §二-M 另用 2 位（`P0-01/02/03`），与旧清单同号不同义。

**建议**：排期表统一写成 `P0-02[R10]`、`P0-831[legacy]`、`P0-003[legacy]`、`P0-RISK-003[Gas]`、`P0-RISK-003[Intraday]`。

出处：`BUG_TRACKER.md:14-27`、`:60`、`:153`、`:1068-1097`；`MASTER_TASKS.md:92-98`。

### 0.2 测试基线：419/126 是旧快照

`BUG_TRACKER.md:31` 的 `419 passed / pytest 126 passed` 是 **2026-10-19 的 P0-RISK-004 Phase 1 快照**，不是当前基线。

当前可引用的最近一次**代码**基线（`1250970`）：

```text
cargo test      561 passed / 1 ignored（lib 536 + bin 6 + p0 18 + doctest 1，真实 PG 17.11）
cargo clippy    21 error / 19 duplicate（既有基线，未新增）
cargo fmt       72 hunk（既有基线）
checksum        10/10
pytest          未运行（本机缺 pytest / psycopg2 / testing.postgresql）
```

出处：`MASTER_TASKS.md:1839`、`docs/PHASE3_ROUND10_T12_PROGRESS_2026-12-03.md:49`。

**限制**：`561` 是在 `1250970` 上执行的，**没有在 `f0062ec` 上重跑**。因 `1250970..f0062ec` 无代码改动，结果可合理沿用，但严格口径应写「在 `1250970` 执行，`f0062ec` 未重跑」。若审计要求当前 HEAD 执行，需重跑 `cargo test`。

### 0.3 状态词义（本表不改写）

| 台账写法 | 含义 |
|---|---|
| `OPEN` | 已确认、未修复 |
| `PARTIAL` | 部分实现，剩余部分未闭合 |
| `FIXED_PENDING_REVIEW` / `FIXED` | 实施者报告已改，**未经独立验证** |
| `BLOCKED` | 受外部依赖/环境阻塞 |
| `PROPOSED` / `CANDIDATE` | 已登记、未定级或未施工 |
| `VERIFIED` / `CLOSED` | 仅独立审查者可判；本表**不产生**该状态 |

---

## 1. P0 及 P0 候选主表（尚未完成独立验证或关闭）

> 「可否独立实施」= OpenCode 在不新增外部账户/凭据/样本的前提下能否推进（仍需 Human / 审计授权）。
> 「UMA」= 是否强依赖 UMA 生产结算结果源。
> **统计**：正式 P0 13 项 + P0 候选 4 项 = **17 项**；其中 `OBS-FILL-01/02` 为 `CANDIDATE/TODO`，`OBS-FILL-05/06` 为代码级 `FIXED` 待验证。

| # | Finding | 问题（简） | 台账状态 | 阻塞原因 | 前置依赖 | UMA | 可独立实施 | 验收证据现状 | 独立审查 / 终审 | LIVE | 出处 |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | `P0-RISK-001` | 日亏熔断生产零调用 | **PARTIAL**（M1 进程内接线 IMPLEMENTED） | 生产结算源 + 跨重启持久化未实现 | HA-007（UMA POC-1/2/3）、HA-006 持久化、T12-03/T12-04 | **是** | **否** | M1 单测 + mutation 已有；生产调用链缺失 | GPT/WorkBuddy → Human | 阻断 | `BT:17,234-256` |
| 2 | `P0-RISK-002` | 结算窗口未注册 + 未知即放行 | **OPEN** | 生产装配未注册；`None` 时 fail-open | 权威结算时间源（市场 `endDate`/CLOB metadata **待核实**）、fail-closed 接线 | **否 / 部分**（时间源待核实；若含 `umaEndDate` 争议期则部分依赖 UMA 时间语义） | **是**（需授权） | 无生产注册证据；三场景测试未实施 | GPT/WorkBuddy → Human | 阻断 | `BT:18,260-275`；`MT:100-115` |
| 3 | `P0-RISK-003`<br>[Intraday] | 盘中 SELL Fill 的 Realized PnL 绕过日亏 | **OPEN** | 仅设计；FIFO/均价成本 + 风控接入未定 | 成本核算设计授权（不混入 M1） | **否** | **是**（先设计，需授权） | 无 | GPT/WorkBuddy → Human | 阻断 | `MT:92-98`；`BT:19,603` |
| 4 | `P0-RISK-004` | Poller 预结算旁路绕过 `report_pnl` | **FIXED**（待独立定级） | Phase 1 已移除旁路；最终状态未判 | 独立审查；生产结算源仍缺 | **部分**（生产源） | 审查可推进 / 源不可 | 端到端单测 + mutation 已有 | GPT/WorkBuddy → Human | 阻断至 VERIFIED | `BT:20,279-309` |
| 5 | `P0-EXEC-004` | 实时成交链不生效 | **FIXED**（09-17，待 VERIFIED） | 待独立三重证据 | G6 / 独立审查 | 否 | 审查可推进 | 09-17 修复记录 | GPT/WorkBuddy → Human | 阻断至 VERIFIED | `BT:154` |
| 6 | `P0-EXEC-005` | Maker 成交方向归属错误 | **FIXED**（09-17，待 VERIFIED） | 待独立三重证据 | G6 / 独立审查 | 否 | 审查可推进 | 09-17 修复记录 | GPT/WorkBuddy → Human | 阻断至 VERIFIED | `BT:155` |
| 7 | `P0-RISK-003`<br>[Gas] | Gas 费保护被硬编码 `0` 绕过 | **FIXED**（09-17，待 VERIFIED） | 待独立判级 | G1-003 独立审查 | 否 | 审查可推进 | 09-17 修复记录 | GPT/WorkBuddy → Human | 阻断至 VERIFIED | `BT:153` |
| 8 | `P0-BUYNO-001` | BUY_NO 概率/市价二次取反 + 限价错位 | **OPEN / TODO** | 未施工 | R6-G1 授权 | 否 | **是** | 无 | GPT/WorkBuddy → Human | 阻断 | `BT:14,521` |
| 9 | `P0-GAMMA-001` | Gamma 字段 JSON 字符串解析失败 + 静默 Mock 回退 | **OPEN / TODO** | 未施工 | R6-G2 授权 | 否 | **是** | 无 | GPT/WorkBuddy → Human | 阻断 | `BT:15,523` |
| 10 | `P0-FORECAST-001` | 非降水指标返回物理量而非 [0,1] 概率 | **OPEN / TODO** | 未施工 | R6-G2 授权 | 否 | **是** | 无 | GPT/WorkBuddy → Human | 阻断 | `BT:16,524` |
| 11 | `OBS-FILL-01` | Fill 事实无耐久来源（仅内存） | **CANDIDATE / TODO**（P0 候选） | 运行时投影未接线 | MT-P3-02/04 | 否 | **是** | 设计已批；运行时未接 | GPT/WorkBuddy → Human | 候选阻断 | `BT:45,587` |
| 12 | `OBS-FILL-02` | 冷启动无法重建逐笔 Fill | **CANDIDATE / TODO**（P0 候选） | 启动恢复不完整 | MT-P3-02/04、WAL replay | 否 | **是** | 设计已批；未实施 | GPT/WorkBuddy → Human | 候选阻断 | `BT:588` |
| 13 | `OBS-FILL-05` | 结算错误传播缺失 | **FIXED**（代码级，待独立验证） | 待运行时接线与验证 | MT-P3-04 | 部分 | 验证可推进 | 代码级修复记录 | GPT/WorkBuddy → Human | 候选阻断 | `BT:589` |
| 14 | `OBS-FILL-06` | 订单方向无持久权威源 | **FIXED**（代码级，待独立验证） | 待独立验证 | MT-P3-02-01 | 否 | 验证可推进 | 方向持久化记录 | GPT/WorkBuddy → Human | 候选阻断 | `BT:590` |
| 15 | `P0-01`[R10] | `AlreadyApplied` 未验证成交集合身份 | **FIXED_PENDING_REVIEW** | 待独立复审 | Batch A 复审 | 否 | 复审可推进 | 源码 diff + 定向/重放测试（实施者报告） | GPT/WorkBuddy → Human | 阻断至 VERIFIED | `BT:1068-1080` |
| 16 | `P0-02`[R10] | Server 未证明接入 FillWal | **IN_PROGRESS** | completeness reconciliation + 进程级启动测试未完成 | MT-P3-04 装配完成 | 否 | **是** | 装配/replay/挂载/门禁已有 | GPT/WorkBuddy → Human | 阻断 | `BT:1082-1089` |
| 17 | `P0-03`[R10] | 生产 `settlement_id` 来源未证明 | **BLOCKED** | 无生产事件源/样本 | T12-03 适配器 + T12-04 生产者 + G6 | **部分**（事件源三层 CLOB/gamma/链上，UMA 为最终性关键） | **否** | 一手样本已有（T12-06 过复审）；生产源未证 | GPT/WorkBuddy → Human | 阻断 | `BT:1091-1097,1465` |

> 说明：`P0-RISK-001` 与 `P0-03[R10]` 是 UMA 强耦合项；`P0-RISK-002` **不应默认归入 UMA 阻塞**（结算时间 vs 结算结果），但其时间语义（`endDate` vs 含 `umaEndDate` 争议期）**待核实**；`P0-03[R10]` 的 UMA 关联标为「部分」（事件源三层，UMA 为最终性关键）。

### 1.1 已 `VERIFIED`、禁止回退（不列入清零范围）

- 旧 P0 清单中的 `P0-001`、`P0-831`、`P0-003`~`P0-007` 及 `P0-07`/`P0-11`（TradingGate）均记录为 `VERIFIED`（2026-09-09）。
- Round 05 晋升的 9 项（`R5-001+A7`、`R5-002+A8`、`R5-003`、`R5-004`、`R5-007/R5-008`、`A2`、`A4`、`A5`、`A6`）禁止回退。
- `P0-015` 等于 2026-09-16 `VERIFIED`；`P0-013/014` 已闭环。

出处：`BUG_TRACKER.md:29,49-51,101,498-513`。

---

## 2. P1 / 口径项（影响 LIVE 或 P0 验收）

| # | Finding | 问题（简） | 台账状态 | 阻塞原因 | 前置依赖 | UMA | 可独立实施 | 出处 |
|---|---|---|---|---|---|---|---|---|
| 1 | `P1-02` | 手续费固定为 0 / 权威口径缺失 | **BLOCKED** | 缺逐笔 fee 样本（L2 凭据）；`exponent=2` 公式未证实 | B5 凭据或确认无逐笔字段；`fd.r/e/to` + 公式 | 否 | **部分**（无凭据不能闭合） | `BT:1104,1684` |
| 2 | `T12-09` | P1-02 手续费口径升级 | **OPEN（P2）** | `base_fee↔rate` 已否证；`exponent`、扣取/rebate 未证实 | 同 `P1-02` | 否 | 部分 | `BT:1459,1520` |
| 3 | `P1-13` | PostgreSQL 使用 `NoTls` | **BLOCKED** | compose 无 PG 服务，部署拓扑未定义 | 部署网络/证书批准 | 否 | **否** | `BT:1115,1272` |
| 4 | `P1-RISK-UNIT-001` | Python RiskGate shares/USDC 混用 | **CONFIRMED / OPEN** | 需 proto `RiskState` 契约变更 | Human 授权 | 否 | **否**（需授权） | `BT:22,208,317` |
| 5 | `P1-RISK-015` | 撤单后迟到成交 → 预留二次释放 + 终态倒退 | **OPEN（R6-G3）** | 未施工 | R6-G3 授权 | 否 | **是** | `BT:23,525` |
| 6 | `P1-CONSIST-016` | in-doubt 永久锁死 TradingGate + 指纹过严 + cursor 未编码 | **OPEN（R6-G3）** | 未施工 | R6-G3 授权 | 否 | **是** | `BT:24,526` |
| 7 | `P1-010` | 下单响应路径非原子 R-M-W | **PARTIAL** | 覆盖机制不可达，但存在可达隐患 | B4 设计授权 | 否 | **是**（需授权） | `BT:25,209,318` |
| 8 | `T12-07` | `state_sync` 仍用 Data API v1 `/positions`（410） | **OPEN（P1，CONFIRMED）** | v1 已退役；需 v2 DTO + 分页 + 过滤 | J1 判定；实施 **NOT AUTHORIZED** | 否 | **是**（未授权） | `BT:1457,1543` |
| 9 | `T12-08` | 负风险 winner 映射红线 | **OPEN（P1，CONFIRMED）** | 缺争议/WS 样本；Adapter 未授权 | C2/C3 样本；T12-03 | 部分 | **否**（缺样本） | `BT:1458,1544` |
| 10 | `T12-10` | v2 positions 完整性（proxy/EOA、过滤） | **PROPOSED** | 生产 `WALLET_ADDRESS` 是 EOA 还是 proxy 未证明；未全量枚举 token | A1/A2/A3、A5 | 否 | **否**（需账户/全量样本） | `BT:1683` |

---

## 3. 外部输入 → Finding 映射

| 外部输入 | 用途 | 影响 Finding | 当前状态 | 提供方 |
|---|---|---|---|---|
| D1-A：dust / archived / redeemable 账户对拍 | 证明 v2 默认过滤是否漏报 | `T12-10`（A1/A2/A3） | 待拍板/待提供 | Human |
| D1-B：收费成交 + BUY/SELL 资金流水 | 证明 fee 扣取/rebate 时机 | `P1-02` / `T12-09`（B1/B4） | 待拍板/待提供 | Human |
| D2：`market_resolved` WS 挂机 | 证明实时结算事件形态 | `T12-08`（C3） | 待拍板 | Human / 挂机 |
| B5：L2 API 凭据 | 读逐笔 fee 字段 | `P1-02` / `T12-09` | 无凭据，实测 401 | Human |
| C2：当前未决争议 / `reproposed_price≠price` 样本 | 证明争议改判路径 | `T12-08` | 缺 | 外部样本 |
| A5：全量链上 token 枚举 | 证明「缺失=漏报」 | `T12-10` | 未做 | OpenCode 可做但需 RPC 配额 |
| UMA 生产结算源 | 生产日亏熔断 / `settlement_id` | `P0-RISK-001`、`P0-03[R10]`、`T12-03/04` | BLOCKED（HA-007） | 外部协议/数据源 |
| 部署拓扑 / 证书 | PG TLS | `P1-13` | 未定义 | Human / 运维 |

---

## 4. 依赖分层（排期参考，非权威排期）

### 第 0 层：不依赖新外部输入（仍需授权）

- `P0-RISK-002`：结算窗口 fail-closed 接线（时间源待核实；若含 `umaEndDate` 争议期则部分依赖 UMA）。
- `P0-RISK-003[Intraday]`：成本核算设计（先设计，不实施）。
- `P0-BUYNO-001`、`P0-GAMMA-001`、`P0-FORECAST-001`：Python 上游/策略修复。
- `P0-02[R10]`：completeness reconciliation + 进程级启动测试。
- `P1-RISK-015`、`P1-CONSIST-016`、`P1-010`：Rust 执行层后置缺陷。
- 独立复审：`P0-01[R10]`、`P0-RISK-004`、`P0-EXEC-004/005`、`P0-RISK-003[Gas]`、`OBS-FILL-05/06`。

### 第 1 层：依赖账户/样本/凭据

- `T12-10`（D1-A / A1/A2/A3/A5）、`P1-02`（D1-B / B1/B4/B5）、`T12-08`（C2/C3）。

### 第 2 层：强依赖 UMA

- `P0-RISK-001`（生产结算源 + 持久化）、`P0-03[R10]`、`T12-03` / `T12-04`。

> **关键判断**：第 2 层不等于「全部历史 P0」。`P0-RISK-002`、`P0-RISK-003[Intraday]`、`P0-BUYNO-001`、`P0-GAMMA-001`、`P0-FORECAST-001`、`P0-02[R10]` 均可与 UMA 解耦推进。

---

## 5. `UMA-PROD-SETTLEMENT-POC` 三层调查清单（仅调查，不实施）

> 对应 GPT 建议：先证明「数据源 / 最终性 / 工程接入」，不得预先认定 UMA 无解。

### 5.1 数据来源

- [ ] 确认官方结算结果入口：Gamma resolution、CLOB `tokens[].winner`、Data API v2 `final_price`、UMA oracle 接口各自的权威边界。
- [ ] 确认负风险市场：`resolutions.price` 为 1e18 标度，**不得**直接当 0/1 winner。
- [ ] 确认事件/轮询的稳定主键（`condition_id` / `question_id` / `settlement_id` 派生规则）。

### 5.2 最终性验证

- [ ] 采集「已 proposed」→「disputed」→「re-proposed」→「resolved」全链路样本。
- [ ] 确认争议期、liveness、`umaEndDate`、`was_disputed` 的语义与时序。
- [ ] 明确「未最终化 / 结果冲突 / 缺样本」时的 fail-closed 行为。

### 5.3 工程接入

- [ ] 评估 T12-03 适配器与 T12-04 生产者的最小接线面（当前均 **NOT AUTHORIZED**）。
- [ ] 评估 `condition_resolution` / `settlement_identity`（T-11 已落地）与生产事件的衔接。
- [ ] 评估跨重启持久化与恢复（HA-006）对结算最终性的依赖。
- [ ] 评估 `SETTLEMENT_PRODUCER_ENABLED` 默认 OFF 的放行条件。

> 现状：`T12-03` / `T12-04` / v1 迁移均 **NOT AUTHORIZED**；本节只登记调查项，不产生代码。

---

## 6. 本表没有做的事

1. **没有重跑** `cargo test` / `pytest`；没有声称当前 HEAD 的测试结果。
2. **没有逐条重读源码**验证台账；所有结论来自 `BUG_TRACKER.md` / `MASTER_TASKS.md` / `DECISIONS.md`。
3. **没有升级或关闭**任何 Finding；`VERIFIED` / `CLOSED` 列一律留空或写「待」。
4. **没有修改**任何代码、迁移、`RiskConfig`、proto/gRPC 契约、`cold_wallet`、签名实现。
5. **没有**给出工期承诺；第 4 节只是依赖分层，不是排期。

---

## 7. 给 WorkBuddy 的填写说明

本表预留以下列由 WorkBuddy / Human 补全，OpenCode 不填：

| 列 | 填写方 | 说明 |
|---|---|---|
| 排期批次 / 目标日期 | WorkBuddy | 以第 4 节依赖分层为输入 |
| 负责人 | WorkBuddy | 实施者 / 审查者分离 |
| 验收证据链接 | WorkBuddy | 源码 diff、测试、运行证据 |
| 独立审查结论 | GPT / WorkBuddy | **不得**由实施者填写 |
| 最终裁决 | Human | `VERIFIED` / `CLOSED` 仅此处产生 |
| LIVE 影响 | WorkBuddy + Human | 是否阻断放行 |

> 当前总闸不变：`LIVE = NO-GO`；`P0-02[R10]` / `P0-03[R10]` 未关闭；Adapter / Producer / v1 迁移未授权。
