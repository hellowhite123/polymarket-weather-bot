# MASTER_TASKS.md

**唯一工程修改任务来源。** 实施者（Work Buddy）默认只以本文件作为代码修改授权依据。

- 未经本文件明确授权的任务，实施者不得自行改动交易语义 / Risk Model / Strategy / 资金控制逻辑。
- 每个任务一次只做一个 Task Group，完成后走 `docs/CODE_REVIEW_STANDARD.md` 的验收门禁。
- 状态机：`TODO → IN_PROGRESS → FIXED → VERIFIED → CLOSED`（VERIFIED 由非实施者判定）。

---

## ⛔ 当前总闸：Round 05 分类整改（2026-10-13）＋ Round 06 授权整改（2026-10-14）

> **审查基线**：`99a89f84caa4643779607a0fd13531a8e689c6d6`（10-13）｜ `7c75285` / `a2dde81`（10-14 终审）
> **审查方式**：静态代码审查 + 生产调用链追踪 + 测试与部署配置核查
> **总体状态**：🔴 **`LIVE NO-GO`**（不因分类而改变）
>
> 🆕 **2026-10-14 更新**：
> - **Round 05 已正式晋升 `VERIFIED`（9 项，🔒 禁止回退）**：R5-001+A7、R5-002+A8、R5-003、R5-004、R5-007/R5-008、A2(P1-007)、A4(P1-012)、A5(P1-013)、A6(P1-014)。→ 本文件「分类整改 Task Group · 已有实现、待测试验收（优先级 9）」**已由独立审查闭环**。
> - **Round 06 已授权开工**（冯·诺伊曼 10-14 指令）→ 见「活跃任务 → **阶段六**」：R6-G1 / R6-G2 / R6-G3，含新增 **3 项 P0**（P0-BUYNO-001、P0-GAMMA-001、P0-FORECAST-001）＋ 2 项 P1（P1-RISK-015、P1-CONSIST-016）。
> - 编号与 `BUG_TRACKER.md` **§二-G** 双向对齐（P1-B1-LATEFILL→P1-RISK-015；P1-B2-INDOUBT→P1-CONSIST-016）。
>
> 🆕 **2026-10-21 更新（仅登记，未施工）**：
> - 新增「活跃任务 → **阶段八**」：**Phase 3 — Fill 事实源与恢复协议**（`MT-P3-00 ~ MT-P3-05`）。设计方向已批准（Round 06），**实施前需重新核对分支/HEAD/工作区**。
> - 关联候选 Finding `OBS-FILL-01 ~ OBS-FILL-06`（见 `BUG_TRACKER.md` §二-H）——**本文件只追踪进度与依赖，不代替 Bugtracker 的 Finding 状态裁决**。
> - `LIVE NO-GO` 维持；Phase 3 的生产放行门槛见「阶段八 → 7.4 生产放行门槛」。
>
> **分类标准（本节口径）**
>
> | 分类 | 定义 | 是否可以关闭 |
> |---|---|---|
> | 已确认问题 | 源码或生产调用链已提供足够证据，证明存在具体缺陷或保护链路缺失 | **不能直接关闭**，须整改并通过验收 |
> | 待验证问题 | 发现可疑代码路径或潜在风险，但尚缺并发测试、运行时证据或完整调用链证明 | 暂不能关闭 |
> | 部分实现 / 尚未关闭 | 部分代码已实现，但存在已知限制、缺少必要功能或尚未完成独立验收 | 不能标记 VERIFIED |
> | 已实现、待验收 | 源码已具备预期实现，但本次没有成功执行相应测试 | 待验收后再决定是否关闭 |
>
> ⚠️ **「问题已确认」与「修复已确认」是两个不同状态。** 已确认的问题仍是 OPEN，直至修复证据和验收结果满足要求。
>
> **优先级表**
>
> | 优先级 | Finding | 当前分类 | 行动 |
> |---|---|---|---|
> | 1 | P0-RISK-001 | 已确认问题 | 补齐 PnL 生产更新与日亏熔断链（**M1 进程内接线已授权 2026-10-17；M2 待 HA-007/持久化**） |
> | 2 | P0-RISK-002 | 已确认问题 | 补齐结算时间注册及 fail-closed |
> | — | P0-RISK-003 | 新登记 P0（2026-10-17） | 盘中平仓 Realized PnL 风控接入（先设计，**不混入 M1**） |
> | 3 | P1-RISK-UNIT-001 | 已确认问题 | 统一 shares/USDC 和阻断风控权威（归入 **R6-G1**） |
> | 4 | P1-010 / B4 | 待验证并发后果 | 消除非原子读改写并补并发测试 |
> | 5 | B1 / P1-008 | 部分实现 | 完成预留释放回归测试 |
> | 6 | B2 / P1-009 | 部分实现 | 明确持久化恢复要求并补测试 |
> | 7 | B5 / R5-005 | 待验证 | 完成密钥生命周期审计 |
> | 8 | R5-009 | BLOCKED | 完成 Docker Runtime 验收 |
> | 9 | ~~R5-001/002/003/004/007/008~~ | ✅ **已 VERIFIED（10-14）** | ~~补跑完整测试门禁~~ → 已闭环，禁止回退 |
> | **R6-1** | **P0-BUYNO-001** | Round 06 新增 P0 | **R6-G1**：BUY_NO 概率/市价二次取反 + 限价错位 |
> | **R6-2** | **P0-GAMMA-001** | Round 06 新增 P0 | **R6-G2**：Gamma 字段 JSON 字符串解析 + 静默 Mock 回退 |
> | **R6-3** | **P0-FORECAST-001** | Round 06 新增 P0 | **R6-G2**：非降水指标返回物理量而非概率 |
> | R6-4 | P1-RISK-015 | Round 06 新增 P1 | **R6-G3**：撤单后迟到成交预留二次释放 + 终态倒退 |
> | R6-5 | P1-CONSIST-016 | Round 06 新增 P1 | **R6-G3**：已成交 in-doubt 锁死闸门 + 指纹容差 + cursor 编码 |
>
> **最终裁决**：Round 05 继续 `LIVE NO-GO`。在 P0 全部整改并由独立审查者确认、必要 P1 按既定标准完成验收、Rust/Python 测试门禁通过之前，**不建议进入实盘**。

---

## 活跃任务

### 【分类整改 Task Group】Round 05 已确认问题（P0×2 + P1×1）— 优先级 1~3

> 来源：Round 05 审查问题分类与整改清单 §二「已确认问题」（2026-10-13，基线 `99a89f8`）。
> 红线不变：不得改交易语义 / Risk Model 阈值 / Strategy / 资金控制逻辑；本组**仅做接线与 fail-closed**。

#### P0-RISK-001 日亏熔断没有接入生产盈亏更新链

- **Status**: ⬜ **OPEN / TODO**（分类：已确认问题）｜**M1 进程内接线已授权（2026-10-17 指令）**
- **Owner**: 待派（实施者）
- **确认依据**: `src/fast/risk_engine.rs:1159–1185` `RiskEngine::post_check` 更新持仓、日亏和回撤；`src/grpc/service.rs:416–425` `settle_fill`/`settle_token` 当前**只调用 `FillLedger` 结算**；生产源码搜索**未发现 `post_check` 的生产调用**（找到的外部调用位于测试代码）。
- **结论**: 日亏熔断实现存在，但**无证据证明真实成交或结算路径会更新日亏状态** → 不能认定为已接入生产。
- **整改要求**:
  1. 明确权威 PnL 数据来源；
  2. 将盈亏更新接入真实成交/结算生命周期；
  3. 保证重复事件不会重复计入盈亏；
  4. 验证熔断触发后交易执行路径**确实拒绝新订单**；
  5. 明确熔断状态的重启恢复与复位规则。
- **M1/M2 拆分（2026-10-17 架构裁决校准，见设计稿 §18）**:
  - **M1（本轮授权 — 进程内消费端风控管线接线）**: `MarketEvent::Settlement → ExecutionService::apply_settlement → FillLedger::settle_by_token_with_pnl → RiskEngine::report_pnl → TradingGate/RiskState` 的**纯内存受控闭环**。
  - **M2（后续阻塞范围 — 生产端到端闭环）**: 依赖 HA-007（UMA 链上轮询 POC-1/2/3）及 PG 运行时持久化接入。
  - **诚实红线**: M1 完成后 `P0-RISK-001` 整体状态仅可标 **`PARTIAL (M1 In-Memory Wired; Production Source & Persistence BLOCKED)`**，**严禁标记 `VERIFIED` / `CLOSED`**（无上游 UMA 生产事件源时，生产日亏熔断无法自动触发）。
  - **settlement_ts 内存态硬边界**: `FillLedger` 强制记录权威 `settlement_ts`（废除结算路径 `now_secs()`）；仅当 `settlement_ts` 所属 UTC 日 == 当前 UTC 日才累加今日 `DailyLossLimit`；跨日迟到 → `warn!` + 跳过今日累加（权威归属交后续 PG `accounting_effects`）；`settlement_ts == 0` 或未来异常 → FAIL-CLOSED 拒绝 + `error!`。
- **Allowed Files**: `polymarket-rust/polymarket-rust/src/grpc/service.rs`、`polymarket-rust/polymarket-rust/src/bin/server.rs`（如需）；`risk_engine.rs` 仅限新增 getter / 接线，**阈值与判定逻辑不改**（如确需改动须先申请）；**M1 特批新增 `fast/fill_records.rs`**（仅新增 `settle_by_token_with_pnl` 返回权威 `(count, pnl_delta)`，不改 accounting 口径）
- **Forbidden**: `strategy_engine/`、RiskConfig 阈值含义、交易语义、资金控制逻辑
- **Required Tests**: 当日结算熔断闭环 + 跨日迟到结算隔离 + 进程内幂等 + 非法边界 FAIL-CLOSED + mutation（断 `report_pnl` 必 FAILED）
- **关闭条件**: 生产调用链、幂等测试、熔断触发测试及**独立审查**全部通过。
- **关联**: 设计稿 `docs/design/settlement_pnl_risk_wiring.md`（Draft v7，待审查；P0-2 UMA POC BLOCKED → 需 HA-007；**§18 = 2026-10-17 架构裁决校准与 M1 受限实施**）；`docs/R5B_REVIEW_FINDINGS_2026-10-12.md` 不适用（本项为新授权实施）。**M1 不混入 P0-RISK-003（盘中平仓 Realized PnL）。**

#### P0-RISK-003 盘中提前平仓（SELL Fill）Realized PnL 风控接入

- **Status**: ⬜ **OPEN / TODO**（**新登记 P0，2026-10-17**；先设计，**不混入 M1**）
- **Owner**: 待派
- **漏洞描述**: `RiskEngine::on_fill`（`risk_engine.rs:1202-1212`）刻意不更新 PnL；`compute_pnl`（`fill_records.rs:291-297`）仅在市场最终 `Settlement` 触发。策略在结算前通过 `SELL` 提前止损平仓（如 $0.40 买入、$0.25 卖出）产生的**真实已实现亏损完全绕过 `DailyLossLimit`**。
- **处置要求**: 后续里程碑单独设计（FIFO/均价成本 + 平仓盈亏核算 + 风控接入）；**未经设计授权不得仓促修改 FIFO/均价成本逻辑**（涉及风险语义变更）。
- **Forbidden**: 未授权修改成本核算/风控口径。

#### P0-RISK-002 结算时间未接入生产注册链

- **Status**: ⬜ **OPEN / TODO**（分类：已确认问题）
- **Owner**: 待派（实施者）
- **确认依据**: `src/fast/risk_engine.rs:529–541` 结算时间需通过 `set_settlement`/`set_settlements` 注册；`risk_engine.rs:547–569` **未注册的 `token_id` 会直接通过结算窗口检查**；`src/grpc/service.rs:234–252` `RiskStateInternal::to_proto()` 当前返回**空的 `settlement_times`**，并注明市场数据获取逻辑尚未实现；**生产初始化路径未发现 `set_settlements` 调用**。
- **结论**: 结算窗口保护**缺少可证明的生产数据注册链**；未注册市场可能绕过该检查。
- **整改要求**:
  1. 接入权威结算时间来源；
  2. 在**启动和市场更新时**注册结算时间；
  3. **缺失、过期或无效的结算时间不得默认放行开仓**（fail-closed）；
  4. 补充临近结算、缺失数据、更新失败等测试。
- **Allowed Files**: `polymarket-rust/polymarket-rust/src/grpc/service.rs`、`polymarket-rust/polymarket-rust/src/bin/server.rs`、`polymarket-rust/polymarket-rust/src/fast/risk_engine.rs`（仅注册接口/接线）
- **Forbidden**: `strategy_engine/`、RiskConfig 阈值含义、交易语义
- **Required Tests**: `test_settlement_window_blocks_buy_when_registered` + `test_unknown_settlement_fail_closed`（未注册/过期 → 按约定拒绝并告警）+ 更新失败测试
- **关闭条件**: 生产注册链和 fail-closed 行为**均有测试与独立审查证据**。
- **关联**: 设计稿 `docs/design/update_settlement_times_rpc.md`（Draft v3，待审查）；「未注册结算时间」的处置口径需伯森先生先确认。

#### P1-RISK-UNIT-001 Python 风控混用 shares 与 USDC

- **Status**: ⬜ **OPEN**（分类：已确认问题）｜**前置：proto 契约变更须 Human 授权**
- **Owner**: 待派（实施者）
- **确认依据**: `strategy_engine/aggregator/risk_gate.py:131–142` 单市场检查将 `order.quantity` 加到持仓数量后与风险限额比较；`risk_gate.py:151–160` 全局暴露检查同样；`strategy_engine/aggregator/models.py:165–202` `positions` 表数量、`position_notionals` 表 USDC 名义价值，**名义价值缺失时可能退回数量之和**；`src/fast/risk_engine.rs:243–319` Rust 风控以 USDC 名义价值执行检查与预留；`proto/polymarket.proto:99–120` `RiskState` **当前没有 `position_notionals` 字段**；`strategy_engine/grpc_bridge/converter.py:92–111`、`152–170` 转换链**没有传输或恢复名义价值字段**。
- **结论**: Python 风控存在单位混用，新增订单数量与 USDC 暴露相加，**可能造成错误拒单或错误放行**。
- **整改要求**:
  1. 按**冻结的 B3 设计**明确 **Rust 为最终阻断风控权威**；
  2. Python advisory 检查**不得将 shares 当作 USDC**；
  3. 补齐名义价值数据的权威来源及传输链；
  4. **未经授权不得擅自修改 Proto 契约或 RiskConfig 阈值**；
  5. 对齐 Python/Rust 配置来源及有效限额。
- **Allowed Files**: 待授权确认后填写（涉及 `strategy_engine/aggregator/risk_gate.py`、`models.py`、`grpc_bridge/converter.py`、`proto/polymarket.proto`——**proto 变更须先取得 Human 明确授权**）
- **Forbidden**: 未授权修改 proto 契约、RiskConfig 阈值、聚合器与 gRPC 契约
- **关闭条件**: 单位一致性、接口传输、生产调用链及边界测试**全部通过**。
- **关联**: `docs/design/ROUND05_B_DESIGN_DRAFTS.md`（B3）；`docs/R5B_REVIEW_FINDINGS_2026-10-12.md` §1
- ⚠️ **R5-002 与 P1-RISK-UNIT-001 必须继续作为不同 Finding 追踪，不应合并。**

---

### 【分类整改 Task Group】Round 05 待验证问题（优先级 4、7、8）

#### P1-010 / B4 下单响应可能覆盖并发成交状态

- **Status**: 🟡 **OPEN，待并发测试**（分类：待验证问题——已发现具体风险路径，最终并发后果仍待验证）
- **Owner**: 待派（实施者）
- **证据**: `src/grpc/service.rs:1023–1042` 下单响应路径执行「读取订单副本 → 修改副本 → `upsert` 写回」；`service.rs:512–517` 成交事件路径调用 `apply_fill_by_exchange_order_id`；`src/fast/order_state.rs:208–225` 成交事件更新在**单次写锁**中执行。
- **风险**: 若成交事件在下单响应读取旧订单后、写回前发生，**旧副本可能覆盖新的成交状态**。
- **已确认事实**: 两条路径存在**非原子读改写**与**原子事件更新**的差异。
- **尚未确认事实**: 真实并发交错是否稳定触发状态覆盖，以及是否进一步造成 `RiskEngine`/`FillLedger`/订单状态不一致。
  - ⚠️ **补充复核（`docs/R5B_REVIEW_FINDINGS_2026-10-12.md` §3）**：所述「成交事件先更新后被 upsert 覆盖」的机制**不可达**——窗口期内订单尚无 `exchange_order_id`，事件路径按 exchange id 定位必然命中不了。真实可达隐患是：**丢成交 / 覆盖 B2 绑定 / 潜在重复计数**。
- **整改要求**:
  1. 将订单状态更新改为**原子状态转换**；
  2. **禁止旧订单副本整体覆盖**更新后的状态；
  3. 明确**累计成交快照与增量成交事件的合并规则**；
  4. 补充下单响应、成交、撤单交错的**并发测试**。
- **Allowed Files**: `polymarket-rust/polymarket-rust/src/grpc/service.rs`、`polymarket-rust/polymarket-rust/src/fast/order_state.rs`（新增原子方法，语义参照既有 `apply_fill_by_exchange_order_id`）
- **Forbidden**: `strategy_engine/`、`risk_engine.rs` 阈值、交易语义
- **关闭条件**: 修复后并发测试通过，并**证明订单状态、预留、成交账本保持一致**。

#### B5 / R5-005 热钱包密钥缓存的实际清理效果

- **Status**: 🟡 **待验证**（分类：已确认实现部分零化措施，但实际生命周期行为尚未完成验证）
- **Owner**: 待派（实施者/审查者）
- **证据**: `src/fast/wallet/keystore.rs:94–131` 加密路径使用 `Zeroizing`；`keystore.rs:146–170` 解密路径使用 `Zeroizing`；`src/fast/wallet/manager.rs:83–92` 解密字符串用于解析 `LocalWallet`；`src/fast/hot_wallet.rs:24–30`、`312–322` 热钱包缓存采用 TTL、驱逐和 best-effort 清理。
- **已知限制**: 清理解密明文**不等于**证明 `LocalWallet` 内部所有密钥副本都已清除；`Arc<LocalWallet>` 意味着**缓存驱逐不必然等于对象立即销毁**。
- **待验证内容**:
  1. TTL 到期后的缓存清理行为；
  2. 锁定、驱逐及最后一个引用释放的生命周期；
  3. 密钥材料是否存在**未使用零化容器的副本**；
  4. 是否有意外日志输出或长期缓存。
- **Allowed Files**: `polymarket-rust/polymarket-rust/src/fast/hot_wallet.rs`、`src/wallet/keystore.rs`、`src/wallet/manager.rs`（仅零化增强，**不改签名算法/PBKDF2/AES-GCM/cold_wallet**）
- **关闭条件**: 完成**生命周期审计**、相关测试及 best-effort 保证边界说明。

#### R5-009 Docker 健康检查运行时行为

- **Status**: ⛔ **BLOCKED**（分类：静态实现已存在，运行时结果待验证）｜**代码侧已冻结，不得再改（除非新 Finding）**
- **Owner**: 待派（有 Docker 主机的环境）
- **证据**: `docker-compose.yml:47–61` 已包含检查 `market_discovery` 进程的健康探针和失败重试配置。
- **待验证内容**:
  1. 正常启动时健康检查是否通过；
  2. 停止目标进程后是否在规定失败次数后转为 `unhealthy`；
  3. 容器是否按设计**保持运行**；
  4. 恢复进程后健康状态是否恢复；
  5. 进程匹配是否可能误判其他进程。
- **关闭条件**: 完成**真实 Docker Compose 运行测试并保存输出**。
- **验收手册**: `docs/DEPLOY_HEALTHCHECK_RUNBOOK.md` §5（5 步实机验收）

---

### 【分类整改 Task Group】Round 05 部分实现 / 尚未关闭（优先级 5、6）

> ⚠️ 本组**不能仅凭代码存在就标记 VERIFIED**。

#### B1 / P1-008 订单级预留释放

- **Status**: 🟡 **部分实现，待独立验收**（分类：部分实现 / 尚未关闭）
- **Owner**: 待派（独立审查者）
- **已实现的代码路径**:
  - `src/grpc/service.rs:452–480` 成交时按**订单限价**计算预留释放；
  - `service.rs:615–655` 撤单**先转换状态**，再释放预留；
  - `src/fast/risk_engine.rs:358–375` 区分**预留释放**与**实际成交暴露**；
  - `risk_engine.rs:1041–1051` 集中度检查采用 **committed 口径**。
- **尚未完成的验证**:
  1. 多笔同 token、不同限价订单；
  2. 部分成交和价格改善；
  3. 撤单与成交并发；
  4. **拒单状态转换失败时是否仍释放预留**；
  5. 未知身份订单的后续恢复。
- **状态判定**: **不能仅凭上述代码存在就标记 VERIFIED。**

#### B2 / P1-009 未知订单对账与跨重启恢复

- **Status**: 🟡 **部分实现**（分类：部分实现 / 尚未关闭）
- **Owner**: 待派（实施者 + 独立审查者）
- **已实现的代码路径**:
  - `src/fast/order_state.rs:457–501` 识别 in-doubt 订单并进行**唯一绑定保护**；
  - `src/fast/state_sync.rs:1110–1119` 歧义订单保持 unresolved，**不因 TTL 自动释放预留**；
  - `src/bin/server.rs:176–208` 启动时执行匹配；
  - `server.rs:249–260` 未解决订单**阻止 TradingGate 进入 READY**。
- **已知缺口**: `state_sync.rs:1119` 明确记载当前状态**只在内存中，重启后不会恢复**；持久化恢复测试**被延期**。
- **整改要求**:
  1. 明确**是否要求**未知订单跨进程重启持续恢复；
  2. 如果 Design V2 要求持久化，补齐**订单状态和预留状态的持久化**；
  3. 在恢复完成前**保持交易闸门关闭**；
  4. 补充**真实重启恢复测试**。
- **状态判定**: 唯一匹配与 fail-closed 部分已有实现，但**不能认定完整恢复能力已经通过**。
- 关联：`docs/R5B_REVIEW_FINDINGS_2026-10-12.md` §2（现有延期属 **DCR-001 方案 A** 已批准，Human 2026-10-04）；建议补文档注记说明「启动 in-doubt 约束依赖 R2-P2 持久化，当前为空转」。

---

### 【分类整改 Task Group】Round 05 已有实现、待测试验收（优先级 9）

> **本次静态检查中相关源码与测试文件存在；但由于 Rust 测试没有执行、Python 测试收集失败，本次不能独立确认回归测试通过。**
> 后续应**逐项运行对应测试，保留命令、退出码和输出**。

> 📌 **2027-01-01 勘误（Nit-2）**：下表「状态」列为 **2026-10-14 Round 05 独立终审前**的快照 —— Round 05 的 9 项已由独立终审统一升 ✅ **VERIFIED**（🔒 禁止回退）；现行状态见 `BUG_TRACKER.md` §二-G §1。

| 项 | 内容 | 状态 |
|----|------|------|
| R5-001 | 集中度检查 TOCTOU（分母漏计 pending 预留）+ Sell 分支修正 | 已有实现、待验收（09-18 独立审查曾判 ✅ CONFIRMED，仍需补跑门禁） |
| R5-002 | 建议仓位与资本脱节 — MultiSource `_calculate_quantity` | ✅ 已验收 **VERIFIED**（2026-10-14 Round 05 独立终审；见 `BUG_TRACKER.md` §二-G §1「`R5-002 + A8`」——指数饱和 `edge = 1 - exp(-abs(dev)/σ)`、USDC 层 cap 后 `/cost` 转 shares；与 P1-RISK-UNIT-001 **分开追踪，不得合并**） |
| R5-003 | `clean_forecast` 原地修改输入 | 已有实现、待验收 |
| R5-004 | `AdaptiveWeighter` 最小权重语义 | 已有实现、待验收 |
| R5-007 | 权益曲线年化因子硬编码 | 已有实现、待验收 |
| R5-008 | 持仓时间/分组统计用 `token_id` 表匹配 | 已有实现、待验收 |

- **Required Tests**: 逐项运行对应 Rust/Python 测试，**保留命令 + 退出码 + 输出**。
- **关闭条件**: 完整测试门禁通过 + 独立审查确认。

---

### 【测试环境问题】TEST-ENV-002 Rust/Python 门禁未能执行（2026-10-13）

> 分类：**测试环境/依赖一致性问题**，不能直接认定为业务逻辑测试失败。

#### TEST-ENV-002-A Python Protobuf 版本不匹配

- **现象**: 当前运行时 `protobuf 6.33.6`，生成代码要求 `protobuf 7.35.1` → **三个测试模块在收集阶段报错**。
- **后续操作**:
  1. 核对 `requirements.txt` 与 `requirements-dev.txt`；
  2. 按**项目指定版本**重建干净环境；
  3. **不得通过未经授权的依赖升级绕过问题**；
  4. 重新运行完整 Python 测试。
- **Status**: ⬜ OPEN

#### TEST-ENV-002-B Rust 工具链缺失

- **现象**: 本次环境**没有安装 Cargo**，因此未运行 `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`。
- **后续操作**: **必须在指定的 Windows MSVC 环境补跑完整门禁。**
- **Status**: ⬜ OPEN
- ⚠️ 注意既有基线约束：全库 `cargo fmt --check` / `cargo clippy -D warnings` = **PRE-EXISTING BASELINE FAILURE**（非本次引入）；**禁止声称 clippy PASS**，**禁止借整改之名扩大范围清理**。

---

## 阶段一（09-13 授权开工）：Trade 一致性链 P0-013 / P0-014 / P0-015

> 三者耦合，须一起实现。修复顺序：归属 → 接线 → 幂等。

#### P0-013 Trade 归属 attribution

- **Status**: FIXED（09-13：`attribute_order` 归属 + 6 测试全绿）
- **Owner**: Work Buddy
- **Allowed Files**:
  - `polymarket-rust/polymarket-rust/src/fast/market_events.rs`
- **Forbidden**: `strategy_engine/`、`risk_engine.rs`、`executor.rs`、`grpc/service.rs`（本项不改）
- **Required Tests**: `poll_trades` 按 `trader_side` 正确归属（TAKER→taker_order_id / MAKER→maker_orders 内自己的 order）
- **Acceptance**: 不再无条件用 `taker_order_id` 当 `order_id`；`TradeEvent` 携带 `trade_id`/`trader_side`/`owner` 完整 metadata。

#### P0-014 MarketEventPoller → ExecutionService 接线

- **Status**: FIXED（09-13：`consume_trade_events` 接线 + 测试全绿；默认关 `MARKET_EVENTS_ENABLED=1`）
- **Owner**: Work Buddy
- **Allowed Files**:
  - `polymarket-rust/polymarket-rust/src/bin/server.rs`
  - `polymarket-rust/polymarket-rust/src/grpc/service.rs`
- **Forbidden**: `strategy_engine/`、`risk_engine.rs`
- **Required Tests**: 事件 consumer 订阅 `MarketEvent::Trade` → `on_market_trade()` 串起来
- **Acceptance**: 生产级 consumer 存在；默认以环境开关禁用真实轮询（sandbox 无外网），启用后 `poll → Trade → on_market_trade → RiskEngine/OrderState/FillLedger` 闭环。

#### P0-015 Fill 幂等 / 双路重复记账

- **Status**: FIXED（09-13：`FillLedger.claim_trade` + `trade_id` 字段 + 幂等测试全绿）
- **Owner**: Work Buddy
- **Allowed Files**:
  - `polymarket-rust/polymarket-rust/src/fast/fill_records.rs`
  - `polymarket-rust/polymarket-rust/src/grpc/service.rs`
- **Forbidden**: `strategy_engine/`、`risk_engine.rs`（不改 RiskEngine 计算逻辑，仅加幂等去重）
- **Required Tests**: 同一 `trade_id` 重复投递只记账一次；`FillRecord` 以 `trade_id` 为 fill 级 identity，`order_id` 作关联字段。
- **Acceptance**: `on_market_trade` 入口 `atomic dedup(trade_id)`，已处理则忽略。

> ✅ **记账归属决策已定（09-13，伯森先生选方案 X）**：成交记账唯一走路径 B（`on_market_trade`）。路径 A（`place_order`）下单只更新 OrderStore 状态，已移除即时 `on_fill` + `FillLedger.record`。仓位预留由 P0-008 check-and-reserve 解决。

### 阶段二（09-13 授权开工）：资金并发安全 P0-008 ~ P0-012

> 与阶段一衔接：路径 A 不再即时记账后，仓位预留交给 P0-008 原子 check-and-reserve；P0-009 输入校验是风控入口第一道闸；P0-010/011 是 Nonce 并发安全；P0-012 是 Mempool 容量原子。

#### P0-008 Risk check-and-reserve 原子化

- **Status**: FIXED（09-13：`PositionLimits::check_and_reserve` 原子预留 + `release_reserve` 回退 + `post_check` 冲抵预留；`RiskEngine::check_and_reserve` 接入 `place_order`；4 测试全绿）
- **Owner**: Work Buddy
- **Allowed Files**:
  - `polymarket-rust/polymarket-rust/src/fast/risk_engine.rs`
  - `polymarket-rust/polymarket-rust/src/grpc/service.rs`
- **Forbidden**: `strategy_engine/`、`executor.rs`、交易语义 / Risk Model 阈值
- **Required Tests**: `test_check_and_reserve_blocks_second_order` / `test_check_and_reserve_global_limit` / `test_on_fill_converts_reserve_to_filled` / `test_release_reserve_frees_capacity`
- **Acceptance**: 并发下单不会同时通过仓位上限（预检与预留在同一写锁内原子完成）；下单失败/无 FastExecutor 时释放预留；真实成交 `on_fill` 把预留冲抵为 filled。

#### P0-009 Risk 输入校验 NaN/Inf/负值

- **Status**: FIXED（09-13：`validate_order_inputs` 拒绝 notional/qty 的 NaN/Inf/≤0；`RiskConfig::validate` 启动 fail-fast；5 测试全绿）
- **Owner**: Work Buddy
- **Allowed Files**:
  - `polymarket-rust/polymarket-rust/src/fast/risk_engine.rs`
- **Forbidden**: `strategy_engine/`、交易语义
- **Required Tests**: `test_reject_nan_notional` / `test_reject_inf_notional` / `test_reject_negative_notional` / `test_reject_zero_or_negative_qty` / `test_risk_config_validate_invalid`
- **Acceptance**: 风控入口对 NaN/Inf/负值/零数量一律拒单；非法 `RiskConfig` 启动即 panic（fail-fast）。

#### P0-010 Nonce 并发分配原子化

- **Status**: FIXED（09-13：`NonceTracker.next_local` 用 `AtomicU64::fetch_add` 原子递增游标替代「读 max + 写 insert」两步；并发测试 800 nonce 唯一）
- **Owner**: Work Buddy
- **Allowed Files**:
  - `polymarket-rust/polymarket-rust/src/fast/nonce_manager.rs`
- **Forbidden**: `strategy_engine/`、交易语义
- **Required Tests**: `test_nonce_concurrent_allocation_unique`
- **Acceptance**: 多线程并发 `next_nonce()` 各拿唯一 nonce，无重复。

#### P0-011 Nonce 确认语义状态机

- **Status**: FIXED（09-13：`NonceState` 枚举 Allocated/Pending + `HashMap<u64, NonceState>` 替代 `HashSet<u64>`；`mark_pending`/`nonce_state` 新增；分配游标与确认解耦）
- **Owner**: Work Buddy
- **Allowed Files**:
  - `polymarket-rust/polymarket-rust/src/fast/nonce_manager.rs`
- **Forbidden**: `strategy_engine/`、交易语义
- **Required Tests**: `test_nonce_state_machine_transitions` / `test_nonce_out_of_order_confirm_no_skip` / `test_nonce_sync_advances_allocator`
- **Acceptance**: 明确 Allocated→Pending→Confirmed/Failed 状态转换；乱序确认不导致 next_nonce 跳过 pending 或重复已确认。

#### P0-012 Mempool capacity TOCTOU

- **Status**: FIXED（09-13：`PendingOrderTracker::try_submit` 把 capacity check + reservation 合入同一写锁；`submit` 委托 `try_submit`；并发测试 8 线程仅 2 笔成功）
- **Owner**: Work Buddy
- **Allowed Files**:
  - `polymarket-rust/polymarket-rust/src/fast/mempool.rs`
- **Forbidden**: `strategy_engine/`、交易语义
- **Required Tests**: `test_try_submit_atomic_capacity`
- **Acceptance**: 并发 submit 不会突破 per-token/global capacity；锁顺序统一「先 orders 后 counts」避免死锁。

> ✅ **阶段二全部闭环（09-13）**。

### 阶段三（09-13 授权开工）：状态恢复 P0-007B

#### P0-007B full_reconcile 自动恢复

- **Status**: FIXED（09-13：`full_reconcile_with_recovery` + `build_recovery_plan` + `ExecutionService::apply_recovery` + `RiskEngine::sync_position`；15 测试全绿）
- **Owner**: Work Buddy
- **Allowed Files**:
  - `polymarket-rust/polymarket-rust/src/fast/state_sync.rs`
  - `polymarket-rust/polymarket-rust/src/fast/risk_engine.rs`（仅加 `sync_position` 对账重建，不改 Risk Model 阈值）
  - `polymarket-rust/polymarket-rust/src/grpc/service.rs`
  - `polymarket-rust/polymarket-rust/src/bin/server.rs`
- **Forbidden**: `strategy_engine/`、交易语义 / Risk Model 阈值 / 资金控制逻辑
- **Required Tests**: `test_build_recovery_plan_*`（成交/非成交/仓位重建/unresolved）+ `test_classify_vanished_order_*` + `test_sync_position_*` + `test_apply_recovery_*`
- **Acceptance**: `full_reconcile` 从「只检测」升级为「检测 + 自动恢复」——消失订单通过 `/data/trades` 分类终态（Filled → 补记 fill；NonFilled → 标记终态），仓位差异以远端为权威重建；trades 拉取失败时消失订单进入 unresolved 保持 FAIL-CLOSED；启动 + 后台 30s 循环均应用恢复，恢复后复核对账驱动 TradingGate。

---

### 阶段四（09-23 伯森先生授权开工）：Round 05 代码整改（9 项）

> 授权来源：伯森先生 09-23 逐条整改指令（P0×1 + P1×4 + P2×4）。
> 红线不变：**不得改交易语义 / 改 RiskConfig 阈值含义 / 改聚合器或 gRPC 契约 / 大规模重构 / 触碰 cold_wallet 与签名算法标准实现**。
> 通用 Allowed：仅改下列各条指定文件 + 对应测试。通用 Forbidden：上述红线全部适用。
> 通用验收锚点：`cargo clippy --all-targets` 0 error；`cargo test` 全绿；`python -m pytest -q` 全绿。

#### R5-001（P0）集中度检查 TOCTOU — 分母漏计 pending 预留

- **Status**: ✅ **CONFIRMED**（09-18 独立审查，见 `docs/CONSENSUS_ROUND05_R5-001_R5-009.md`）；实现（09-23 分母统一）+ Sell 分支修正与测试重做（09-18）均通过独立审查
- **Owner**: OpenCode
- **Allowed Files**: `polymarket-rust/polymarket-rust/src/fast/risk_engine.rs`
- **Forbidden**: `strategy_engine/`、`RiskConfig` 阈值含义、`ConcentrationChecker` 判定语义
- **改法**: `PositionLimits` 新增 `committed_total()`（`notional + reserved` 全市场求和）；`check_concentration` 分母改用 committed 口径，统一「要么全含 reserved、要么都事后加」，禁止混用（`check_and_reserve` 已预留 → 不重复加 notional；`pre_check` 未预留 → 补本单 notional）。
- **Required Tests**: 新增「预留下单 A 后下单 B，集中度校验必须计入 A 的 pending 额度」回归测试；既有 `test_check_and_reserve_concentration_failure_rolls_back` 保持全绿。
- **Acceptance**: clippy 无新增告警；新增测试通过；cargo test 全绿。
- **Sell 分支修正（09-18，伯森先生指令「P0 必须先修」）**: 上项引入 `check_concentration(..., already_reserved)` 后，`check_and_reserve` 对 **Sell 也硬编码 `true`**（Buy 才预留）→ `future_total` 漏算 Sell 本单 notional，与 `pre_check(.., false)` 口径不一致，集中度门禁/比率被低估。改法：`already_reserved = matches!(side, Side::Buy)`。🔧 FIXED（待独立判 VERIFIED）。
- **测试重做（09-18，独立审查要求「测试必须只因 concentration 失败」）**:
  - `test_sell_concentration_rejected_without_position_limit_breach`（Test A）：构造 `max_position=5000 / committed=9900 / Sell 200` → **Position Limit PASS + Global PASS**，仅 |committed| 加本单跨过 `2×max` 门禁后 `new_market/future_total = 3800/10100 ≈ 37.6% > 30%` → 拒；并断言错误信息含 `集中度限制`、**不含** `仓位硬限制`/`全局暴露限制`（旧测试因 over-limit 构造无法证明失败原因）。
  - `test_sell_concentration_failure_does_not_release_existing_reserve`（Test B）：已有 Buy 预留 500，Sell 集中度失败后 `committed_total` **不变**（回滚仅 Buy 分支，不误释放）。
  - Buy rollback 保持（Test C：`test_check_and_reserve_concentration_failure_rolls_back`）。
  - **Test D（mutation）**：`already_reserved = matches!(side, Buy)` → Test A/B PASS；临时改 `true` → **A/B 均 FAILED**（已验证）；恢复后全绿。
