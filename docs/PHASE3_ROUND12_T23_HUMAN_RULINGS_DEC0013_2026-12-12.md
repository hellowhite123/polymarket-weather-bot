# T-23 交付报告 — W1 三项 Human 裁定落盘 + T15-REV-001 + DEC-0013 正式立册

- **授权**：伯森先生（2026-12-12），含 T-23 补充指令（证据口径修订）
- **性质**：纯文档；零代码 / 零迁移 / 零 RiskConfig / 零 proto·gRPC 契约改动
- **状态**：`FIXED_PENDING_REVIEW`（本报告不判定 `VERIFIED` / `CLOSED`）
- **总闸**：`LIVE = NO-GO`（不变）
- **分支**：`feature/trading-database`

---

## 0. HEAD 三元关系

| 项 | 值 |
|---|---|
| 内容提交 H | `75cb77b900db6cc60c41888d0b1cf643f7787059`（`75cb77b`） |
| 最终 HEAD H2 | `7645f7a57cd676c26d38f3f23367a4dd1579e6c3`（`7645f7a`） |
| `ACCEPTANCE:8` 指向 | `75cb77b`（内容提交 H；Document commit 语义） |
| H2 改动 | 仅 `ACCEPTANCE:8` 一行；H2 后无其他提交（截至本报告生成） |

> 说明：H 完成两文档全部内容修改，`:8` 保持旧值；H2 仅将 `:8` 指向 H。若后续还有修正提交，`:8` 不再追改，由后续任务/复审报告记录新 HEAD。

---

## 1. 改动清单（仅 2 个文件）

| 文件 | 改动 |
|---|---|
| `docs/PHASE3_INDUSTRIAL_GRADE_ACCEPTANCE_2026-12-05.md` | T15-REV-001 + 三项裁定写回（D-02/D-06/D-09/D-10/IG-01/IG-05/IG-08/IG-09）+ Code baseline 更新 |
| `DECISIONS.md` | DEC-0013 `PROPOSED` → `APPROVED`；3 立册 + 2 引用补丁 + 10 挂起；D-03/D-08 引用补丁标已生效；三项裁定要点与依据 |

**未改动**：`BUG_TRACKER.md`、`MASTER_TASKS.md`、任何 `.rs` / `.py` / `.sql`、迁移、`RiskConfig`、proto / gRPC、T12-08 红线措辞、10 条挂起项（D-09 除外）。

---

## 2. 三项裁定落盘对照表

| 裁定 | 落盘位置 | 落盘内容 |
|---|---|---|
| 裁定一 F-10 敞口口径 + 热/冷钱包 | `ACCEPTANCE:36` D-02、`:44` D-10、`:63-66` §2.1 裁定一、`:92` IG-01、`:154` IG-05 决策、`:168` IG-05 核查项、`:244` IG-09 | 敞口 = 资金占用口径 Σ(持仓数量 × 成交价)；三层统一；热钱包 ≤2,500 = 运营资金上限；目标 5,000 由冷→热补位；补位 runbook 为 IG-05 演练必备；D-06 仅剩 F-14 |
| 裁定二 D-02 日亏 PnL | `ACCEPTANCE:36` D-02、`:68-74` §2.1 裁定二、`:96`/`:98` IG-01、`DECISIONS.md:150` | 已实现口径；UTC 当日；Settlement PnL + 盘中平仓 Realized PnL − 实际手续费；不含浮亏；顺序累加；FillLedger 幂等；P0-RISK-003[Intraday] 强制约束 |
| 裁定三 D-09 告警最小集 | `ACCEPTANCE:43` D-09、`:76-81` §2.1 裁定三、`:219-233` IG-08、`DECISIONS.md:152` | 9 类 + 6 类盲区；Critical 不统一 24h；第二通道心跳；DEC-0013 结构 3 立册 + 2 引用 + 10 挂起 |

---

## 3. 残留核销（逐条 file:line + 改后文本）

### 3.1 已核销（与三项裁定/T15-REV-001 相关）

| file:line | 原标记 | 改后文本 |
|---|---|---|
| `ACCEPTANCE:8` | `Current review HEAD: 9c727e5` | `Current review HEAD`：`75cb77b`（T-23 内容提交 H，2026-12-12 纯文档；最终 HEAD H2 见交付报告）。 |
| `ACCEPTANCE:37` D-03 | `补丁（待 F-13 复审）` | `补丁（已生效，F-13 复审 APPROVE 2026-12-08）` |
| `ACCEPTANCE:40` D-06 | `PROPOSED 挂起（F-10/F-14 待裁）` | `PROPOSED 挂起（仅 F-14 待补）`；F-10 已于 2026-12-12（T-23）闭合 |
| `ACCEPTANCE:42` D-08 | 无显式「待」标记 | `补丁（已生效，F-12 复审 APPROVE 2026-12-08）` |
| `ACCEPTANCE:43` D-09 | `资金安全最小集（9 类）` | `立册（2026-12-12，T-23）`：9 类 + 6 类盲区 + Critical 不得统一 24h + 第二通道心跳 |
| `ACCEPTANCE:98` IG-01 | `待 Human 裁定（F-10）：日亏 PnL 是否含…` | `已裁定（2026-12-12，T-23）`：已实现口径 / UTC / 不含浮亏 / 顺序累加 / FillLedger 幂等 |
| `ACCEPTANCE:168` IG-05 | `目标敞口可达性（F-10，待 Human 裁定）` | `目标敞口可达性（F-10，已裁定 2026-12-12，T-23）`：资金占用口径 / 热钱包运营上限 / 冷→热补位 / runbook 必备 |
| `ACCEPTANCE:224` IG-08 | `候选盲区审查（REV-007，待 Human 确认后才增为 D-09 正式决策）` | `盲区纳入（2026-12-12，T-23；D-09 立册）`：6 类盲区逐项列出 |
| `ACCEPTANCE:52-55` | `立册：D-02、D-07`；`PROPOSED 挂起（11 条）`；`DEC-0013 仍为 PROPOSED` | `立册 DEC-0013（3 条）：D-02、D-07、D-09`；`PROPOSED 挂起（10 条）`；`DEC-0013 已于 2026-12-12 正式立册` |
| `ACCEPTANCE:419` | `2 条立册 + 2 条引用补丁 + 11 条 PROPOSED 挂起` | `3 条立册（D-02/D-07/D-09）+ 2 条引用补丁（D-03/D-08，已生效）+ 10 条 PROPOSED 挂起` |
| `ACCEPTANCE:111` IG-02 | `资产角色矩阵（F-13，待复审）` | `资产角色矩阵（F-13，已复审 APPROVE 2026-12-08）` |
| `DECISIONS.md:146` | `DEC-0013 草案 …（PROPOSED — 待 Human 追认）` | `DEC-0013 — 工业化验收基线（APPROVED — 2026-12-12 Human 追认）` |
| `DECISIONS.md:148` | `2 条立册 + 2 条引用补丁 + 11 条 PROPOSED 挂起` | `3 条立册 + 2 条引用补丁 + 10 条 PROPOSED 挂起` |
| `DECISIONS.md:153` | `引用 + 补丁（待 F-12/F-13 修订复审通过生效）` | `引用 + 补丁（2 条，已生效）` |
| `DECISIONS.md:156` | `PROPOSED 挂起（11 条）…D-09、D-10…` | `PROPOSED 挂起（10 条）…D-10…`（D-09 移入立册） |
| `DECISIONS.md:157` | `D-06 挂 F-10（敞口口径待裁）+ F-14` | F-10 已闭合；剩余仅 F-14，D-06 维持挂起 |
| `DECISIONS.md:159` | `PROPOSED（…待 Human 追认）` | `APPROVED（2026-12-08 Human 裁定结构 + 2026-12-12 伯森先生追认，指令 T-23）` |

### 3.2 保留（不在三项裁定范围，按指令不得改动）