- **完成标准核对**：[1]逻辑正确 ✅ [2]Sell 仅因 concentration 失败 ✅ [3]mutation 捕获旧 Bug ✅ [4]Buy rollback ✅ [5]Sell 不误释放 ✅ [6]Rust 全量 `338 + 4 + 18 + 1` 全绿 ✅。
  - [7] `cargo fmt --check`：**R5-001 授权文件 `risk_engine.rs` rustfmt 干净**；但**全库** `cargo fmt --check` 失败于**预存**文件（`server.rs`/`fill_records.rs`/`market_events.rs`/`mempool.rs`/`nonce_manager.rs`/`order_state.rs`/`state_sync.rs`/`service.rs`/`tests/*`）——非 R5-001 引入，按「仅改授权范围」**不擅自全库 rustfmt**。
  - [8] `cargo clippy -D warnings`：失败于 **20 个预存残留**（8× `non_snake_case` serde JSON 字段名 `apiKeys`/`orderType`/`orderID`/`errorMsg`/`makingAmount`/`takingAmount` 等、`very complex type`、`Err`-variant 过大）——**R5-006 已记录为 JSON 契约不可改名**；修它属越权/破坏契约。
  - → [7]/[8] **受预存基线阻断**，需单独授权（全库 fmt 或显式 `#[allow]` 白名单）方能满足；**本任务不擅自处理**。

#### R5-002（P1）建议仓位与资本脱节 — MultiSource `_calculate_quantity`

- **Status**: 🔧 **FIXED（09-18，待独立审查）** — V3 授权实施完成，commit `a2dde81`；报告 `docs/R5-002_IMPLEMENTATION_REPORT.md`。📌 **2027-01-01 勘误**：「待独立审查」为 09-18 当时状态 —— 该项已于 2026-10-14 由 Round 05 独立终审判定 ✅ **VERIFIED**（见 `BUG_TRACKER.md` §二-G §1「`R5-002 + A8`」，🔒 禁止回退）；实际实施公式见下方「改法」行的 2027-01-01 勘误。
  - 公式：`edge=1−exp(−|market_dev|/σ)`（σ=`DeviationTracker.stats()` **残差σ**，非 z）；`advisory_notional=base_capital×kelly_fraction×edge`；**USDC cap** 后 `/cost` 得 shares；无效 σ/cost/参数→0
  - 资本：`AggregatorParams.from_env()`（`AGG_*` 唯一读取点）→ 装配注入 `MultiSourceStrategyParams`（策略内无 `os.getenv`）
  - 测试：T1–T12；`pytest` **123 passed**；mutation 捕获（线性 edge → 5 测试 FAILED）
  - **未修改** `risk_gate.py`/`risk_engine.rs`/`PositionSizer`/`Aggregator` final sizing/proto/Rust
  - **E4**（Python/Rust `max_position_per_market` 双权威 + Python risk_gate 单位非 USDC）按 V3 §1 **剥离**，建议另立 P1 Finding
- **Owner**: OpenCode
- **Allowed Files**: `strategy_engine/strategies/multi_source.py`、`strategy_engine/config.py`（仅新增 MultiSource 参数字段）、`test_multi_source.py`
- **Forbidden**: 改 `max_position_per_market` 硬顶语义；改其他策略；改聚合器 Kelly 实现
- **改法**: 📌 **2027-01-01 勘误 —— 本行为历史设计稿，已被实际实施取代（勿按此理解当前代码）**：`MultiSourceStrategyParams` 增加 `kelly_fraction`（默认 0.25）、`base_capital`（默认 1000.0，与 `.env` AGG_* 对齐）；`_calculate_quantity` 改为 `kelly_fraction × base_capital × 价差优势系数`，`cap = min(结果, max_position_per_market)`。**实际实施**（`strategy_engine/strategies/multi_source.py:443-446`、`:476-484`）为指数饱和 `edge = 1 - exp(-|market_dev| / dev_scale_sigma)`（σ = 残差标准差，非 z）、`advisory_notional = base_capital × kelly_fraction × edge`、**USDC 层** `cap = min(advisory_notional, max_position_per_market)` 后 `/cost` 得 shares；参数名沿用 `kelly_fraction`/`base_capital`，但「价差优势系数」**非线性**。状态以 `BUG_TRACKER.md` §二-G §1（`R5-002 + A8` VERIFIED）为准。
- **Required Tests**: `test_multi_source.py` 断言金额受资本约束、同 dev_sigma 下不随 market_dev 线性飙升。
- **Acceptance**: pytest 全绿。

#### R5-003（P1）clean_forecast 原地修改输入

- **Status**: 🔧 FIXED（09-23：方案 A `copy.deepcopy` 兑现不可变契约；新增 `test_cleaning.py` 2 用例）
- **Owner**: OpenCode
- **Allowed Files**: `weather_data_ingestion/cleaning.py`、`test_cleaning.py`（或新增用例）
- **Forbidden**: 改清洗数值语义
- **改法**: 方案 A（推荐）——`clean_forecast` 先 `copy.deepcopy(forecast)` 再清洗并返回新对象，兑现「不修改原始对象」契约；核对 `pipeline.py`/回测/`strategy_engine` 调用点语义一致。
- **Required Tests**: 断言 `clean_forecast(f) is not f` 且原对象字段不变。
- **Acceptance**: pytest 全绿。

#### R5-004（P1）AdaptiveWeighter 最小权重语义

- **Status**: 🔧 FIXED（09-23：归一化后再抬升 + 超量按比例扣回；+2 测试含不可行退化）
- **Owner**: OpenCode
- **Allowed Files**: `strategy_engine/ensemble_fusion.py`、`test_ensemble_fusion.py`
- **Forbidden**: 改 Brier/衰减公式
- **改法**: 先常规归一化得 `w_i`，再 `max(w_i, min_weight)`，二次归一化到 1；若多下限互斥致总和 > 1，按比例缩减超下限源的超量保证和 = 1。
- **Required Tests**: 3 源、`min_weight=0.1`，断言任一源权重 ≥ 0.1 且总和 = 1；覆盖边界。
- **Acceptance**: pytest 全绿。

#### R5-005（P1）私钥/密码未零化

- **Status**: 🔧 FIXED（09-23：`zeroize = "1"`；`decrypt` 返回 `Zeroizing<String>`，`encrypt`/`decrypt` 的 pk_bytes/derived_key/plaintext 均 `Zeroizing`；wallet 13 测试全绿）
- **Owner**: OpenCode
- **Allowed Files**: `polymarket-rust/polymarket-rust/Cargo.toml`（加 `zeroize = "1"`）、`src/wallet/keystore.rs`、`src/wallet/manager.rs`、`src/fast/hot_wallet.rs`（仅零化缓冲，不改签名算法）
- **Forbidden**: 改 PBKDF2 迭代/AES-256-GCM 算法、改 cold_wallet、改签名标准实现
- **改法**: `decrypt` 返回 `Zeroizing<Vec<u8>>`（或签名路径内以 `Zeroizing<Vec<u8>>` 承载私钥字节）；`encrypt` 的 `pk_bytes`/`derived_key` 用 `Zeroizing`；密码参数可保持 `&str`。
- **Required Tests**: cargo test 全绿；代码审查确认签名流程私钥不在非 Zeroizing 缓冲长期存活。
- **Acceptance**: cargo test 全绿。

#### R5-006（P2）clippy 门禁修复

- **Status**: 🔧 FIXED（09-23：`cargo clippy --all-targets` **0 error**；警告 82→23。`approx_constant` 用 PI 断言消除；`field_reassign_with_default` 全改结构体初始化；2 处 `await_holding_lock`（uma_monitor/daemon）改为 await 前释放锁；清理 unused/needless_borrow/casts 等。**残留 23 警告**：8 处 serde API 字段名 `non_snake_case`（JSON 契约，不可改名）、never-read/dead-code、complex type、too many args、is_empty 建议——均非资金类，记录在案）
- **Owner**: OpenCode
- **Allowed Files**: `polymarket-rust/polymarket-rust/src/**`（仅 clippy 整改）
- **Forbidden**: 借 clippy 之机改业务语义/阈值
- **改法**: `client.rs` 测试字面量改用 `std::f64::consts::PI` 消除 2 个 `approx_constant` error；`field_reassign_with_default` 改 `Struct { field, ..Default::default() }`；`uma_monitor.rs` 2 处 `await_holding_lock` 在 await 前 drop guard；清理 unused。
- **Required Tests**: `cargo clippy --all-targets` 0 error；`cargo test` 全绿。
- **Acceptance**: clippy 0 error；残留警告记录。
- **撤回（09-18，伯森先生指令）**: `daemon.rs` 启动预检 `rpc.check_health_all().await;` **撤回到 `let _ = rpc.check_health_all();`**（不 await），除非另行明确授权。该处不属 clippy 必修项；撤回后 `cargo test` 仍 `337+4+18+1` 全绿。若后续 clippy 因 `let_underscore_future` 报错，须先取得授权再处理。

#### R5-007（P2）权益曲线年化因子硬编码

- **Status**: 🔧 FIXED（09-23：`_resolve_periods_per_year` 由 `total_hours / len(equity_curve)` 反推；+1 测试验证 Sharpe 按采样粒度 √缩放）
- **Owner**: OpenCode
- **Allowed Files**: `strategy_engine/backtest/metrics.py`、`test_backtest.py`
- **Forbidden**: 改收益率序列定义
- **改法**: `calculate()` 依据 `total_hours / len(equity_curve)` 反推实际采样间隔换算 `periods_per_year`，或加参数由调用方传入。
- **Required Tests**: 若断言 Sharpe 需随新口径核对期望值。
- **复审纠正（09-18，伯森先生）**: 确认 `total_hours` 生产定义 = **回测窗口首尾跨度**（`engine.py`：`events[0].deadline-48h → events[-1].deadline+1h`），**非** equity 曲线首尾；且 n 个点只有 **n-1** 个间隔。旧口径 `total_hours / len(equity_curve)` 分母错误（混用窗口/曲线 + 把 n 当间隔数），会低估间隔、放大年化。**纠正**：`_resolve_periods_per_year` 改为**优先由真实 `EquityPoint.timestamp` 反推** `interval=(last-first)/(n-1)`，时间戳不可用时回退 `total_hours/(n-1)`。测试改为 timestamp-based：`test_sharpe_annualization_follows_sampling`（1h vs 6h → √6）、`test_periods_per_year_uses_real_timestamps_not_total_hours`、`test_periods_per_year_fallback_uses_n_minus_1`；鉴别力验证：改回旧口径 3 测试必 FAILED。全量 pytest `111 passed`。
- **Acceptance**: pytest 全绿。

#### R5-008（P2）持仓时间/分组统计用 token_id 表匹配

- **Status**: 🔧 FIXED（09-23：改为按 token 维护 OPEN 队列 FIFO 配对，一一对应；+1 测试同 token 两次开平）
- **Owner**: OpenCode
- **Allowed Files**: `strategy_engine/backtest/metrics.py`、`strategy_engine/backtest/models.py`（如需加批次字段）、`test_backtest.py`
- **Forbidden**: 改交易记录语义
- **改法**: 为 `TradeRecord` 增加唯一 `batch_id`/`order_id`（OPEN 与对应 SETTLE 共享）按批次配对；或按时间序 FIFO 匹配同 token 的 OPEN↔CLOSE 保证一一对应。
- **Required Tests**: 同 token 多次开平场景下持仓时间/胜率统计正确。
- **Acceptance**: pytest 全绿。

#### R5-009（P2）假健康检查

- **Status**: ⛔ **BLOCKED — ENVIRONMENT**（09-18 独立审查：设计通过，等待真实 Docker Runtime Evidence；本环境无 Docker）。代码侧已 FIXED（09-23 探测 + 09-18 方案1 entrypoint 保持 Up）；**不得再改代码**（除非新 Finding）
- **Owner**: OpenCode
- **Allowed Files**: `docker-compose.yml`（app 段 healthcheck）
- **Forbidden**: 改服务依赖/网络语义
- **改法**: 改为真实探测（HTTP/gRPC 就绪端点，或进程存活 + 心跳输出），参照 polymorph 段 `nc -z localhost 50051`。
- **Required Tests**: `docker compose config` 合法；app 失活时 healthcheck 转 unhealthy。
- **Acceptance**: compose 配置合法。
- **补充复审（09-18，伯森先生）**: 实机验收要求 `docker compose config/up` + 停 `market_discovery` 后 3 次 healthcheck 转 `unhealthy`。**本环境无 Docker**（无 `docker.exe` / Docker Desktop / WSL 发行版）→ **真实 Docker 验收 BLOCKED**。静态复核：healthcheck 谓词**正确**（`p` 为每个进程的 argv 列表，`b'-m' in p and b'market_discovery' in p` 成立；不误匹配自身）；`polymarket-rust/Dockerfile` 已装 `netcat-openbsd`。
- **行为修正（方案 1）**: 原 daemon 监督在子进程退出时 `exit 1` + `restart: unless-stopped` → 容器直接重启，healthcheck 来不及转 `unhealthy`。`docker-entrypoint.sh` daemon 分支改为**子进程退出后保持容器 Up**（仅记录一次告警），使 healthcheck 能累积 3 次转 `unhealthy`。`bash -n` 语法通过。**真实 Docker 验收仍需在有 Docker 的主机执行**（runbook 见对话/交付说明）。
- **运行手册（09-18）**: 新增 `docs/DEPLOY_HEALTHCHECK_RUNBOOK.md`——明确「Up ≠ Healthy」、healthcheck 检查真实 `market_discovery` 进程且不误匹配其他 python 模块、`retries=3` 由 Docker 负责、**unhealthy 不自动重启**（单机 Compose 由人工 `docker compose restart app` 处置）、真实 Docker 5 步验收、信号处理静态核验。

---

### 阶段六（2026-10-14 授权开工）：Round 06 双 AI 共识缺陷与上下游全链路整改（R6-G1 ~ R6-G3）

> **授权来源**：冯·诺伊曼（2026-10-14 指令：剔除过时重复项，核心层与上游同步解决）。
> **通用红线（Forbidden）**：
> 1. 严禁返工已 `VERIFIED` 的历史任务（`P0-002` 密码读取、`P0-004` `claim_or_retry`、`R5-001` 集中度公式、`R5-002` MultiSource `_calculate_quantity` 公式、`ENV-001` pytest 配置）。
> 2. 严禁修改 `RiskConfig` 阈值定义、冷钱包与 EIP-712 签名标准实现、gRPC `polymarket.proto` 消息结构。
> 3. 实施者（OpenCode）完成后仅可将状态置为 `FIXED` 并附 `git diff` + 测试输出，**不得自行标记 `VERIFIED` 或 `CLOSED`**。
>
> **统一编号说明**（与 `BUG_TRACKER.md` §二-G 对齐，双向一致）：
>
> | 本文档「关联编号」 | 统一编号 | 说明 |
> |-------------------|---------|------|
> | `P0-BUYNO-001` | **P0-BUYNO-001** | 原名保留（已符合 `P0-<域>-<NNN>` 约定） |
> | `P1-RISK-UNIT-001 (B3)` | **P1-RISK-UNIT-001** | 再登记，沿用既有编号 |
> | `P0-GAMMA-001` | **P0-GAMMA-001** | 原名保留 |
> | `P0-FORECAST-001` | **P0-FORECAST-001** | 原名保留 |
> | `P1-B1-LATEFILL` | **P1-RISK-015** | ⚠️ `B1` 不得单独作 Finding ID（已表 Round 05 设计批次 B1）；本项为 B1 二审追加发现 |
> | `P1-B2-INDOUBT` | **P1-CONSIST-016** | ⚠️ 同理，`B2` 为 Round 05 设计批次 B2；本项为 B2 二审追加发现 |
> | `A3 (Gap G8)` | **A3 / P1-011** | A3 即 `阶段五` 的 A3 游标分页项；`G8` 为 Round 04 候选任务组的 Mempool/Nonce 潜伏缺陷分组 |
>
> 📌 状态同步口径：本节仅登记 `TODO` / `FIXED`；`VERIFIED` / `CLOSED` 由非实施者判定并回写 `BUG_TRACKER.md` §二-G。

---

#### R6-G1（P0/P1）Python `BUY_NO` 概率/定价链路修复与 `RiskGate` USDC 单位统一

- **Status**: ⬜ TODO（已授权）
- **Owner**: OpenCode
- **关联编号**: `P0-BUYNO-001`、`P1-RISK-UNIT-001 (B3)`
- **Allowed Files**:
  - `strategy_engine/strategies/multi_source.py`
  - `strategy_engine/strategies/forecast_deviation.py`
  - `strategy_engine/strategies/nowcast_correction.py`
  - `strategy_engine/strategies/historical_statistical.py`
  - `strategy_engine/aggregator/position_sizer.py`
  - `strategy_engine/aggregator/models.py`
  - `strategy_engine/aggregator/aggregator.py`
  - `strategy_engine/aggregator/risk_gate.py`
  - `strategy_engine/grpc_bridge/converter.py`
  - `test_aggregator.py`、`test_multi_source.py`
- **Forbidden**:
  - 不得修改 `multi_source.py:_calculate_quantity` 的 R5-002 饱和公式；
  - 不得修改 `proto/polymarket.proto`。
- **改法**:
  1. **内部概率与市场价口径统一为 YES 参考系**：策略输出 `TradingSignal` 时，`target_price` 统一表示模型预测的 $P(\text{YES})$，`market_price` 统一表示当前市场的 $P_{\text{mkt}}(\text{YES})$（即 `market.implied_probability` / `yes_price`），消除上游传 `no_price`、下游再算 `1 - price` 的二次取反 Bug。
  2. **修复 `PositionSizer._kelly` 的 `BUY_NO` 胜率**：在 `BUY_NO` 分支中，单位成本 `cost = 1.0 - price`，赔率 `b = price / (1.0 - price)`，获胜概率必须设为 `p_win = 1.0 - p`（即 $P(\text{NO})$），失败概率 `q_lose = p`。
  3. **区分公平概率与执行限价/成本**：在 `AggregatedOrder` 中提供 `unit_cost_usdc` 与 `execution_target_price` 属性（`BUY_YES` 时为 `market_price` / `target_price`；`BUY_NO` 时为 `1 - market_price` / `1 - target_price`）。在 `grpc_bridge/converter.py` 转 gRPC 下单请求时，使用对应方向 token 的真实目标限价。
  4. **统一 `RiskGate` 后检查为 USDC Notional**：在 `risk_gate.py` 的 `_check_position_limit` 和 `_check_global_exposure` 中，使用 `order_notional = order.quantity * order.unit_cost_usdc`（USDC），并验证价格合法性（`NaN/Inf/<=0` 时 Fail-Closed 拦截）；单市场持仓优先读取 `state.get_position_notional(token_id)`；`_check_daily_loss` 边界由 `<` 修正为 `<=`。
- **Required Tests**:
  - `test_kelly_buy_no_realistic`：给定 $P(\text{YES})=0.20$、市场 $P_{\text{mkt}}(\text{YES})=0.55$、`direction=BUY_NO`，断言 `f_star > 0` 且计算出正数 `quantity`。
  - `test_risk_gate_uses_usdc_notional_not_shares`：给定 `max_position_per_market=500 USDC`，已持仓 `200 USDC`，新增买入 `400 shares @ $0.50`（即 `200 USDC`），总暴露 `400 USDC <= 500 USDC` 应 **PASS**（旧逻辑 `200 + 400 = 600 > 500` 会误拒）。
  - `test_risk_gate_buy_no_notional_uses_no_cost`：验证 `BUY_NO` 时按 `quantity * (1 - yes_price)` 计算风控敞口。
- **Acceptance**: `python -m pytest -q` 全绿。

---

#### R6-G2（P0）上游市场发现 Gamma JSON 解析加固与气象指标概率化防线

- **Status**: ⬜ TODO（已授权）
- **Owner**: OpenCode
- **关联编号**: `P0-GAMMA-001`、`P0-FORECAST-001`
- **Allowed Files**:
  - `market_discovery/models.py`
  - `market_discovery/gamma_client.py`
  - `strategy_engine/strategies/forecast_utils.py`
  - `test_market_discovery.py`
- **Forbidden**: `polymarket-rust/`、策略核心公式。
- **改法**:
  1. **Gamma 字段兼容解析**：在 `market_discovery/models.py` 中支持 `outcomes`、`clobTokenIds`（及 V2 `positionIds` 回退）为 JSON 字符串（`json.loads`）或原生列表；严格按 `"YES"` / `"NO"` 文本标签对齐 token_id，禁止盲目假设下标 0 为 YES。
  2. **禁止实盘静默回退 Mock**：在 `gamma_client.py` 中增加 `allow_mock_fallback: bool` 控制（默认从环境变量读取，生产/实盘模式下为 `False`），当 API 请求或解析失败且禁止 fallback 时，显式抛出异常或返回空并打印 `ERROR` 告警，绝不静默生成假市场。
  3. **气象指标 `[0, 1]` 概率守卫**：在 `forecast_utils.py:extract_probability` 中，确保返回值严格处于 `[0.0, 1.0]` 概率空间；若提取的是温度/风速等未完成阈值概率化转换的原始物理量（或超出 `[0, 1]`），必须通过阈值正态 CDF/Sigmoid 映射为概率，若无阈值上下文则返回 `None` 跳过该市场（Fail-Closed），严禁把摄氏度/风速数值直接当作概率返回。
- **Required Tests**:
  - `test_gamma_parses_json_string_outcomes_and_tokens`：用官方 JSON 字符串格式 `'["Yes", "No"]'` 与 `'["tok_yes", "tok_no"]'` 验证解析成功。
  - `test_gamma_no_silent_mock_when_disabled`：验证 `allow_mock_fallback=False` 时 API 异常不产生 Mock 市场。
  - `test_extract_probability_always_in_unit_interval`：验证 `extract_probability` 对任意事件类型只返回 `None` 或 `[0.0, 1.0]` 内的浮点数。
- **Acceptance**: `python -m pytest -q` 全绿。

---

#### R6-G3（P1）Rust 执行层 `B1` 迟到成交防双释、`B2` 已成交 In-Doubt 解绑与 `A3` 游标编码

- **Status**: ⬜ TODO（已授权）
- **Owner**: OpenCode
- **关联编号**: `P1-B1-LATEFILL`（统一编号 **P1-RISK-015**）、`P1-B2-INDOUBT`（统一编号 **P1-CONSIST-016**）、`A3 (Gap G8)`（＝ A3 / P1-011）
- **Allowed Files**:
  - `polymarket-rust/polymarket-rust/src/fast/order_state.rs`
  - `polymarket-rust/polymarket-rust/src/fast/state_sync.rs`
  - `polymarket-rust/polymarket-rust/src/grpc/service.rs`
  - `polymarket-rust/polymarket-rust/src/bin/server.rs`
- **Forbidden**: `strategy_engine/`、`RiskConfig` 阈值、签名与钱包模块。
- **改法**:
  1. **`B1` 防止取消后迟到成交二次释放预留**：
     - `OrderStore::apply_fill_by_exchange_order_id` 改为返回 `Option<(OrderState, f64)>`（即 `(更新后状态, 本次实际扣减的 remaining_size 增量 actual_delta)`）；
     - 若订单已处于 `Cancelled / Rejected / Expired / Filled` 终态，状态保持不变（不倒退）且 `actual_delta = 0.0`；
     - `service.rs::on_market_trade` 先调用该方法拿到 `actual_delta`，仅按 `actual_delta * st.limit_price` 计算 `reserve_release`，杜绝已取消订单再次释放预留偷扣其他挂单额度。
  2. **`B2` 支持已立即成交的 In-Doubt 订单通过 `/data/trades` 对账解绑 + 时间戳容差**：
     - 在 `state_sync.rs` 的 `fingerprint_match` 中，将 `created_at` 严格相等改为 `rc.abs_diff(local.created_at) <= 60`（60 秒容差）；
     - 若 `in_doubt` 订单在 `remote_open_orders` 中未命中，继续在本次对账已拉取的 `remote_trades` 中按 `client_order_id` 或唯一指纹匹配：若唯一命中成交记录，则将其绑定 `exchange_order_id` 并通过恢复计划触发成交入账与预留冲抵，不再永久滞留 `unresolved` 锁死 `TradingGate`。
  3. **`A3` 分页 Cursor URL 编码**：
     - 在 `state_sync.rs` 的 `fetch_positions`、`fetch_open_orders`、`fetch_trades` 中，对 `next_cursor` 做百分号编码（Percent-Encoding，处理 `=`、`+`、`/`），确保 HTTP 请求 URL 与 L2 HMAC 签名路径严格一致。
- **Required Tests**:
  - `test_b1_late_fill_after_cancel_does_not_double_release_reserve`：挂单 A（reserve 60）与挂单 B（reserve 40）同 token；A 先 `cancel` 释放 60（剩余总预留 40），随后收到 A 的迟到 `TradeEvent`，断言总预留仍为 40（不误扣 B 的预留），且 A 状态不倒退。
  - `test_b2_in_doubt_filled_immediately_resolved_via_trades`：构造 `in-doubt` 订单不在 `open_orders` 但出现在 `remote_trades`，断言成功解绑并释放预留，`unresolved == 0`。
  - `test_b2_fingerprint_allows_timestamp_drift_within_tolerance`：本地与远端 `created_at` 相差 5 秒仍唯一匹配成功。
  - `test_a3_pagination_cursor_url_encoded_in_l2_signature`：含 `=` 与 `/` 的 Base64 游标正确编码并完成翻页。
- **Acceptance**: `cargo test` 全绿；`cargo clippy --all-targets` 0 error。

> ⚠️ **门禁前置提醒**：本组含 Rust 测试，须在 Windows MSVC 环境执行——
> `PROTOC=C:/Users/32389/tools/protoc/bin/protoc.exe cargo test --target x86_64-pc-windows-msvc`。
> 另注意已知基线约束：全库 `cargo fmt --check` / `cargo clippy -D warnings` = **PRE-EXISTING BASELINE FAILURE**（非本次引入）；**禁止声称 clippy PASS**，**禁止借本组之名扩大范围清理 baseline lint**。

---

### 阶段七（2026-10-14 派发实施 / 2026-10-15 登记）：数据库预备工程（DB-001 ~ DB-010）

> **授权来源**：伯森先生《数据库预备工程（Trading Database Preparation）》任务书（2026-10-14 派发）。
> **性质**：**P1 架构准备任务**（⚠️ 不代表已有 Bug 的 P1 等级）；**不改变 🔴 `LIVE NO-GO` 裁决**。
> **实施背景**：OpenCode Go 额度暂时耗尽，本轮由 **WorkBuddy** 承接；**不代替原有交易代码审计与 Bug 修复任务**（Round 05/06 仍为当前主线）。
> **目标**：为交易记录持久化、历史回测、Dashboard 与多平台扩展做准备。
>
> **任务书原文状态**：待执行 / 未验证。
> **实际状态（实施者自报，2026-10-14）**：文档 / Migration / 独立测试均已产出，独立 PG 测试 **31 passed / 0 failed**；
> 按协议 **实施者不得自行标记 `VERIFIED` / `CLOSED`**，故 DB-001~DB-010 一律记为 **`FIXED`（待非实施者判定）**。
>
> **通用红线（Forbidden，逐条沿用任务书执行约束）**：
> 1. 前期以只读审查、设计文档、独立 SQL 和测试为主。
> 2. 未经单独授权，**不修改交易核心代码**，**不改变交易语义 / `RiskConfig` 阈值 / 既有接口**（含 gRPC `polymarket.proto`）。
> 3. **不连接生产数据库执行迁移**，**不启用未经验证的实盘持久化**。
> 4. **数据库不得成为同步下单链路的无限等待依赖**（异步事件总线 + 有界队列 + spill 落盘）。
> 5. 所有设计假设、未验证事项及发现的问题**必须单独标注**（设计文档 §6/§7/§8）。
>
> **状态口径**：本节仅登记 `TODO` / `FIXED`；`VERIFIED` / `CLOSED` 由非实施者判定并回写。

| 编号 | 内容 | 状态 | 证据 / 产出 |
|---|---|---|---|
| **DB-001** | 只读审查 `OrderStore` / `FillLedger` / `OrderState` / `RiskEngine` / Settlement-PnL / Python 策略模块 | 🟦 **FIXED** | `docs/design/trading_database_design.md` §1.1（含 file:line 证据表） |
| **DB-002** | 整理现有数据模型、字段来源与待持久化事件 | 🟦 **FIXED** | `docs/design/trading_database_field_mapping.md`（逐字段追溯） |
| **DB-003** | 设计 PostgreSQL Schema、主键、外键、唯一约束及索引 | 🟦 **FIXED** | 设计文档 §4 + `db/migrations/0001_init.up.sql` |
| **DB-004** | 设计 10 张核心表（signals / forecast_runs / markets / orders / fills / positions / settlements / pnl_records / risk_events / system_events） | 🟦 **FIXED** | 16 表（10 核心 + 6 辅助：market_tokens、signal_order_links、order_events、accounting_effects、reconciliation_runs、schema_migrations） |
| **DB-005** | Rust/Python 字段映射及 `signal_id → order_id → fill_id → settlement_id` 关联机制 | 🟦 **FIXED**（含 1 项缺口已标注） | 映射文档 + 设计文档 §D-3；⚠️ `AggregatedOrder` 当前**不带 signal_id 列表**（C-3） |
| **DB-006** | 独立 SQL Migration 与回滚方案 | 🟦 **FIXED** | `db/migrations/0001_init.up.sql` / `.down.sql` / `CHECKSUMS.txt` / `README.md` |
| **DB-007** | 幂等、部分成交、重复事件、故障恢复测试 | 🟦 **FIXED** | `db/tests/test_trading_schema.py`：**31 passed / 0 failed**（嵌入式 PG 17.11） |
| **DB-008** | 异步持久化、重试、重启恢复与状态对账方案 | 🟦 **FIXED**（仅设计，未实施） | 设计文档 §D-5 + `docs/design/trading_database_integration_plan.md` §4 |
| **DB-009** | 审查数据库设计与现有交易架构的兼容性 | 🟦 **FIXED**（待独立审核确认） | 设计文档 §D-5b（与 G1-001 v7 对齐）+ §6 C-1~C-6 + §7 V-1~V-5 |
| **DB-010** | 后续 Rust/Python 集成计划 | 🟦 **FIXED**（未实施，需另行授权） | `docs/design/trading_database_integration_plan.md`（I-0 ~ I-5） |

**Allowed Files（本轮仅新增，未改动任何既有文件）**：
`docs/design/trading_database_design.md`、`docs/design/trading_database_field_mapping.md`、
`docs/design/trading_database_integration_plan.md`、`db/**`（migrations + tests）。

**Required Tests（DB-007，已执行）**：
```
C:\Users\32389\.workbuddy\binaries\python\envs\default\Scripts\python.exe -m pytest db/tests -v
→ 31 passed in ~32s（一次性嵌入式 PostgreSQL 17.11，数据落系统临时目录，不连真实库）
```
覆盖：16 表齐全 / 全部时间列 `TIMESTAMPTZ` / down 回滚干净 / 订单 claim 唯一 / `exchange_order_id` 部分唯一 /
`trade_id` 幂等（含空 `trade_id` 放行口径）/ 预报重复拉取 / 事件重放 / signal→order→fill→settlement→effect→pnl 全链 /
部分成交→全成 / 撤单 / CHECK 约束 / **I2 恰一笔 effect** / **D1 crash-before-COMMIT 回滚后重试** /
冲突拒绝不改写 / **I1 按日可重建** / 迟到结算归属 `settlement_ts` 日 / PnL 幂等 / 本地+远端持仓共存 / 熔断事件 / 对账告警 / 恢复扫描。

**Acceptance（对照任务书完成标准）**：
- ✅ 设计与现有代码兼容：`OrderStateStatus` / `FillStatus` / `compute_pnl` 口径 / `PositionEntry` 逐字段核对；与 G1-001 v7 `SettlementRecord`+`AccountingEffect` 逐字段对齐。
- ✅ 唯一性、幂等、关联、恢复机制有明确方案（与内存机制一一对应，见设计文档 §D-4）。
- ✅ SQL 已在独立测试环境验证（31 passed）。
- ✅ 未实现功能均标注状态：`settlement_id` 未经 POC-3 前**禁止生产写入**；DB 定位为**审计副本**，不参与重启恢复。
- ⚠️ **诚实声明**：完成设计 ≠ 完成数据库集成，更 ≠ 交易记录已实现持久化。**当前无任何生产写入路径。**

**依赖与优先级**：优先级 **P1（架构准备）**；前置 = DB-001（已完成）；后续依赖 = 数据库接入、持久化故障恢复、对账、Dashboard 数据接口（见 integration_plan I-0~I-5）。

**⚠️ 两项待决冲突（需伯森先生裁决，本轮未擅自处理）**：
1. **`DCR-001` 方案 A 冲突**：方案 A 冻结「B2 不支持跨重启、不新增持久化文件」；本数据库为新的独立持久层。若未来让 DB 参与重启恢复（方案 B 化），须**先立 DCR 修订案并经 Human 批准**（设计文档 C-4）。
2. **`HA-006` 持久化选型未冻结**：G1-001 v7 倾向 SQLite（未正式冻结），本轮按 **PostgreSQL** 出 Schema。两套表结构与状态机已设计为逐字段一致，降级 SQLite 仅需方言微调（设计文档 §D-5b）。

**与既有编号体系的关系**：本组为**独立架构准备任务**，不占用 `P0-*` / `P1-*` Finding 编号；发现的既有问题已在设计文档 §6 登记为 `C-1 ~ C-6`（不自行进入 `BUG_TRACKER.md`，遵循「不得擅自处理或重写已有 P0/P1 Bug」约束）。

---

## 已闭环任务（历史）

### P0-02 Docker Secret 与环境变量一致性

- **Status**: ✅ DONE（09-09 修复 + 4 测试全绿 + commit a963231）
- **Owner**: Work Buddy
- **Allowed Files**:
  - `Dockerfile`
  - `docker-compose.yml`
  - `docker-entrypoint.sh`
  - `polymarket-rust/polymarket-rust/src/wallet/keystore.rs`
  - `polymarket-rust/polymarket-rust/src/bin/server.rs`
- **Forbidden**: `strategy_engine/`
- **Required Tests**:
  - `secret_loaded_consistently_in_docker`
- **Acceptance**: Docker 侧 `WALLET_PASSWORD_FILE` 与 Rust 侧 `WALLET_PASSWORD` 读取链路统一，无不一致风险。

---

### P1-010 Order Dedup claim 占位失败清理（P0-004 遗留）

- **Status**: ✅ DONE（09-10 修复 + 4 测试全绿；代码改动待 Human review 后 commit）
- **Owner**: Work Buddy
- **Allowed Files**:
  - `polymarket-rust/polymarket-rust/src/fast/order_state.rs`
  - `polymarket-rust/polymarket-rust/src/grpc/service.rs`
- **Forbidden**: `strategy_engine/`、`polymarket-rust/polymarket-rust/src/fast/risk_engine.rs`
- **Required Tests**:
  - `claim_retry_after_rejected`
  - `failed_place_order_marks_rejected`
- **Acceptance**: `claim()` 占位后任一下单失败路径（非 OPEN / 熔断 / RiskEngine 缺失 / 风控拦截 / fast path 失败 / 未初始化）将占位标记为 `Rejected`；幂等检查对 `Rejected/Expired/Cancelled` 终态允许重新占位下单，进行中/已成交仍去重。

---

## 旧清单对照（P0-01~P0-14 → 新编号，全部闭环）

> 8/25 第一版 P0 清单（14 项）已全部映射到 `BUG_TRACKER.md` 新编号（P0-001~007 + P1-001~010），全部闭环。下表为对应关系，防止旧任务被误重新执行。

| 旧编号 | 内容 | 新编号 | 状态 |
|--------|------|--------|------|
| P0-01 | FastExecutor API Key / Warmup | P0-001 | VERIFIED（09-08） |
| P0-02 | Docker Secret 一致性 | P0-002 | VERIFIED（09-09） |
| P0-03 | RiskEngine pre_check 接入 | P0-003 | VERIFIED |
| P0-04 | FastExecutor 真实执行路径 | 执行层 15 子模块（185 tests）+ P0-001 调用链 | 已实现；真实 CLOB 下单端到端留待实盘/Shadow Trading |
| P0-05 | 幂等保护 | P0-004 | VERIFIED |
| P0-06 | post_check 基础实现 | P1-005 / P1-006 | DONE |
| P0-07 | TradingGate 状态机 | 保持旧编号 | VERIFIED |
| P0-08 | StateSync 仓位接口 | P0-007 | VERIFIED |
| P0-09 | Position 对账逻辑 | P0-007 | VERIFIED |
| P0-10 | full_reconcile 接入启动 | P0-007 | VERIFIED |
| P0-11 | TradingGate 进入 READY | 保持旧编号 | VERIFIED |
| P0-12 | Pending Orders 状态同步 | P1-005 / P1-007 | DONE |
| P0-13 | 成交回报连接 post_check | P1-005 / P1-006 | DONE |
| P0-14 | 后台周期对账循环 | P1-007 | DONE |

---

## P0 → P1 降级记录

> 资金安全相关项降级按协议需 Human 显式确认。以下理由已记录，待伯森先生最终拍板归档。

| 项 | 降级理由 |
|----|---------|
| post_check 成交闭环（旧 P0-06/13 → P1-005/006） | 逻辑已实现并有单测，但真实成交触发依赖 L2 `/data/trades` 轮询，sandbox 无外网无法端到端验证 → 推迟到 Shadow Trading |
| pending orders 同步（旧 P0-12 → P1-005/007） | 状态同步已有单测，对账闭环已在启动 + 后台 30s 循环实现 |
| 后台对账循环（旧 P0-14 → P1-007） | 已实现每 30s full_reconcile + 差异告警；无资金直接暴露，属健壮性增强 |

> ⚠️ 以上 3 项涉及资金/仓位安全的降级，是否同意归档，请伯森先生明示。

---

## 候选任务（Round 04 审查产出）