| file:line | 保留标记 | 原因 |
|---|---|---|
| `ACCEPTANCE:44` D-10 | `同城市/同事件簇 ≤2,000 … NOT CONFIRMED` | 裁定一只覆盖敞口口径，未确认该候选规则 |
| `ACCEPTANCE:248` IG-09 | 同上 | 同上 |
| `ACCEPTANCE:250` IG-09 | `流动性 ≥500 的计算口径（待定）` | 与三项裁定无关 |
| `ACCEPTANCE:179` IG-06 | `故障模型（F-11，待复审）` | 与三项裁定无关 |
| `ACCEPTANCE:276` IG-11 | `Canary 量化（REV-011，具体金额待 Human）` | 与三项裁定无关 |
| `ACCEPTANCE:37` / `:117` D-03/IG-02 | `手续费实际扣取资产仍待一手样本` | 证据缺口，非 Human 裁定；D-03 补丁本身已生效 |
| `ACCEPTANCE:118-119` IG-02 | `入账方式待实现` / `待核实` | 资产换算证据缺口，非三项裁定 |
| `ACCEPTANCE:40` D-06 | `仅 F-14 待补` | 裁定一明确保留 F-14 为唯一剩余阻塞 |

> 说明：`ACCEPTANCE:65`、`:78`、`:81` 中的「待 Human」「2 立册」「11 挂起」字样属于 **§2.1 裁定原文/旧→新对照**，不是待办标记。

---

## 4. 码点断言（file:line 证据）

### 4.1 DEC-0013 立册段

`DECISIONS.md:146-152`：

```
146: ## 三、DEC-0013 — 工业化验收基线（APPROVED — 2026-12-12 Human 追认）
148: - **Decision**: 采用「3 条立册 + 2 条引用补丁 + 10 条 PROPOSED 挂起」三层结构…
149:   - **立册（3 条）**：
150:     - **D-02 风险预算**：…资金占用口径 Σ(持仓数量 × 成交价)…日亏 PnL 口径 = 已实现口径…
151:     - **D-07 恢复目标**：…
152:     - **D-09 告警最小集**（2026-12-12 T-23 立册）：9 类 + 6 类盲区…
```

补充锚点：`DECISIONS.md:164` `Approved: APPROVED（…2026-12-12 伯森先生追认，指令 T-23）`。

### 4.2 D-02 日亏口径段

`docs/PHASE3_INDUSTRIAL_GRADE_ACCEPTANCE_2026-12-05.md:68-74`：

```
68: **裁定二：D-02 日亏 PnL 口径**
70: 1. 日亏 = **已实现口径**，当日（UTC）累计：Settlement PnL + 盘中平仓（SELL）Realized PnL − 实际发生手续费。
71: 2. **不含浮亏**：unrealized 仅作告警监测，不触发熔断。
72: 3. 日界线 = **UTC 日**…
73: 4. 合并方式 = 同一日累计器顺序累加；幂等由 FillLedger 权威 settlement_id / trade_id 保证。
74: 5. 本口径为 **P0-RISK-003[Intraday] 后续实施的强制约束**…
```

补充锚点：`ACCEPTANCE:36` D-02 行、`:96`/`:98` IG-01、`DECISIONS.md:150`。

### 4.3 D-09 六盲区段

`docs/PHASE3_INDUSTRIAL_GRADE_ACCEPTANCE_2026-12-05.md:76-81`：

```
76: **裁定三：D-09 告警最小集升格**
78: 1. 6 类盲区全部纳入 D-09：钱包余额异常 / Allowance 不足 / Fill 状态不一致 / 市场争议改判 / 备份失败 / 告警通道失效。
79: 2. 分级响应…Critical 立即通知 / High ≤15min / Medium 24h / Low 计划处理；**Critical 不得统一 24h**。
80: 3. 告警通道失效必须由**独立第二通道心跳**监护。
81: 4. DEC-0013 结构…更新为「3 立册（D-02 / D-07 / D-09）+ 2 引用补丁 + 10 挂起」…
```

补充锚点：`ACCEPTANCE:43` D-09 行、`:219` IG-08 决策、`:224` 盲区逐项、`DECISIONS.md:152`。

---

## 5. 证据命令与输出

### 5.1 本任务提交（H）仅 2 个文件

```
$ git show --name-only --format='%h %s' 75cb77b
75cb77b docs(r12): T-23 Human 三项裁定落盘 + DEC-0013 正式立册（内容）
DECISIONS.md
docs/PHASE3_INDUSTRIAL_GRADE_ACCEPTANCE_2026-12-05.md
```

### 5.2 H2 仅 `ACCEPTANCE:8` 一行

```
$ git show --name-only --format='%h %s' 7645f7a
7645f7a docs(r12): T-23 review HEAD 指向内容提交 H（75cb77b）
docs/PHASE3_INDUSTRIAL_GRADE_ACCEPTANCE_2026-12-05.md

$ git diff --stat 75cb77b..7645f7a
 docs/PHASE3_INDUSTRIAL_GRADE_ACCEPTANCE_2026-12-05.md | 2 +-
 1 file changed, 1 insertion(+), 1 deletion(-)
```

### 5.3 代码零改动断言

```
$ git diff --name-only HEAD^..HEAD -- '*.rs' '*.py' '*.sql'
（空）

$ git diff --name-only 75cb77b^..75cb77b -- '*.rs' '*.py' '*.sql'
（空）
```

### 5.4 `1250970..HEAD` 如实披露（29 个代码文件，均为 T-23 之前已批准任务）

```
$ git diff --name-only 1250970..HEAD -- '*.rs' '*.py' '*.sql' | wc -l
29
```

逐条归属见 §6。**这 29 个文件均不属于 H/H2 改动**；H/H2 的代码 diff 为空（§5.3）。

### 5.5 分支状态

```
$ git log --oneline -3
7645f7a docs(r12): T-23 review HEAD 指向内容提交 H（75cb77b）
75cb77b docs(r12): T-23 Human 三项裁定落盘 + DEC-0013 正式立册（内容）
4587e1f fix(strategy): T17-FC-001 缺数据禁止 0.5 中性回退（fail-closed）
```

---

## 6. `1250970..HEAD` 29 个代码文件逐条归属

| # | 文件 | 任务 / 提交 |
|---|---|---|
| 1 | `db/migrations/0007_fill_ingest_state.up.sql` | T-22 / `b631f1c` |
| 2 | `db/migrations/0007_fill_ingest_state.down.sql` | T-22 / `b631f1c` |
| 3 | `gui/dashboard.py` | T-17 / `cbd2246` |
| 4 | `market_discovery/gamma_client.py` | T-16 / `b81d64d` |
| 5 | `market_discovery/main.py` | T-17 / `cbd2246` |
| 6 | `market_discovery/models.py` | T-16 / `b81d64d`；T-17 / `3819350` |
| 7 | `polymarket-rust/.../src/bin/server.rs` | T-21 / `8e640ad`、`9d9126d`；T-22 / `b631f1c` |
| 8 | `polymarket-rust/.../src/fast/fill_projection.rs` | T-21 / `9d9126d`；T-22 / `b631f1c` |
| 9 | `polymarket-rust/.../src/fast/pg_test_support.rs` | T-21 / `9d9126d`；T-22 / `b631f1c` |
| 10 | `polymarket-rust/.../src/fast/settlement_repo.rs` | T-21 / `9d9126d`；T-22 / `b631f1c`；T-22-R1 / `97a964d` |
| 11 | `polymarket-rust/.../src/fast/startup_gate.rs` | T-21 / `8e640ad`、`9d9126d`；T-22 / `b631f1c`、`d6c84b3`；T-22-R1 / `97a964d` |
| 12 | `polymarket-rust/.../src/grpc/service.rs` | T-21 / `9d9126d` |
| 13 | `strategy_engine/aggregator/confidence_fuser.py` | T-18 / `081ad6a` |
| 14 | `strategy_engine/aggregator/position_sizer.py` | T-18 / `081ad6a` |
| 15 | `strategy_engine/backtest/engine.py` | T-18 / `081ad6a` |
| 16 | `strategy_engine/main.py` | T17-FC-001 / `4587e1f` |
| 17 | `strategy_engine/models.py` | T-17 / `3819350` |
| 18 | `strategy_engine/pipeline.py` | T17-FC-001 / `4587e1f` |
| 19 | `strategy_engine/strategies/forecast_deviation.py` | T-17 / `3819350`；T-18 / `081ad6a` |
| 20 | `strategy_engine/strategies/forecast_utils.py` | T-17 / `3819350`；T-20 / `9669f7e` |
| 21 | `strategy_engine/strategies/historical_statistical.py` | T-17 / `3819350`；T-19 / `c3a5a6e` |
| 22 | `strategy_engine/strategies/multi_source.py` | T-17 / `3819350`；T-18 / `081ad6a` |
| 23 | `strategy_engine/strategies/nowcast_correction.py` | T-17 / `3819350`；T-19 / `c3a5a6e` |
| 24 | `test_aggregator.py` | T-18 / `081ad6a` |
| 25 | `test_buyno_pricing.py` | T-18 / `081ad6a` |
| 26 | `test_grpc.py` | T-17 / `3819350` |
| 27 | `test_market_discovery.py` | T-16 / `b81d64d` |
| 28 | `test_p0_fixes.py` | T-17 / `3819350`；T-20 / `9669f7e`；T17-FC-001 / `4587e1f` |
| 29 | `test_t19_buyno_target_price.py` | T-19 / `c3a5a6e` |