> 来源：`audits/round_04/audit_opencode_round_04.md`（OpenCode，commit `21fdcf8`）。
> **状态说明**：Round 04 独立共识审查已完成（2026-09-17）：`P0-RISK-001/002/003`、`P0-EXEC-004`、`P0-EXEC-005` 均 **CONFIRMED / P0**；G1/G2/G3 与 ENV-001 **已授权**，`Status` 置为 `TODO`。一次只做一个 Task Group。
> ⚠️ **总体状态 LIVE = NO-GO**：任何 P0 未闭环前禁止实盘。CONSENSUS 原件：`audits/round_04/CONSENSUS_ROUND_04.md`。
> 红线不变：不得改交易语义 / Risk Model 阈值 / Strategy / 资金控制逻辑；本批**仅做接线与 fail-closed**。

### G1 风控三闸接线（P0-RISK-001/002/003）

- **Status**: 🚧 IN_PROGRESS（已授权 2026-09-17；CONSENSUS_ROUND_04 确认 P0-RISK-001/002/003 = CONFIRMED/P0）
  - G1-003 Gas 保护：🔧 **FIXED（09-17）**
  - G1-001 日亏熔断：⬜ TODO（依赖结算/PnL 链）— 方案 `docs/design/settlement_pnl_risk_wiring.md` **Draft v7，待审查**（统一 D1 SQLite 单事务模型：S4 COMMIT=effect 已生效唯一 durable boundary；Case A–E 区分 D1/D2、D1 无 Case C；durable conflict algorithm；§14.12 原子性测试。**P0-2 UMA POC BLOCKED → 实施阻断，需 HA-007**；HA-006 倾向 D1 SQLite 待冻结）
  - G1-002 结算窗口：⬜ TODO（需先出 `UpdateSettlementTimes` 接口方案待批）— 方案 `docs/design/update_settlement_times_rpc.md` **Draft v3，待审查**（二轮整改：Unknown/STALE gate 落 `place_order::settlement_gate`、双 freshness、replace_all 原子语义、增长保护、Human Acceptance 冻结）
  - 🔁 **2026-10-13 复审再确认（分类：已确认问题）**：见本文件顶部「已确认问题」组——`risk_engine.rs:1159–1185` `post_check` **生产零调用**（`service.rs:416–425` 只调 `FillLedger`），日亏熔断不能认定已接入生产；`risk_engine.rs:547–569` **未注册 token_id 直接通过**结算窗口检查，`service.rs:234–252` `settlement_times` 恒空、生产无 `set_settlements`。两项维持 **OPEN**。
  - 设计审查记录：`docs/design/CONSENSUS_DESIGN_ROUND_01.md`；审查清单：`docs/design/REVIEW_CHECKLIST_DESIGN.md`
- **Owner**: Work Buddy
- **Goal**: 让已实现但未接入生产路径的三项风控真正生效——① 日亏熔断（`post_check`→`report_pnl`）；② 结算前 2h 禁开 Buy；③ Gas 费保护。仅接线，**不改任何阈值/语义**。
- **G1-003 实现说明（09-17）**：`place_order` 在 `check_and_reserve` 前调用 `gas_gwei_for_risk()`——经 `FastExecutor::rpc_pool().rpc_call("eth_gasPrice")` 取价并解析为 gwei（`parse_gas_price_hex_to_gwei`，向下取整）。
  - 未挂载执行器/未配 RpcPool（mock/paper）→ `Ok(0)` 不阻塞（此类订单随后因「FastExecutor 未初始化」被拒）。
  - 已挂载但 RPC 调用/解析失败 → **FAIL-CLOSED**，`mark_rejected` + 返回 `Rejected`；不再把 gas 硬编码为 0 绕过上限检查。
  - 改动仅 `service.rs`（未改 `risk_engine.rs` 阈值/逻辑）。
- **G1-003 测试**（实际落地名，全部在 `service.rs` tests）:
  - `test_parse_gas_price_hex_to_gwei` / `test_parse_gas_price_invalid_returns_err`
  - `test_gas_protection_rejects_high_gwei`（501 gwei 拒、500 放行）
  - `test_place_order_fails_closed_when_gas_fetch_fails`（RPC 不可达 → 拒单，错误含「Gas 费获取失败」）
  - **鉴别力验证**：将失败分支改回放行、解析器改恒 0 后，后 2 个测试必 FAILED。
- **Allowed Files**:
  - `polymarket-rust/polymarket-rust/src/grpc/service.rs`
  - `polymarket-rust/polymarket-rust/src/bin/server.rs`
  - `polymarket-rust/polymarket-rust/src/fast/executor.rs`（仅取 gas price 调用，若需要）
- **Forbidden**:
  - `strategy_engine/`
  - `polymarket-rust/polymarket-rust/src/fast/risk_engine.rs`（**阈值与判定逻辑不改**；如确需新增 getter 须先申请）
- **Required Tests**:
  - `test_daily_loss_halts_after_threshold_integration`（结算/盈亏回填后达阈值 → `check_gates` 拒单）— 待 G1-001
  - `test_settlement_window_blocks_buy_when_registered`（注册结算时间后，2h 内 Buy 被拒、Sell 放行）— 待 G1-002
  - `test_unknown_settlement_fail_closed`（未注册结算时间 → 按约定拒绝并告警）— 待 G1-002
  - ~~`test_gas_protection_rejects_high_gwei`~~ ✅ 已完成
- **Acceptance**: 三项在真实 `place_order` 调用链上可触发并拒绝；`get_risk_state` 的熔断标志与 `RiskEngine` 权威状态一致（002 的 fail-closed 策略需伯森先生先确认「未注册结算时间」的处置口径）。**当前验证**：Rust 330 + 4 + 18 + 1 全绿。

### G2 实时成交链可用性（P0-EXEC-004）

- **Status**: 🔧 FIXED（2026-09-17；CONSENSUS_ROUND_04 确认 P0-EXEC-004 = CONFIRMED/P0）
- **Owner**: Work Buddy
- **Goal**: 启用 `MARKET_EVENTS_ENABLED=1` 后，`poll_trades → Trade → on_market_trade` 真正闭环——补 L2 认证头、从注册表填充监控 token、`tick` 不再吞错。
- **实现说明（09-17）**：
  - **L2 认证**：`MarketEventPoller` 新增 `.with_l2_auth(wallet, creds)`；`poll_trades`（`/data/trades`）与 `poll_open_orders`（`/data/orders`）按 `{ts}{METHOD}{path}` 签名并注入 `POLY_*` 头，非 2xx 显式返回 `Err`。
  - **监控 token 来源**：`MarketEventPoller::load_token_ids_from_registry(path)` 读取 MarketDiscovery 注册表 JSON 的 `yes_token_id`/`no_token_id`；server 侧支持 `MARKET_EVENTS_TOKEN_IDS`（CSV）覆盖、`MARKET_EVENTS_REGISTRY` 指定路径。
  - **不再吞错 + fail-closed**：`tick` 返回 `TickOutcome { tokens, poll_errors, events }`，trades/book/orders 任一失败计数并 `tracing::error!/warn!`；server 轮询循环在 `outcome.should_degrade()` 时调用 `trading_gate.reconcile_complete(false,false)` 降级。
- **Allowed Files**:
  - `polymarket-rust/polymarket-rust/src/fast/market_events.rs`
  - `polymarket-rust/polymarket-rust/src/bin/server.rs`
- **Forbidden**: `strategy_engine/`、`risk_engine.rs`、交易语义
- **Required Tests**（实际落地名）:
  - `test_poll_trades_attaches_l2_headers`（wiremock 断言 POLY_ADDRESS/SIGNATURE/TIMESTAMP/API_KEY/PASSPHRASE 齐备）
  - `test_tick_reports_errors_and_degrades_on_poll_failure`（仅 trades 500 → `poll_errors==1` + `should_degrade()`）
  - `test_tick_uses_configured_token_ids`（tick 按传入 token 列表请求 `/data/trades`）
  - `test_load_token_ids_from_registry`（注册表解析 + 缺失文件 Err）
- **验证**：全量 Rust `326 + 4 + 18 + 1` 全绿；**鉴别力验证**：分别关闭 L2 头挂载 / 错误计数 / token 遍历后，对应 3 测试必 FAILED，还原后转绿。
- **Acceptance**: 认证头齐备、错误可见且 fail-closed、token 列表来自配置/注册表。**待独立审查员判 VERIFIED**。

### G3 Maker 成交方向归一化（P0-EXEC-005）

- **Status**: 🔧 FIXED（2026-09-17；P0-EXEC-005 = CONFIRMED/P0。外部事实已确认：Polymarket Trade schema 同时含 `side`/`trader_side`/`maker_address`/`maker_orders`/`taker_order_id`，**不得仅凭顶层 `side` 归属本方成交方向**）
- **Owner**: Work Buddy
- **Goal**: `trader_side == "MAKER"` 时把成交 `side` 归一化到本方视角（BUY↔SELL），使 `RiskEngine`/`risk_state`/`FillLedger` 方向正确。
- **实现说明（09-17）**：归一化落在**事件产生处**而非入账处——实时路径 `market_events::own_side()`（`poll_trades` 构造 `TradeEvent.side` 时按 `trader_side` 取反）；恢复路径 `state_sync::own_recovery_side()`（按 `taker_order_id`/`maker_order_id` 判定本方角色后取反）。`on_market_trade` 仍是唯一入账点，`TradeEvent.side` 语义统一为「本方视角」。
- **Allowed Files**:
  - `polymarket-rust/polymarket-rust/src/fast/market_events.rs`（新增 `own_side` + `poll_trades` 归一化）
  - `polymarket-rust/polymarket-rust/src/fast/state_sync.rs`（新增 `own_recovery_side` + `build_recovery_plan` 归一化）
  - （`service.rs` 无需改动——入账点未变）
- **Forbidden**: `strategy_engine/`、`risk_engine.rs`、交易语义（不改 token 路由决策 DEC-0001/0002）
- **Required Tests**（实际落地名）:
  - `test_own_side_maker_inverts` / `test_own_side_taker_unchanged`（纯函数）
  - `test_poll_trades_maker_side_inverted`（wiremock：MAKER + side=SELL → 事件 side=BUY，order_id 归属正确）
  - `test_build_recovery_plan_maker_side_inverted` / `test_build_recovery_plan_taker_side_unchanged`
- **验证**：全量 Rust `322 + 4 + 18 + 1` 全绿；**鉴别力验证**：关闭两处归一化后 3 个 maker 测试必 FAILED、taker 测试仍绿。
- **Acceptance**: Maker/Taker 两种角色下仓位方向与 `risk_state` 一致；回归全绿。**待独立审查员判 VERIFIED**。

### G4 预留生命周期（P1-RISK-006/007；008/009 需设计）

- **Status**: 🚧 IN_PROGRESS（2026-09-17 伯森先生授权）
  - P1-RISK-006 取消订单释放预留 + OrderStore 原子取消：🔧 FIXED（09-17）
  - P1-RISK-007 后台对账后重建 open 预留：🔧 FIXED（09-17）
  - P1-RISK-008 成交价优于限价时的预留残余：⬜ **需设计/显式授权**（须改 `risk_engine.rs` 预留记账 = Risk Model 红线）— 方案 `docs/design/reserve_release_accounting.md`（Draft v1，待审）
  - P1-EXEC-009 未知结果订单被对账输入集排除：⬜ **需设计/显式授权**（对账语义变更）— 方案 `docs/design/indoubt_order_reconciliation.md`（Draft v1，待审）
- **Owner**: Work Buddy
- **Goal**: 消除预留（reserve）泄漏：① 取消订单时释放该单剩余预留并标记 OrderStore；② 后台对账触发仓位重建后重建远端 open 订单预留（避免暴露漏计）。
- **实现说明（09-17）**：
  - `order_state.rs`：`OrderState` 新增 `limit_price`；`OrderStore` 新增 `set_limit_price` / 原子 `mark_cancelled`（终态保护）/ `mark_cancelled_by_exchange_order_id` / `active_orders`。
  - `service.rs`：下单 claim 后记录 `limit_price`；新增 `settle_cancel`（按 `remaining_size × limit_price` 释放预留 + 原子取消）；`cancel_order`/`cancel_all` 成功后调用（cancel_all 同时修正 `cancelled_count`）；`apply_recovery::MarkOrderNonFilled` 改用原子取消；`rebuild_open_order_reserves` 增加 `_filtered` 变体（只重建指定 token，规避 `rebuild_reserve` 累加语义的双计）。
  - `server.rs`：后台 30s 对账中，若有 `RebuildPosition` 动作 → `fetch_open_orders` + 只对这些 token `rebuild_open_order_reserves_filtered`。
- **Allowed Files**:
  - `polymarket-rust/polymarket-rust/src/grpc/service.rs`
  - `polymarket-rust/polymarket-rust/src/fast/order_state.rs`
  - `polymarket-rust/polymarket-rust/src/bin/server.rs`
- **Forbidden**: `strategy_engine/`、`fast/risk_engine.rs`（**阈值/记账逻辑不改**）、`fast/fill_records.rs`、交易语义
- **Required Tests**（实际落地名）:
  - `test_cancel_order_releases_reserve`、`test_cancel_all_releases_reserves`
  - `test_mark_cancelled_atomic_terminal_protection`、`test_mark_cancelled_by_exchange_order_id`、`test_active_orders_excludes_terminal`
- **验证**: 全量 Rust `335 + 4 + 18 + 1` 全绿；**鉴别力验证**——禁用预留释放后取消类测试必 FAILED；去掉终态保护后 `test_mark_cancelled_atomic_terminal_protection` 必 FAILED。
- **Acceptance**: 取消成功后该单预留被释放、OrderStore 转 Cancelled；后台恢复后只对仓位重建 token 重建预留。**待独立审查员判 VERIFIED**。
- **未纳入本批（原因）**: P1-RISK-008 需要「按 order_id 的预留台账」才能精确释放残余，属 Risk Model 记账变更；P1-EXEC-009 需要重新定义 `Received` 订单的对账语义。两者须先出设计并经授权。

### ENV-001 Python 测试门禁修复（流程/测试基础设施）

- **Status**: 🔧 FIXED（2026-09-17）
- **Owner**: Work Buddy
- **Goal**: 让 `AGENTS.md` 承诺的 Python 验证门禁**真实可用且可复现**：修复 pytest 依赖缺失、async 用例挂起、脚本式测试误收集、fixture 缺失四项，并让文档与命令一致。不改任何业务代码逻辑。
- **背景证据**: 见 `audits/round_04/audit_opencode_round_04.md` §六 ENV-001——venv 未装 pytest 且 `requirements.txt` 未声明；装上后 `test_grpc.py` 在 pytest 下挂起（自带 `main()` 脚本跑法全绿）；`test_mock.py::test_formatter` 缺 `noaa_fc/caiyun_fc` fixture。
- **实现说明（09-17）**：
  - 新增 `pytest.ini`（`asyncio_mode=auto` + 忽略脚本式 return 警告）、`conftest.py`（`noaa_fc`/`caiyun_fc` fixture，复用 `test_mock` 内联 mock）、`requirements-dev.txt`（pytest / pytest-asyncio / anyio）。
  - `test_grpc.py`：**修正项**——9 个 async 用例在 pytest 的 per-test event loop 下实测必挂起（90s 未返回），根因在 `strategy_engine/grpc_bridge` 的 gRPC async 生命周期，而该目录不在本任务 Allowed Files 内，**无法修复**。故对 9 个 async 用例加 `__test__ = False` 标记，从 pytest 收集排除；其 4 个同步转换器用例仍由 pytest 覆盖，全部用例由 `python test_grpc.py` 脚本 runner 验证（全绿）。
  - `.gitignore` 增加 `.pytest_cache/`；`AGENTS.md` 门禁命令改为 `python -m pytest -q`（基线 94 passed）+ `python test_grpc.py`。
- **Allowed Files**:
  - `pytest.ini`（新建）
  - `conftest.py`（新建）
  - `requirements-dev.txt`（新建）
  - `test_grpc.py`、`test_mock.py`（仅加 pytest 适配标记 / fixture，不改断言与业务）
  - `AGENTS.md`（仅修正「Python 验证门禁」命令描述）
  - `.gitignore`（如新增缓存/产物需忽略）
- **Forbidden**: `strategy_engine/`、`weather_data_ingestion/`、`market_discovery/`、`polymarket-rust/`（业务逻辑一律不改）
- **Required Tests**（实际结果）:
  - `python -m pytest -q` → **94 passed / 0 failed / 0 error，2.7s 完成（不再挂起）**
  - `python test_grpc.py`（脚本 runner，含 9 个 async 用例）→ 全部 PASS
- **Acceptance**: 已达成；`AGENTS.md` 门禁命令与实际一致。
- **遗留**: 原「`test_grpc.py` async 挂起根因」已由 **TST-001** 闭环（session 级 event loop，无需改 `grpc_bridge`）。

---

### TST-001 test_grpc.py async 用例 pytest 挂起根因修复

- **Status**: 🔧 FIXED（2026-09-17）
- **Owner**: Work Buddy
- **Goal**: 修复 `test_grpc.py` 的 9 个 async 用例在 pytest 下挂起的**根因**，使其可被 pytest 正常收集执行，随后移除 ENV-001 中的 `__test__ = False` 规避标记。
- **根因（已定位）**: pytest-asyncio 默认**每测试一个 event loop**；`MockExecutionServer`（`grpc.aio.server`）/ `GrpcExecutionClient`（`grpc.aio` channel）跨多个 event loop 反复启停时，异步资源在 loop 关闭处挂起。用 `pytest-timeout` 定位：单独跑任一 async 用例均通过，但整套顺序跑到最后一个用例时超时（`event_list = self._selector.select(timeout)` 处阻塞）——即**累积的 per-test loop 资源**所致。脚本 runner（`asyncio.run(main)` 单 loop）天然无此问题。
- **修复（最小、无业务逻辑改动）**: `pytest.ini` 设 `asyncio_default_test_loop_scope = session`（+ `asyncio_default_fixture_loop_scope = session`），让全部 async 用例共享一个 session 级 loop（等价脚本 runner 的单 loop）；并加 `timeout = 120` 安全网。
- **Allowed Files**:
  - `pytest.ini`、`requirements-dev.txt`（新增 `pytest-timeout`）
  - `test_grpc.py`（移除 `__test__ = False` 标记）
  - `strategy_engine/grpc_bridge/client.py`、`mock_server.py`（**最终无需改动**）
- **Forbidden**: 业务逻辑（converter 转换语义、proto 契约、下单业务规则）一律不改
- **Required Tests**（实际结果）:
  - `python -m pytest -q test_grpc.py` → **13 passed / 2.0s（0 hang / 0 error）**
  - `python -m pytest -q`（全量）→ **103 passed / 7.3s**（原 94，test_grpc 的 9 个 async 用例已纳入）
  - `python test_grpc.py` 脚本 runner → 全绿
- **Acceptance**: 已达成；`__test__ = False` 已移除；根因与修复记录于本条目 / commit message / `pytest.ini` 注释；无业务行为变化。**待独立审查员判 VERIFIED**。

---

### 后续候选（P1/P2，待 G1~G3 后再排期）

> 明细见 `audits/round_04/audit_opencode_round_04.md` 第四、五节。建议分组：
> G4 预留生命周期（P1-RISK-006/007/008、P1-EXEC-009）；G5 对账数据完整性（P1-CONSIST-011、P1-DATA-012）；
> G6 认证防御（P1-SEC-013）；G7 OrderStore 记账一致性（P1-CONSIST-010）；
> G8 Mempool/Nonce 潜伏缺陷（P1-EXEC-014 及 P2 潜伏项，**接入生产前必须修**）。
> 另有流程项 **ENV-001**：Python `pytest` 门禁实际不可用，建议补 `pytest.ini`/`conftest.py` 与 dev 依赖清单。

---

### 阶段五（Round 05 P1 整改，commit `7c75285`）：A1–A8 + B1 + B2 已实施 / B3–B5 待授权 / C1 BLOCKED

> 来源：`round 5.md`（Round 05 P1 独立二审）+ `docs/INSTRUCTION_TO_OPENCODE_ROUND05_P1_REMEDIATION.md`。
> 红线：不得改交易语义 / RiskConfig 阈值 / proto / cold wallet；**不得由实施者写 VERIFIED/CLOSED**。
> 基线→新：本轮改动未单独记录基线 commit（见 `git show 7c75285`）。

> 📌 **2027-01-01 勘误（Nit-2）**：下表「状态」列为 **2026-10-14 Round 05 独立终审前**的快照 —— `A2(P1-007)` / `A4(P1-012)` / `A5(P1-013)` / `A6(P1-014)` / `A7` / `A8` 已随 Round 05 升 ✅ **VERIFIED**；`A1` / `A3` / `B1` / `B2` 见 §二-G 与 `BUG_TRACKER.md` 对应条目。

| 项 | 内容 | Allowed | 状态 |
|----|------|---------|------|
| A1 / P1-006 | 取消订单：**先转换成功再释放** reserve（client+exchange；`limit_price≤0` fail-closed） | `grpc/service.rs` | 🔧 FIXED（5 测试 + mutation 2 FAILED） |
| A2 / P1-007 | reconcile 预留重建失败 → **强制不进入 READY**（启动+后台 fail-closed） | `bin/server.rs` | 🔧 FIXED（代码；服务端集成测试待真实运行/Docker） |
| A3 / P1-011 | positions/orders/trades **游标分页**（推进/去重/页数上限/中间页错误 fail-closed） | `fast/state_sync.rs` | 🔧 FIXED（5 测试） |
| A4 / P1-012 | `parse_json_f64→Result`；非法恢复成交进 `unresolved` | `fast/state_sync.rs` | 🔧 FIXED（3 测试） |
| A5 / P1-013 | 删 HMAC raw ASCII fallback；空/非法 secret fail-closed | `clob/signing/hmac_sig.rs`、`clob/auth.rs` | 🔧 FIXED（官方 vector + 2 测试） |
| A6 / P1-014 | 全局容量只计 active；terminal 释放容量 | `fast/mempool.rs` | 🔧 FIXED（3 测试 + mutation 3 FAILED） |
| A7 / R5-001 分子 | 集中度**分子**改用 `committed(filled+reserved)` | `fast/risk_engine.rs` | 🔧 FIXED（1 测试 + mutation FAILED） |
| A8 / R5-002 | cap 在 **USDC notional** 层（补测试，不改公式） | `test_multi_source.py` | 🔧 FIXED（3 测试） |
| B1 / P1-008 | on_fill 预留释放改按**订单限价**（成交暴露按执行价；身份/限价未知**保守持有**待对账） | `fast/risk_engine.rs`、`grpc/service.rs` | 🔧 FIXED（8 测试 + mutation 7 FAILED） |
| B2 / P1-009 | in-doubt（Received 无 exchange id）对账候选：唯一匹配→Submitted；ambiguous/unresolved 保守持有预留（无 TTL 释放）；闸门非 READY；进程内幂等重放 no-op | `fast/order_state.rs`、`grpc/service.rs`、`bin/server.rs`、`fast/state_sync.rs` | 🔧 FIXED（15 测试 + mutation 2×3 FAILED；durable-restart 测试 DEFERRED per DCR-001 方案 A） |
| B3–B5 | P1-RISK-UNIT-001 / P1-010 / R5-005 | `docs/design/ROUND05_B_DESIGN_DRAFTS.md` | ⛔ WAITING_AUTHORIZATION（B3 需先确认 proto `RiskState` 配置字段变更） |
| C1 / R5-009 | Docker runtime 验收 | — | ⛔ BLOCKED（环境无 Docker） |

- 验证（B1 后）：`cargo test` 386 passed；`pytest` 126 passed；`cargo clippy --all-targets` 0 error。
- 验证（B2 后）：`cargo test` **379 + 4 + 18 + 1 = 402 passed**（另 1 ignored = B2 durable-restart DEFERRED）；`pytest` **126 passed（exit 0）**；`cargo clippy --all-targets` **0 error**（警告均为既有基线）；mutation：ambiguous 自动绑定 → 3 FAILED、gate 忽略 unresolved → 3 FAILED（均已还原）。
- **未自证 VERIFIED/CLOSED**；状态由独立审查者更新。

---

### 阶段八（2026-10-21 登记，待授权开工）：Phase 3 — Fill 事实源与恢复协议（MT-P3-00 ~ MT-P3-05）

> **登记来源**：Round 06 审查指令（Fill 事实持久化 / Settlement D1 事务 / 成交摄取完整性 / 启动恢复与 Ready-Halt 门禁）。
> **当前状态**：**设计方向已批准，待分阶段实施与独立验证**。本节**仅登记任务、依赖与门槛，本轮不施工**。
> **基线（实施前必须重新核对）**：分支 `feature/trading-database`，HEAD `fe53960d232ac9b1738d68a75f48ccf31cc8708c`；工作区已有未提交草稿（`Cargo.toml` PG 依赖、`fill_records.rs` Preview/Commit 草稿、`0002` 迁移草稿、DCR/计划更新、Phase 1 可靠性改动）——**实施时须先保存现状、不得 reset/checkout 覆盖**。
> **生产状态**：🔴 **LIVE NO-GO**（维持）。
> **数据库约束**：`0001_init.up.sql` **冻结**，只能提出新增迁移；**Settlement spool 暂不新增独立 spool**。
> **口径**：本节只追踪进度与依赖；**Finding 状态裁决在 `BUG_TRACKER.md` §二-H**，实施者不得自行写 `VERIFIED/CLOSED`。

#### 7.0 必须遵守的架构约束

1. Settlement **同步等待** PG D1 durable COMMIT。
2. **不新增**独立 Settlement spool（除非另行批准设计变更）。
3. **不修改** `0001_init.up.sql`；只提出并审查新的 `0002_*.up.sql` / `.down.sql`。
4. **POC-3 前**不得硬编码或未经验证派生生产 `settlement_id`。
5. **COMMIT 前**不得修改内存 FillStatus、PnL 或 daily_pnl。
6. COMMIT 结果**不确定且无法判定**时 → **Halt**。
7. **启动恢复必须在 Ready 之前完成**。
8. 未经批准不得改变 `RiskConfig` 阈值、aggregator、gRPC/proto 契约或交易语义。

#### 7.1 已批准的设计方向（12 条）

1. Fill 事实源采用 **WAL + PG 投影 + 交易所对账**。
2. 每笔 Fill **fsync**，失败时不得视为耐久接收。
3. D1 结算事务内**幂等 UPSERT `fills`**。
4. **D1 durable COMMIT 是唯一结算持久化边界**。
5. **COMMIT 后**才更新内存结算状态并报告 PnL。
6. `accounting_effects` 是**日 PnL 唯一权威来源**，禁止与 `pnl_records` 双计。
7. 通过**水位与对账**判断 Fill 完整性；历史不完整**不得普通放行**。
8. **下单时持久化**权威订单方向。
9. **费用来源验证后**才启用真实费用计算。
10. **WAL 运维规范与实现同步交付**。
11. `0002` 迁移**按职责分阶段审查**。
12. `OBS-FILL-01..06` 登记为**候选 Finding**，等级与关闭状态由验证证据决定。

#### 7.2 工作包与依赖

| 工作包 | 目标 | 依赖 | 状态 |
|---|---|---|---|
| **MT-P3-00** | 基线与文档：保存当前工作区 / Diff / HEAD / 未跟踪迁移；更新 DCR、Master Task 与实施计划；登记候选 Finding | — | 🔧 **已登记（本轮仅文档，未施工代码）** |
| **MT-P3-01** | **Fill WAL 与摄取完整性**：定义 WAL 格式、fsync、校验、重放、冲突检测、轮转与安全清理；验证真实成交 API、分页、响应包装及对账水位 | MT-P3-00 | 🔧 **FIXED（代码 + 单测；待独立审查）** |
| **MT-P3-02** | **订单身份与 PG 投影**：解决 `BUY_YES/BUY_NO` 持久化；审查 `0002`；实现 WAL → PG 幂等 UPSERT、外键与冲突处理 | MT-P3-01 | 🔧 **FIXED（代码 + 单测 + 真实 PG 集成；待独立审查）** |
| **MT-P3-03** | **Settlement D1 事务**：Preview/Commit 分离、`SettlementAccountingRepo`、PG 事务、错误通道、幂等与 COMMIT 歧义恢复 | MT-P3-01、MT-P3-02 | 🔧 **FIXED（代码 + 单测 + 真实 PG 集成；待独立审查）** |
| **MT-P3-04** | **启动恢复与 Ready/Halt**：恢复 WAL、PG Fill 投影、未完成 Settlement、`accounting_effects` 与持久化 Halt；恢复未完成或完整性未知时**禁止 Ready** | MT-P3-03 | 🔧 **FIXED（2026-12-10 Human 批准并实施：`b631f1c` / `d6c84b3` / `97a964d`；复审判 FIXED，见 §7.15.1 与 `BUG_TRACKER.md` §46；本行原记「⬜ TODO（待授权）」为 2026-12-08 前状态，2026-12-27 文档对齐更新）** |
| **MT-P3-05** | **独立验证与审计关闭**：故障注入、真实 PG 集成、并发、崩溃恢复、迁移与回滚测试；运行 Rust/Python 验收命令；独立审查 Finding | MT-P3-04 | ⬜ TODO（待授权）｜📌 2027-01-01 口径勘误（**状态不变**）：Batch-1 独立复审已于 2026-12-27 完成（WorkBuddy，senior-developer，非实施者；报告 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`）——`MT-P3-RV-001..003` 任务级已 ✅ VERIFIED（**仅限各行已修复子项**）、`MT-P3-RV-004` 任务级整体**不标 VERIFIED**（`SRV-002` 仍 OPEN）；子项 `SR-002`/`SR-003`/`FR-007`/`SRV-002` 仍 OPEN、`MT-P3-04` 未闭合 → 本包整体未关闭 |

> **依赖性质**：MT-P3-01 → 02 → 03 → 04 → 05 为强序（事实源 → 投影 → 事务 → 恢复 → 验证）；任一包未通过验收，后续包不得开工。

**实施记录（2026-10-23，MT-P3-01 / MT-P3-02）**

- 代码：`src/fast/fill_wal.rs`（WAL append+fsync、校验/重放/冲突、轮转与受控清理、对账完整性判定）；`src/fast/fill_projection.rs`（WAL → `orders`/`fills` 单事务幂等 UPSERT、冲突拒绝、部分唯一索引冲突目标、`::text::numeric` 绑定）；`src/fast/order_state.rs`（`OrderState.direction` + `set_direction`/`require_direction`，缺失/冲突一律 Err）；`src/grpc/service.rs`（下单时写入权威方向；`on_market_trade` 先 WAL fsync 后改内存，失败 Halt）。
- 迁移：`0002_m2_settlement_d1.{up,down}.sql`（移除未批准的 `spool_entry_id`；settlements retry 字段 + `settlement_gate_state`）；新增 `0003_m3_fill_projection.{up,down}.sql`（`fills.source/exchange_trade_ts/fee_rate_bps` + source CHECK）；`CHECKSUMS.txt` 已登记新文件真实 SHA-256。
- 测试（真实嵌入式 PostgreSQL 17.11.0）：`cargo test fill_projection` 5 passed；全量 `cargo test` **416 + 4 + 18 + 1 = 439 passed / 1 ignored**；`cargo clippy --all-targets` exit 0（21 lib warnings，均为既有基线）；`cargo fmt --check` exit 1（**73 hunk**，与基线一致，无新增）；`python -m pytest -q` exit 0（**175 passed**，含 DB schema 49 项含 0002/0003 正反向迁移）。
- **状态口径**：以上为实施者证据，**未**标记 `VERIFIED`/`CLOSED`；`P0-RISK-001` 仍 PARTIAL，`LIVE NO-GO` 不变。

#### 7.3 验收命令（目标版本；每包执行并记录退出码）

```
cargo fmt --check
cargo clippy --all-targets --target x86_64-pc-windows-msvc
cargo test --target x86_64-pc-windows-msvc
python -m pytest -q
```

> 基线失败与本次新增必须区分记录；`cargo fmt --check` / `clippy -D warnings` 仍为**预存基线失败**，**禁止声称 PASS**，**禁止借整改扩大范围清理**。

#### 7.4 生产放行门槛（全部满足才可申请重新评估 LIVE NO-GO）

- [ ] Fill 耐久事实源和完整性检查通过
- [ ] PG 投影与 D1 事务通过真实集成测试
- [ ] 重复事件、并发、崩溃与 COMMIT 歧义不会导致重复入账
- [ ] PnL 恢复不双计，费用与订单方向得到验证
- [ ] Ready/Halt 门禁有效
- [ ] 所有 P0 Finding 均有修复证据与独立验证结果

#### 7.5 与 BUG_TRACKER 的对齐

| 本文件工作包 | 关联候选 Finding（`BUG_TRACKER.md` §二-H） |
|---|---|
| MT-P3-01 | `OBS-FILL-01`、`OBS-FILL-02`、`OBS-FILL-03` |
| MT-P3-02 | `OBS-FILL-06` |
| MT-P3-03 | `OBS-FILL-05`（含 D1 事务边界） |
| MT-P3-04 | 启动门禁（与 `OBS-FILL-02` 交叉） |
| MT-P3-05 | 全部候选的等级与关闭裁决 |

> ⚠️ 候选编号 `OBS-FILL-0x` 尚未定级；定级后按 `<级别>-<域>-<三位序号>` 规则正式编号（域 `FILL`），并回写 §二-H。

#### 7.6 停止条件

- 任一工作包出现与已批准设计方向冲突的实现需求 → **停止并提交 DCR**。
- 需要改 `RiskConfig` 阈值 / proto / 交易语义 / 新增 Settlement spool → **停止并请求授权**。
- 需要改 `0001_init.up.sql` → **停止**（只能新增迁移）。
- 每包完成：隔离 worktree → 单测 + 变异检查 → `git diff` + 测试输出 → 独立审查 → 再提交；实施者最多置 `FIXED`。

> **本节到此为止：仅登记，未施工。** 等待明确授权后自 MT-P3-01 起按序开工。

---

### 7.7 第三阶段（MT-P3-02）正式审批基线（2026-10-23）

> **文件性质**：Human 审批记录存档，作为 Phase 3 第三阶段的**正式审批基线**。
> **审批结果**：**有条件批准进入 MT-P3-02**，仅批准**受控实施**，**不批准实盘上线**。
> **审批性质**：**实施权限，不是实现验收**。
> **证据边界**：本审批依据已提交的阶段报告与既有设计决策作出；**完整 Git diff、实际迁移文件及相关实现代码尚未经本次独立核验**，因此**不代表**第二阶段已通过独立代码审查，也**不代表**第三阶段实现已经验收通过。

#### 7.7.1 审批范围（仅授权事项）

1. 补齐权威订单方向的持久化。
2. 审查并整理 `0002` 数据库迁移。
3. 建立 WAL → PostgreSQL 的幂等 UPSERT 投影。
4. 为后续 D1 结算事务和启动恢复门禁提供必要的数据基础。

> **实施范围与验收标准的正式拆分**：见 `BUG_TRACKER.md` **§二-I**（`MT-P3-02-01 ~ MT-P3-02-05`）。
> **实施证据**：见 `docs/PHASE3_MT-P3-02_IMPLEMENTATION_REPORT_2026-10-23.md`（实施者自证，非独立验收）。

#### 7.7.2 审批限制与执行边界（冻结）

1. **数据库基线保护**：不得修改 `0001_init.up.sql`；新增结构只能经后续迁移。
2. **交易语义保护**：未经明确批准，不得改变 `RiskConfig` 阈值、Aggregator、gRPC/proto 合约或既有交易语义。
3. **Settlement spool 限制**：不得新增独立 Settlement spool；若实现依赖该设计，必须暂停并提交设计变更申请。
4. **结算身份保护**：POC-3 确认生产 `settlement_id` 来源与语义前，不得硬编码、猜测或自行推导生产结算身份。
5. **工作区保护**：不得删除用户已有工作、覆盖未提交修改或清理未经批准的文件。
6. **生产环境保护**：不得执行未经批准的生产迁移或生产结算写入。
7. **审计状态保护**：不得因本阶段开始或测试通过而自动关闭既有 Finding。
8. **上线状态保护**：不得将第三阶段测试通过等同于 Ready 门禁通过或实盘放行。

#### 7.7.3 与后续阶段的关系（审批口径）

| 阶段 | 审批状态 | 说明 |
|---|---|---|
| MT-P3-03 | **待第三阶段交付审查后决定** | 负责 `SettlementAccountingRepo`、D1 事务、`apply_settlement` 错误传播；第三阶段完成**不构成**自动批准 |
| MT-P3-04 | **仍未批准** | 负责启动恢复门禁（WAL / PG / 对账完整性纳入 Ready 前置）；未完成并通过独立验收前，不得声称启动恢复闭环 |
| 独立验证 | **必须单独记录** | 阶段实施报告、自动化测试结果与独立代码审查结论**不得混为一谈** |

#### 7.7.4 阶段结束放行条件（进入下一阶段前必须全部满足）

- [ ] 第三阶段验收标准均有实现和测试证据（见 `BUG_TRACKER.md` §二-I）
- [ ] `0002` 迁移通过审查
- [ ] WAL → PG 投影具备明确的幂等与冲突处理语义
- [ ] 未解决的 P0 风险已明确登记，且不存在未经批准的风险接受
- [ ] 阶段交付及剩余风险已完整报告

> 第三阶段通过**不代表**系统可以实盘上线。D1 结算事务、启动恢复门禁和整体独立验证仍需分别验收。

#### 7.7.5 最终状态

- **MT-P3-02**：有条件批准开始实施（实施权限，非实现验收）。
- **MT-P3-03**：待第三阶段交付审查后决定。
- **MT-P3-04**：仍未批准。
- **整体**：🔴 `LIVE NO-GO` 维持；`P0-RISK-001 = PARTIAL`；`P0-RISK-004` 未 `VERIFIED/CLOSED`。 📌（历史表述，2026-10-19～10-30；已被 2026-12-08 独立审计判定取代：代码级预结算旁路 ✅ **VERIFIED**，生产结算源（UMA / C2 / C3）仍 ⛔ **BLOCKED**；Human 2026-12-27 裁定以该独立判为准；见 `docs/PHASE3_ROUND11_VERIFIED4_REVIEW_2026-12-08.md`、修复提交 `fe53960`）

---

### 7.8 第四阶段（MT-P3-03）任务与阶段状态（2026-10-23 授权）

> **授权来源**：Human 2026-10-23「Phase 3 — MT-P3-02 阶段交付记录与 MT-P3-03 启动计划」。
> **授权性质**：**可进入受控实施**；其完成**仍需独立审查**。
> **阶段边界**：MT-P3-04 启动恢复门禁仍是**独立后续任务**，本次**未**授权。
> **总状态**：🔴 `LIVE NO-GO`（不因本授权改变）。

#### 7.8.1 基线核实（本次实际检查结果）

| 项 | 实测值 |
|---|---|
| 分支 | `feature/trading-database` |
| HEAD | `fe53960d232ac9b1738d68a75f48ccf31cc8708c` |
| 暂存区 | 空 |
| 已修改（未提交） | 13 个跟踪文件（`+1640 / −142`） |
| 未跟踪 | 8 个（迁移 0002/0003 四件、`fill_wal.rs`、`fill_projection.rs`、两份 Phase 3 文档） |
| 生产迁移 / 生产 Settlement | **未执行 / 未启用** |

> 实施报告记录的 HEAD 仅作参考；**每次开工前必须重做本表核实**。

#### 7.8.2 阶段状态（冻结口径）

| 工作包 | 状态 |
|---|---|
| **MT-P3-01** | `FIXED — PENDING INDEPENDENT REVIEW` |
| **MT-P3-02** | `FIXED — PENDING INDEPENDENT REVIEW` |
| **MT-P3-03** | `FIXED — PENDING INDEPENDENT REVIEW`（2026-10-29 实施记录见 §7.8.7；**2026-10-30 审查登记 4 项 P0 未闭合，禁止验收/关闭**，见 §7.9） |
| **MT-P3-04** | **未批准**（独立后续任务） |
| **MT-P3-05** | 待 MT-P3-04 后另行安排 |

- 不得自动标记 `VERIFIED` / `CLOSED`。
- `P0-RISK-001` 继续 `PARTIAL`；`P0-RISK-004` 未 `VERIFIED/CLOSED`。 📌（历史表述，2026-10-19～10-30；已被 2026-12-08 独立审计判定取代：代码级预结算旁路 ✅ **VERIFIED**，生产结算源（UMA / C2 / C3）仍 ⛔ **BLOCKED**；Human 2026-12-27 裁定以该独立判为准；见 `docs/PHASE3_ROUND11_VERIFIED4_REVIEW_2026-12-08.md`、修复提交 `fe53960`）
- `OBS-FILL-03`、`OBS-FILL-06`：代码级修复声明，**等待独立验证**。
- `OBS-FILL-04`：费用来源待验证，**保持候选**。

#### 7.8.3 已知未完成事项（MT-P3-03 前置与遗留）

1. `FillProjectionRepo` 尚未接入 `server.rs` 启动或后台投影流程。
2. `fill_ingest_state` 水位持久化尚未建立。
3. `SettlementAccountingRepo`、D1 事务和 `apply_settlement` 错误通道尚未完成。
   - **2026-10-29 更新**：代码级已实现（`src/fast/settlement_repo.rs` + `service.rs` 错误通道），**待独立审查**；生产 `settlement_id` 未定，生产 D1 结算仍 fail-closed。
4. `settlement_gate_state` 尚无完整读写流程。
   - **2026-10-29 更新**：已实现 `persist_halt` / `load_gate_state` / `clear_halt(actor)` 与启动恢复读取；**启动门禁整体闭环仍属 MT-P3-04**。
5. WAL、PG、交易所对账完整性尚未接入 `Ready` 启动门禁。
6. 生产 `settlement_id` 尚未通过 POC-3 确定。
7. 真实交易所分页语义与 `feeRateBps` 实际费用关系尚未验证。

#### 7.8.4 MT-P3-03 任务分解

| 编号 | 实施范围 | 验收要求 | 状态 |
|---|---|---|---|
| **MT-P3-03-01** | 实现/完善 `SettlementAccountingRepo`；PG 事务原子处理 `accounting_effects`、`settlements`、`fills` 结算状态与关联字段；`(account_id, settlement_id)` 为幂等/冲突核心身份；复用 `PENDING/RETRYABLE` 与重试字段；**不新增 Settlement spool** | 三表同事务；并发重复不产生第二笔 effect；冲突不覆盖 | 🔧 已实施（待独立审查） |
| **MT-P3-03-02** | Preview/Commit 边界：`Preview → PG D1 COMMIT → 内存 commit → report_pnl`；Preview 只读；COMMIT 后才提交内存与 PnL；COMMIT 结果不明确时查询持久状态幂等恢复，无法判定则 fail-closed；重放不重复累计日 PnL | 事务失败不改内存账本；崩溃/重放不重复入账 | 🔧 已实施（待独立审查） |
| **MT-P3-03-03** | 错误传播：审查 `apply_settlement` 返回类型与调用链；持久化失败/身份冲突/状态不一致必须显式返回；不得退化为 `(0, 0.0)`；消费者不得忽略结果；按故障分类重试或 `TradingGate::halt` | 失败可区分、可重试、可审计；关键故障 fail-closed | 🔧 已实施（待独立审查） |
| **MT-P3-03-04** | 持久化 Halt：审查 `settlement_gate_state` 与 `TradingGate` 映射；Halt 可持久化/可恢复/不被普通启动意外清除；清除需授权并审计；无法完整接线须列为未完成依赖 | 重启后 Halt 保持；普通 reconcile 不覆盖；清除有审计 | 🔧 已实施（待独立审查） |
| **MT-P3-03-05** | 测试与交付：首次/重复结算、同身份异内容冲突、事务中途失败回滚、COMMIT 后崩溃恢复、COMMIT 歧义、Fill 与 effect 一致性、日 PnL 恢复与不重复记账、错误传播、持久 Halt 恢复与清除约束；报告命令/退出码/完整 diff/迁移状态/剩余风险 | 不以定向测试通过宣称阶段整体通过 | 🔧 已交付实施报告（待独立审查） |

#### 7.8.5 硬性约束（与 §7.7.2 同等效力）

1. 不修改 `0001_init.up.sql`。
2. 不擅自改变 `RiskConfig` 阈值、Aggregator、gRPC/proto 合约或既有交易语义。
3. 不新增独立 Settlement spool。
4. 不硬编码或猜测生产 `settlement_id`。
5. 不执行生产迁移或生产 Settlement 写入。
6. 不覆盖、删除或清理未经批准的工作区变更。
7. 不自动关闭任何 Finding。
8. **不得**将 Repo 级测试通过宣称为生产投影和启动恢复已经闭环。

#### 7.8.6 阶段放行与上线状态

- MT-P3-03 完成并提交报告后，**先独立审查**，再决定 MT-P3-04。
- MT-P3-04（启动恢复门禁）未完成且未独立验证前，**不得**声称启动恢复链路闭环。
- 所有关键持久化、恢复与对账条件通过独立验证前，整体保持 **`LIVE NO-GO`**。
- `P0-RISK-001 = PARTIAL`；`P0-RISK-004` 未 `VERIFIED/CLOSED`。 📌（历史表述，2026-10-19～10-30；已被 2026-12-08 独立审计判定取代：代码级预结算旁路 ✅ **VERIFIED**，生产结算源（UMA / C2 / C3）仍 ⛔ **BLOCKED**；Human 2026-12-27 裁定以该独立判为准；见 `docs/PHASE3_ROUND11_VERIFIED4_REVIEW_2026-12-08.md`、提交 `fe53960`）

#### 7.8.7 实施记录（2026-10-29，MT-P3-03）

> **性质**：实施者自证，**非**独立验收；**未**标记 `VERIFIED` / `CLOSED`；整体仍 **`LIVE NO-GO`**。
> **详细报告**：`docs/PHASE3_MT-P3-03_IMPLEMENTATION_REPORT_2026-10-29.md`。

**基线复核（2026-10-29 实测）**：分支 `feature/trading-database`；HEAD `fe53960`（未变）；已修改 14 个跟踪文件（`+2600 / −192`）；未跟踪 11 个（迁移 0002/0003 四件、`fill_wal.rs`、`fill_projection.rs`、`settlement_repo.rs`、`pg_test_support.rs`、三份 Phase 3 文档）；暂存区空；未提交、未推送、未清理。

**代码**

- 新增 `src/fast/settlement_repo.rs`：`SettlementRepo` 提供 D1 单事务（`settlements` + `accounting_effects` + `fills`）、`(account_id, settlement_id)` 幂等/冲突判定、COMMIT 歧义查询 `query_state`、`mark_retryable`、`mark_failed`（同事务写 `system_events(critical)`）、`daily_pnl_utc`（仅聚合 `accounting_effects`）、`persist_halt` / `load_gate_state` / `clear_halt(actor)`；**未新增独立 Settlement spool**。
- 新增 `src/fast/pg_test_support.rs`：PG 集成测试共享 schema 初始化（单 `OnceCell`，避免并发 `DROP SCHEMA` 互毁）。
- `src/fast/fill_records.rs`：新增只读 `preview_settlement_fills`；`FillLedgerCommitError` 实现 `Display`。
- `src/fast/market_events.rs`：`SettlementEvent.settlement_id: Option<String>`；新增 `mark_settled_with_identity`，`mark_settled` 以 `None` 委托（不猜测生产身份）。
- `src/grpc/service.rs`：`apply_settlement` 改为 `Result<SettlementOutcome, SettlementError>`；PG 路径严格 `Preview（只读）→ D1 COMMIT → 内存 commit → report_pnl`；`AlreadyApplied` 不重复 `report_pnl`；消费者显式处理 `Err`（不再丢弃）；`SettlementOutcome { settled_count, pnl_delta, already_applied }`。
- `src/bin/server.rs`：`TRADING_DATABASE_URL` 存在时挂载 `SettlementRepo`，并在启动时读取 `settlement_gate_state` 恢复持久化 Halt（读取失败 fail-closed 保持 Halted）。

**迁移**：仅新增 `0002_m2_settlement_d1.{up,down}.sql`（retry 字段 + `settlement_gate_state`）与 `0003_m3_fill_projection.{up,down}.sql`（`fills.source/exchange_trade_ts/fee_rate_bps`）；`0001_init.up.sql` **未修改**；`CHECKSUMS.txt` 已登记真实 SHA-256。

**测试（真实嵌入式 PostgreSQL 17.11，`127.0.0.1:55433`）**

- `cargo test settlement_repo` → 10 passed / 0 failed（首次写入+fill 结算、重复幂等、同身份异内容冲突、并发重复仅一笔 effect、事务中途失败全回滚、COMMIT 歧义可查询恢复、日 PnL 仅取 `accounting_effects`、RETRYABLE/FAILED 持久化、缺方向拒绝且不落库、PG 不可达分类）。
- `cargo test fill_projection` → 5 passed / 0 failed。
- `cargo test mt_p3_03` → 6 passed / 0 failed（非法输入不 Halt、旧内存路径、缺身份 fail-closed + 持久 Halt、方向缺失 fail-closed、PG happy path + 重放不重复 PnL、PG 不可达错误上抛 + Halt）。
- 全量 `cargo test --target x86_64-pc-windows-msvc` → **432 lib + 4 bin + 18 p0 + 1 doctest = 455 passed / 1 ignored**，exit 0。
- `cargo clippy --all-targets` → exit 0；lib 21 warnings、lib test 19 duplicates（**均为既有基线，无新增**）。
- `cargo fmt --check` → exit 1，**73 hunk**（与基线一致，无新增）。
- `git diff --check` → exit 0。

**剩余未完成（不得据此宣称闭环）**

1. 生产 `settlement_id` 未定（POC-3 前置）→ 生产 D1 结算保持 fail-closed。
2. `FillProjectionRepo` 运行期接线、`fill_ingest_state` 水位仍缺（MT-P3-04）。
3. WAL / PG / 交易所对账完整性尚未纳入 `Ready` 启动门禁（MT-P3-04）。
4. 真实 CLOB/Data API 分页包装与 `feeRateBps` 费用语义未验证（`OBS-FILL-04` 仍为候选）。
5. Python 验收（`pytest`）本轮**尝试失败于环境**（`testing.postgresql` 的 `initdb` 在中文 locale + 临时目录下报错，全部为 fixture `ERROR`）；未获得有效 Python 证据，历史 175 passed 不代表本轮结果。Rust 侧改用独立 PG 实例，不受影响。

#### 7.9 代码审查登记：Phase 3 四文件（2026-10-30）

> **来源**：`C:\Users\32389\Downloads\MASTER_TASKS_P3_CODE_REVIEW.md`；逐字归档 `docs/PHASE3_CODE_REVIEW_2026-10-30.md`（SHA-256 一致）。
> **审查对象**：`settlement_repo.rs`、`fill_records.rs`、`service.rs`、`server.rs`。
> **性质**：静态审查发现 / 待验证项，**不代表均已在运行时复现**；本轮**只登记**，未修改代码、未关闭任何 Finding。
> **明细**：`BUG_TRACKER.md` **§二-K**（任务级 `RV-*`）与 **§二-L**（文件级 `SR/FR/SVC/SRV`）。
> **状态**：🔴 `LIVE NO-GO` 不变。

##### 7.9.1 审查项与状态

| 编号 | 标题 | 级别 | 状态 | 归属 |
|---|---|---|---|---|
| `MT-P3-RV-001` | Settlement COMMIT ambiguity 与恢复 | P0 | ✅ **VERIFIED**（2026-12-27；**仅限**已修复子项 `SR-001`/`SVC-02`；OPEN 子项 `SR-003`/`SR-002` 不在本次范围。复审人 WorkBuddy（senior-developer，非实施者），依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`；Human 已批准回填（提交 `d279114`）；见 `BUG_TRACKER.md` §二-K §1） | MT-P3-03 修复轮 |
| `MT-P3-RV-002` | `FillLedger::record()` 原子幂等 | P0 | ✅ **VERIFIED**（2026-12-27；**仅限**已修复子项 `FR-001`/`FR-003`/`FR-004`；`SR-003`/`SR-002` 仍 OPEN。勘误：报告 §7.2「`known_trade_matches` 忽略 `filled_at`」表述有误 —— 代码实际**比较** `filled_at`；复审人 WorkBuddy（非实施者），依据同上报告；Human 已批准回填；见 `BUG_TRACKER.md` §二-K §1） | MT-P3-01/03 修复轮 |
| `MT-P3-RV-003` | Preview / Commit 绑定同一成交快照 | P0 | ✅ **VERIFIED**（2026-12-27；**仅限**已修复子项 `FR-002`/`FR-008`；`FR-007` 仍 OPEN；复审人 WorkBuddy（非实施者），依据同上报告；Human 已批准回填；见 `BUG_TRACKER.md` §二-K §1） | MT-P3-03 修复轮 |
| `MT-P3-RV-004` | 生产启动强制 PG 与完整账务恢复 | P0 | ⚠️ **任务级整体不标 VERIFIED**（2026-12-27 复审结论 APPROVE WITH COMMENTS，任务级 NO）：门禁已实现；恢复链由 MT-P3-04（`b631f1c`）交付；子项 `SRV-001` 已单独 ✅ VERIFIED，`SRV-002` 仍 OPEN（其 OPEN 理由口径滞后于 HEAD，`run_startup_recovery_with_lifecycle` 已接线，待口径裁定）；复审人 WorkBuddy（非实施者），依据同上报告；见 `BUG_TRACKER.md` §二-K §1 | MT-P3-04 |
| `MT-P3-RV-005` | Service `AlreadyApplied` / `Ambiguous` 错误处理 | P1 | 🔧 Batch 1 已修复（待复审） | MT-P3-03 修复轮 |
| `MT-P3-RV-006` | `SettlementRepo` 幂等与数据完整性 | P1 | ⬜ TODO（未修复） | MT-P3-03 修复轮 |
| `MT-P3-RV-007` | 数值精度与合法性 | P1 | ⬜ TODO（未修复） | MT-P3-03 修复轮 |
| `MT-P3-RV-008` | `FillRecord` 生命周期与逐笔结算口径 | P1 | ⬜ TODO（未修复） | MT-P3-01/03 修复轮 |
| `MT-P3-RV-009` | 后台 `TradingGate` 与 Recovery 收敛 | P1 | ⬜ TODO（未修复） | MT-P3-04 |
| `MT-P3-RV-010` | 凭证与 `MarketEventPoller` Fail-Closed | P1 | ⬜ TODO（未修复） | MT-P3-04 |
| `MT-P3-RV-011` | Fill Projection 与 watermark 生产接线 | P1 | ⬜ TODO（未接线） | MT-P3-04 |
| `SR-011` ~ `SR-013`、`FR-010`、`SRV-008/009` | 时间戳范围、`fills_updated` 语义、测试隔离、slippage 口径、错误上下文与恢复输出 | P2 | ⬜ TODO | 各修复轮 |

> **断点（2026-12-27；2027-01-01 勘误）**：`MT-P3-RV-001` / `RV-002` / `RV-003` 代码已入库（`a692590`，2026-11-26）——「**至今无任何非实施者独立复审**」为 **2026-12-27 复审前**的当时状态；该独立复审**已于 2026-12-27 完成**（WorkBuddy，senior-developer，非实施者；结论 APPROVE WITH COMMENTS），报告 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`（归档提交 `2cdf7e7`），verdict 已回填 `BUG_TRACKER.md` §二-K §1（提交 `d279114`）。`RV-004` 门禁已实现、恢复链由 `MT-P3-04`（`b631f1c`）交付；其复审同样已完成，但**任务级整体不标 VERIFIED**（仅 `SRV-001` 单独 VERIFIED，`SRV-002` 仍 OPEN）。
> **下一步**：Batch-1（`RV-001..004`）复审**已闭合**；剩余 = 仍 OPEN 的子项 `SR-002` / `SR-003` / `FR-007` / `SRV-002`（**不得**随本批次关闭）+ `MT-P3-RV-005..011` 与 P2 候选的后续批次复审（沿用 `docs/REVIEW_PACKET_MT-P3-RV_BATCH1_2026-12-27.md` 同等格式：复审人身份 + 日期 + 复审的 commit + 门禁数字与退出码 + 是否可标 `VERIFIED`）。
> **约束**：复审人已定为 WorkBuddy（senior-developer，非实施者）；未回填 verdict 前不得标 `VERIFIED` / `CLOSED`（Batch-1 已回填，其余仍适用）；`LIVE = NO-GO` 不变。

##### 7.9.2 定位参考（实施者自查，不作为“已修复/已复现”结论）

| 编号 | 当前代码位置 | 初判 |
|---|---|---|
| RV-001 | `service.rs::apply_settlement_pg`（`AlreadyApplied` / `Ambiguous` 分支）、`fill_records.rs::commit_settlement` | 部分实现：歧义查询存在；内存 commit 错误被忽略 |
| RV-002 | `fill_records.rs::record` | 未拒绝空 `trade_id`；幂等/冲突语义未在此层闭合 |
| RV-003 | `fill_records.rs::commit_settlement` | 仅比较 `count` 与 Σ PnL（`to_bits`），未绑定逐笔集合身份 |
| RV-004 | `server.rs` 启动顺序（PG → Halt 恢复 → FastExecutor → 对账） | 无 production/paper 显式区分；缺失即内存模式（仅 `warn!`） |
| RV-005 | `service.rs` `AlreadyApplied` 分支 | `warn!` 后返回成功（审查所指问题） |
| RV-006 | `settlement_repo.rs::commit_settlement` 冲突字段集；`mark_retryable`；`mark_failed` | 冲突仅比 effect canonical 字段；`mark_retryable` 未检查 affected rows；`mark_failed` 仅有 `status <> 'ACCOUNTED'` 守卫 |
| RV-007 | `settlement_repo.rs::num()`（`format!("{v:.6}")`） | 所有金额/数量统一 6 位，无字段级精度策略 |
| RV-008 | `FillRecord::new()` 调用方；`settle_by_token_with_pnl` | 测试以 `new + mark_filled` 构造“真实成交”；找不到 order 聚合时静默跳过 |
| RV-009 / RV-010 | `server.rs` 后台对账 / Secret 读取 | 未逐项核对 |
| RV-011 | `FillProjectionRepo` | 运行期未接线（已知） |

##### 7.9.3 对阶段门禁的影响

- **MT-P3-03 不得验收/关闭**：4 项 P0 未闭合；`FIXED` 仅为实施者声明。
- **MT-P3-04** 仍未批准；其验收范围至少应覆盖 `RV-004`、`RV-009`、`RV-010`、`RV-011`。
- 生产 `settlement_id`（POC-3）未解决前保持 fail-closed，**不得**以审查项修复为由推导身份。
- 关闭条件（审查 §5）：每项须附 commit、修改文件、测试名称与**实际输出**、数据库/重启/并发证据、独立复审结果；实施报告或单测数量不足以关闭 P0；`pytest` 环境失败不得记为通过。

##### 7.9.4 建议处置顺序（待授权）

`RV-001 → RV-003 → RV-002 → RV-004`（P0）→ `RV-005 ~ RV-011`（P1）→ P2。
修复期间继续遵守 §7.8.5 冻结约束（不改 `0001`、不改 `RiskConfig`/proto/交易语义、不新增 spool），不得借修复扩大范围。

##### 7.9.5 文件级明细登记（2026-10-30，`BUG_TRACKER.md` §二-L）

> 来源：`C:\Users\32389\Downloads\BUGTRACKER_P3_FOUR_FILE_FINDINGS.MD`；逐字归档 `docs/PHASE3_FOUR_FILE_FINDINGS_2026-10-30.md`（SHA-256 `C8DA86AC…`）。
> 39 项 = P0 **8** + P1 **22** + P2 **9**（`OPEN` 31 / `NEEDS-VERIFICATION` 8）；本轮未重跑测试，状态沿用源文件。

| 任务级（§7.9.1） | 文件级明细 |
|---|---|
| `RV-001` | `SR-001`、`SVC-02` |
| `RV-002` | `FR-001`、`FR-003`、`FR-004`、`SR-003` |
| `RV-003` | `FR-002`、`FR-007`、`FR-008` |
| `RV-004` | `SRV-001`、`SRV-002` |
| `RV-005` | `SVC-01`、`SVC-02` |
| `RV-006` | `SR-003 ~ SR-010` |
| `RV-007` | `SR-002`、`FR-006`、`FR-007`、`FR-008` |
| `RV-008` | `FR-005`、`FR-009`、`FR-011`、`FR-012` |
| `RV-009` | `SRV-003`、`SRV-004`、`SRV-005`、`SRV-010` |
| `RV-010` | `SRV-006`、`SRV-007` |
| `RV-011` | 明细单未单列（见 MT-P3-03 报告未完成项、`SRV-002`） |
| 未映射 | `SVC-03`、`SVC-04`（须并入修复批次） |

**P0 全集（8 项，均未修复）**：`SR-001`、`SR-002`、`FR-001`、`FR-002`、`SVC-01`、`SVC-02`、`SRV-001`、`SRV-002`。

**修复批次（源文件 §F，未授权执行）**

| 批次 | 范围 |
|---|---|
| Batch 1（P0） | `SR-001/002`、`FR-001/002`、`SVC-01/02`、`SRV-001/002` |
| Batch 2（P1） | `SR-003~010`、`FR-003~009`、`SVC-03/04`、`SRV-003~007` |
| Batch 3（P2） | `SR-011~013`、`FR-010~012`、`SRV-008~010` |

**跨文件依赖（源文件 §E）**：`SR-001 ↔ SVC-02` 必须同批修复；`FR-001/003/004 ↔` WAL replay / projection；`FR-002/008 ↔ SVC-01/02`；`SR-002 ↔ FR-007/008`；`SRV-001/002 ↔` POC-3；`SRV-003/004/005/010 ↔ TradingGate`。

#### 7.10 Batch 1（P0）修复记录（2026-10-30）

> **依据**：`OPENCODE_INSTRUCTIONS_P3_FOUR_FILE_REMEDIATION.md` §3（仅 Batch 1）。
> **报告**：`docs/PHASE3_MT-P3-03_BATCH1_REMEDIATION_2026-10-30.md`。
> **性质**：实施者自证，**非独立复审**；未标记 `VERIFIED`/`CLOSED`；`LIVE NO-GO` 不变。

##### 7.10.1 修复项

> 📌 **2027-01-01 勘误（Nit-2）**：下表「状态」列为 **2026-12-27 独立复审前**的快照 —— `SR-001` / `SVC-02` / `FR-001` / `FR-003` / `FR-004` / `FR-002` / `FR-008` / `SRV-001` 已于 2026-12-27 由 WorkBuddy（senior-developer，非实施者）升 ✅ **VERIFIED**（依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`）；`SVC-01` 仍 `FIXED-PENDING-REVIEW`，`SRV-002` 仍 ⚠️ **OPEN**。现行状态见 §7.9.1 与 `BUG_TRACKER.md` §二-L §9。

| Finding | 修复要点 | 状态 |
|---|---|---|
| `SR-001` | COMMIT 错误归 `Ambiguous`；COMMIT 前失败保持确定分类；服务层逐状态处理 | 🔧 待独立复审 |
| `SVC-01` / `SVC-02` | `Accounted` 后内存 commit 失败 → Halt + `Err(LedgerCommit)` | 🔧 待独立复审 |
| `FR-001` | 空 `trade_id` 拒绝；`Duplicate` / `Conflict`；订单聚合不重复累计 | 🔧 待独立复审 |
| `FR-003` | 移除 claim→record 两步；WAL 重放单次原子入账 | 🔧 待独立复审 |
| `FR-004` | 单 `RwLock<LedgerInner>` 覆盖 fills/orders/seen | 🔧 待独立复审 |
| `FR-002` | Preview 稳定快照 + 摘要；Commit 全量校验 | 🔧 待独立复审 |
| `FR-008` | 稳定排序累加 + bit 摘要；无 epsilon | 🔧 待独立复审 |
| `SRV-001` | `TRADING_ENV` 显式化；production 缺 DB/仓储/Halt 不可读 → 启动失败 | 🔧 待独立复审 |
| `SRV-002` | 启动恢复**门禁**已实现（production 必然 fail-closed）；恢复链本体未实现 | ⚠️ **仍 OPEN**（MT-P3-04） |

##### 7.10.2 代码与测试

- 新增 `src/fast/startup_gate.rs`；修改 `fill_records.rs`、`service.rs`、`settlement_repo.rs`、`server.rs`、`executor.rs`、`mod.rs`。
- 真实 PG 17.11：`cargo test settlement_repo` 11、`fill_records` 27、`startup_gate` 10、`batch1` 5、`mt_p3_03` 6。
- 全量 `cargo test`：**477 passed / 1 ignored / 0 failed**（lib 454 + bin 4 + p0 18 + doctest 1），exit 0。
- `cargo clippy --all-targets` exit 0（21 + 19 duplicates，基线）；`-D warnings` exit 101（仅 21 项既有 warning）。
- `cargo fmt --check` exit 1，**72 hunk**（基线 73，净 −1，无新增）；`git diff --check` exit 0。
- `pytest` 环境失败（`initdb`），不得记为通过。

##### 7.10.3 未完成 / 待裁决

1. **`SRV-002` 恢复链**：WAL replay/completeness、FillProjection recovery、runtime PnL recovery、未完成 settlement 扫描 → **MT-P3-04（未批准）**。在此之前 production 不能启动（预期）。
2. **`SR-002`（精度）**：审查 §F 列为 Batch 1，执行指令 §3 未列 → 本次未改，**待裁决**。
3. **Batch 2 / 3 未开始**（`SR-003~013`、`FR-005~012`、`SVC-03/04`、`SRV-003~010`）。
4. 生产 `settlement_id`（POC-3）仍未解决 → 生产 D1 结算 fail-closed。
5. 未提交；无 commit hash；复审需以工作区为准。

##### 7.10.4 放行口径

- Batch 1 完成**不等于** P0 关闭；需**独立复审**逐项核对。
- 在 `SRV-002` 恢复链（MT-P3-04）与 POC-3 未完成前，**不得**声称启动恢复闭环或生产可用。


#### 7.11 六文件源码审查与整改总任务清单（2026-11-07 登记）

> **来源**：Human 2026-11-07 提供的《Phase 3 — 六文件源码审查与整改总任务清单》。
> **审查范围**：`fill_records.rs`、`service.rs`、`executor.rs`、`settlement_repo.rs`、`startup_gate.rs`、`server.rs`。
> **登记性质**：本轮**只登记**，未修改代码、未关闭任何 Finding、未开始整改。
> **当前结论**：🔴 **`LIVE NO-GO`**；所有 P0 关闭、恢复链完整接通并独立验收前，禁止真实资金交易。
> **Bugtracker**：`BUG_TRACKER.md` **§二-M**（逐项状态、验收证据模板）。
> **统计**：P0 **3** / P1 **15** / P2 **8**，合计 **26**。Batch A/B/C 已实施（§7.11.11~13）：`P0-02` = IN_PROGRESS；`P0-03` / `P1-13` = BLOCKED；其余已修复项为 `FIXED_PENDING_REVIEW`。

> **与既有条目的关系（不得混淆）**
> - 2026-10-30 Batch 1 的 `FR-002`/`FR-008` 只覆盖**内存侧** Preview/Commit 快照，**不等同**于本节 `P0-01` 要求的 **DB fills 集合**校验。
> - `startup_gate.rs` 的恢复门禁（`SRV-002`）只是**门禁**；`P0-02` 要求的是 FillWal 的真实装配、重放、校验与完整性对账。
> - `P1-06` 正是 Batch 1 引入的 `known_trade_matches`（忽略 `filled_at`）取舍，现被正式列为 P1。
> - 既有 `SR-*` / `FR-*` / `SVC-*` / `SRV-*` 的独立复审状态不因本节登记而改变。

##### 7.11.1 审查目标

核验六文件之间的调用链与状态一致性，重点：

1. Settlement 持久化事务与内存提交边界；
2. FillLedger 幂等与成交事实一致性；
3. Preview / Commit 生命周期；
4. 执行器成交处理路径；
5. Fill WAL 接入与恢复；
6. PostgreSQL 持久化状态；
7. 启动恢复门禁；
8. 生产环境 READY 条件。

审查原则：以实际源码为准；实施报告的 `FIXED` 不视为已修复；无源码证据标待验证；无测试证据不得标测试通过；不得为通过测试绕过启动门禁。

##### 7.11.2 P0 阻断任务（3 项，均 ⬜ OPEN）

**`MT-P3-SR-P0-01` — Settlement `AlreadyApplied` 成交集合身份验证**

- **涉及**：`settlement_repo.rs`、`service.rs`。
- **问题**：`accounting_effects` 已存在时主要比较 Settlement canonical fields / PnL，未完整比较本次 `req.fills` 与 DB 已持久化 fills 集合。两组不同成交可能总 PnL 相同，被误判为同一次结算，导致 DB 与内存 Preview 分叉后继续提交。
- **整改要求**：
  1. 建立稳定的成交集合 digest；
  2. digest 覆盖 `trade_id`、`order_id`、`side`/`direction`、token、price、size、fee、`filled_at`；
  3. `AlreadyApplied` 必须验证 DB 成交集合与本次请求完全一致；
  4. 不一致 → `Conflict`；
  5. `Conflict` 必须触发 Halt；
  6. 不得继续提交本次内存 Preview。
- **必须测试**：不同 `trade_id` 集合但总 PnL 相同；相同集合重复结算；DB 缺失成交记录；DB 多出成交记录；成交字段不同但 PnL 相同。
- **验收**：集合一致才可 `AlreadyApplied`；不一致必须 `Conflict`/Halt；不允许 DB 与内存状态分叉。
- **状态**：`FIXED_PENDING_REVIEW`（Batch A / 2026-11-07；限制：`fills` 无 `settlement_id`，按 `settled_at` 关联）。

**`MT-P3-SR-P0-02` — Server 启动流程接入 FillWal**

- **涉及**：`server.rs`、`service.rs`、`startup_gate.rs`。
- **问题**：Service 默认 `fill_wal=None`；`on_market_trade()` 仅在挂载 WAL 后才先 append+fsync。启动流程未证明：创建 FillWal、WAL replay、校验 replay、completeness reconciliation、`set_fill_wal()`、全部恢复成功后才 READY。风险：成交已入内存但 Settlement 持久化前崩溃 → 成交事实可能丢失。
- **整改要求**：
  1. Server 启动时创建 FillWal；
  2. 执行 WAL replay；
  3. 校验 replay 数据；
  4. 执行 completeness reconciliation；
  5. 恢复成功后挂载 FillWal；
  6. 所有恢复步骤完成后才允许 READY；
  7. 任意步骤失败必须阻止 READY。
- **必须测试**：真实 Server 装配路径；WAL 初始化失败；replay 失败；数据损坏；completeness 失败；WAL 未挂载时禁止接收生产成交；恢复完成后 Service 确实使用 WAL。
- **状态**：`IN_PROGRESS`（Batch B：open/replay/恢复/挂载/require_wal/门禁已实现；**completeness reconciliation 未接线、进程级启动测试缺失**）。

**`MT-P3-SR-P0-03` — 生产 `settlement_id` 来源验证**

- **涉及**：`service.rs`、生产事件来源相关文件。
- **问题**：Service 缺少 `settlement_id` 时会 fail-closed，但六文件未证明生产事件源可提供稳定、唯一、可重放的 `settlement_id`。
- **整改要求**：
  1. 明确生产 `settlement_id` 字段来源；
  2. 明确唯一性范围；
  3. 同一结算事件重放时 ID 稳定；
  4. 不同结算周期使用不同 ID；
  5. 提供真实生产事件样本；
  6. 增加重启与事件重放测试。
- **验收**：同一事件重复处理不生成新结算身份；不同周期不误用同一 ID；无法确定身份必须 fail-closed。
- **状态**：`BLOCKED`（无生产事件源/样本可证明稳定唯一 ID；见 Batch C 报告 §3）。

##### 7.11.3 P1 整改任务（15 项，均 ⬜ OPEN）

| 编号 | 问题 | 整改要求 | 状态 |
|---|---|---|---|
| `MT-P3-SR-P1-01` | FillLedger 与 WAL 的成交事实字段可能不一致（limit_price 取成交价、`filled_at` 取本机时间、fee 固定 0；WAL 可能用 OrderStore 限价与事件时间） | 建立统一规范化 `FillFact`，再分别生成 FillLedger 与 WAL 记录 | 🔧 FIXED_PENDING_REVIEW |
| `MT-P3-SR-P1-02` | `fee=0`、`fee_rate_bps=None`，净 PnL 可能高估 | 明确手续费权威来源、maker/taker 口径、缺失时策略 | ⛔ **BLOCKED**（无生产样本/权威口径） |
| `MT-P3-SR-P1-03` | `mark_retryable` 的 UPDATE 影响 0 行仍可能返回成功 | 检查 affected rows，明确 Missing 处理 | 🔧 FIXED_PENDING_REVIEW |
| `MT-P3-SR-P1-04` | `halt_persisted` 持久化失败仅记日志，调用方无法确认 durable Halt | 返回明确持久化结果；区分内存 Halt 与 durable Halt；失败不得伪装成功 | 🔧 FIXED_PENDING_REVIEW |
| `MT-P3-SR-P1-05` | Startup Gate 空 `steps` 可能通过 | 内置 required steps；缺失视为 Unavailable；拒绝重复步骤；未知步骤明确处理 | 🔧 FIXED_PENDING_REVIEW |
| `MT-P3-SR-P1-06` | `known_trade_matches()` 忽略 `filled_at`，但 `record()` 比较 `filled_at`，口径不一致 | 统一重复成交判定；增加跨秒并发重复成交测试 | 🔧 FIXED_PENDING_REVIEW |
| `MT-P3-SR-P1-07` | FillLedger / Service / Repo 对成交字段校验不足 | finite、正数、side 校验；订单聚合一致性；未知 side 显式报错 | 🔧 FIXED_PENDING_REVIEW（`compute_pnl` 见 P2-05） |
| `MT-P3-SR-P1-08` | 已有 `accounting_effect` 时未完整校验 Settlement 行与 `accounting_effect_id` 关联 | 异常关联必须 `Conflict`/Halt | 🔧 FIXED_PENDING_REVIEW |
| `MT-P3-SR-P1-09` | PG 重复 `trade_id` 检查字段不足（未比较 `limit_price`、`filled_at`、`fee_rate_bps`） | 补齐关键字段冲突检查 | 🔧 FIXED_PENDING_REVIEW |
| `MT-P3-SR-P1-10` | `clear_halt` 仅检查 actor 非空 | 增加恢复条件、授权规则、审计记录；不得无条件解除 Halt | 🔧 FIXED_PENDING_REVIEW |
| `MT-P3-SR-P1-11` | Secret 文件读取失败后静默回退环境变量 | 已配置但读取失败 → 启动失败；仅未配置时允许既定 fallback | 🔧 FIXED_PENDING_REVIEW |
| `MT-P3-SR-P1-12` | Poller 启用时 Token Registry 读取失败可能以空列表继续 | Registry 失败 → 初始化失败；必需 Token 为空明确报错；数据源不可用阻止 READY | 🔧 FIXED_PENDING_REVIEW |
| `MT-P3-SR-P1-13` | PG pool 使用 `NoTls` | 确认生产网络拓扑；跨不可信网络必须支持 TLS 与证书校验 | ⛔ **BLOCKED**（compose 无 PG 服务，拓扑未定义） |
| `MT-P3-SR-P1-14` | `format!("{v:.6}")` 统一六位小数可能损失精度 | 定义 price/size/fee/PnL 字段级精度与舍入；不得修改冻结 migration | 🔧 FIXED_PENDING_REVIEW（outcome 修正为 4dp） |
| `MT-P3-SR-P1-15` | `cancel()` 可能把已成交 Fill 一并置 `Cancelled`（Settlement Preview 会排除） | 只取消未成交剩余；已成交保持 `Filled`；核对全仓调用方；增加部分成交后取消测试 | 🔧 FIXED_PENDING_REVIEW |