---

## 7. 状态与边界（不变）

- `LIVE = NO-GO` 不变。
- `P0-02[R10]` / `P0-03[R10]` 状态不变；`T12-08` 维持 P1/OPEN；Settlement Producer 维持 OFF。
- 不产生任何 `VERIFIED` / `CLOSED`；本任务状态仅 `FIXED_PENDING_REVIEW`。
- T12-08 红线措辞未动：赢家映射唯一合法来源仍是 CLOB `winner` / v2 `final_price`，`resolutions.price` 无论标度不得当 0/1。
- 未改 `BUG_TRACKER.md` / `MASTER_TASKS.md`；未改任何 Finding 状态。
- 未改 10 条挂起项（D-09 除外）的状态或措辞；D-10/IG-09 的同城/同事件簇 `NOT CONFIRMED` 与流动性口径 `待定` 原样保留。

---

## 8. 复审重点（供 WorkBuddy）

1. 提交文件数：H = 2（ACCEPTANCE + DECISIONS）；H2 = 1（ACCEPTANCE）；H2 仅 `:8` 一行。
2. 代码零改动：H/H2 的 `*.rs/*.py/*.sql` diff 为空；`1250970..HEAD` 的 29 个文件逐条归属见 §6。
3. 三项裁定：D-02/D-06/D-09/D-10/IG-01/IG-05/IG-08/IG-09 的 `file:line` 与改后文本见 §3.1。
4. DEC-0013：3 立册（D-02/D-07/D-09）+ 2 引用补丁（D-03/D-08，已生效）+ 10 挂起；`APPROVED` 字段含 2026-12-12 伯森先生追认。
5. 边界：`LIVE=NO-GO`、P0-02/P0-03、T12-08、Producer OFF、无 VERIFIED/CLOSED 均未改变。
6. 保留项：D-10/IG-09 同城/同事件簇 NOT CONFIRMED、流动性待定、F-11 待复审、Canary 待 Human、资产矩阵证据缺口，均未被越权改动。

---

## 9. 签署（实施者不填）

| 角色 | 姓名 / Agent | 结论 | 日期 |
|---|---|---|---|
| 实施 | OpenCode | 仅落盘，不判定达标；`FIXED_PENDING_REVIEW` | 2026-12-12 |
| 独立复审 | WorkBuddy |  |  |
| 终审 | Human |  |  |