##### 7.11.4 P2 整改任务（8 项，均 ⬜ OPEN）

| 编号 | 问题 | 整改要求 | 状态 |
|---|---|---|---|
| `MT-P3-SR-P2-01` | `u64 as i64` | 使用 `i64::try_from()` | 🔧 FIXED_PENDING_REVIEW |
| `MT-P3-SR-P2-02` | `mark_failed` 未检查 affected rows | 检查行数，处理 Missing | 🔧 FIXED_PENDING_REVIEW |
| `MT-P3-SR-P2-03` | 新建订单投影字段语义 | 核对 `requested_size` / `status` | 🔧 FIXED_PENDING_REVIEW |
| `MT-P3-SR-P2-04` | 已有 `client_order_id` 投影 | 完整核对 `exchange_order_id` | 🔧 FIXED_PENDING_REVIEW |
| `MT-P3-SR-P2-05` | 未知 side 返回 `PnL=0` | 显式错误 | 🔧 FIXED_PENDING_REVIEW |
| `MT-P3-SR-P2-06` | WAL replay 部分失败 | 明确部分成功语义，失败阻止 READY | 🔧 FIXED_PENDING_REVIEW |
| `MT-P3-SR-P2-07` | `apply_recovery` 返回 action 数量 | 改为逐项成功结果 | 🔧 FIXED_PENDING_REVIEW |
| `MT-P3-SR-P2-08` | FastExecutor warmup 结果被忽略 | 明确硬门禁或可降级策略 | 🔧 FIXED_PENDING_REVIEW |

##### 7.11.5 修复批次（未授权执行）

| 批次 | 范围 |
|---|---|
| **Batch A** — 账务身份与成交事实 | `P0-01`、`P1-01`、`P1-02`、`P1-06`、`P1-07`、`P1-08`、`P1-09`、`P1-14` |
| **Batch B** — 持久化状态与启动门禁 | `P1-03`、`P1-04`、`P1-05`、`P1-10`、`P1-11`、`P1-12`、`P0-02` |
| **Batch C** — 生产运行条件与外围风险 | `P0-03`、`P1-13`、`P1-15`、`P2-01` 至 `P2-08` |

##### 7.11.6 不可违反的架构约束

1. Schema v3.1 已冻结。
2. `db/migrations/0001_init.up.sql` 不可修改。
3. 未经批准不得改变 `RiskConfig` 阈值。
4. 不得改变交易语义、策略参数、aggregator 或 gRPC/proto contract。
5. 不新增独立 Settlement spool。
6. Settlement 顺序固定：Preview（只读）→ PG 单一事务 COMMIT → 内存 commit → `report_pnl`。
7. COMMIT 前不得不可逆修改 FillLedger / FillStatus / daily PnL / risk state。
8. COMMIT 结果不确定时按 `account_id + settlement_id` 查询。
9. 仍不确定必须 fail-closed / Halt。
10. `accounting_effects` 是 daily PnL 持久化权威。
11. `pnl_records` 仅用于审计。
12. SELL 使用 FIFO 成本基础。
13. BUY fills 减少 `open_size`。
14. 最终结算只应用剩余 open shares。
15. **不得为了通过测试将 Recovery 的 `Unavailable` 改为 `Ok`。**

##### 7.11.7 当前 Production 启动状态

`startup_gate.rs` 中下列恢复步骤仍为 `Unavailable`：

- `fill_wal_replay`
- `fill_projection_recovery`
- `runtime_pnl_recovery`
- `settlement_recovery`

因此当前 production 即使 DB / SettlementRepo / Halt 正常，也**必须拒绝 READY**。这是正确的 fail-closed 保护，**不得弱化**。

##### 7.11.8 验收标准（每项修复必须提供）

1. 修改文件及具体 diff；
2. 新增或修改测试；
3. 定向测试结果；
4. Rust 全量 `cargo test`；
5. `cargo clippy --all-targets`；
6. `cargo fmt --check`；
7. `git diff --check`；
8. Python `pytest` 结果；
9. Bugtracker 状态与证据。

口径：`pytest` 环境失败标 `BLOCKED`/`ERROR`；clippy 必须说明基线而非只报“无新增”；fmt 必须区分原有与新增；不接受仅“修复完成”的文字报告。

##### 7.11.9 上线门禁（全部满足前保持 `LIVE NO-GO`）

- `P0-01` 关闭并通过独立复审；
- `P0-02` 关闭并通过真实 Server 装配测试；
- `P0-03` 关闭并通过生产事件重放测试；
- WAL / Fill Projection / PnL / Settlement Recovery 完整接通；
- Startup Gate 的 required steps 全部有真实实现；
- 全部验收测试通过；
- 无 DB 与内存账务状态分叉。

##### 7.11.10 登记状态

- 本节 26 项初始全部登记；**Batch A / B / C 已实施**（§7.11.11~13）：`P0-02` = `IN_PROGRESS`，`P0-03` / `P1-13` = `BLOCKED`，其余 `FIXED_PENDING_REVIEW`。
- 未修改 `0001_init.up.sql`、`RiskConfig`、aggregator、proto 或交易语义。
- 未提交、未推送、未清理工作区。
- 下一步：独立复审（逐项核对证据）、`P0-03` 上游决策、`P1-13` 拓扑/证书决策、MT-P3-04 恢复链。


##### 7.11.11 Batch A 执行记录（2026-11-07，FIXED_PENDING_REVIEW）

> 报告：`docs/PHASE3_SIX_FILE_BATCH_A_REPORT_2026-11-07.md`；Bugtracker：`BUG_TRACKER.md` §二-M §10。
> 未提交；未声明 `VERIFIED` / `LIVE GO`。

**修复项**

| ID | 结果 |
|---|---|
| `P0-01` | `AlreadyApplied` 增加 **DB 成交集合摘要** 校验（新增 `fill_identity`）；不一致 → `Conflict` → Halt |
| `P1-01` | WAL 与 FillLedger 共用同一 `FillFact`（`FillRecord::from_fact`） |
| `P1-06` | 预检与 `record` 统一含 `filled_at`；交易所时间缺失时复用首次值 |
| `P1-07` | side/size/price/fee/filled_at 校验 + 订单聚合 token/side 一致性 |
| `P1-08` | settlement 行 + `accounting_effect_id` 关联校验 |
| `P1-09` | 重复 `trade_id` 冲突补齐 `limit_price` / `filled_at` / `fee_rate_bps` |
| `P1-14` | 字段级精度（price/size/fee/pnl=6，**outcome=4**） |
| `P1-02` | **BLOCKED**：无生产手续费样本/权威口径，未改 fee 语义 |

**证据**

- `cargo test`（真实 PG 17.11）：**491 passed / 1 ignored / 0 failed**。
- `settlement_repo` 16；`fill_identity` 6；`fill_records` 29；`service` 全通过。
- `clippy --all-targets` exit 0（21 + 19 duplicates 基线）；`-D warnings` exit 101（仅 21 项既有 warning）。
- `fmt --check` exit 1，**72 hunk**（与 Batch 1 结束态逐文件一致，无新增）。
- `git diff --check` exit 0；`pytest` **BLOCKED**（initdb 环境）。

**限制与依赖**

- `fills` 表无 `settlement_id` 列 → 以 `(account, token, status='settled', settled_at)` 关联；强 FK 需新 migration 审批。
- `P1-02` 需上游样本；`compute_pnl` 未知 side 仍返回 0（`P2-05`）。
- Batch B（`P1-03/04/05/10/11/12` + `P0-02`）与 Batch C **未开始**。


##### 7.11.12 Batch B 执行记录（2026-11-07）

> 报告：`docs/PHASE3_SIX_FILE_BATCH_B_REPORT_2026-11-07.md`；Bugtracker：`BUG_TRACKER.md` §二-M §11。
> 未提交；未声明 `VERIFIED` / `LIVE GO`。

**修复项**

| ID | 结果 |
|---|---|
| `P1-03` / `P2-02` | `mark_retryable` / `mark_failed` 检查 affected rows；Missing → `NotFound`；ACCOUNTED 幂等 no-op；已有 effect 禁止 FAILED |
| `P1-04` | `halt_persisted` 返回 `HaltDurability`（MemoryAndDurable / MemoryOnly） |
| `P1-05` | `REQUIRED_STEPS` 内置；空/缺失/重复/未知 steps 全部拒绝 |
| `P1-10` | `clear_halt(actor, reason, recovery_confirmed)` + `system_events` 审计 + 二次清除 no-op |
| `P1-11` | 已配置 secret 读取失败/为空 → 启动失败；仅未配置时 fallback |
| `P1-12` | Poller 启用时 Registry 失败/空 token → 启动失败 |
| `P0-02` | **IN_PROGRESS**：`TRADING_FILL_WAL_PATH` → open → replay/校验 → FillLedger 恢复 → 挂载 → `require_fill_wal` → 门禁；**completeness 未接线** |

**证据**

- `cargo test`（真实 PG 17.11）：**503 passed / 1 ignored / 0 failed**（lib 479 + bin 5 + p0 18 + doctest 1）。
- `startup_gate` 14；`settlement_repo` 18；`service` Batch B 5 项；bin 密码 5 项。
- `clippy --all-targets` exit 0（21 + 19 duplicates）；`fmt --check` 72 hunk（无新增）；`git diff --check` 0；`pytest` BLOCKED。

**未完成（P0-02 阻断关闭）**

1. completeness reconciliation：需交易所成交查询（`RemoteTrade` + 历史完整性），启动流程无数据源 → `fill_wal_replay` 仍 `Unavailable`，production 继续 fail-closed。
2. 进程级 Server 启动测试：`main` 依赖钱包/CLOB/凭证；现有测试覆盖 `main` 调用的同一装配函数，不等同进程级集成测试。
3. `P0-03`、`P1-13/15`、其余 P2 未开始（Batch C）。


##### 7.11.13 Batch C 执行记录（2026-11-07）

> 报告：`docs/PHASE3_SIX_FILE_BATCH_C_REPORT_2026-11-07.md`；Bugtracker：`BUG_TRACKER.md` §二-M §12。
> 未提交；未声明 `VERIFIED` / `LIVE GO`。

**修复项**

| ID | 结果 |
|---|---|
| `P1-15` | `cancel()` 只取消未成交剩余；已成交 fill 保持 `Filled`；终态保护 |
| `P2-01` | `to_ts` / ts 比较使用 `i64::try_from` |
| `P2-03` | 订单投影 `requested_size/status`：满量 → `filled`，否则 `partial_filled` |
| `P2-04` | 已有订单 `exchange_order_id` 一致性校验（空值可填） |
| `P2-05` | `compute_pnl` → `Result`；未知 side 显式错误；结算两阶段 |
| `P2-06` | 任一 WAL 存档损坏 → 整体失败（新增测试） |
| `P2-07` | `RecoveryApplyReport` 逐项结果；server 失败 Halt/非 READY |
| `P2-08` | warmup 失败显式 warn（可降级但可观测） |

**BLOCKED（证据）**

- `P0-03`：`mark_settled_with_identity` 无调用方；poller 无结算数据源；`settlement_id` 仅消费端使用。需上游字段/样本/重放设计。
- `P1-13`：`docker-compose.yml` 无 PostgreSQL 服务，DB 拓扑未定义；仓库无 TLS 依赖。跨网需 TLS + 证书与依赖批准。

**证据**

- `cargo test`（真实 PG）：**508 passed / 1 ignored / 0 failed**（lib 484 + bin 5 + p0 18 + doctest 1）。
- `fill_records` 33；`settlement_repo` 21；`startup_gate` 15。
- `clippy --all-targets` exit 0（21 + 19 duplicates）；`fmt --check` 72 hunk（无新增）；`git diff --check` 0；`pytest` BLOCKED。

**整体状态**

- `FIXED_PENDING_REVIEW`：`P0-01`、`P1-01/03/04/05/06/07/08/09/10/11/12/14/15`、`P2-01~08`。
- `BLOCKED`：`P0-03`、`P1-02`、`P1-13`。
- `IN_PROGRESS`：`P0-02`（completeness + 进程级测试）。
- 仍 `LIVE NO-GO`；需独立复审与 MT-P3-04。


##### 7.11.14 Round 06 核心一致性整改（2026-11-12）

> 报告：`docs/PHASE3_ROUND06_REPORT_2026-11-12.md`；Bugtracker：`BUG_TRACKER.md` §二-M §13。
> 未提交；未声明 `VERIFIED` / `LIVE GO`。

**范围与结果**

| ID | 修复要点 | 状态 |
|---|---|---|
| `P0-01` | Digest v2（长度前缀，NULL 与空串/0 区分，含 `fee_rate_bps`）；`AlreadyApplied` 通过同事务 `pnl_records` 关联成交集合；空 Preview fail-closed；同 token 单 settlement 守卫 | FIXED_PENDING_REVIEW |
| `P1-01` | `FillRecord` 保留完整身份；WAL 内存索引 + 幂等/冲突；服务 WAL-first；`conflicts_with` 严格比较全部字段 | FIXED_PENDING_REVIEW |
| `P1-05` | Early Gate（仅基础设施）/ Recovery Gate（REQUIRED_STEPS + `halted`）拆分 | FIXED_PENDING_REVIEW |

**证据**

- `cargo test`（真实 PG 17.11）：**518 passed / 1 ignored / 0 failed**（lib 494 + bin 5 + p0 18 + doctest 1）。
- `fill_identity` 8；`fill_records` 33；`fill_wal` 7；`settlement_repo` 20；`startup_gate` 20。
- `clippy --all-targets` exit 0（21 + 19 duplicates）；`-D warnings` 101（仅 21 项既有 warning）。
- `fmt --check` 72 hunk（基线，无新增）；`git diff --check` 0；`pytest` N/A（未改 Python 契约）。

**待审批 / 风险**

1. **`pnl_records` 身份关联**：在冻结 Schema 下用审计表 `(settlement_id, fill_id)` 建立 durable 关联；若复审不接受，P0-01 回退 `BLOCKED`，并申请 `fills.settlement_id` migration（建议：新增列 + 复合外键 + 回填索引）。
2. 同 token 仅允许一个 `ACCOUNTED settlement_id`（新增业务约束，需确认）。
3. WAL 冲突口径收紧，历史异常重复会 fail-closed。
4. `P0-02` completeness、`P0-03`、`P1-02`、`P1-13` 状态不变。


##### 7.11.15 Round 07 资金安全整改（2026-11-17）

> 报告：`docs/PHASE3_ROUND07_IMPLEMENTATION_REPORT_2026-11-17.md` 等 5 份交付文档；Bugtracker：`BUG_TRACKER.md` §二-M §14。
> 未提交；未声明 `VERIFIED` / `LIVE GO`。

**范围与结果**

| ID | 本轮要点 | 状态 |
|---|---|---|
| `P0-01` | 维持 Digest v2 + 同事务 `pnl_records` 关联（方案 A，已获用户批准）；空 Preview 走 `preview_settled` 复核；同 token 单 settlement 守卫 | FIXED_PENDING_REVIEW |
| `P0-02` | 新增 `FillLedger::verify_matches_wal` 启动集合核对（不一致 → Halt / production 拒绝启动）；`apply_recovery` 冲突 → Failed + Halt；`rebuild_from_wal_facts` 改用 `from_fact` | **IN_PROGRESS** |
| `P0-03` | 调查报告：生产端无 `settlement_id` 来源/样本，`mark_settled*` 无生产调用方 | **BLOCKED** |
| `P1-01` | 恢复/回放路径统一 `FillFact` 完整身份；WAL 先于 Ledger；价格 bit 级比较 | FIXED_PENDING_REVIEW |
| `P1-02` | 调查报告：`fee=0` 未验证，无权威费率口径 | **BLOCKED** |
| `P1-05` | Early Gate（仅基础设施）/ Recovery Gate（5 项 REQUIRED_STEPS + `halted`） | FIXED_PENDING_REVIEW |

**证据**

- `cargo test`（真实 PG 17.11，`127.0.0.1:55433`）：**520 passed / 1 ignored / 0 failed**（lib 496 + bin 5 + p0 18 + doctest 1）。
- `fill_identity` 8；`fill_records` 34（+1）；`fill_wal` 7；`settlement_repo` 20；`startup_gate` 20；`recovery` 19（1 ignored）。
- `clippy --all-targets` exit 0（21 + 19 duplicates）；`-D warnings` 101（仅既有 21 项）。
- `fmt --check` 72 hunk（基线，无新增）；`git diff --check` 0；`pytest` 未运行（未改 Python 契约）。

**关键测试证据（非空转）**

- `test_verify_matches_wal_detects_set_differences` **首次运行失败**，暴露 `rebuild_from_wal_facts` 丢失 `client_order_id`/`direction`/`fee_rate_bps`；修复后通过。
- `test_recovery_report_distinguishes_conflict` 证明同 `trade_id` 异事实不再被当作 `Skipped(duplicate)`，且原成交价不被覆盖。

**未完成 / 阻断（不得关闭）**

1. 交易所侧 **completeness reconciliation**：`fill_wal_replay` 仍 `Unavailable`，production 继续 fail-closed。
2. 真实进程级 `kill -9` 注入：`main` 依赖钱包/CLOB 凭证，测试环境无法启动生产二进制。
3. `P0-03`、`P1-02`、`P1-13` 维持 `BLOCKED`。

**待审批**

- `pnl_records` 作为 settlement↔fill 身份关联（方案 A）；若驳回 → `P0-01` 回退 BLOCKED + 申请 `fills.settlement_id` migration。
- 同 token 仅允许一个 `ACCOUNTED settlement_id` 的业务前提。


### 7.12 Round 07 外部交叉复审整改（2026-11-26，`CHANGES_REQUESTED`）

> **来源**：WorkBuddy 独立审计（`docs/PHASE3_ROUND07_FINDINGS.md`）+ GPT 外部交叉复审（`docs/PHASE3_ROUND07_MASTER_TASKS_UPDATE.md`）。
> **基线**：`feature/trading-database` / HEAD `6c4370d`；Round 06/07 源码与审计文档已入库，工作区仅余 1 个未跟踪审计包。
> **判定**：`CHANGES_REQUESTED`；`LIVE = NO-GO`。
> **原则**：实施者只能登记 `FIXED_PENDING_REVIEW`；`VERIFIED` / `CLOSED` 仅由非实施方依据三重证据判定。

#### 7.12.1 任务登记

| 任务 | Finding | 优先级 | 状态 | 依赖 / 备注 |
|---|---|---|---|---|
| `T-00` 同 Token 单结算业务假设 | 前置（R7-REV-001） | P0 前置 | **OPEN**（等待业务证据） | 产出 `docs/design/token_settlement_invariant.md`；**未确认前禁止加唯一索引** |
| `T-01` 同 Token 并发结算保护 | R7-REV-001 | P0 | **FIXED_PENDING_REVIEW**（DEC-0010 解锁；advisory lock + 并发测试 + migration 0004） | 见 `docs/PHASE3_ROUND08_T01_IMPLEMENTATION_REPORT_2026-11-26.md` |
| `T-02` WAL 失败 → 持久 Halt | R7-REV-003 | P1 | **FIXED_PENDING_REVIEW**（DEC-0007：durable Halt + fatal 信号 + sidecar + 启动隔离核实） | 见 `docs/PHASE3_ROUND08_T02_IMPLEMENTATION_REPORT_2026-11-26.md` |
| `T-03` WAL 归档安全 | R7-REV-004 | P1 | **FIXED_PENDING_REVIEW** | 饱和 fail-closed，禁止覆盖未投影归档；用例通过 |
| `T-04` FillProjection 数值精度 | R7-REV-012 | P1 / 待验证 | **FIXED_PENDING_REVIEW**（DEC-0008：`num()` 统一 `quantize`；8 类测试含 PG 往返） | 见 `docs/PHASE3_ROUND08_T04_IMPLEMENTATION_REPORT_2026-11-26.md` |
| `T-05` Migration checksum | R7-REV-009 | P2 | **FIXED_PENDING_REVIEW** | 0001 实际哈希已修正；6/6 对拍通过 |
| `T-06` `effect_identity` 编码 | R7-REV-005 | P2 | **FIXED_PENDING_REVIEW** | 已拒绝 `\|`/控制字符；单测通过 |
| `T-07` FillProjection 冲突校验 | R7-REV-008 | P2 | **OPEN** | 补 4 字段（limit_price/fee_rate_bps/direction/filled_at） |
| `T-08` orders 账户隔离 | R7-REV-010 | P2 | **FIXED_PENDING_REVIEW**（只读调查完成；migration 0005 草案已出，**未实施**，需 Human 批准） | 见 `docs/PHASE3_ROUND08_T08_ORDERS_ACCOUNT_ISOLATION_2026-11-26.md` |
| `T-09` 生产成交摄取门禁 | R7-REV-011 | P1 | **OPEN** | production 缺 `MARKET_EVENTS_ENABLED` 不得静默 |
| `T-10` 交易所成交完整性对账 | R7-REV-007 | P1 / 实盘阻断 | **OPEN / IN_PROGRESS**（外部 BLOCKED） | 需只读成交流水 API 与历史窗口保证 |
| `T-11` Settlement ID 权威来源 | P0-03 | P0 / 实盘阻断 | **BLOCKED** | 需上游字段 + 样本 + 重放语义 |
| `T-12` 手续费权威口径 | P1-02 | P1 / 实盘阻断 | **BLOCKED** | 已确认上游 `feeRateBps` 被解析后丢弃（R7-REV-002）；口径仍需裁决 |
| `T-13` PostgreSQL 生产 TLS | P1-13 | P1 / 实盘阻断 | **BLOCKED** | 需拓扑 + 证书 + 依赖批准 |

#### 7.12.2 执行顺序与门禁

1. `T-00` 未确认前：**不得**新增 `(account_id, token_id)` 唯一索引；不得放宽现有守卫。
2. `T-01` 分两段：先做并发测试 + advisory lock（不改 Schema），唯一约束待 T-00 结论。
3. `T-02` / `T-03` / `T-06` / `T-07` / `T-09` 不依赖 T-00，可并行实施。
4. `T-04` 先“核实现状”，再决定是否改规范化规则；不得无证据增加小数位。
5. `T-08` 只先补暴露性测试；migration `0005` 需 Human 批准。
6. `T-10` ~ `T-13` 保持外部阻断登记，不得以模拟数据解除。

#### 7.12.3 本轮进展（2026-11-26）

- 已完成：基线核对（HEAD `6c4370d`）；审计 12 项 Finding 与源码交叉核对；`T-00` 证据文档 `docs/design/token_settlement_invariant.md`。
- `T-02`（**IN_PROGRESS**）：WAL 非 Conflict 失败分支改 `halt_persisted`；真 PG 用例通过；`MemoryOnly` 策略待裁决。
- `T-03`（**FIXED_PENDING_REVIEW**）：归档饱和 fail-closed + 用例通过。
- `T-05`（**FIXED_PENDING_REVIEW**）：checksum 修正 + 6/6 对拍。
- `T-06`（**FIXED_PENDING_REVIEW**）：字符集校验 + 单测通过。
- `T-04`：精度核实完成（专项文档），未改代码。
- 未开始：`T-01`（阻塞于 T-00）、`T-07`、`T-08`、`T-09`、`T-10`~`T-13`。
- 测试：`cargo test`（真实 PG）**523 passed / 1 ignored**；clippy exit 0（基线）；fmt 72 hunk（基线）；`pytest` 未运行（缺依赖）。
- 详细报告：`docs/PHASE3_ROUND07_REMEDIATION_REPORT_2026-11-26.md`。
- 未标记任何 Finding 为 `VERIFIED`（`R7-REV-006` 的 `VERIFIED` 系审计方判定，非实施者）。

#### 7.12.4 GPT 交叉复审与格式基线核实（2026-11-26 晚）

- **Format 基线核实（独立 worktree 对照）**：Baseline commit `6c4370d` = **80 hunks**；当前工作区 = **80 hunks**；本轮新增 = **0**。历史报告"72 hunk"计数更正为 80（差异自 Round 06/07 报告期即存在）。结论：Round 07 整改未引入新格式问题，不构成阻塞理由。核实人：WorkBuddy（独立对照，方法：`git worktree add` 至 `/tmp/fmt_baseline` + `cargo fmt --check`）。
- **Python pytest**：未运行（本机 Python 3.14 缺 pytest/psycopg2/testing.postgresql），保留为交付限制，不得以 Rust 测试结果替代；补跑前不得声称 Python 测试通过。
- **Finding 账本（三方一致：OpenCode / WorkBuddy / GPT）**：VERIFIED 4（R7-REV-006/004/005/009）；IN_PROGRESS 1（R7-REV-003，待 DEC-0007 两层保护 + 6 项验收测试）；OPEN 6（R7-REV-001 阻塞于 T-00 业务证据 / 007 / 008 / 010 / 011 / 012）。
- **裁决入库**：DEC-0007（T-02 两层保护：fatal shutdown 禁底层 exit + 启动层人工恢复隔离）、DEC-0008（R7-REV-012 方案 A + 前置核实清单 + 8 类测试 + PG 精度红线）、DEC-0009（T-00/T-01 维持 BLOCKED + 6 项证据清单；Q5 orders 唯一键独立推进）。三项待 Human 追认。
- **测试口径（分列，不得混淆）**：`cargo test` 523 passed / 1 ignored（实施者报告，PG 17.11）；clippy exit 0（21/19 基线 warnings）；fmt 基线 80 = 当前 80，新增 0；checksum 对拍脚本通过；pytest 未运行；`git diff --check` 通过。
- **下一轮顺序**：T-02 收尾（Fatal Shutdown + 启动隔离测试）→ T-04 实施（方案 A + PG 往返）→ T-08 只读调查（R7-REV-010，migration 0005 需 Human 批准）→ T-00 等上游证据，不改业务逻辑。
- 详细复审记录：`docs/PHASE3_ROUND07_REVIEW_STATUS_UPDATE_2026-11-26.md`（GPT 复审书面结论）；审计方台账：`docs/PHASE3_ROUND07_FINDINGS.md` 第三轮复审节。

#### 7.12.5 Round 08 T-01 实施记录（2026-11-26，FIXED_PENDING_REVIEW）

> 报告：`docs/PHASE3_ROUND08_T01_IMPLEMENTATION_REPORT_2026-11-26.md`。未推送；未标 VERIFIED；`LIVE = NO-GO`。

- **依据**：DEC-0010（Human 确认同 token 单结算不变量，T-01 解锁）+ Round 08 §1 + GPT §2~§4 补充。
- **实施**：`commit_settlement` 事务内 `pg_advisory_xact_lock(hashtextextended(len:account:token,0))`；`accounting_effects` 新增唯一索引 `(account_id, token_id)`（migration 0004）；唯一违例映射为 `Conflict`；原 token 守卫保留（三层防御）。
- **写入路径盘点**：生产代码仅 `commit_settlement` 一处 `INSERT INTO accounting_effects`。
- **测试**：3 个真实 PG 并发用例（不同 sid 20 轮 / 同 sid 幂等 / 跨账户同 token 不冲突）；`cargo test` **526 passed / 1 ignored**；clippy exit 0；fmt 触碰文件 0 hunk；checksum 8/8。
- **未解决**：生产历史重复数据预检（无生产库）、`CREATE UNIQUE INDEX` 锁窗口评估、`CONCURRENTLY` 方案未采用。
- **状态**：`R7-REV-001` → `FIXED_PENDING_REVIEW`（待独立复审）。

#### 7.12.6 Round 08 T-02 实施记录（2026-11-26，FIXED_PENDING_REVIEW）

> 报告：`docs/PHASE3_ROUND08_T02_IMPLEMENTATION_REPORT_2026-11-26.md`。未标 VERIFIED；`LIVE = NO-GO`。

- **依据**：DEC-0007（Human 追认）+ Round 08 §2 + GPT §5。
- **实施**：新增 `fast::fatal_shutdown`（首个事件为准的 sticky 信号 + 原子 sidecar）；`halt_persisted::MemoryOnly` → `trigger_fatal`；`consume_trade_events` 在循环顶部停止消费；`server.rs` 生命周期层写 sidecar 后 `exit(70)`（底层库无 exit）。
- **启动隔离**：核实既有门禁（`halted` / `gate_state_readable` / `REQUIRED_STEPS`），`wal_step` 仍恒 `Unavailable`，P0-02 未解决前 production 拒 READY。
- **测试**：6 项验收（append/fsync × durable/MemoryOnly、重启 Halt、完整性不可证、全通过）+ sidecar/粘性 2 个单测；`cargo test` **531 passed / 1 ignored**；clippy exit 0；fmt 触碰文件 0 新 hunk。
- **未解决**：OS 级 kill/重启注入（无生产二进制启动条件）、sidecar 多实例路径需部署配置。
- **状态**：`R7-REV-003` → `FIXED_PENDING_REVIEW`（待独立复审）。

#### 7.12.7 Round 08 T-04 实施记录（2026-11-26，FIXED_PENDING_REVIEW）

> 报告：`docs/PHASE3_ROUND08_T04_IMPLEMENTATION_REPORT_2026-11-26.md`。未标 VERIFIED；`LIVE = NO-GO`。

- **依据**：DEC-0008（Human 追认方案 A）+ Round 08 §3 + GPT §6/§7。
- **前置核实**：scale 与 DB 列（10,6 / 20,6 / 20,6 / 10,4）完全对齐；负数 half-away；1e12 guard 严于 NUMERIC(20,6)；无需迁移；f64 损失点已列。
- **实施**：`fill_projection::num()` 弃用 `format!("{:.6}")`，改调 `fill_identity::quantize`（price/size/fee=6）；失败 → `InvalidFact`（不静默转 0）；`fee_rate_bps` 保持整数文本。
- **测试**：8 类（正负半值/>6dp 价与量/极小值/1e12 guard/PG 往返/Digest 一致/不同事实不合并）；`cargo test` **535 passed / 1 ignored**；clippy 21/19；fmt 触碰文件 0 新 hunk。
- **观察**：首次全量运行时 `test_projection_concurrent_and_restart_replay_no_duplicates` 曾 1 次失败（`orders upsert 失败: db error`，代码未改），随后单独 5 次 + 全量 3 次均通过；判为既有并发竞争，待独立登记。
- **状态**：`R7-REV-012` → `FIXED_PENDING_REVIEW`（待独立复审）。

#### 7.12.8 Round 08 T-08 只读调查记录（2026-11-26，调查完成）

> 报告：`docs/PHASE3_ROUND08_T08_ORDERS_ACCOUNT_ISOLATION_2026-11-26.md`。**零代码改动**；migration 0005 仅草案。

- **证据**：源码直读 + 本地测试库只读查询（PostgreSQL 17.11）；生产库不可达，生产结论未验证。
- **确认**：`uq_orders_platform_client` 缺 `account_id`；两处订单 UPSERT 冲突目标同为 2 列且**不校验 account**；`fills.order_id` 单列外键、无 account 一致性约束；`OrderStore` 以 client_order_id 为键（进程内单账户）。
- **实测**：测试库 `(platform, client_order_id)` 重复 0；**跨账户 fills 1 行**（测试种子 `acct-r6-empty` → 订单 `acct-svc-happy`），证明结构允许错挂；生产该计数未知。
- **测试缺口**：Python 有多账户 trade/settlement/positions/signal，**无 orders**；Rust 无同 `client_order_id` 跨账户用例。
- **0005 草案**：`UNIQUE (platform, account_id, client_order_id)`；附前置检查、锁窗口评估、回滚失败预案、可选 `fills(order_id, account_id)` 复合外键建议。
- **状态**：`R7-REV-010` 保持 **OPEN**；T-08 调查完成，migration 0005 待 Human 批准。

#### 7.12.5 Round 08 复审结论（2026-11-26 夜，审计方：WorkBuddy）

- OpenCode 交付 T-01/T-02/T-04/T-08（496a8c8/321e3d7/cbf3ca9/1f4bd98 + d8e57d3）。
- 审计方独立复审全部通过：diff 直读 + 独立复跑（`test_concurrent_*` 5 passed / `fatal` 5 passed / fill_projection 9 passed / 全量 **535 passed / 1 ignored**）+ fmt 80=基线新增 0 + checksum 8/8。
- **判定：R7-REV-001（P0）/ R7-REV-003（P1）/ R7-REV-012（P2）→ VERIFIED**；R7-REV-010 调查核实通过、维持 OPEN（migration 0005 待 Human 批准）；新登记 **R7-REV-013**（投影并发 flake，OPEN）。
- 过程事件：`fatal_shutdown.rs` DACL 损坏（sandbox-cli 二次发作），用户 takeown/icacls 修复；已建议 OpenCode 加作业后新建文件可读性自检。
- 部署前置（不阻塞 VERIFIED）：migration 0004 生产预检/锁窗口/回滚演练；exit(70) 运维预案；DEC-0008 舍入归并备案。
- 复审记录：`docs/PHASE3_ROUND07_FINDINGS.md` Round 08 复审节。LIVE = NO-GO 维持。

#### 7.12.9 DEC-0012 三轮 GPT 复审与 v4 修订（2026-11-30，审计方：WorkBuddy）

- **过程**：DEC-0012（settlement_id 派生，P0-03 解除方案）经 GPT 三轮交叉复审，逐轮 `CHANGES_REQUESTED` → v2（全长哈希/规范编码/三层源）→ v3（逻辑键身份/condition 终态表）→ **v4**。
- **三轮关键 Finding（DEC12-005，P0）**：v3 把 winner 放进逻辑唯一键 `(account, condition, winner)`，反而允许同 condition 不同 winner 并存两行。v4 修正：**逻辑身份 = `(account_id, condition_id)`**，winner 为身份建立时确定的不可变结果；同键不同 winner → Conflict + Halt。
- **v4 其余闭环**：uint256 最大值字符串比较（非仅位数）；`ver="PMSET1"` 固定 6 字节编码 + `id_algo_version=1` 固定映射；get-or-create CTE 原子解析、禁 `ON CONFLICT DO UPDATE` 覆盖 winner；`condition_resolutions` 主键 `(chain_id, protocol, condition_id)` + 追加式 `condition_resolution_events` 证据表 + 失败语义红线（链上 RPC 不可用绝不退化为"两 API 一致即放行"）；migration 0006 expand-contract 策略（可空列→回填→预检→NOT NULL+索引；生产库预期零结算行须预检证实）。
- **DEC12-001**（0004 索引描述）维持文档勘误结论。
- **当前状态**：DEC-0012 v4 待 GPT 四轮复审 + Human 签署；**migration 0006 暂不授权实施**；OpenCode 实施方案已备（`docs/PHASE3_ROUND09_T11_V4_PLAN_2026-11-30.md`，签署+0006 预检演练后生效）。P0-03 保持 OPEN，LIVE = NO-GO 维持。

#### 7.12.10 GPT 对 T-11 方案的审查与 v4.1 修订（2026-12-02，审计方：WorkBuddy）

- GPT 审查 T-11 v4 方案：`CHANGES_REQUESTED`，4×P0 + 5×P1（T11-GPT-001~009）。
- **关键采纳**：① 废弃 get-or-create CTE（READ COMMITTED 同语句快照可返回零行）→ 事务内显式 advisory lock + SELECT → INSERT 流程；② down.sql 数据保护门禁（有业务数据即拒删，不可逆边界=前向修复）；③ 追加式证据表 REVOKE UPDATE/DELETE + 触发器兜底；④ 事务边界：Settlement 单事务原子域、Halt 独立小事务持久化、COMMIT 歧义走 query_state；⑤ chain_id 改 BIGINT、版本四分法（DEC 文档版/编码版/算法版/DB 字段，固定映射）、三层证据字段规范、全量测试锚点。
- 方案修订为 **v4.1**（同文件）；生产预检 SQL 已备 `db/production_precheck_0006.sql`（T11-GPT-005 六行报告）。
- **待 Human 提供的两项**：DEC-0012 v4 签署；生产库跑 `production_precheck_0006.sql` 贴回结果（回滚演练由审计方在测试库执行，同 0005 模式）。

#### 7.12.11 DEC-0012 Human 追认（2026-12-02 夜）

- **DEC-0012 v4.1 APPROVED**（裁决链：WorkBuddy 初裁 → GPT 三轮设计复审+一轮方案审查全 `CHANGES_REQUESTED` 逐轮闭环 v1→v4.1 → Human 追认；按审计方建议免第四轮，残余风险由实施复审兜底）。
- 待办：① 用户生产库跑 `db/production_precheck_0006.sql` 贴回；② 审计方 0006 回滚演练 → 解除 T-11 门禁，OpenCode 按 v4.1 实施；③ 实施后审计方复审，P0-03 方可 CLOSED。

#### 7.12.12 0006 预检与空库重建（2026-12-02 夜）

- 本机预检发现 43 行 `stl-*` 测试合成 settlements，无 condition/winner 语义、不可回填。Human 裁决「空库重建」。
- 执行：新建 `127.0.0.1:55433 dbname=trading`，应用 0001–0004，全表 0 行；重建后预检 settlements_total=0 ✅。旧 postgres 库保留作备份。
- **0006 基线库 = trading**。剩余：0006 回滚演练（待 OpenCode 交付 0006 up/down）+ OpenCode T-11 实施 + 审计方复审。

#### 7.12.10 Round 09 T-11 设计阶段（2026-11-30，门禁内）

> 指令：`docs/PHASE3_ROUND09_T11_V4_PLAN_2026-11-30.md`（PREPARED / GATED）。
> 报告：`docs/PHASE3_ROUND09_T11_DESIGN_STAGE_2026-11-30.md`。未标 VERIFIED；LIVE = NO-GO。

- **门禁**：DEC-0012 v4 仅完成 GPT 三轮复审（待四轮 + Human 签署）；migration 0006 预检/回滚演练未做 → **未解除**。
- **已完成（允许项）**：`fast/settlement_identity.rs` 纯函数 + 10 个单测（condition/winner 规范化、uint256 边界、长度前缀载荷、已知 sha256 向量、拒绝未规范化输入）。
- **未实施**：migration 0006、`settlements` 写入路径、`condition_resolution`、生产者、Feature Flag；`P0-03` 维持 OPEN/BLOCKED。
- **差异待确认**：指令写 `derive_settlement_id -> String`，实现为 `-> Result` 以满足 fail-closed。
- **测试**：`cargo test --lib settlement_identity` 10 passed；clippy 21/19；fmt 72（新文件 0 hunk）；pytest 未运行。

#### 7.12.11 Round 09 T-11 G3 完成（2026-12-03）

> 报告：`docs/PHASE3_ROUND09_T11_G3_COMPLETE_2026-12-03.md`。未标 VERIFIED；`LIVE = NO-GO`；待 G4/G5。

- **交付**：0006 已接入 `ensure_schema`；结算请求携带 condition/winner；派生身份（终态校验 → sik 锁 → SELECT/INSERT）+ `condition_resolution`（三层证据/显式锁/winner 不可覆盖）+ 生产者状态机（事件源可注入）+ `SettlementEvent` 透传。
- **测试专用缝（发布构建不包含）**：`force_request_settlement_id`、service 身份注入/终态播种；派生路径另有隔离 schema 测试独立覆盖。
- **证据**：`cargo test` **559 passed / 1 ignored**；settlement_repo 29；identity 4；condition_resolution 3；producer 4；clippy 21/19；fmt 72；checksum 10/10；pytest 未运行。
- **未完成**：真实 CLOB/Gamma/链上适配器（缺一手样本）、server 主循环与 `SETTLEMENT_PRODUCER_ENABLED` 接线、生产开启 `require_settlement_identity`、Python 迁移清单补 0006。
- **下一步**：G4 迁移复跑 + G5 全量复审；P0-03 仍待样本 + G6。

#### 7.12.12 Round 10 T-12 进度（2026-12-03）

> 报告：`docs/PHASE3_ROUND10_T12_PROGRESS_2026-12-03.md`。未标 VERIFIED；`LIVE = NO-GO`。

- **T12-01（FIXED_PENDING_REVIEW）**：测试 DSN 改为 `Config::options`；`test_repo_accepts_url_and_libpq_dsn` 双格式通过。
- **T12-02（FIXED_PENDING_REVIEW）**：Python 迁移清单补 0006（pytest 环境不可用；Python 插入 settlements 的用例待恢复后补 identity）。
- **T12-05（FIXED_PENDING_REVIEW）**：`TRADING_REQUIRE_SETTLEMENT_IDENTITY`（默认 false；非法值启动失败）；bin 单测覆盖。
- **BLOCKED**：T12-03 真实适配器（缺一手样本）、T12-04 生产者接线（依赖 T12-03）、T12-06 用户采样。
- **证据**：`cargo test` **561 passed / 1 ignored**（lib 536 + bin 6 + p0 18 + doctest 1）；clippy 21/19；fmt 72；checksum 10/10；pytest 未运行。
- **顺序约束**：先上线生产者（提供身份/终态），再开启 `TRADING_REQUIRE_SETTLEMENT_IDENTITY`，否则旧事件全部 fail-closed。
- **G6 前置未满足**：真实适配器 + 接线 + 一手样本。

#### 7.12.13 Round 10 T12-06 一手采样结果（2026-12-04）

> 报告：`docs/PHASE3_ROUND10_T12_FIRSTHAND_2026-12-04.md`；样本：`docs/samples/`。

- **网络**：本机 DNS 对 Polymarket 污染、直连 TLS 重置；经系统代理 `127.0.0.1:7897` 全部抓通。
- **一手确认**：
  - **Data API v1 已退役（410 Gone）**；v2 为 `/v2/*` + `{data,pagination}` + snake_case + cursor。
  - **新问题 T12-07（P1）**：`state_sync` 仍用 v1 `/positions` → 生产对账会失败；需迁移 v2。
  - CLOB `/markets/{condition}` 公开返回 `tokens[].winner`、`maker/taker_base_fee`、`condition_id`。
  - data-api `/v2/resolutions` + `/v2/tokens` 可拼出 condition→winning token（tx/log 可链上复核）。
  - `/v2/trades?user=` 可用且含 `condition_id/token_id/side/size/price/timestamp/tx_hash`，**无手续费字段**。
  - 手续费公式一手确认：`fee = C × rate × p × (1-p)`，仅 taker；类别费率 0/0.01/0.05；市场参数 `feesEnabled/feeSchedule{rate,exponent,takerOnly,rebateRate}`。
  - RPC：`polygon-rpc.com` 401；`1rpc.io/matic` / `publicnode` / `drpc` 可用；历史回执需 archive。
- **未确认**：`base_fee=1000` 与 `rate` 换算、`exponent` 完整公式、舍入；负风险多 token winner 聚合。
- **下一步**：实现 T12-03（CLOB+Gamma+v2 resolutions+tokens+链上）；同时登记并修复 T12-07。

#### 7.12.14 Round 10 T12-06 — 审计方独立复审（2026-12-04）

> 复审报告：`docs/PHASE3_ROUND10_T12_FIRSTHAND_REVIEW_2026-12-04.md`。**一手证据成立；`LIVE = NO-GO` 不变；`P0-03` 不关闭。**

- **方法**：独立重跑 5 条 curl（v2/status 200、v1/trades 410、v1/positions 410、v2/positions 200+envelope、CLOB winner 200）+ 字段逐项核对 + `git show 1250970` + 源码核对。
- **交叉验证一致**：同一 condition 下 CLOB `tokens[].winner`（No=true）↔ v2 `tokens[].final_price`（No=1.0），token_id 相同。
- **`T12-07` CONFIRMED（P1，生产阻断）**：`state_sync.rs:419` v1 `/positions`（`data_api_host` 默认无 `/v2`）；`RemotePosition` 仍 camelCase。迁移需 URL + envelope + snake_case + 字段重映射 + cursor。
- **`T12-08` CONFIRMED（P1，设计红线）**：负风险市场 `v2/resolutions.price` 是 UMA 索引编码非 0/1；T12-03 适配器赢家只认 CLOB winner / v2 final_price，resolutions 仅取 tx/log。
- **`T12-09` CONFIRMED（P2）**：`P1-02` 由"无权威口径"升级为"有公式+舍入(5位,min 0.00001 USDC)+费率表"；剩余 base_fee↔rate、exponent 待样本对账。
- **`T12-05` 属实**：`TRADING_REQUIRE_SETTLEMENT_IDENTITY` 默认 false、非法值 fail-closed、缺身份 `halt+IdentityUnavailable`（service.rs:745）。
- **下一步（T-13 指令要点）**：① T12-07 优先迁移 v2 + 真实网络 smoke；② T12-08 并入 T12-03 设计红线 + 正面对照样本；③ T12-09 补 1 笔手续费样本对账。

#### 7.12.15 GPT 审查文件（CHANGES_REQUESTED）交叉复核（2026-12-04）

> GPT 对 T12-06 报告给出 CHANGES_REQUESTED 整改指令；审计方交叉复核，裁决见 `BUG_TRACKER.md` §17。**`LIVE = NO-GO` 不变。**

- **关键纠错**：GPT 指令 2.1「修正官方费率表」**错误**——审计方实时抓取官方 `docs.polymarket.com/trading/fees.md`（快照 `docs/samples/fees_official_live_2026-12-04.md`），14 行费率与 OpenCode 采样完全一致；GPT 声称的 `Crypto=0.07 / Finance=0.04 / Politics=0.04 / Mentions=0.04 / Tech=0.04` 等 8/11 项错误，`0.07` 官方无出处。**该条整条剔除，OpenCode 的 `0.01` 来源可确证。**
- **`T12-08` 定级**：GPT 定 P2 → 审计方 + Human **终审 P1**（2026-12-04 拍板）。错误赢家→错误结算=资金损失；并入 T12-03 设计红线。
- **`T12-10` 新增（P1 候选，PROPOSED）**：审计方源码核查判「情况 B」——cursor 分页已实现（非只读第一页）、410 fail-closed（非误解释空仓），但 dust/archived/inactive/resolved-but-unredeemed 无处理、去重字段仍 v1 `asset`。维持 PROPOSED。
- **state_sync 源码事实已固化**（供 OpenCode 直接引用，免重复核查）：`state_sync.rs:419` v1 `/positions`、`server.rs:321` `data_api_host` 默认无 `/v2`、`RemotePosition` camelCase（`:37-52`）、fail-closed（`:430-437`）、分页（`:417,148`）、去重字段 `asset`（`:449`）。
- **下一步**：产出 T-13 整改指令（`docs/PHASE3_ROUND10_T13_REMEDIATION_2026-12-04.md`），剔除 GPT 错误费率指令，并入审计方源码事实。

#### 7.12.16 Round 10 T-13 执行记录（2026-12-04，文档/核查）

> 交付：`PHASE3_ROUND10_T12_FIRSTHAND_2026-12-04.md`（修订）、`..._T13-01_DATA_API_V2_AUDIT_...`、`..._T13-04_POSITIONS_COMPLETENESS_...`、`..._T12-08_NEGRISK_REDLINE_...`、`..._T13-03_FEES_REVISION_...`。
> 未改生产代码；未迁移 v1；未实施 Adapter/Producer；未标 VERIFIED；`LIVE = NO-GO`。

- **T12-07**：v1 `/positions` 全仓仅 1 处（`state_sync.rs:419`）；410 → `Err`（fail-closed，非静默清仓）；迁移需 URL + envelope + snake_case + 字段重映射 + `pagination.next_cursor` + 默认过滤。实施 **NOT AUTHORIZED**。
- **T12-08**：负风险 winner 只认 CLOB `tokens[].winner` / v2 `final_price`；`resolutions.price/reproposed_price` 不得当 winner；`tx/log` 仅作链上复核；不唯一/争议 → fail-closed。Adapter **NOT AUTHORIZED**。
- **T12-09 / P1-02**：官方费率表 + 公式 + 舍入(5dp)/min(0.00001 USDC) 已确证；剩余 `base_fee↔rate`、`exponent`、`feesEnabled`、BUY/SELL 扣取、rebate 时机待样本。
- **T12-10**：A（分页/错误处理完整）/ B（默认过滤、dust、archived、redeemable、字段映射、清零门禁）/ C 无；维持 **PROPOSED**。
- **验证**：无代码改动 → 未运行 cargo/pytest；`git diff --check` = 0；原始样本保留。

#### 7.12.17 GPT 补充指令两个新线索 — 审计方独立实证（2026-12-04）

> GPT 复核后产出补充指令（撤销错误费率表 + 新增两源码线索）。审计方独立实证，见 `BUG_TRACKER.md` §19。**`LIVE = NO-GO` 不变。**

- **线索①（分页 v2 兼容）已实证**：`parse_paginated`（`state_sync.rs:156`）读**顶层** `next_cursor`；v2 的 `next_cursor` 嵌套在 `pagination.next_cursor`。`RemotePosition`（`:37-52`）camelCase vs v2 snake_case 完全不匹配。两种失败模式：仅改 URL → `Err`（fail-closed）；改 DTO 漏分页 → **静默只取第一页**（最危险）。→ T12-07 迁移须同步改分页结构 + 加「`has_more` 但 `next_cursor=None` 即报错」断言。
- **线索②（清零链路）已实证**：`build_recovery_plan`（`state_sync.rs:1100-1107`）「本地有远端无 → `RebuildPosition{qty:0}`」→ `apply_recovery`（`service.rs:1519-1526`）`positions.remove` + RiskEngine 清零 → 生产调用点 `server.rs:332/338/532/586` 确凿。→ T12-10 风险从「抽象」升为「代码确凿，待 v2 行为触发实证」。
- **T12-10 维持 PROPOSED**：唯一缺口 = 实证 v2 默认过滤（dust/archived/inactive/redeemable）会漏报真实持仓；漏报实证 → 升级 C。
- **实证方向**：用含 dust(<0.1)/archived 仓位的账户对拍 `/v2/positions` vs CLOB/链上真实仓位。

#### 7.12.18 Round 10 T-13 交付 — 审计方全量复审（2026-12-04）

> 复审报告：`docs/PHASE3_ROUND10_T13_REVIEW_2026-12-04.md`。被复审 commit `c2c3974`。**🟢 全部通过，交付质量高；`LIVE = NO-GO` 不变。**

- **git 真实性**：HEAD `c2c3974`；审计方 4 文件保持 `??` 未改动。
- **5 份交付文档逐份通过**：T13-01（全仓清单比审计方更全，含 `market_events.rs:358`）、T13-04（A/B/C 准确，B1–B10）、T13-03（正确费率表）、T12-08（红线完整）、T12_FIRSTHAND §9。
- **审计方新增确认 B9**：`WALLET_ADDRESS`（EOA）与 v2 `user`（proxy wallet）语义不一致 → 空集合 → 清零风险（B 类，待部署配置实证）。
- **裁决**：T12-07/T12-08 P1/OPEN；T12-09/P1-02 OPEN；T12-10 PROPOSED（+B9）；P0-02/P0-03 OPEN；迁移/Adapter/接线均 NOT AUTHORIZED。
- **下一步**：T12-10 升级需 v2 漏报/EOA≠proxy 实测；P1-02 需收费成交样本；争议/负风险/WS 样本待采。

#### 7.12.19 GPT 审查指令两处不精确 — 交叉验证（2026-12-05）

> 见 `BUG_TRACKER.md` §21。GPT 另出「T-13 文档整改验收」指令，§E 新增两条「已确认规则」，审计方独立抓官方原文核实**均不精确**。

- ① Maker rebate：`$1` 门槛 + 按日**属实**，但币种官方是 **pUSD**（GPT 写 USDC）。
- ② BUY/SELL 扣取：「BUY 收 shares / SELL 收 USDC」官方 `fees.md` **无出处**，且 `place-orders.md:1191` 给出相反线索（BUY amount = pre-fee USD notional）→ 属推断，降回「待验证」。
- **OpenCode `T13-03` 维持不变**（正确标为「未验证」，未带偏）；`P1-02` 仍 OPEN。三方交叉验证原则再次生效。

#### 7.12.20 Round 10 T-14 采集结果（2026-12-05，只读）

> 报告：`docs/PHASE3_ROUND10_T14_RESULTS_2026-12-05.md`；样本：`docs/samples/t14-*`。未改代码；未标 VERIFIED；`LIVE = NO-GO`。

- **A4**：proxy `0x53dd…`（owner EOA `0x1937…`）→ v2 positions 82 行 / EOA 0 行（均 `has_more=false`）→ **proxy/EOA 地址语义已实证**；生产 `WALLET_ADDRESS` 类型仍待核实。
- **A5**：20/20 链上 `balanceOf` 与 v2 `current_size` 一致（v2 4dp、链上 6dp）；未枚举全量 token，不能证明远端缺失。
- **B2**：rate 0.01/0.05/**0.25** 的 `mbf/tbf` 均 1000 → `base_fee=rate×1e5` **否证**；`fd.rate` 与 Gamma 一致。
- **B3**：`exponent=2` 样本存在（6 个 `crypto_fees`、rate 0.25、e=2）；公式未证实。
- **B5**：无 L2 凭据，逐笔 fee 字段**未证实**。
- **C1**：唯一赢家 Todd Blanche；CLOB winner ↔ `final_price=1.0`；`resolutions.price=1e18`（禁直接当 0/1）。
- **C2**：历史 disputed → 最终 `was_disputed=false`；当前未决/改判样本仍缺。
- **C4**：native v2 `payouts=[1000000,0]`；v1_ctf 无 `payouts`/`settled_price`。

- **状态不变**：`T12-07` P1 OPEN、`T12-08` P1 OPEN、`T12-09/P1-02` OPEN、`T12-10` PROPOSED、`P0-02/P0-03` OPEN。
- **新增事实**：类别费率表非穷尽（0.25/e2 市场）；不得按类别表硬编码 fee。

#### 7.12.21 Round 10 T-14 第一批 — 审计方独立复审（2026-12-05）

> 见 `BUG_TRACKER.md` §23；报告：`docs/PHASE3_ROUND10_T14_REVIEW_2026-12-05.md`。被复审 commit `e044e1a`。

- **总体**：🟢 8 项全部属实，3 个实质发现成立；其中 2 项推翻/修正审计方此前假设。`LIVE = NO-GO` 不变。
- **发现 1**：`base_fee=1000` 是废弃固定字段，不能反推 rate → **否证**审计方「疑似 `1000=rate×1e5`」；权威费率在 CLOB `fd`。
- **发现 2**：官方类别费率表非穷尽，存在 `crypto_fees` rate=0.25 / exponent=2 → 费率必须逐市场读 `fd.r/e/to`，公式不能只按 `e=1`。
- **发现 3**：`resolutions.price` 是 UMA 1e18 标度定点数（非索引编码）；T12-08 红线不变（只认 CLOB `winner`/v2 `final_price`）。
- **状态**：`T12-10` B9 地址语义已实证（地址传错→空集合），但生产 `WALLET_ADDRESS` 实际传 EOA 还是 proxy 未证明 → 维持 PROPOSED；`P1-02` base_fee↔rate 已否证解决，新增「费率非穷尽」「exponent=2」两项；`T12-08` 补表述修正。
- **需撤销**：T-14 指令 T14-B2 假设「疑似 `1000=rate×1e5`」表述（已被发现 1 否证；§16 仅记为「base_fee↔rate 待对账」中性表述，无需撤销）。

#### 7.12.22 Phase 3 工业化实盘验收基线 — 审计方独立复审（2026-12-06）

> 见 `BUG_TRACKER.md` §24；报告：`docs/PHASE3_INDUSTRIAL_GRADE_REVIEW_WORKBUDDY_2026-12-06.md`。被审：OpenCode 的 `83d8829`（P0 事实摘录）+ `0b16b7e`（工业化验收基线）。

- **裁决**：🟡 CHANGES_REQUESTED。`0/14 无完整验收证据` + `LIVE=NO-GO` 成立；3 P1 + 4 P2 + 2 P3 需改。
- **P1（F-1 待 OpenCode 修正；F-3/F-4 已裁定）**：F-1 编号维度颠倒+虚构 `P0-002`（重映射为 `P0-831`，不存在 `P0-002`）；F-3 ✅ RPO=0=本地已确认事实零丢失（交易所同步延迟另设 SLA 归 G4）；F-4 ✅ 单市场 2,000 ≤ 目标 5,000 ≤ 瞬时红线 10,000。
- **DEC-0013 建议**：纳入 D-02/03/05/06/07（修正后）；D-08 已由 DEC-0012 覆盖。
- **一句话**：不能托管真实资金；最先关 **G1 账务门**。
- **Human 已裁定（2026-12-06）**：D-02 敞口 10,000=瞬时红线 / 5,000=正常目标 / 2,000=单市场硬上限；D-07 RPO=0=本地已确认事实零丢失（交易所事实另设 SLA 归 G4）。
- **Gemini 意见综合（2026-12-08，见 BUG_TRACKER §25 / 报告 §10）**：裁决维持 CHANGES_REQUESTED + LIVE=NO-GO。REV-01（缺正文）对当前不成立（`9c727e5` 已补入全文）；REV-02 采纳，区分「草案决策」与「放行许可」；新增 F-10(P1，热/冷钱包与敞口口径对齐，待 Human 裁定) + F-11(P2，RTO 计时+IG-07 样本覆盖)。下一步：① Human 裁 F-10 → ② OpenCode 修 F-1/F-11/P2/P3 → ③ 追认 DEC-0013 → 排 G1。
- **GPT 意见综合（2026-12-08，见 BUG_TRACKER §26 / 报告 §11）**：16 条 IG-REV 中 15 条原文属实、1 条已被裁定覆盖。新增 **F-12(P0，IG-07 将 CLOB/v2 候选结果等同结算最终性)** + F-13(D-03 pUSD 资产角色) + F-14(IG-05 威胁模型) + F-15(全量映射矩阵) + F-16(IG-09 事件簇未经确认)；D-02 日亏 PnL 口径并入 F-10。**守 T12-08 红线**：赢家来源不变、resolutions.price 不得当 0/1、T12-08 P1/OPEN。**DEC-0013 暂缓**（15 决策 vs 5 条入册结构不明）。下一步见 BUG_TRACKER §26。
- **Human 裁定 + T-15 指令（2026-12-08）**：F-12 按边界定稿；DEC-0013 按三层方案（立册 D-02/D-07，引用补丁 D-03/D-08，挂起 11 条含 D-06）。指令 `docs/PHASE3_ROUND11_T15_DOC_REVISION_2026-12-08.md` 已出，待 OpenCode 执行；报告 §6 旧 DEC 建议已标作废，执行以 §11.6 为准。
- **T-15 交付复审（2026-12-08，见 BUG_TRACKER §27 / 报告 `PHASE3_ROUND11_T15_REVIEW_2026-12-08.md`）**：✅ APPROVE（文档修订层面）。OpenCode 4 提交全文档、代码零改动、T12-08 红线守住、无静默定级；F-1 编号码点断言通过（虚构 P0-002 / 重映射 P0-002）。附 1 处 P3（review HEAD 未更新）。下一步：Human 追认 DEC-0013 → 裁定 F-10/日亏口径 → 排 G1 门。

---

### 7.13 下一步工作清单（2026-12-05）

> 当前状态：`LIVE = NO-GO`；P0-02/P0-03 OPEN；T12-07/T12-08 P1/OPEN；P1-02 OPEN；T12-10 PROPOSED。
> 3 个硬缺口全卡在「外部样本/实证」，非代码。治理链：OpenCode 实施 → GPT 交叉审查 → WorkBuddy 独立复审 → Human 终审。

#### 7.13.1 决策项（阻塞样本采集，待 Human 拍板）

| # | 事项 | 状态 |
|---|---|---|
| D1 | T-14 责任分工：A1/A2/A3（dust/archived/redeemable 账户）、B1/B4（收费成交+资金流水）是否由伯森先生提供真实账户 | 待拍板 |
| D2 | C3 `market_resolved` WS 挂机：现在做 / 跳过后补 | 待拍板 |

#### 7.13.2 样本采集（T-14，决策后执行）

| # | 任务 | 目的 | 责任方 |
|---|---|---|---|
| T14-A4/A5 | EOA vs proxy 对拍 + 链上真相基准 | T12-10 漏报实证（地址错配侧） | OpenCode 独立 |
| T14-A1/A2/A3 | dust / archived / redeemed 三方对拍 | T12-10 漏报实证（默认过滤侧） | 需伯森先生账户 |
| T14-B2/B3/B5 | base_fee↔rate、exponent、逐笔 fee 字段来源 | P1-02 关闭 | OpenCode 独立 |
| T14-B1/B4 | 收费成交样本 + BUY/SELL 流水 | P1-02 扣取/rebate 实证 | 需伯森先生账户 |
| T14-C1/C2/C4 | 负风险赢家对照、争议改判、UMA payouts | T12-08 落库验收 | OpenCode 独立 |
| T14-C3 | 真实 market_resolved WS 事件 | T12-08 实时结算源 | 挂机/伯森先生配合 |

#### 7.13.3 依赖样本的实质判定（样本到位后）

| # | 判定 | 触发条件 | 结果 |
|---|---|---|---|
| J1 | T12-10 是否升级 C | v2 漏报 或 EOA≠proxy 实证成立 | PROPOSED → OPEN(已证实缺陷) |
| J2 | P1-02 是否可关闭 | base_fee↔rate + exponent + 扣取 + rebate 全对账 | OPEN → FIXED_PENDING_REVIEW |
| J3 | T12-08 落库验收标准固化 | 争议/负风险/WS 样本齐 | 验收清单可执行 |

#### 7.13.4 未授权实施（样本+判定闭环后，审计方另行授权）

| # | 任务 | 前置 | 授权 |
|---|---|---|---|
| I1 | T12-07 迁移 v2（DTO+分页+过滤+完整性门禁） | J1 判定完成 | ❌ NOT AUTHORIZED |
| I2 | T12-03 真实适配器（红线：winner 只认 CLOB/v2 final_price） | J1+J3 | ❌ NOT AUTHORIZED |
| I3 | T12-04 生产者接线 + `SETTLEMENT_PRODUCER_ENABLED`（默认 OFF） | I2 | ❌ NOT AUTHORIZED |

#### 7.13.5 治理闭环（最终）

| # | 事项 | 前置 |
|---|---|---|
| G1 | G6 全量复审 | I1+I2+I3 完成 |
| G2 | P0-03 关闭 | G6 通过 |
| G3 | Human LIVE 放行 | P0-02/P0-03 关闭 + 全部 P1 清零 |

#### 7.13.6 ROI 排序建议

1. **D1/D2 先拍板**（不拍板，T-14 一半任务卡住）；
2. **T14-A4/A5 + B2/B3/B5 + C1/C2/C4**——OpenCode 可独立 7 项，零成本并行启动；
3. **需账户项（A1/A2/A3、B1/B4）**第二批，伯森先生备好即补；
4. **WS 挂机（C3）**放最后，耗时不定、非关键路径。

#### 7.13.7 T-14 落盘记录（2026-12-05）

> 指令：`docs/PHASE3_ROUND10_T14_SAMPLING_2026-12-05.md`。伯森先生拍板：先跑 OpenCode 可独立项。

- **已授权（第一批 8 项）**：A4/A5、B2/B3/B5、C1/C2/C4。
- **待外部输入（不授权）**：A1/A2/A3、B1/B4（待账户）；C3（WS 挂机，待拍板）。
- 目标：T12-10 升级证据、P1-02 关闭、T12-08 落库验收。

### 7.14 三线作战图（GPT 2026-12-08 意见 + 审计方修正，待 Human 确认）

> GPT 提出 A 线（历史 P0 清零）/ B 线（外部证据）/ C 线（UMA 专项）三线并行。审计方回 BUG_TRACKER §〇/§二 核验 P0 真实状态后：**框架采纳，A 线措辞须按真实状态分三桶修正，三线并非真并行，C 线须收敛范围**。

#### 7.14.1 A 线 — 历史 P0（⚠️ GPT 原「逐项清零」表述过度简化，按下表分三桶）

| 桶 | 项 | 真实状态（BUG_TRACKER） | 正确动作 |
|---|---|---|---|
| **已 FIXED 待 VERIFIED** | P0-GAS-001（历史别名 P0-RISK-003(Gas)）、P0-RISK-004、P0-EXEC-004、P0-EXEC-005 | 🟢 代码级 FIXED（09-17），未独立验证 | **不是「清零/处理」，是补三重证据（git diff + 测试 + 调用链）判 VERIFIED**；严禁自证 📌（本桶「未独立验证」对 **P0-RISK-004** 而言为历史表述，2026-10-19～10-30；已被 2026-12-08 独立审计判定取代：代码级预结算旁路 ✅ **VERIFIED**，生产结算源（UMA / C2 / C3）仍 ⛔ **BLOCKED**；Human 2026-12-27 裁定以该独立判为准；见 `docs/PHASE3_ROUND11_VERIFIED4_REVIEW_2026-12-08.md`、提交 `fe53960`） |
| **BLOCKED 依赖 UMA / 外部样本** | P0-RISK-001（生产结算源 UMA + 跨重启持久化 BLOCKED）、P0-RISK-004（生产源未接通）、P0-03[R10]（无生产事件源/样本） | 🔴 PARTIAL / BLOCKED | **A 线内部无法闭环**，依赖 C 线（UMA）+ B 线（C2/C3 样本）；不得当作可独立清零项 📌（**P0-RISK-004**：本行「生产源未接通 / BLOCKED」部分仍成立；其「已 FIXED 待独立验证」的历史表述（2026-10-19～10-30）已被 2026-12-08 独立审计判定取代：代码级预结算旁路 ✅ **VERIFIED**，生产结算源仍 ⛔ **BLOCKED**；Human 2026-12-27 裁定以该独立判为准；见 `docs/PHASE3_ROUND11_VERIFIED4_REVIEW_2026-12-08.md`、提交 `fe53960`。**P0-03[R10]**：「无生产事件源/样本 → BLOCKED」为历史表述，2026-12-08 §7.14 口径；已被 2026-12-27 Human 裁定取代为 🔴 **OPEN — 等外部输入**（T12-03 适配器 / T12-04 生产者 / G6 / Human）；实质未变，仍无生产事件源/样本） |
| **OPEN 待设计/实施** | P0-RISK-002（结算窗口 fail-closed）、P0-RISK-003[Intraday]（先设计不混 M1）、P0-BUYNO-001、P0-GAMMA-001、P0-FORECAST-001、P0-01[R10]（待复审）、P0-02[R10]（IN_PROGRESS） | 🔴 OPEN / IN_PROGRESS | 才是真正的「清零」对象；需 OpenCode 授权 + 六态状态机，不得跳过 |

> 🔴 红线不变：A 线不因「优先推进」而绕过 BUG_TRACKER Finding 状态机、不经授权直接改代码、不把 FIXED 待验证项自证 VERIFIED。

#### 7.14.2 交叉依赖（GPT 未标注，审计方补）

- P0-RISK-001 / P0-RISK-004 的生产结算源、P0-03[R10] 的 settlement_id 源 → **依赖 C 线 UMA 调查结论**。
- P0-03[R10] 另依赖 B 线 C2（争议改判样本）/ C3（market_resolved WS）。
- 结论：三线是**战略并行、执行有硬依赖**，不是三条独立流水线。

#### 7.14.3 C 线 — UMA 专项（收敛范围 + 独立取证）

- **产出物明确**：`生产结算接入条件清单`（最终性证据、争议/改判流程、链上结算证据、接入前置），**不是**研究 UMA 全部机制。
- **不阻塞**：不依赖 UMA 的项（P0-02[R10] FillWal、P0-BUYNO/GAMMA/FORECAST 等）照常推进，不因 C 线未完成而停摆。
- 🔴 **取证红线**：UMA 结论必须独立抓官方文档 / 合约源码 / 链上事件，**不采信 GPT 记忆**（其有费率表 0.07/0.04、pUSD→USDC 两次前科）；不预先认定 UMA 无解，也不预先认定可解。

#### 7.14.4 B 线 — 外部证据（沿用 §7.13，无变化）

- D1-A/D1-B（账户对拍/收费成交）、D2（WS 挂机）、B5（L2 凭据）→ **Human 提供**；C2（争议样本）→ 外部；A5（全量 token 枚举）→ OpenCode 可做（需 RPC 配额）。
- 提供方不同，不能笼统「并行采集」：Human 侧先拍板 D1-A/D1-B/D2/B5，OpenCode 侧 A5 已可启动。

#### 7.14.5 优先级（审计方建议，ROI 排序）

> 🔴 **2026-12-08 修订（读代码后推翻初版）**：初版把「G1 账务门 P0-02 最优先可推进」列为第 1，**错**。读源码后确认 P0-02 剩余阻塞分两类，均非「直接可做」：
> - **代码内阻塞**：`startup_gate.rs:281-292` 硬编码 `fill_projection_recovery` / `runtime_pnl_recovery` / `settlement_recovery` 三项为 `Unavailable` → `recovery_steps()` 必然产出 blocker → production 恒 `RecoveryIncomplete`。修复这三项即 **`MT-P3-04`**，台账 `MASTER_TASKS:979` 明确「⬜ TODO（**待授权**）」、`:1067/:1084/:1116` 三处重申「**仍未批准**」。
> - **外部阻塞**：`server.rs:178-182` completeness reconciliation 因「缺交易所成交数据源」恒为 `Unavailable` → 依赖 B5（L2 凭据）/ D1-B 样本。
>
> 因此 G1 账务门**不是第 1 优先可直接推进项，而是需先授权 MT-P3-04 + 等外部凭据**。修正后排序如下。

1. **4 项已 FIXED 待 VERIFIED**（P0-GAS-001（历史别名 P0-RISK-003(Gas)） / P0-RISK-004 / P0-EXEC-004 / P0-EXEC-005）：**唯一零前置、纯审计动作**——补三重证据（git diff + 测试 + 调用链）判级。审计方可立即启动，不需 OpenCode 改代码、不需外部输入。**这才是真第 1 优先**。
2. **B 线 Human 侧拍板**（D1-A / D1-B / D2 / B5）：不拍板则 G1 账务门外部阻塞、P0-03[R10]、P1-02、T12-08 全部继续卡；是解锁面最大的动作。
3. **G1 账务门**：需 Human 先授权 `MT-P3-04`（启动恢复门禁），再交 OpenCode 实现三项 recovery + completeness 接线；P0-01[R10] 复审可并行（FIXED_PENDING_REVIEW，仅需审计方出复审）。
4. **C 线 UMA**：并行启动调查，产出接入条件清单，不阻塞 1/2/3。
5. **OPEN 待实施**（P0-BUYNO/GAMMA/FORECAST/RISK-002/RISK-003[Intraday]）：逐项授权，不批量放行。

> 待 Human 确认三线框架 + 修正后优先级；当前不产生任何授权，`MT-P3-04` 仍未批准。

> 📌 **已被取代（2026-12-27 文档对齐）**：§7.14 为 2026-12-08 历史快照，**不作为当前状态依据**：
> - `MT-P3-04`「仍未批准 / 待授权」为 12-08 当时状态；12-10 已由 Human 批准并实施（`b631f1c` / `d6c84b3` / `97a964d`），复审判 FIXED，见 §7.15.1 与 `BUG_TRACKER.md` §46；§7.2 工作包表 `MT-P3-04` 行已同步更新（`MT-P3-05` 行未动，仍 `⬜ TODO（待授权）`）。
> - §7.14.1「OPEN 待设计/实施」桶中的 `P0-BUYNO-001` / `P0-GAMMA-001` 为 12-08 当时状态；`BUG_TRACKER.md` 顶部汇总表已记 2026-12-08 ✅ VERIFIED。
> - §7.14.5 优先级 1～5 与「待 Human 确认」为当时建议，**不构成任何授权**；当前授权与状态一律以 `BUG_TRACKER.md` 条目正文与 §7.15 及之后各节为准。

---

### 7.15 2026-12-09 ~ 12-14 推进补录（2026-12-14 依 Git 历史回填）

> **依据与边界**：`git log --since="2026-12-08" --stat`、`git show <commit>`、`git status`、`git diff --stat`。本节仅按真实提交回溯补录进度，**不改变任何 Finding 的 VERIFIED / CLOSED 判定**；复审结论以 `BUG_TRACKER.md` 对应章节为准；`LIVE = NO-GO` 不变。
> **无提交日**：12-09、12-11 全库无提交。实际推进集中在 12-10、12-12、12-13、12-14。
> **回填时 Git 状态**：分支 `feature/trading-database`，HEAD `02c5305`，ahead `origin/feature/trading-database` **1**（`02c5305` 未推送）；工作区 4 文件未提交（详见 7.15.6）。
> **2026-12-15 复查更新**：`02c5305` 与后续 P2-2 整改提交 `43bfce2` 已如实入库，HEAD = `43bfce2`，ahead **2**（两者均未推送）；工作区仅剩本节（`MASTER_TASKS.md`）未提交。

#### 7.15.1 Round 11/12 任务链收口 — T-20 / T-21 / T-22 / T-22-R1（2026-12-10）

> 依据 commits `9669f7e`、`8e640ad`、`9d9126d`、`b631f1c`、`d6c84b3`、`97a964d`；复审结论见 `BUG_TRACKER.md` §40 / §43 / §44 / §45 / §46 / §47 / §48。

- [x] **T-20 湿度概率化启用**（`9669f7e`，Human 裁定 `HUMIDITY_STD_PCT=0.19`）：`forecast_utils.py` 湿度阈值支持 `%` / `percent` / `rh` / 无符号，读取 `ForecastPeriod.humidity`（0~1）走 `probability_above`；**顺带修复** T-17 误读 `temperature.humidity` 的路径 bug。test_p0_fixes 44/0、13 个 test_*.py 全绿；FIXED_PENDING_REVIEW；零 `.rs`。
- [x] **T-21 completeness reconciliation 接线 + 进程级测试**（`8e640ad` / `9d9126d`）：新增 `ExchangeTradesProvider` 注入点（生产默认 `Unavailable`，B5 凭据到位后替换）；WAL facts 按 `(account_id, token_id)` 分组调 `reconcile_token_completeness`；`wal_step` 三态——全部 Complete→`Ok`、Gap/Unknown→production Halt（paper/test `Failed` 继续）；6 条进程级启动测试；RUST-SKIP-001 采用方案 A（缺 `TRADING_DATABASE_URL` 直接 panic，删全部静默 SKIP）。复审判 P0-02[R10] **VERIFIED**，历史 P0 清至 8/12（§44）。
- [x] **T-22 启动恢复三项接线 + 0007 水位表**（`b631f1c` / `d6c84b3`）：`fill_projection` 按 WAL 水位幂等补投影并单调推进（冲突 fail-closed）；`runtime_pnl` 从 `accounting_effects` 重建当日 UTC PnL 喂 `DailyLossLimit`（ACCOUNTED 缺 effect→Halt）；`settlement` 只扫描并报告到期 PENDING/RETRYABLE、启动路径不重试；新增 `0007_fill_ingest_state` 水位表（0001~0006 零改动）；6 场景真实 PG 测试（缺 env 显式 panic）。复审判 MT-P3-04 **FIXED**，G1 账务门代码侧 100% 清除（§46）。
- [x] **T-22-R1 NULL 口径**（`97a964d`）：`due_unfinished_settlements` 改为 `(next_attempt_at IS NULL OR next_attempt_at <= now())`；PENDING/RETRYABLE + NULL 为 `commit_settlement` 初建真实态，启动扫描必须报告；新增对照断言（报告但不自动重试）。复审闭合（§48）。
- **时序说明**：7.14（12-08）所记「`MT-P3-04` 仍未批准」为当时状态；12-10 已由 Human 批准授权并实施完成。

#### 7.15.2 T17-FC-001 修复 + T-23 裁定 — DEC-0013 立册（2026-12-12）

> 依据 commits `4587e1f`、`75cb77b`、`7645f7a`。

- [x] **T17-FC-001 缺数据禁止 0.5 中性回退（fail-closed）**（`4587e1f`）：`main.py` / `pipeline.py` 的 `_generate_mock_markets`、`_multi`、`observations`、`climatology` 缺数据返回 `None`，不再静默 `0.5`；新增对齐过滤（缺数据组在 `evaluate_batch` 前剔除、不产信号）；`test_p0_fixes.py` 补回归断言。代码级 **FIXED**，待独立复审；BUG_TRACKER §34/§37/§39/§48 旧记「本轮不修 / 治理债」为当时状态，已在该文件尾部补记同步。
- [x] **T-23 Human 三项裁定落盘 + DEC-0013 正式立册**（`75cb77b`，`7645f7a` 校正 review HEAD）：F-10 敞口口径 / D-06 挂起原因 / D-02 日亏口径 / D-09 六盲区 / D-10+IG-01/05/09 写回 ACCEPTANCE；`DECISIONS.md` 立册 DEC-0013（3 立册 + 2 引用补丁 + 10 挂起），D-03/D-08 引用补丁标生效。纯文档、零代码/迁移/RiskConfig/proto。

#### 7.15.3 链上取证四线闭环 — POC-1 / POC-2 / E1 / POC-3（2026-12-13）

> 依据 commits `c16253d`、`195b7e1`、`a758cb1`（POC-1）；`020a107`、`fe02411`、`6c5644d`、`82b367e`、`a0faf3a`（POC-2）；`511349d`、`ea2485a`（E1）；`24ac138`、`9fd7023`、`d84b713`、`f15e3cb`、`4815874`、`5d48a3c`（POC-3）。全部为只读取证 + 文档，零业务代码、零 `.env`、零 VERIFIED/CLOSED 晋升。

- [x] **POC-1 UMA/CTF 已结算事件解码（样本 A/B）**：样本 A 用公共 archive fallback（`c16253d`），R1 修 Alchemy key 截断（25→26）、10 块窗口收窄复核 MATCH（`195b7e1`）；样本 B 全程 Alchemy、10 块扩窗，Preparation/Resolution 身份与 payouts [0,1]、winner [1]（NO 赢）实测（`a758cb1`）。Gamma 脚本侧因本机 DNS 被劫持持续 ERROR，Human 侧 `closed=true` 直查 MATCH 5/5 作引用证据，未用链上反推。工程约束：Alchemy Free tier `eth_getLogs` 单次上限 10 块。
- [x] **POC-2 NYC 温度区间组 outcome 映射**：7 子市场按各自 `closedTime` 二分 + 10 块窗口命中 Resolution，4 条组级不变量全 PASS（`020a107`）；Gamma 脚本侧经本地代理逐条单查成功、questionID 三值 7/7、链上 payouts ↔ Gamma `outcomePrices` 7/7 MATCH（`6c5644d`）；定稿补丁补语义边界句、三值改造（`question_id_match` 7/7 true）、`payoutDenominator` 7 次实测全 1（`82b367e`）。方法学 PASS / APPROVED（`a0faf3a`）。**审计方错误留痕**：指令样本表 `negRisk=false` 有误、实测 `true`（P3-6 跨样本误传播）。
- [x] **E1 双端点可复现性**：Resolution 9/9 + Preparation 3/3 = **12/12 PASS**，114 请求（主 57 + 副 57）；统一 10 块切片、全字段 keccak 指纹 + 逐字段比对（`511349d`）；P3 澄清请求分类、`blockTimestamp` 原生、补 host（`ea2485a`）。**审计方错误留痕**：P3-1「请求数差额 14 无归因」系复核计数错误，已撤回。
- [x] **POC-3 结算身份稳定性**：E2 跨确认深度 330/342、5 指纹全等、5 分母=1；E3 23 次观测/10 组全等、5 扰动两两不同、multi 9/9 single_resolution（`24ac138`）；settlement_id 规范范围界定 + 多结算留证（`9fd7023`）；签发 `chain_settlement_event_id`（cse_id）与 DEC-0012 三层分层（`d84b713`）；恢复 04 至入档版本、scope 更正移 04b 侧车（`f15e3cb`）；**DEC-0014 正式 APPROVED**（`4815874`）；样本只读口径收口（`5d48a3c`）。POC-3 整体不判 VERIFIED/CLOSED。

#### 7.15.4 流程纪律与审计归档（2026-12-13）

> 依据 commits `0662916`、`d7db78e`、`9d470c4`、`f5f8921`、`44fb168`、`ec50062`、`45e90fb`。

- [x] **提交历史纪律入册**（`0662916`，同步 `AGENTS.md` + `docs/CODE_REVIEW_STANDARD.md`）：禁止对已推送且已复审的 commit 做 rebase/squash/amend/reset；整合一律叠加提交；误改须给「旧→新哈希映射 + 逐文件差异 + 测量值等价证明」，经复审方独立验证后方可沿用原结论。
- [x] **28 份审计文档归档 + 索引**：Round 11（13 份，`d7db78e`）、Round 12（14 份，`9d470c4`）、12-06 工业级复审（`f5f8921`）入 `audits/`；`docs/AUDIT_INDEX.md`（`44fb168`）承载 28 份状态图例 + 5 处已知瑕疵，不产生 VERIFIED/CLOSED。12-14 `b547b97` 补登 BUG_TRACKER 编号顺序异常 3 处（导航层，正文未改）。
- [x] **von-neumann v0 spec 冻结并移出**（`ec50062` / `45e90fb`）：两城 paper 纵切 spec（NYC KLGA + Shanghai ZSPD、日最高温、METAR 60-90 天 + walk-forward + paper 30 笔/4 周 + live）冻结；文件已移出仓库至 `D:\WorkBuddyData\VON_NEUMANN`（内容逐字节一致，blob `fd4e6ac`），**未启动实现**。

#### 7.15.5 Fill 耐久事实源与城市注册表（2026-12-14 ~ 12-15）

> 依据 commits `a096d7f`、`ebdf5ab`、`b547b97`、`4e98a0a`、`f61d36d`、`02c5305`、`43bfce2`、`18656c9`。

- [x] **N1-1 城市白名单与数据源路由注册表**（`a096d7f`）：新增 `strategy_engine/city_registry.py` + `config/cities.json`（15 城：US 7 + 中国 3 `enabled=true`，Tier-2 5 城 `enabled=false`）；API `load_cities` / `enabled_cities` / `sources_for` / `enabled_location_names_normalized`；**未改 pipeline/scanner**，N1-2/N1-3 后续接入。
- [x] **WAL↔PG 完整性检查 + 24 笔崩溃恢复实证**（`4e98a0a`）：新增 `reconcile_fill_completeness`（WAL 有/PG 无告警后幂等补齐；PG 有/WAL 无 Halt 不删；字段不符 Halt 不覆盖）；24 笔（BUY_YES/BUY_NO、同订单不同 trade_id partial）`kill -9` 后 3 次重启，笔数/金额/PnL 不双计；三失效路径实测；cargo test 576 passed；OBS-FILL-01/02 更正为 FIXED_PENDING_REVIEW。未改 0001/proto、零链上请求。
- [x] **P2-1 复审整改**（`02c5305`）：补 `limit_price` / `filled_at` 完整性比对（9+2=11 字段）；`filled_at` 统一 UTC 秒级、同秒 ±999999µs 容差不误报；P3-1/P3-4/P3-5 留痕；579 passed。
- [x] **P2-2 复审整改：`fee_rate_bps` 纳入比对（11→12 字段）**（`43bfce2`）：`load_account_fills` 增 `f.fee_rate_bps::text`、`ProjectedFill` 增 `Option<String>`；比对用 `FEE_RATE_SCALE`(=4) 对齐 `NUMERIC(10,4)`（与 `FEE_SCALE`=6 对应 `fills.fee` 无换算系数）；`None`/`NULL` 四象限（对称通过、单边缺失或值不等 Halt 不覆盖）；新增 2 条单测，`cargo test` 581 passed / 0 failed / 1 ignored；更正「fee_rate_bps 因 PG 无列不比对」误判，三处措辞改 12 字段口径（`slippage`/`slippage_pct` 才是真建模限制）。禁区零命中（无 0001/迁移/proto/`service.rs`）。
- [x] **OBS-FILL 误判更正**（`f61d36d`）：撤回 12-14「生产零接线」判断——`grpc/service.rs:1299` 的 `append_fill`、`startup_gate.rs:540` 的 `project` 均为生产调用；错因 `grep | head -8` 截断输出导致全称结论（路径字典序 `bin/` < `fast/` < `grpc/`）。原判断留痕不删，AUDIT_INDEX §5 增第 7 条。
- [x] **台账入库**（`ebdf5ab`）：OBS-FILL-01/02 复核改判 + Round 10-12 审计注记累积；MASTER_TASKS 补 §7.12.22 / §7.14。纯台账/任务表，零代码、零样本。

#### 7.15.6 未完成项 — 当前断点与下一步（截至 2026-12-25）

- [x] **N1-2 / N1-3 城市路由接入**（commit `9df6418`，2026-12-24 已提交）：`weather_data_ingestion/config.py` 新增 `default_enabled_locations()`，默认城市改为注册表 enabled 10 城（注册表不可用回退 NYC/Beijing）；`pipeline.py` 新增 `_sources_for_city()`（并删除未引用死常量 `_SOURCE_CLASS_BY_NAME`），采集任务从「全源×全城」改为按 `sources_for(city)` 路由（`open_meteo` 为声明性兜底标识，复用 ECMWF/JMA 内部回退路径，不新造源类）；`market_discovery/models.py` 新增 `_known_cities()`（静态 25 美国城 + 注册表 15 城，长名优先）供 `extract_location` 使用；`scanner.py` 新增 `whitelist` 参数与 `_filter_by_whitelist()`，在拉取后、registry 去重前过滤（空白名单 fail-safe 放行并记 warning）。测试：新建 `test_city_registry.py`（8 用例）、`test_market_discovery.py` 补 4 个白名单用例、新建 `test_weather_pipeline_routing.py`（13 用例，纯离线 mock 覆盖默认 10 个 enabled 城市 / 美国城只路由 noaa / 中国城只路由 caiyun / 未知城市零任务 / 注册表不可用降级全启用源 / `open_meteo` 声明性兜底不产任务 / 缺表回退 NYC+Beijing）；既有 `test_scanner` 两处构造注入 `whitelist=set()` 保持原语义。验证：指定 venv 针对性 `python -B -m pytest -q test_city_registry.py test_market_discovery.py test_weather_pipeline_routing.py -p no:cacheprovider` = 35 passed / 0 failed（退出码 0）；全量 `python -B -m pytest -q --ignore=db/tests -p no:cacheprovider` = **163 passed / 0 failed**（退出码 0；基线 138 + 25，其中本轮新增 pipeline 路由 13 用例）。**已提交 `9df6418`，待 Human Review；不自行标 VERIFIED。**
- [x] **N1-4 mock 端到端联调：🟢 VERIFIED（2026-12-27；Verified By：非实施者审核 + 伯森先生独立复核 + 独立复跑 verifier exit 0〔S1 16 / S2 10 / S3 9，失败 0〕；pytest 173 passed 未独立复跑〔环境 PermissionError〕；不标 CLOSED；`LIVE = NO-GO` 不变）**：Goal / Allowed / Forbidden / Required Tests / Acceptance 以 `docs/PLAN_N1_city_whitelist_routing.md` §N1-4 为准；允许文件仅 `verify_city_pipeline_e2e.py`，须覆盖白名单内城市产出 `AggregatedOrder`、非白名单城市被过滤、Tier-2 城市不产生采集任务且不接盘。**2026-12-25 Human 已批准启动；2026-12-27 已实施完成（脚本落地 + 证据齐备）。状态由「已批准启动 / 尚未开始」推进至 `FIXED`（证据已备），并于 2026-12-27 由**非实施者**判定 `VERIFIED` —— `P1-PIPELINE-001` 修复提交、脚本内别名移除并重跑通过三项前置条件已于 2026-12-27 全部满足。本条不标 CLOSED。**
  - **交付物**：`verify_city_pipeline_e2e.py`（**唯一新增文件**）；commit `e569f5c`（`verify: add N1-4 city pipeline e2e verifier (3 scenarios, exit-code gated)`）；别名移除提交 `4a6d924`（2026-12-27，见下「别名移除后重跑」证据）；未改任何生产代码 / 既有测试 / 迁移 / proto / 阈值。
  - **证据（命令 + 结果，原样记录）**：
    - `python -B verify_city_pipeline_e2e.py` → **退出码 0**；3 场景 PASS；断言数 S1 **16** / S2 **10** / S3 **9**；失败 **0**。
    - `python -B -m pytest -p no:cacheprovider --ignore=db/tests` → `169 passed in 7.00s`（**0 failed**）。注意：`pytest.ini` 已含 `addopts = -q`，命令中再额外加 `-q` 会变成 `-qq` 并隐藏统计行。
    - **2026-12-27 别名移除后重跑（`P1-PIPELINE-001` 已修复）**：commit `4a6d924`（`verify: drop N1-4 in-process alias now that P1-PIPELINE-001 is fixed`）已删除 `ensure_pipeline_alias()`、其调用点与顶部缺陷打印块 —— **无死代码**、**无未使用 import**、脚本内**不再出现** `__normalize_location_safe` / `setattr` / `monkeypatch` 引用。重跑 `python -B verify_city_pipeline_e2e.py` → **退出码 0**；3 场景 PASS；断言数 S1 **16** / S2 **10** / S3 **9**；失败 **0**。全量门禁 `python -B -m pytest -p no:cacheprovider --ignore=db/tests` → **173 passed / 0 failed**。**S2 现直接跑未修改的生产代码**（原 `P1-PIPELINE-001` workaround 已不存在）。
    - 运行脚本前后 `git status --short` 除该文件外**零改动**；写盘全部在临时目录，**未写** `data/market_registry.json`、日志或缓存。
    - **阈值零放宽**：脚本打印 12 项生产默认值原样未改；场景 2、3 不依赖任何放宽。
  - **Known deviations / 状态注入**（原样登记于此，**不得**只留在脚本 print 里）：
    - **S1 状态注入**：`DeviationTracker` 12 条历史偏差样本经生产 `save/load` 路径写入临时目录作为初始状态。**原因**：生产 `is_extreme()` 要求样本数 n ≥ 10（`is_significant`），空追踪器永不产生信号。**阈值未改**（Human 2026-12-27 同意）。
    - **预报 `valid_time = now + 2h`**：相对取值。生产 `extract_probability` 只取 `[now, now+24h]` 窗口，固定绝对时间会漂出窗口。**非放宽**（Human 2026-12-27 同意）。
    - **S3 测试替身**：`IngestionPipeline.__new__`、实例级替换 `_init` / `_fetch_and_clean`、`_StaticGammaClient`、`FIXED_END_TS` —— 仅进程内生效，不改文件、不触网、不落盘到仓库 `data/`。
    - **S2 依赖已消除（2026-12-27）**：原「S2 依赖脚本内进程别名 `ensure_pipeline_alias()`」**已不成立** —— `P1-PIPELINE-001` 已由提交 `4c262f5` 修复（`strategy_engine/pipeline.py:50` 的定义名与 `:1085` / `:1109` 的调用名统一为 `_normalize_location_safe`），别名 shim 已由提交 `4a6d924` 删除；S2 现直接跑**未修改的生产代码**，脚本不再做任何进程内别名补丁。
  - **后续条件（`VERIFIED` 前置）—— 已满足（2026-12-27）；`VERIFIED` 已由非实施者判定（2026-12-27）**：原前置为「`P1-PIPELINE-001` 修复提交 → 删除 `ensure_pipeline_alias()` 及顶部缺陷打印块（**不留死代码**）→ 重跑三个场景并要求 exit 0」。三项均已达成：`P1-PIPELINE-001` 修复提交 `4c262f5`；别名 / 调用点 / 缺陷打印块删除提交 `4a6d924`（无死代码、无未使用 import）；重跑 `python -B verify_city_pipeline_e2e.py` → **exit 0**、3 场景 PASS（S1 16 / S2 10 / S3 9，失败 0），**S2 现直接跑未修改的生产代码**。**2026-12-27 由**非实施者**判定 `VERIFIED`**（实施者不自行标记；判定口径见本条状态行，含 `pytest 173 passed 未独立复跑〔环境 PermissionError〕` 之证据缺口）；`LIVE = NO-GO` 不变。
- [ ] **N1-5 剩余测试与城市配置文档（已补立项；2026-12-25 Human 已批准启动，截至收工尚未开始）**：Goal / Allowed / Forbidden / Required Tests / Acceptance 以 `docs/PLAN_N1_city_whitelist_routing.md` §N1-5 及验收门禁为准；剩余范围为城市配置说明（加城、启用 Tier-2、数据源与凭证对照）及计划内尚未覆盖的测试。现有 `test_city_registry.py` / `test_market_discovery.py` 随 N1-2/N1-3 审查，不重复记为 N1-5 已完成。**2026-12-25 Human 已批准启动；截至收工尚未开始（0 代码/文档改动）。下一步：补 `docs/` 城市配置说明（加城 / Tier-2 启用 / 数据源与凭证对照）及计划内未覆盖测试。**
- [ ] **von-neumann v0 实现未启动**：spec 已冻结于 `D:\WorkBuddyData\VON_NEUMANN`，未进入本仓库。下一步：待 Human 定 paper 观察期验收标准后启动两城纵切。
- [x] **`feature/trading-database` 的 7 commits（`fc9c611..79b4f64`）已推送至 `79b4f64`**：含 NEX-003 提交链 `7cb1bf4` / `2a047f5` / `bdd29a4` / `d3a0e75` / `c23383e`、合入后的门禁证据 docs 提交 `3e8bbfb` 及 NEX-003 VERIFIED 状态文档提交 `79b4f64`；主分支 `feature/trading-database` 已 `git merge --ff-only omos/nex-p0-repair` 线性合入 `fc9c611..3e8bbfb`（6 commits），worktree `nex-p0-repair` 与 `omos/nex-p0-repair` 已快进至主分支最新 tip。该 5 commits（`c02b2c5`/`8facac0`/`f5b92e2`/`3a9f67d` + 状态 docs 提交 `85afa11`）已于 2026-12-25 推送至 `85afa11`；`origin/feature/trading-database == HEAD == 85afa11`（`fc9c611..85afa11` 全部已推送）。
- [ ] **POC-3 §7.4 第一条仍不打勾（交易所对账未验证）**：`reconcile_token_completeness` 生产 provider 仍为 `UnavailableExchangeTradesProvider`（`startup_gate.rs` / `server.rs:252`），需 B5 L2 凭据。下一步：B5 到位后补 `ExchangeTradesProvider` 生产实现并实测；在此之前 WAL↔PG 侧（12 字段）已实证。
- [ ] **同 `trade_id` 多 fill 风险待验收**：若真实 `/data/trades` 存在「同一 `trade_id` 对多笔 fill」，`(account_id, trade_id)` 唯一键会丢数据；本轮未动键模型。下一步：B5 凭据到位后用真实分页样本验证，不得提前声称已验证。
- [ ] **`missing_in_pg` WARN 告警归类待 Human 裁定（D-09）**：现仅 `tracing::warn!`，不进 `signal` / `order` / `risk_halt` / `daily_summary` 四类飞书通道。下一步：Human 在「归入 `risk_halt` 即时通知」与「并入 `daily_summary` 计数」间裁定后接线。
- [x] **TST-002（测试基础设施，✅ VERIFIED，不标 CLOSED；2026-12-24 Human 确认并合入 `c4fd3ec`）**：新空集群并行应用 0006 触发 CREATE ROLE app_role 竞态已修复。测试侧新增 `MIGRATION_LOCK`/`acquire_migration_lock()`（`pg_test_support.rs`），5 条迁移 setup 路径共用共享锁，移除 3 处模块内 SETUP，新增锁互斥单测；未改 0006/CHECKSUMS/生产逻辑。验收：`C:\Users\32389\AppData\Local\Temp\opencode\tst002_gate_20261224_230114\` 全新 cluster #1 `app_role` 0→1，首命令全量 `cargo test` = 614 passed / 0 failed / 1 ignored；cluster #2 新集群 lib 568 passed / 全量 614；`cargo check` exit 0。后续：nextest / 多进程并发同 DSN 或 `examples/fill_recovery_harness.rs` 再评估 advisory lock；新增迁移 fixture 须复用锁。

> 本节为回填记录，不产生新的工程授权；未完成项须按 `MASTER_TASKS.md` 正常 Task 流程取得授权后实施。

#### 7.15.7 NEX-P0 正式入册与本轮窄授权（2026-12-18；2026-12-24 NEX-002/NEX-004 合入）

> **真源与决策**：完整范围、Allowed / Forbidden / Required Tests / Acceptance 见 `docs/PLAN_NEX_P0_adaptation.md`；D1～D4 及授权边界正式立册为 `DECISIONS.md` **DEC-0015**。硬截止 **2026-12-29**；`LIVE = NO-GO` 不变。正式入册不等于四项全部开工。

- **NEX-001-S1 — V2/V3 静态元数据只读比对：🟢 VERIFIED（仅 Step 1；Verified By：2026-12-25 重跑 + 独立 review APPROVE WITH COMMENTS + Human 接受（2026-12-25）；NEX-001 整体未关闭；Step 2 / NEX-001B 仍 TODO（未授权）；不标 CLOSED）**
  - **2026-12-18 执行结果**：经 Human 提供的 `http://127.0.0.1:7897` 显式代理完成公共只读探测。`tag_id=84` 最新 100 条天气市场全部 `version=v2` 且均为 12-17 新建；3 个真实样本的生产 `/book` 均 HTTP 200，实测 tick 0.01/0.001、min size 5、`version=v2`。官方文档直连确认 ExchangeV3 `0xe333…00Aa`、domain `"3"`、11 字段 struct、PositionManager/pUSD 地址，并确认 `clob-v2` 测试域名已退役、生产入口为 `https://clob.polymarket.com`。本地 verifyingContract / Exchange domain version / Order 类型与字段集均不兼容；生产地址取用点实际 8 处。3 样本 `positionIds=clobTokenIds`，但不得外推为全局保证。证据：`docs/NEX_001_STEP1_READ_ONLY_2026-12-18.md`。**Step 1 待复审；NEX-001 整体不关闭，Step 2 未授权、未执行。**另发现独立 bug 候选：Gamma `tag=weather` / `tag_slug=weather` 返回非天气盘，本地 `gamma_client.py` 使用 `tag`；已登记 `BUG_TRACKER.md` §49 / P1-GAMMA-002（候选），未改代码，待单独立项。
  - **2026-12-25 复跑（Human 选择 B：重跑只读比对刷新证据）**：在当前 HEAD `8facac0`（post-NEX-002/003、P1-GAMMA-002）经 `http://127.0.0.1:7897` 重跑公共只读 GET，共 15 次调用（curl exit 全 0）：**12 次有效 GET 均 HTTP 200**（`clob.polymarket.com/time`、Gamma `tag_id=84` 列表与 3 个单市场、3 个以正确 YES token 请求的生产 `/book`、4 份官方文档）+ **3 次操作者畸形 `token_id` 的 `/book` 请求 HTTP 404**（已记录、未隐藏；原始 404 侧车被后续正确调用覆盖，响应体取自终端输出）；修正 YES token 后重调均 HTTP 200，**BLOCKED 0 次**。Gamma `tag_id=84` 列表 100 条全部 `version=v2` 且均为 2026-12-25 新建；3 个新样本（A `8034230`、B `8034226`、C `8033444`，覆盖 `negRisk` true/false 与 tick 0.001/0.01）**单市场样本 17 个 provenance 字段**（与列表一致）；**`/book` 实测 11 字段且含 `version=v2`**、`min_order_size=5`；4 份官方文档直取确认 ExchangeV3 `0xe333…00Aa`、V2 Order Domain `"3"`、CTF domain `"2"`、11 字段 struct、L1 `ClobAuthDomain` 仍 `"1"`。当前 HEAD 兼容性结论不变：签名路径仍用旧 V1 地址、`PROTOCOL_VERSION="1"`、12 字段 `Order` 与 `(chain_id, verifying_contract)` 缓存键，与生产 v2 不兼容；NEX-002 的 V2/V3 常量仅用于 allowance 预检读取、不参与签名；`get_exchange_address` 生产签名调用 7 处 + 域预热 1 处（旧报告计入的 `executor.rs:777` 现为测试代码，本轮修正）；`gamma_client.py` 已由 P1-GAMMA-002 改为 `tag_id=84`（旧 tag 缺陷在代码层已修；P1-GAMMA-002 于本次复跑时为 FIXED，后已记 VERIFIED，见 §7.15.8）。`positionIds=clobTokenIds` 仅 3 样本与列表快照实测，不外推为全局不变量；`min_order_size=5` 不设为通用常量。**证据：`docs/NEX_001_STEP1_RERUN_2026-12-25.md`、`docs/samples/nex001/`；本报告取代 2026-12-18 报告的测量数据（旧报告原样保留）。复跑时点状态为 `FIXED_PENDING_REVIEW`；2026-12-25 经独立 review APPROVE WITH COMMENTS 与 Human 接受后，Step 1 记 🟢 VERIFIED（仅 Step 1，不标 CLOSED）；NEX-001 整体不关闭；Step 2 / NEX-001B 仍 `TODO（未授权）`、未执行、未触碰；`LIVE = NO-GO` 不变。**
  - **独立验证与接受（2026-12-25）**：Verified By：2026-12-25 重跑 + 独立 review APPROVE WITH COMMENTS + Human 接受（2026-12-25）。证据：`docs/NEX_001_STEP1_RERUN_2026-12-25.md`（2026-12-25 重跑报告）、`docs/samples/nex001/`（`manifest.json`、`samples_2026-12-25.json`、`book_<id>.json`、`docs_evidence_2026-12-25.json`）；旧报告 `docs/NEX_001_STEP1_READ_ONLY_2026-12-18.md` 原样保留、SHA-256 未变，作为 2026-12-18 历史证据。仅 Step 1 记 🟢 VERIFIED（不标 CLOSED）；NEX-001 整体未关闭；Step 2（NEX-001-S2）与 NEX-001B 仍 `TODO（未授权）`；`LIVE = NO-GO` 不变；批准随 `c02b2c5` 等 4 commits + 本状态 docs 提交（`85afa11`）已推送至 `origin/feature/trading-database`。
  - **Goal**：寻找 2026-12-01 后新建天气市场样本，经公共只读 GET `/book` 获取实际元数据，并与本地 exchange 地址、domain version、签名 Order 字段和 token id 形态逐字段比对，界定 NEX-001B 范围。
  - **Allowed**：公共只读 HTTP GET；本地只读代码检查；如需沉淀证据，仅 `scripts/` 与 `docs/`。本轮报告目标为 `docs/NEX_001_STEP1_READ_ONLY_2026-12-18.md`；2026-12-25 复跑报告为 `docs/NEX_001_STEP1_RERUN_2026-12-25.md`（证据目录 `docs/samples/nex001/`）。
  - **Forbidden**：严禁 NEX-001 Step 2、挂单、撤单、approve、签名发送及任何资金操作；严禁修改 `polymarket-rust/src/`、proto、RiskConfig、迁移和既有 N1 工作区代码；严禁把计划中的外部声明写成本轮亲测事实。
  - **Required Tests**：若新增探测脚本，样本拉取失败必须明确非零报错退出、不得静默成功；记录精确 URL / HTTP 状态 / UTC 时间。无新增脚本时保留只读命令与原始响应摘要。
  - **Acceptance**：报告包含样本来历、`/book` 元数据表、本地逐字段比对表、已实测与未验证结论的明确分界；网络阻塞不得判 PASS。Step 1 完成不关闭 NEX-001 整体任务。
- **NEX-001-S2 — 极端限价 Post-Only 挂撤单：TODO（未授权）**：Goal / Allowed / Forbidden / Required Tests / Acceptance 见计划 §NEX-001 Step 2；每次执行前必须由 Human 复述并确认目标市场、价格、数量和预期撤单行为。
  - **当前断点（2026-12-25 收工）**：未开始、0 代码/0 证据、未授权；下一步：待 Human 基于 NEX-001-S1 结论（本地签名与生产 v2 不兼容）确认仍按原计划执行 Step 2，或改为先走 NEX-001B 质询。
- **NEX-001B — V2/V3 签名适配：TODO（未授权，延后）**：属交易语义变更；须单独质询与立项，遵守 DEC-0015 及计划 D4 的合入边界。
  - **当前断点（2026-12-25 收工）**：未开始、0 代码改动、未授权；红线（DECISIONS.md:219 / PLAN §D4 执行红线）：12-29 前不得合入主干，仅可在 P0-1 后做设计质询（不产出可合入代码）；下一步：待 Human 排定 12-29 后立项/质询优先级。
- **NEX-002 — 启动前 allowance 双通道预检：✅ VERIFIED（2026-12-24；WorkBuddy 独立 review APPROVE WITH COMMENTS 无阻塞 + Human 接受并合入 `d5e4b12`；不标 CLOSED）**：Goal / Allowed / Forbidden / Required Tests / Acceptance 见计划 §NEX-002；严禁主交易引擎自动 approve 或代调缓存刷新。Production 必须配置 `NEX_PREFLIGHT_TOKEN_IDS` 逐 token 执行 `CONDITIONAL-V2` 缓存检查，缺失/未知即 Halt。
  - **当前断点**：改动 7 个文件（新增 `src/fast/preflight_allowance.rs`、`tests/p0_production_validation/preflight_allowance.rs`；修改 `src/bin/server.rs`、`src/clob/constants.rs`、`src/clob/endpoints.rs`、`src/fast/mod.rs`、`tests/p0_production_validation.rs`），约 +2086 行；focused lib 11 passed、integration 16 passed；worktree 提交 `d5e4b12`（父 `a0de405`），主分支 `--ff-only` 线性合入；worktree 文档提交后快进至主分支最新 tip；合入时点 NEX-002 提交未 push（后已随 `79b4f64` 推送）；NEX-003 未动。
  - **全量门禁**：证据目录 `C:\Users\32389\AppData\Local\Temp\opencode\nex002_gate_20261224_222043\`；`cargo check --offline --target x86_64-pc-windows-msvc` exit 0；全量 `cargo test` 首跑 exit 101（lib 568 = 566 passed / 1 failed / 1 ignored，`finalize_is_idempotent_and_conflict_preserves_existing` 报 `E23505 ... pg_authid_rolname_index`，已知 TST-002 迁移竞态，首跑止于 lib）；同集群复跑 exit 0 = **613 passed / 0 failed / 1 ignored**（lib 567 + init_wallet 0 + server 11 + p0_production_validation 34 + doctest 1）；TST-002 当时 OPEN/TODO（已由 2026-12-24 提交 `c4fd3ec` 修复，见 §7.15.6）。
  - **下一步 / 限制**：不标 CLOSED；Production `ConditionalCachePolicy::Unverified` 必然 Halt（预期 fail-closed，不代表生产可用；`LIVE = NO-GO` 不变）；WorkBuddy Nit（N-1..N-4）仅登记 follow-up；范围差异（第 4 spender NegRiskAdapter 未决、Deposit Wallet / `signature_type=3` 未支持、P1-AUTH-QUERY-001 仍 OPEN、响应体上限 / 上游回显 URL）另行立项或加固；push 已完成（origin == 85afa11）；上述范围差异 follow-up 另行立项。
- **NEX-003 — MATCHED / CONFIRMED / FAILED 双轨状态机：🟢 VERIFIED（Verified By：WorkBuddy 独立 review + Human 接受（2026-12-25）+ 独立门禁（Rust full 704 passed / 0 failed / 1 ignored；Python gate 163 passed；checksum 16/16 LF hashes）；已合入本地 `feature/trading-database`（`fc9c611..3e8bbfb` fast-forward，状态文档提交 `79b4f64`；7 commits `fc9c611..79b4f64` 已推送至 `79b4f64`）、未 CLOSED；历史别名 `FIXED_PENDING_REVIEW` ≡ `FIXED`）**：Goal / Allowed / Forbidden / Required Tests / Acceptance 见计划 §NEX-003（含定稿补充 D1-A～D9-A）；涉及账务、风控、WAL/PG 与 migration，按 oracle 设计门禁实施。Human 已批准 FAILED 仅撤 `trade.order_id` 活动本单（失败 Halt，禁止 `cancel_all`）及 `fast/state_sync.rs` 读取真实 status；真实撤单仅 mock，不在本环境执行。
  - **提交链与 review**：隔离 worktree `nex-p0-repair`（分支 `omos/nex-p0-repair`）提交链 `7cb1bf4`（parent `fc9c611`，15 files，+9458/−673，reviewed 冻结：新 `trade_lifecycle.rs`、`0008_fill_lifecycle.up/down.sql`、CHECKSUMS 0007/0008、`market_events` 复合键三态去重、独立 lifecycle WAL、`FillLedger` pending/confirmed/failed 双轨、`RiskEngine` order-level 预留守恒/三态/pending 恢复、`service` 三态分流 + FAILED 远端确认后单笔撤单（失败 Halt、禁 `cancel_all`）、`state_sync` 真实 status、`fill_projection` lifecycle 投影、`startup_gate` pending 重建/超龄 Halt、server 接线）→ `2a047f5`（D4-A/D6-B 告警/审计 + harness 纳入 0008）→ `bdd29a4`（D8-A `.gitattributes` `*.sql text eol=lf`）→ `d3a0e75`（docs 记录 review 接受、决策与 follow-up 证据）→ `c23383e`（D6-B FAILED 审计回放/幂等修复）。WorkBuddy 独立 review APPROVE WITH COMMENTS（0 Critical / 0 Major / 0 Minor / 4 Nit），Human 2026-12-25 接受并裁决 D1-A～D9-A（见 `DECISIONS.md` DEC-0015 补充、`docs/NEX_003_REVIEW_2026-12-25.md` §8）；follow-up 独立 diff review 结论 APPROVE WITH COMMENTS，其 major 审计回放 finding 已由 `c23383e` 修复，剩余 minor/nit（额外定向测试覆盖、审计行无 DB unique index、`.gitattributes` 仅 `*.sql`）作为非阻塞已知边界。
  - **验收证据**：reviewed 提交全量门禁：全新空 PG 集群首跑 **697 passed / 0 failed / 1 ignored**（日志 `C:\Users\32389\AppData\Local\Temp\opencode\nex003_final_gate_20261225_010129\`），`cargo check --offline` exit 0，未触发 TST-002；follow-up 后 focused Rust 测试 8+10 通过、`cargo check` exit 0；24 笔基准复跑 `SUMMARY no_duplicates=true pnl_not_double_counted=true all_snapshots_equal=true`（failures 用例均 true，`C:\Users\32389\AppData\Local\Temp\opencode\nex003_d7_20261225\`）；checksum 测试 16/16 通过（worktree 迁移 LF）。CLI 注记：`NEX003_PENDING_MAX_AGE_SECS` 默认 300 秒已接受（D3-A）；D4 限制：FAILED 结构化告警 + `system_events` 审计（`trade_failed_reversal`）已实现，但代码库内无策略层消费者，外部消费为 follow-up；D7 边界：harness reset 已纳入 0008，但 `recover_once` 仍为 legacy confirmed 路径（不覆盖 pending 崩溃恢复）；D8：checksum LF 已修复。pending 浮动未确认 PnL 计算与看板 D5-A 豁免/不实施。**`c23383e` 审计回放/幂等（D6-B follow-up）**：`system_events` 写入事务内 `pg_advisory_xact_lock`（key `fill_lifecycle:trade_failed_reversal:{account_id}:{trade_id}`）+ `INSERT ... WHERE NOT EXISTS`（按 `component='fill_lifecycle'` / `event_type='trade_failed_reversal'` / `payload->>'account_id'` / `payload->>'trade_id'` 去重）；Duplicate FAILED 重投补写（`source='duplicate_backfill'`，不发告警）与启动时从 lifecycle WAL Failed 终态回放补齐（`source='replay'`）；`source=live|duplicate_backfill|replay`；不可得 `freed_size`/`freed_notional` 等字段及回放专有字段写 JSON `null`（回放非空字段仅 `account_id`/`trade_id`/`status`/`source`）；启动回放或审计写库失败 fail-closed（Halt + 启动 Err）；无新 migration、无 DB unique index。**边界**：崩溃窗口靠 Duplicate 重投或下次启动回放补齐；若既无重投且 lifecycle WAL 丢失则无法重构。**独立门禁（非实施者编排器，2026-12-25）**：`cargo check --offline --target x86_64-pc-windows-msvc` exit 0；全量 `cargo test --offline --target x86_64-pc-windows-msvc` exit 0 = **704 passed / 0 failed / 1 ignored**（lib 655 + server 14 + p2p 34 + doctest 1）；`pytest -q --ignore=db/tests` exit 0 = **163 passed**；`pytest -q db/tests/test_migration_checksums.py` exit 0 = **1 passed**（16/16 LF 哈希）；全量 `pytest -q` 仍因本地 `testing.postgresql` / `initdb.exe` 路径 CRLF/换行在 `db/tests` setup 报错（环境问题，与代码无关；不声称通过）。
  - **合入与下一步（2026-12-25）**：Human 接受 review 并授权合入；主 checkout 未跟踪旧 `docs/NEX_003_REVIEW_2026-12-25.md` 已备份至 `C:\Users\32389\AppData\Local\Temp\opencode\main_stale_NEX_003_REVIEW_2026-12-25.md` 并移除，主分支 `feature/trading-database` 已 `git merge --ff-only omos/nex-p0-repair` 线性合入 `fc9c611..3e8bbfb`（6 commits），状态记 🟢 VERIFIED（Verified By：WorkBuddy 独立 review + Human 接受（2026-12-25）+ 独立门禁（Rust full 704 passed / 0 failed / 1 ignored；Python gate 163 passed；checksum 16/16 LF hashes）），不标 CLOSED；worktree `nex-p0-repair` 与 `omos/nex-p0-repair` 已快进至主分支最新 tip（含本状态文档提交）。该 7 commits（`fc9c611..79b4f64`）已推送至 `79b4f64`（`origin/feature/trading-database` 现为 `79b4f64`）；该批次（含本状态 docs 提交 `85afa11`）已推送至 `85afa11`，`origin/feature/trading-database == HEAD`；CLOSED 未设置。`LIVE = NO-GO` 不变。
- **NEX-004 — 订单终态防回退守卫：✅ VERIFIED（2026-12-24；WorkBuddy 独立 review APPROVE WITH COMMENTS 无阻塞 + Human 接受并合入 `3b1131a`；不标 CLOSED）**：Goal / Allowed / Forbidden / Required Tests / Acceptance 见计划 §NEX-004；按 oracle Gate 2 同时覆盖 OrderStore::upsert 原子防回退与 apply_fill 返回值语义。
  - **当前断点**：改动仅 `fast/order_state.rs`（310 insertions / 20 deletions）；focused `cargo test --lib fast::order_state` = **31 passed / 0 failed**；先由隔离 worktree 分支提交 `3b1131a`（父提交 `a86c737`；工作基线由 `9df6418` ff 至 `a86c737`，该区间仅文档与 `.gitignore`，代码 diff 与复审时一致），主分支 `--ff-only` 线性合入；worktree 已快进至主分支最新 tip；当时未 push；NEX-002/003 未动（以上为 NEX-004 合入时点；NEX-002 后于提交 `d5e4b12` 合入，见上；NEX-003 未动）。
  - **全量门禁**：证据目录 `C:\Users\32389\AppData\Local\Temp\opencode\nex004_gate_20261224_203027\` 与 `C:\Users\32389\AppData\Local\Temp\opencode\nex004_align_20261224_205514\`；`cargo check --offline --target x86_64-pc-windows-msvc` exit 0；`cargo test --offline --target x86_64-pc-windows-msvc` 首跑 exit 101（TST-002 竞态，lib 555 passed / 1 failed / 1 ignored），同集群复跑 exit 0 = **586 passed / 0 failed / 1 ignored**；对齐 `9df6418` 后 Python `pytest --ignore=db/tests` = **163 passed / 0 failed**（`pytest_count.log`；`05_pytest.log` 的 138 为 `1cb4269` 旧基线，不作 163 口径）。合入说明：`a86c737` 相对 `9df6418` 仅改文档与 `.gitignore`，无 Rust/Python 代码变更，故不重跑全量门禁，沿用上述复跑证据。
  - **下一步**：NEX-004 不标 CLOSED；TST-002 已由 2026-12-24 提交 `c4fd3ec` 修复（见 §7.15.6）；WorkBuddy review 非阻塞 comments（M-1 调用方告警后续接入、M-2 终态→终态覆盖后续 B4 加固、N-1/N-2/N-3 观察项）仅登记为 NEX-004 follow-up，不阻塞本次 VERIFIED/合入，如需施工另立任务授权；推送状态以 §7.15.6 为准（`fc9c611..79b4f64` 7 commits 已推送至 `79b4f64`；当前批次 `c02b2c5..85afa11` 已推送（origin == 85afa11））。

#### 7.15.8 P1-GAMMA-002 Gamma 天气标签修复（2026-12-25 Human 授权；🟢 VERIFIED，不标 CLOSED）

- **P1-GAMMA-002 — Gamma 天气标签改 `tag_id=84` 并校验响应类别：🟢 VERIFIED（Verified By：独立复审 APPROVE WITH COMMENTS（2026-12-25）+ 独立门禁（`test_market_discovery.py` 20 passed；Python gate 169 passed；checksum 1 passed）+ Human 接受（2026-12-25）；不标 CLOSED；批准推送（已推送至 85afa11））**
  - **Task ID**：`P1-GAMMA-002`（`BUG_TRACKER.md` §49；授权：Human 2026-12-25 在 NEX-003 之后批准为独立 P1 任务；决策记录见 `DECISIONS.md` DEC-0015 补充，不新增 DEC 编号）。
  - **Goal**：修复 `GammaClient` 以 `tag=weather` 请求 Gamma 返回非天气盘（足球盘）的缺陷：改用 Gamma 天气标签 `tag_id=84`（`WEATHER_TAG_ID`），并对 HTTP 200 响应做类别断言；错误类别响应默认 fail-closed（`GammaUnavailableError`），仅显式 `allow_mock_fallback` 时返回 `is_mock=True` 的 mock。
  - **Allowed Files**：`market_discovery/gamma_client.py`、`test_market_discovery.py`、`MASTER_TASKS.md`、`BUG_TRACKER.md`、`DECISIONS.md`。
  - **Forbidden**：不改 Rust / `strategy_engine` / `weather_data_ingestion` / 交易、风控、下单或白名单行为；不改 proto / RiskConfig / 迁移；不执行任何真实挂单、撤单、签名或资金操作；不 push；不触碰隔离 worktree `.slim/worktrees/nex-p0-repair`；不标 VERIFIED / CLOSED。
  - **Required Tests**：默认请求参数含 `tag_id=84` 且不含 `tag`/`tag_slug`；自定义 `tag_id` 透传；旧 `tag=` 构造参数不再被接受（`TypeError`）；正常路径返回真实 `MarketInfo`（`is_mock=False`，YES/NO token 正确）；错误类别（足球盘）HTTP 200 默认抛 `GammaUnavailableError`、`allow_mock_fallback=True` 仅返回 `is_mock=True` 的 mock；混合页过滤非天气项并记 warning（显式非天气 tags 优先于问题关键词）；空列表仍报错；分页 offset 不受影响；测试只用 mock `aiohttp.ClientSession`，不触网。
  - **Acceptance**：新增 pytest 用例与既有 `test_market_discovery.py` 全部通过；Python 全量门禁（`--ignore=db/tests`）通过且无回归；独立审查方复核后方可 VERIFIED。
  - **开始 / 证据（2026-12-25）**：主 checkout `feature/trading-database` @ `79b4f64`（干净）开工；**修复前基线行号更正**：`79b4f64` 的 `market_discovery/gamma_client.py` 实际为 `:45` `tag: str = "weather"`、`:52` `self.tag = tag`、`:112-114` `params` 中 `"tag": self.tag`（旧稿所写 `:133-139` 行号有误）；经授权代理只读复核 `GET https://gamma-api.polymarket.com/markets?tag_id=84&limit=20&active=true&closed=false` → HTTP 200、20 条，响应项与嵌套 `events` 均**无 `tags` 字段**（也无 `category`），问题含 hottest-year / hurricane / earthquake / volcano / meteor / measles / natural disaster；只读样本 `C:\Users\32389\AppData\Local\Temp\opencode\gamma_tag84_sample20.json`（未入库）。
  - **实现（提交 `c02b2c5`，`market_discovery/gamma_client.py`、`test_market_discovery.py`）**：新增 `WEATHER_TAG_ID = 84`（注释引 NEX-001 2026-12-18 实测）；构造参数/属性由 `tag` 改为 `tag_id: int = WEATHER_TAG_ID` / `self.tag_id`（旧 `tag` 不再被接受，fail-loud）；请求改发 `params["tag_id"]` 并移除 `"tag"`（limit/offset/active/closed/分页/超时/headers 不变）；新增 `_is_weather_market_raw()`：raw 显式带 `tags` 时仅 id==84 或 slug/label/name 含 weather/climate 才放行，无 `tags` 时按 question/slug 关键词兜底（复用 `WEATHER_EVENT_TYPES`，另含 hottest/coldest/heat/cold/storm/thunder/hurricane/typhoon/cyclone/tornado/flood/drought/wildfire/earthquake/volcano/volcanic/meteor/disaster 等；不单独用城市名，因 `extract_location` 对任意大写词有兜底且俱乐部名可能含已知城市）；混合页跳过非天气项并 warning，非空页零天气项抛 `GammaUnavailableError`；空列表仍由 `fetch_weather_markets` 报错；`force_mock` / `allow_mock_fallback` 语义保持（仅显式启用时返回 `is_mock=True` mock）。
  - **验证（2026-12-25，实施者自测，非独立验证）**：`python -B -m pytest -q test_market_discovery.py -p no:cacheprovider` = **20 passed / 0 failed**（exit 0；基线 14 + 新增 6）；`python -B -m pytest -q --ignore=db/tests -p no:cacheprovider` = **169 passed / 0 failed**（exit 0；基线 163 + 新增 6）；`python -B test_market_discovery.py` = **90 通过 / 0 失败**（exit 0）。**未运行全量 `pytest -q`**（`db/tests` 本地 `testing.postgresql` / `initdb.exe` 环境问题仍在，不声称通过）。
  - **残余风险 / 限制**：无 `tags` 时关键词判定为启发式。**误放行（false positive）**：非天气盘问题/slug 含 `heat`/`storm`/`thunder`/`hurricane`/`cyclone` 等词时会被放行，例如 "Miami Heat"（heat）、"Oklahoma City Thunder"（thunder）、"Carolina Hurricanes"（hurricane）、"Seattle Storm"（storm）、"Iowa State Cyclones"（cyclone）；**误过滤（false negative）**：未命中词表的真实天气/气候盘会被跳过，例如 "tropical depression"、"precipitation"、"sunny"；显式非天气 `tags` 存在时以 tags 为准，不受关键词影响。2026-12-25 只读 `tag_id=84` 样本 20 条中，**measles 条目（`Will there be at least 10000 measles cases in the U.S. in 2026?`）被关键词启发式有意过滤，19/20 通过**（与 `test_is_weather_market_raw` 反例一致）；实测响应无 `tags`/`category`，类别断言无法仅依赖 tags。**mock 降级触发条件**：构造参数 `allow_mock_fallback=True` 或环境变量 `ALLOW_MOCK_FALLBACK=1/true/yes`（忽略大小写）；环境变量存在时覆盖构造参数（设为 `1/true/yes` 为 True，其他值为 False），未设置时沿用构造参数；启用后在 API 异常 / 空列表 / 类别校验失败时返回 `is_mock=True` 的 mock，默认 fail-closed。未做真实网络端到端验证（测试全离线 mock）；独立复审已完成（APPROVE WITH COMMENTS，2026-12-25）。
  - **独立复审与接受（2026-12-25）**：Verified By：独立复审 APPROVE WITH COMMENTS（2026-12-25）+ 独立门禁（`test_market_discovery.py` 20 passed；Python gate 169 passed；checksum 1 passed）+ Human 接受（2026-12-25）。独立门禁口径：`test_market_discovery.py` 20 passed（基线 14 + 新增 6）；Python 全量 `pytest -q --ignore=db/tests` 169 passed；`pytest -q db/tests/test_migration_checksums.py` checksum 1 passed；全量 `pytest -q` 的 `db/tests` 仍为本地 `testing.postgresql`/`initdb.exe` 环境项，不声称通过。状态由 🟡 FIXED 升级为 🟢 VERIFIED（**不标 CLOSED**）；残余风险 / 限制保留（见上）。已随 `c02b2c5` 于 2026-12-25 推送；`origin/feature/trading-database == HEAD == 85afa11`。**状态**：🟢 VERIFIED（不标 CLOSED）；`LIVE = NO-GO` 不变。

#### 7.15.9 P1-PIPELINE-001 registry 模式「未匹配城市」占位快照分支 `NameError`（2026-12-27 Human 授权登记与修复）

> **性质**：新登记 P1 缺陷修复任务；本节先登记 Goal / Allowed / Forbidden / Required Tests / Acceptance，**2026-12-27 已实施完成**（状态 `VERIFIED`，2026-12-27 由**非实施者**判定；不标 CLOSED）。
> **总状态**：🔴 `LIVE = NO-GO` 不变。

- **P1-PIPELINE-001 — 🟢 VERIFIED（2026-12-27；Verified By：非实施者审核〔4c262f5 仅 1 行 + 无别名 + :1085 分支经 verifier S2 实测走通〕+ 伯森先生独立复核；pytest 173 passed 未独立复跑；不标 CLOSED；`LIVE = NO-GO` 不变）**
  - **Task ID**：`P1-PIPELINE-001`（`BUG_TRACKER.md` §50；授权：2026-12-27 伯森先生批准登记并修复）。
  - **Goal**：修复 `strategy_engine/pipeline.py` 中 registry 模式下「注册表无匹配城市 → 占位快照 0.5」分支**必然触发的 `NameError`**，使该兜底分支真正可用而不是崩溃；改动最小、**语义保持不变**。
  - **Allowed Files**：`strategy_engine/pipeline.py`；`test_market_discovery.py`（或新建专用测试文件 —— 由实施者自行选择）。
  - **Forbidden**：
    - 不得改动任何阈值 / Risk Model / 交易语义；
    - 不得改动 `pipeline.py` 中其他任何逻辑；
    - **不得新增双下划线别名 shim**（不得新增 `__normalize_location_safe` 别名或兼容层）；
    - 不得改动 `:1085` / `:1109` 两处调用点（其写法已正确）；
    - 不得有 Rust / proto / config 变更；
    - 不得改写（rebase / squash / amend / reset）任何已提交历史。
  - **Required Tests**：
    - `_load_registry_markets`（单源分支）：断言 `token_id == f"unmatched_{loc}"`、`yes_price == no_price == 0.5`，且**不抛异常**；
    - `_load_registry_markets_multi`（多源分支）：同上三项断言；
    - 端到端：`run(market_mode="registry")` 对**未匹配城市**不抛异常；
    - 新测试必须**自建临时 forecast JSON**，**不得依赖** `data/raw/noaa_NewYork_20260729T130543Z.json`（该文件缺失时既有 `test_pipeline_registry()` 会静默 SKIP）；
    - 保留「先红后绿」证据：新测试在修复前**必须失败**、修复后**必须通过**。
  - **Acceptance**：最小修复 = 把 `:50` 的定义名改为 `_normalize_location_safe`（**不加别名**、**不动两处调用点**）；新测试先红后绿；Python 门禁 `python -B -m pytest -p no:cacheprovider --ignore=db/tests` 保持 **169 passed / 0 failed** 且新增测试全绿（注意：`pytest.ini` 已含 `addopts = -q`，命令中再加 `-q` 会变成 `-qq` 并隐藏统计行）；无 Rust / proto / 风险阈值 / 交易语义改动；产出 `git diff` 供 Human review；状态机 `TODO → IN_PROGRESS → FIXED → VERIFIED → CLOSED`，其中 `VERIFIED` 由**非实施者**判定。
  - **实现（提交 `4c262f5`，`fix: P1-PIPELINE-001 rename module-level __normalize_location_safe to _normalize_location_safe`）**：改动**仅 1 行** —— `strategy_engine/pipeline.py:50` 的定义名 `__normalize_location_safe` → `_normalize_location_safe`；`:1085` / `:1109` 两处调用点**未动**；**无别名 shim**；无阈值 / Risk Model / 交易语义改动；`pipeline.py` 内**无其他逻辑改动**（`git show 4c262f5 -- strategy_engine/pipeline.py` = 1 insertion / 1 deletion）。同提交新增测试文件 `test_pipeline_registry_unmatched.py`（4 用例）。
  - **新测试（`test_pipeline_registry_unmatched.py`，4 用例）**：**自建临时 forecast JSON**、**不触网**、**不依赖** `data/raw/noaa_NewYork_20260729T130543Z.json`（该文件缺失时既有 `test_pipeline_registry()` 会静默 SKIP）；`_load_registry_markets`（单源分支）与 `_load_registry_markets_multi`（多源分支）两条未匹配分支均断言 `token_id == f"unmatched_{loc}"`、`yes_price == no_price == 0.5` 且**不抛异常**；另有 registry 模式端到端 `run` / `run_multi_source` 两例。
  - **验证（2026-12-27，实施者自测，非独立验证）**：**先红后绿** —— 修复前 `python -B -m pytest -p no:cacheprovider test_pipeline_registry_unmatched.py` → **退出码 1**、`4 failed`、`NameError: name '_normalize_location_safe' is not defined`（`strategy_engine/pipeline.py:1085` / `:1109`）；修复后同命令 → **退出码 0**、`4 passed`。修复后全量门禁 `python -B -m pytest -p no:cacheprovider --ignore=db/tests` → **173 passed / 0 failed**（原基线 169 + 新增 4），符合 Acceptance「保持 169 passed / 0 failed 且新增测试全绿」口径。注意：`pytest.ini` 已含 `addopts = -q`，命令中再额外加 `-q` 会变成 `-qq` 并隐藏统计行。
  - **影响 / 边界**：修复后仅使「占位 0.5」兜底**真正生效**（不再崩溃）；**并不使占位市场变为可交易**（占位 `token_id=unmatched_<loc>` 非真实市场）。
  - **状态 / 授权**：🟢 VERIFIED（2026-12-27；Verified By：非实施者审核〔4c262f5 仅 1 行 + 无别名 + :1085 分支经 verifier S2 实测走通〕+ 伯森先生独立复核；pytest 173 passed 未独立复跑；不标 CLOSED）；`LIVE = NO-GO` 不变。

#### 7.15.10 DOC-ALIGN-001 文档口径对齐（2026-12-27 Human 指示「先做文档对齐」；🔧 FIXED，待独立复审）

> **性质**：纯文档对齐任务，**零代码 / 零迁移 / 零 proto / 零配置改动**；不改动任何 Finding 的状态与级别，仅校正过期机制口径、过期 HEAD 指针与文档内部自相矛盾行。
> **总状态**：🔴 `LIVE = NO-GO` 不变。

- **DOC-ALIGN-001 — 🔧 FIXED（2026-12-27 实施者完成；待非实施者复审；不标 VERIFIED / CLOSED）**
  - **Task ID**：`DOC-ALIGN-001`（授权：2026-12-27 伯森先生指示「先做 1（文档对齐），其他等 WorkBuddy 复审再决定」）。
  - **Goal**：把文档记录与当前代码真实状态对齐，消除会误导后续实施的过期口径：
    1. `AGENTS.md`「成交幂等」条目的 `FillLedger::claim_trade` / `RiskEngine::on_fill` 口径已失效（`claim_trade` 于 `a692590` 移除；`on_fill` 生产调用点于 NEX-003 `7cb1bf4` 移除），改为当前三态 API 口径并保留历史口径失效说明；
    2. `BUG_TRACKER.md` P0-015 小节（09-16 VERIFIED）追加机制口径校正注记（不改状态）；
    3. `BUG_TRACKER.md` 顶部「当前 HEAD `f13ce2c`」与快照块「基线 HEAD `0d4e75f`」追加当前 HEAD `ad29436` 与区间改动说明；
    4. `BUG_TRACKER.md` Round 05 表 `P1-009` 行 `FIXED` 与顶部表 / §二-F `PARTIAL` 的口径差异追加注记（不改状态）；
    5. `MASTER_TASKS.md` §7.2 工作包表 `MT-P3-04` 行由 `⬜ TODO（待授权）` 更新为 `🔧 FIXED`（依据 §7.15.1 与 `BUG_TRACKER.md` §46）；§7.14 追加「已被取代」注记。
  - **Allowed Files**：`AGENTS.md`、`BUG_TRACKER.md`、`MASTER_TASKS.md`。
  - **Forbidden**：
    - 不得改动任何 `.rs` / `.py` / SQL 迁移 / proto / config / 阈值 / Risk Model / 交易语义 / 资金控制逻辑；
    - 不得改动任何 Finding 的状态或级别（含 P0-015、P1-009、P1-035、MT-P3-04 的 VERIFIED / PARTIAL / OPEN 判定）；
    - 不得改写（rebase / squash / amend / reset）任何已提交历史；不得 push；
    - 不得删除或提交两个未跟踪废件 `REVIEW_BUNDLE_2026-12-27.md`、`polymarket-rust/polymarket-rust/REVIEW_BUNDLE_2026-12-27.md`（未获授权，保持未跟踪）；
    - 不得 `git add` / commit（等 Human review）。
  - **Required Tests**：无代码改动，**不跑** Rust / Python 门禁；仅需 `git status --short`、`git diff --stat`、`git diff` 供 Human review，并核对 `git diff` 内**无** `.rs` / `.py` / `.sql` / proto / config 文件。
  - **Acceptance**：上述 5 项对齐完成且 `git diff` 仅含 3 个 `.md`；代码侧零改动；不产生任何状态晋升；状态机停在 `FIXED`（`VERIFIED` 由**非实施者**判定）。
  - **实施（2026-12-27）**：见本轮 `git diff`（未提交）。核对依据（只读）：`polymarket-rust/polymarket-rust/src` 内 `claim_trade` 零命中；`.on_fill(` 仅命中 `fast/risk_engine.rs` 的 `#[cfg(test)]` 模块（`:2310` 起）内单测调用；`FillLedger` 三态 API 见 `fast/fill_records.rs:662/673/715/753`；`RiskEngine::on_trade_matched` / `on_trade_confirmed` / `on_trade_failed` 见 `fast/risk_engine.rs:981/1073/1168`；空 `trade_id` 拒绝点见 `fast/fill_identity.rs:131`、`grpc/service.rs:1614/2184/5971`、`fast/fill_records.rs:521/544/754/1204`、`fast/fill_wal.rs:53/730`、`fast/market_events.rs:413`、`fast/state_sync.rs:602`、`fast/trade_lifecycle.rs:225`、`fast/risk_engine.rs:1173`；`git diff --stat 0d4e75f..ad29436` = 20 文件，唯一 `.rs` 为 `f13ce2c` 注释级改名。
  - **未纳入本任务（待 Human / WorkBuddy 复审后另议）** —— 📌 **2027-01-01 收口**（详见 §7.15.11 `DOC-ALIGN-002`）：WorkBuddy 独立复审已于 2026-12-27 完成（报告 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`，verdict 已回填 `BUG_TRACKER.md` §二-K §1）→ 末项「`MT-P3-RV-001..004` 独立复审指派」**已闭合**；其余各项处置：`MT-P3-05` 行加口径勘误（状态仍 `⬜ TODO（待授权）`）、`R5-002` 同号两义（§二-G VERIFIED 行 vs §四「未实施」行）已统一到实际实施口径、复审包头 `HEAD 1bcfe55` 漂移已加勘误（代码侧零改动，仅文档行号推移）、§49 P1-RISK-015「仍 OPEN」措辞已改为「总体仍 PARTIAL（未 CLOSED）」、门禁基线独立复跑（Rust 704 / Python 173 / checksum 16/16）与两个未跟踪 `REVIEW_BUNDLE` 废件处置见 §7.15.11。

#### 7.15.11 DOC-ALIGN-002 复审收口后文档口径对齐（2027-01-01；🔧 FIXED，待非实施者复审）

> **性质**：纯文档对齐任务，**零代码 / 零迁移 / 零 proto / 零配置 / 零阈值 / 零交易语义改动**；只校正**已被后续事实取代**的过期口径与自相矛盾行，**不产生任何新的状态晋升判断**（`VERIFIED` 的判定权仍属非实施者）。
> **触发**：`MT-P3-RV-001..004` Batch-1 独立复审已于 2026-12-27 完成（WorkBuddy，非实施者）并回填 `BUG_TRACKER.md` §二-K §1（提交 `d279114`，Human 已批准），§7.15.10 的「未纳入本任务」清单所列前置条件（WorkBuddy 复审）**已满足**。
> **总状态**：🔴 `LIVE = NO-GO` 不变。

- **DOC-ALIGN-002 — 🔧 FIXED（2027-01-01 实施者完成；待非实施者复审；不标 VERIFIED / CLOSED）**
  - **Task ID**：`DOC-ALIGN-002`（授权：2026-12-27 伯森先生「先做文档对齐，其他等 WorkBuddy 复审再决定」+ 2026-12-30 检查点「任务继续」；本轮 WorkBuddy 复审已完成，前置条件满足）。
  - **Goal**：把 §7.15.10「未纳入本任务」清单逐项收口，全部为**口径对齐**：
    1. `MT-P3-05` 行（§7.2）：**状态不变**（仍 `⬜ TODO（待授权）`），仅加口径勘误 —— Batch-1 复审已完成、四个子项仍 OPEN、`MT-P3-04` 未闭合 → 本包整体未关闭；
    2. `R5-002` 同号两义：`BUG_TRACKER.md` §二-G §1「`R5-002 + A8` VERIFIED」vs §四「⏸️ 未实施」行 → 统一到**实际实施口径**（指数饱和 `edge = 1 - exp(-|market_dev|/dev_scale_sigma)`、USDC 层 cap 后 `/cost` 转 shares；`strategy_engine/strategies/multi_source.py:443-446`、`:476-484`）；同步勘误 `MASTER_TASKS.md` §7 分类整改表行、§7 详述块 `Status` 行与「改法」行（历史设计稿标注）；
    3. `docs/REVIEW_PACKET_MT-P3-RV_BATCH1_2026-12-27.md` 头 `HEAD 1bcfe55` 漂移 → 加勘误：**复审基准仍为 `1bcfe55`**，`git diff --stat 1bcfe55..d279114` 仅含 3 个 `.md` + 3 份 `docs/*.md`，**代码侧零改动**；复审完成时 HEAD `ad29436`、回填后 `d279114`，行号推移一律以「ID + 章节号」为准；另补「独立复审 = 不存在」为生成时点状态的勘误；
    4. `BUG_TRACKER.md` §49 `P1-RISK-015` 条目内「仍 OPEN」措辞 → 改为「**总体保持 PARTIAL（未 CLOSED —— 两个子项均已 VERIFIED）**」（`DECISIONS.md` 为**只追加**的决策日志，本轮**不**改动历史条目）；
    5. `MT-P3-RV-001..004` 独立复审指派 → **本项已闭合**（报告 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`，归档提交 `2cdf7e7`，回填提交 `d279114`）；`MASTER_TASKS.md` §7.9.1 四行状态与 §7.9.1「断点 / 下一步 / 约束」三条注记同步为复审后口径；
    6. 门禁基线独立复跑（Rust 704 / Python 173 / checksum 16/16）→ **见下方「门禁独立复跑」**；
    7. 两个未跟踪 `REVIEW_BUNDLE_2026-12-27.md` 废件处置 → 见下方「废件处置」。
  - **Allowed Files**：`MASTER_TASKS.md`、`BUG_TRACKER.md`、`docs/REVIEW_PACKET_MT-P3-RV_BATCH1_2026-12-27.md`。
  - **Forbidden**：
    - 不得改动任何 `.rs` / `.py` / SQL 迁移 / proto / config / 阈值 / Risk Model / Strategy / 交易语义 / 资金控制逻辑；
    - 不得改动任何 Finding 的**级别**；不得**自行**把任何条目标为 `VERIFIED` / `CLOSED`（本轮只**传播**既有的非实施者判定，不作新判定）；
    - 不得改写（rebase / squash / amend / reset）任何已提交历史；**不得 push**（**已解除**：2027-01-01 Human 显式授权「允许 push」，`02eb9e3` 已推送至 `origin/feature/trading-database`；后续修正一律走**叠加提交**）；
    - 不得提交两个 `REVIEW_BUNDLE` 废件（按 §7.15.10 口径保持不入库）。
  - **Required Tests**：本任务零代码改动，**不跑** Rust / Python 门禁为**必需项**；但仍执行**独立门禁复跑**以确认基线未漂移（结果见下），并提交 `git status --short`、`git diff --stat`、`git diff --check` 供复核。
  - **Acceptance**：`git diff` 仅含 3 个 `.md`（`MASTER_TASKS.md`、`BUG_TRACKER.md`、`docs/REVIEW_PACKET_MT-P3-RV_BATCH1_2026-12-27.md`）；代码侧零改动；不产生任何新的状态晋升；工作区无未跟踪废件；状态机停在 `FIXED`（`VERIFIED` 由**非实施者**判定）。
  - **实施（2027-01-01）**：上述 7 项逐条落地；`git diff --stat` = 3 个 `.md`；`git diff --check` 干净；`git status --short` = 3 个 `M`（无 `??`）。
  - **门禁复跑记录（2027-01-01，由独立门禁执行会话在基线 `d279114` 上执行；本轮文档复审人未重跑 `cargo`/`pytest` —— 动态数字在 `docs/INDEPENDENT_REVIEW_DOC-ALIGN-002_2027-01-01.md` §3 标记为 `UNVERIFIED-BY-REVIEWER`）**：基线 HEAD `d279114`（改动前树）；工具链 Python 3.13.14 / rustc 1.97.1 / cargo 1.97.1 / protoc v25.1（`C:/Users/32389/tools/protoc/bin/protoc.exe`）；crate root `polymarket-rust/polymarket-rust`。
    - `cargo test --no-fail-fast --target x86_64-pc-windows-msvc`（`TRADING_DATABASE_URL=postgresql://postgres@127.0.0.1:5432/postgres`）→ exit 0 = **704 passed / 0 failed / 1 ignored**（lib 655 + `server` 14 + `p0_production_validation` 34 + doctest 1）；
    - 不设 `TRADING_DATABASE_URL` 跑 `cargo test --target x86_64-pc-windows-msvc`（**默认 fail-fast**）→ 按设计显式 panic（**73** 条出自 `src/fast/pg_test_support.rs:18`「`PG 环境缺失：TRADING_DATABASE_URL 未设置`（PG 测试必须显式失败，禁止静默 skip）」，**1** 条出自 `src/fast/startup_gate.rs:1795`「`PG 环境缺失：TRADING_DATABASE_URL 未设置`（T-21 禁止静默 skip）」）= lib 581 passed / 74 failed / 1 ignored（止于 lib）—— **环境缺口，非代码失败**；
    - `cargo check --target x86_64-pc-windows-msvc` → exit 0，0 error（14 warning 为预存风格告警）；
    - `python -m pytest --ignore=db/tests` → exit 0 = **173 passed / 0 failed**（`pytest.ini` 已含 `addopts = -q`，勿再加 `-q`）；
    - `python -m pytest db/tests/test_migration_checksums.py` → exit 0 = **1 passed**，`db/migrations/*.sql` **16/16 LF SHA-256 匹配**。
  - **废件处置（2027-01-01，裁决：归档出库，不删、不入库）**：两个未跟踪 `REVIEW_BUNDLE_2026-12-27.md`（根目录件内容 = `cargo test` 参数错误输出；`polymarket-rust/polymarket-rust/` 件 = **13/13 个代码段**全 `MISSING FILE`（末尾另有 1 段空 `## Gate / Test Log`）、标题 SHA `1bcfe55` 与正文 `Git HEAD: ad29436` 自相矛盾）均为**生成器废件**，非复审人收到的权威件（权威件 = `docs/REVIEW_PACKET_MT-P3-RV_BATCH1_2026-12-27.md` + `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`，均已入库）。处置 = **字节保留、移出仓库**至 `C:\Users\32389\AppData\Local\Temp\opencode\review-bundle-archive-2026-12-27\`（`REVIEW_BUNDLE_2026-12-27.md` + `polymarket-rust__REVIEW_BUNDLE_2026-12-27.md`），**未删除**、**未提交**；仓库工作区因此干净（归档授权来源 = 本任务 Goal 第 7 项；§7.15.10 的「保持未跟踪」约束对「入库」仍然成立 —— 二者均未入库）。
  - **未纳入本任务（后续另议）**：`MT-P3-RV-005..011` 与 P2 候选的后续批次复审；`SR-002` / `SR-003` / `FR-007` / `SRV-002` 四个 OPEN 子项（**不得**随 Batch-1 关闭）；`DECISIONS.md` 历史条目口径（只追加，不回改）；`MT-P3-04` / `MT-P3-05` 的**验收与关闭**（需独立验收 + Human 授权）。

#### 7.15.12 DOC-ALIGN-003 独立复审发现项修正（2027-01-01；🔧 FIXED，待非实施者复核）

> **性质**：纯文档修正，**零代码 / 零迁移 / 零 proto / 零配置 / 零阈值 / 零交易语义改动**；不产生任何新的状态晋升判断。
> **触发**：`DOC-ALIGN-002`（`02eb9e3`）的非实施者独立复审（Oracle / Gemini 4 Argon，非实施者，2027-01-01）结论 **APPROVE WITH COMMENTS** —— 0 Critical / 0 Major / **3 Minor** / **3 Nit**；报告归档 `docs/INDEPENDENT_REVIEW_DOC-ALIGN-002_2027-01-01.md`。
> **总状态**：🔴 `LIVE = NO-GO` 不变。

- **DOC-ALIGN-003 — 🔧 FIXED（2027-01-01 实施者完成；待非实施者复核；不标 VERIFIED / CLOSED）**
  - **Task ID**：`DOC-ALIGN-003`（触发：上条独立复审报告；修正一律走**叠加提交**）。
  - **Goal**：逐项落实独立复审的 3 Minor + 3 Nit：
    1. **Minor-1**：`R5-002 + A8` 的 `VERIFIED` 日期由 `2026-09-18` 更正为 **2026-10-14**（Round 05 独立终审；基线 `7c75285` / `a2dde81`，提交 `6722efd`；`2026-09-18` 实为 `R5-001` 审查日与 `R5-002` 未定审实施报告的头部日期，`2026-09-23`（`04665b7`）时 `R5-002` 仍记「未实施」）；历史口径描述改为「`R5-002` 实施前（`a2dde81` 前）」。
    2. **Minor-2**：表格单元格内未转义 ASCII `|` 破坏 GFM 列数（GFM §4.10）→ `|market_dev|` → `abs(market_dev)`（`BUG_TRACKER.md` §四 `R5-002` 行，5 列表头曾被解析为 7 列）、`|dev|` → `abs(dev)`（`MASTER_TASKS.md` §7 `R5-002` 行，3 列表头曾被解析为 5 列）；与 Python 端 `multi_source.py:476` 的 `abs(market_dev)` 一致。
    3. **Minor-3**：§7.15.11 门禁条目改写 —— 执行者身份显式标注 + 「本轮复审人未重跑 `cargo`/`pytest`」；无 DSN 情形改为**默认 fail-fast** 的 `cargo test --target x86_64-pc-windows-msvc`，panic 拆分 **73**（`src/fast/pg_test_support.rs:18`）+ **1**（`src/fast/startup_gate.rs:1795`）。
    4. **Nit-1**：集成测试 target 标签 `p2p 34` → **`p0_production_validation 34`**（`AGENTS.md` 门禁行、`BUG_TRACKER.md:42,62,2105,2123`）；**刻意不改** `DECISIONS.md:234`、`MASTER_TASKS.md:2184`、`docs/NEX_003_REVIEW_2026-12-25.md`、`docs/PLAN_NEX_P0_adaptation.md`、`docs/REVIEW_PACKET_MT-P3-RV_BATCH1_2026-12-27.md`（历史快照 / 决策日志只追加 / 复审证据不改）。
    5. **Nit-2**：相邻历史表加**快照勘误横幅**（`MASTER_TASKS.md` §7 分类整改表、§7.10.1 Batch-1 子项表、A1–A8 表；`BUG_TRACKER.md` §四 Round-05 汇总表）—— 只加横幅，不逐行重写 15 处单元格状态（保持 diff 可审）。
    6. **Nit-3**：`MT-P3-05` 行补「（仅限各行已修复子项）」；§7.15.11 废件描述补「13 个**代码段** + 末尾 1 段空 `## Gate / Test Log`」与归档授权来源更正（授权来源 = `DOC-ALIGN-002` Goal 第 7 项）。
    7. **F.5 push-state 注记**：§7.15.11 Forbidden 的「不得 push」补注「**已解除**：2027-01-01 Human 显式授权「允许 push」，`02eb9e3` 已推送至 `origin/feature/trading-database`」——**不改写** `02eb9e3`（已推送，禁 amend / rebase）。
  - **Allowed Files**：`MASTER_TASKS.md`、`BUG_TRACKER.md`、`AGENTS.md`、`docs/INDEPENDENT_REVIEW_DOC-ALIGN-002_2027-01-01.md`（新增）。
  - **Forbidden**：不得改动任何 `.rs` / `.py` / SQL 迁移 / proto / config / 阈值 / Risk Model / Strategy / 交易语义 / 资金控制逻辑；不得**自行**授予 `VERIFIED` / `CLOSED`；**不得** amend / rebase / squash / reset `02eb9e3` 或任何已推送提交（一切修正走**叠加提交**）；不得回改历史决策记录（`DECISIONS.md` 只追加）。
  - **Required Tests**：零代码改动 → **不跑** Rust / Python 门禁为必需项；需 `git diff --check`、`git status --short`、`git diff --stat` 复核，并核对**被改表格的列数与表头一致**。
  - **Acceptance**：3 Minor + 3 Nit 全部落地；diff 仅含 `.md`；被改表格列数恢复正确；不产生新的状态晋升；`LIVE = NO-GO` 不变；状态机停在 `FIXED`（`VERIFIED` 由**非实施者**判定）。
  - **实施（2027-01-01）**：见本轮 `git diff` / 提交说明；`git diff --check` 干净。
  - **未纳入本任务（后续另议）**：`DECISIONS.md` / `docs/` 历史快照中的 `p2p 34` 旧标签（只追加原则）；Round-05 兄弟行（`R5-001/003/004/007/008`、`A2/A4/A5/A6/A7/A8`）的**逐行**状态重写（现以横幅标注快照差异）；`BUG_TRACKER.md` 顶部「当前 HEAD」指针的滚动更新；`MT-P3-RV-005..011` 与 P2 候选的后续批次复审；`SR-002` / `SR-003` / `FR-007` / `SRV-002` 四个 OPEN 子项（**不得**随 Batch-1 关闭）；`MT-P3-04` / `MT-P3-05` 的验收与关闭。
