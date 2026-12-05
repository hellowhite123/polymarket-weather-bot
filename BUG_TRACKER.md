# BUG_TRACKER.md — 现有 BUG 清单

**数据源**：GPT 修复进度清单（2026-08-26，16 项）＋ 8/25 第一版 P0 清单（14 项）＋ `docs/CODE_REVIEW_STANDARD.md` ＋ `MASTER_TASKS.md` ＋ **Round 05 完整源码审查与整改方案（2026-10-13）** ＋ **Round 05 独立终审裁决与 Round 06 双 AI 交叉核验清单（2026-10-14）**
**状态口径**：按六态状态机，GPT 的「✅已修 / 基本完成」仅等于 `FIXED`（代码已改、未验证），须补三重证据（git diff + 测试 + 调用链）才 `VERIFIED`。

---

## 〇、当前总体裁决（2026-10-14 最新）

> 🔴 **LIVE = NO-GO** ｜ 终审基线 `7c75285` / `a2dde81`

| 阻塞类别 | 编号 | 状态 |
|---------|------|------|
| **P0 硬阻塞（新增）** | **P0-BUYNO-001** BUY_NO 概率/市价二次取反 + 限价错位 | 🔴 OPEN（R6-G1） |
| **P0 硬阻塞（新增）** | **P0-GAMMA-001** Gamma 字段 JSON 字符串解析失败 + 静默 Mock 回退 | 🔴 OPEN（R6-G2） |
| **P0 硬阻塞（新增）** | **P0-FORECAST-001** 非降水指标返回物理量而非 [0,1] 概率 | 🔴 OPEN（R6-G2） |
| P0 硬阻塞（延续） | **P0-RISK-001** 日亏熔断生产零调用 | 🔴 **PARTIAL — M1 进程内接线 IMPLEMENTED（2026-10-17）**；生产结算源（UMA）& 跨重启持久化仍 BLOCKED（见二-F） |
| P0 硬阻塞（延续） | **P0-RISK-002** 结算窗口未注册 + 未知即放行 | 🔴 OPEN（见二-F） |
| P0 硬阻塞（新登记） | **P0-RISK-003** 盘中平仓（SELL Fill）Realized PnL 缺失 | 🔴 OPEN（2026-10-17 新登记；先设计，**不混入 M1**） |
| P0 硬阻塞（新登记） | **P0-RISK-004** Settlement Poller Pre-settlement Bypasses PnL Risk Accounting（`mark_settled` 预结算 → 事件幂等短路 → 绕过 `report_pnl`） | 🟢 **FIXED（Phase 1 代码级旁路已消除，2026-10-19；最终状态待独立审查定级）**；**生产结算源仍未接通（HA-007 UMA BLOCKED）**（见二-F） |
| **P0/P1 候选（本轮新登记·未施工）** | **OBS-FILL-01 ~ OBS-FILL-06** Fill 事实源缺失 / 冷启动无法重建逐笔 Fill / 结算错误传播缺失 / D1 事务边界 / 启动 Ready 门禁 / 成交分页与费用与方向来源 | 🟠 **CANDIDATE — 设计方向已批准（Round 06），本轮仅审查登记、未施工、未验证；最终级别以影响分析与独立验证为准**（见二-H） |
| P1 开放 | P1-RISK-UNIT-001（＝B3）风险单位不一致 | 🟠 不能关闭（R6-G1，须 proto 变更授权） |
| P1 开放（新增） | **P1-RISK-015** 撤单后迟到成交 → 预留二次释放 + 终态倒退 | 🟠 OPEN（R6-G3） |
| P1 开放（新增） | **P1-CONSIST-016** 已成交 in-doubt 永久锁死 TradingGate + 指纹时间戳过严 + cursor 未编码 | 🟠 OPEN（R6-G3） |
| P1 开放 | P1-010（＝B4）响应路径非原子 R-M-W | 🟠 开放 |
| P1 延期 | P1-009（＝B2）跨重启 in-doubt 空转 | ⏸️ PARTIAL（DCR-001 方案 A 已批准延期） |
| 环境阻塞 | R5-009 Docker 健康检查 | ⛔ BLOCKED（无 Docker Runtime Evidence） |

**✅ Round 05 正式晋升 `VERIFIED`（9 项，🔒 禁止回退）**：R5-001+A7、R5-002+A8、R5-003、R5-004、R5-007/R5-008、A2(P1-007)、A4(P1-012)、A5(P1-013)、A6(P1-014)。详见「二-G」§1。

**测试门禁现状**：Rust `cargo check` 0 error；`cargo test` **419 passed / 0 failed / 1 ignored**（lib 396 + bin 4 + p0_production_validation 18 + doctest 1；ignored = B2 durable-restart DEFERRED；含 M1.1 提交 `87560c5` + Phase 1 提交）；`cargo clippy --all-targets` **0 error**（预存 warning，无本次新增）；Python `pytest` **126 passed / 0 failed**；doctest 因本机 `ERROR_PIPE_BUSY`(231) 环境性失败（本次全量运行 doctest 1 passed——单跑不触发管道耗尽）；`cargo fmt --check` = **PRE-EXISTING BASELINE FAILURE（本次 Phase 1 未新增 fmt hunk，净 −1：74→73）**（禁止声称 PASS）；`clippy -D warnings` 仍为基线失败；Docker 未实机验证。

**详见章节**：**「二-M」＝Round 08：六文件源码审查 Bugtracker（11-07，最新）**；「二-L」＝Round 07b：四文件静态审查 Findings 明细（10-30）；「二-K」＝Round 07：Phase 3 四文件代码审查汇总（10-30）；「二-J」＝Round 06 追加审查：MT-P3-02 登记与 MT-P3-03 验收要求（10-23）；「二-H」＝Round 06 追加审查：Fill 事实源 / D1 持久化 / 启动恢复（10-21）；「二-G」＝Round 05 独立终审裁决 + Round 06 双 AI 交叉核验清单（10-14）；「二-F」＝Round 05 完整源码审查与整改方案（10-13）。

---

## 一、总览

| 级别 | 数量 | GPT 状态分布 | 按标准的状态映射 |
|------|------|-------------|-----------------|
| P0 | 7+9 | 6 已修 + 1 基本完成 + 9 新发现 | **7 项 VERIFIED（09-09）+ 9 项实盘阻塞待修（09-13 GPT×Gemini 综合）**；**10-13 复查 2 项 P0 仍开放（P0-RISK-001/002）**；**10-14 Round 06 新增 3 项 P0（P0-BUYNO-001 / P0-GAMMA-001 / P0-FORECAST-001）** |
| P1 | 10+25 | 4 待修 + 5 待验证 + 1 遗留 + 25 新发现 | **10 项完成（09-10）+ 25 项待修（09-13 综合）**；**10-13 复查：P1-RISK-UNIT-001 / P1-010 仍开放，P1-009 部分闭环延期**；**10-14 Round 06 新增 2 项（P1-RISK-015 / P1-CONSIST-016）** |
| **合计** | **17+48** | | |

> **注（2026-10-21，Round 06 追加审查）**：新增 **6 项候选 Finding**（`OBS-FILL-01 ~ OBS-FILL-06`，见「二-H」）。级别尚未定级（P0 候选 4 项 / P1 候选 2 项），**未计入**上表历史数量；**未施工、未验证**，不得计入已修或已验证。


**验证进展**：
- `VERIFIED`：旧 P0-07/P0-11（TradingGate）+ P0-003（RiskEngine 超仓）+ P0-004（Order Dedup 并发）+ P0-007（full_reconcile 启动）+ P0-001（FastExecutor 初始化，09-08）+ P0-005（StateSync L2 认证）+ P0-006（StateSync JSON Decode）+ **P0-002（Docker Secret，09-09）**
- **P0 全部 7 项 VERIFIED（09-09）**
- **P1-001~010 全部完成**：P1-001~009（09-07）+ P1-010 claim 占位失败清理（09-10）

---

## 二、P0 清单（7 项）

| 新编号 | 问题 | GPT 状态 | 标准映射 | 对应旧清单 | 需补证据 |
|--------|------|---------|---------|-----------|---------|
| P0-001 | FastExecutor 初始化 | ✅ 已修 | **VERIFIED** | P0-01（对应） | 调用链逐层验证 + 4 个离线 mock 测试全绿 |
| P0-002 | Docker Secret | ✅ 已修 | **VERIFIED** | P0-02 | `load_wallet_password()` 优先读 secret 文件回退 env + 4 个测试全绿 |
| P0-003 | RiskEngine pre-check | ✅ 已修 | **VERIFIED** | P0-03（对应） | 超仓拒单测试已有 + 集成测试补 3 个 |
| P0-004 | Order Dedup | ✅ 已修 | **VERIFIED** | P0-05（对应） | 并发穿透已修复（原子 claim）+ 并发测试转绿 |
| P0-005 | StateSync API Key | ✅ 已修 | **VERIFIED** | 对应 08-24/25 的 L2 认证 401 修复 | create_l2_headers→HMAC 调用链 + 官方测试向量通过 |
| P0-006 | StateSync JSON Decode | ✅ 已修 | **VERIFIED** | 对应 08-25 PaginatedResponse 修复 | PaginatedResponse 双格式解析 + 6 个测试全绿 |
| P0-007 | StateSync reconciliation | ✅ 基本完成 | **VERIFIED** | P0-09 + 旧 P0-10 | full_reconcile 启动测试已补（reconcile_complete） |

**✅ P0-007 代码 + 测试已闭环**（08-26）：
1. `full_reconcile()` 已接入启动流程（`server.rs:138-141`）；
2. 对账结果驱动 TradingGate：`in_sync` 才切 `Ready`，否则保持 `Reconciling`；
3. 决策逻辑抽为 `TradingGate::reconcile_complete()`，补 4 个单测 + 5 个集成测试全过。

**✅ P0-001 代码 + 测试已闭环**（09-08）：
1. 调用链逐层核对：`server.rs:110/112/139` → `FastExecutor::new()` → `init_api_key()`(executor.rs:292) → `create_or_derive_api_key()`(client.rs:205) → `set_api_creds()`(client.rs:87) → `prewarm_domains()`(signing_cache.rs:131) → `warmup()`(http_fast.rs:127) → `hot.prewarm()`(hot_wallet.rs:135) → `set_fast_executor()`(service.rs:309)，全部落点真实；
2. FAIL-CLOSED：`new()`/`init_api_key()`/`health_check()` 任一失败 → `halt` + `return Err`，进程在 `serve()` 前退出；下单入口 `place_order` 首行 `ensure_ready()` 兜底；
3. 补 4 个离线 mock 测试（`tests/p0_production_validation/fast_executor_init.rs`，wiremock）：400→derive 回退 / 500 传播 / 成功四步预热顺序 / 失败不预热。全绿。

**✅ P0-005 代码 + 测试已闭环**（09-09）：
1. 调用链：`state_sync.rs:337 create_l2_headers` → `auth.rs:62 build_poly_hmac_signature` → `hmac_sig.rs:21` HMAC-SHA256（secret 用 `URL_SAFE` 带 padding 解码，输出同样带 padding）；
2. 官方测试向量对齐：`test_hmac_matches_official_vector`（secret=`AAA…A=`，签名=`4gJVbox-R6XlDK4nlaicig0_ANVL1qdcahiL8CXfXLM=`）通过，`cargo test hmac` 2/2 绿。

**✅ P0-006 代码 + 测试已闭环**（09-09）：
1. 调用链：`state_sync.rs:307/358` 先按 `PaginatedResponse` 包装对象解析，失败兜底顶层数组，保留 body 前 200 字符便于诊断；
2. 6 个双格式解析测试（`state_sync.rs` tests 内 `test_paginated_*`）全绿，`cargo test state_sync` 15/15。

**✅ P0-002 代码 + 测试已闭环**（09-09，Human 授权后修复）：
1. 根因：`docker-compose.yml:81` 设 `WALLET_PASSWORD_FILE=/run/secrets/wallet_password`，但原 `server.rs:42` 只读 `WALLET_PASSWORD`，Docker 部署密码恒空 → fail-closed 起不来；
2. 修复：`server.rs` 新增 `load_wallet_password()` —— 优先读 `WALLET_PASSWORD_FILE` 文件并 trim，未配置/读失败回退 `WALLET_PASSWORD`，两者空返回空串（上层 `!password.is_empty()` 保持 fail-closed）；
3. 测试：抽纯函数 `resolve_password(file_content, env_password)`，补 4 个测试（文件优先/回退 env/空白文件回退/双空 fail-closed）全绿；
4. `MASTER_TASKS.md` P0-02 已把 `server.rs` 加入 Allowed Files。

---

## 二-B、P0 实盘阻塞清单（09-13 GPT × Gemini 综合，待修 9 项）

> 来源：GPT `POLYMARKET_WEATHER_FINAL_CODE_AUDIT.md` + Gemini《代码审查修改建议汇总》。综合见 `docs/audit_synthesis_2026-09-13.md`。

| 编号 | 问题 | 来源 | 状态 | 修复阶段 |
|------|------|------|------|---------|
| P0-013 | Trade 归属 attribution（taker_order_id ≠ 用户订单） | GPT | 🔧 FIXED（09-13） | 阶段一 |
| P0-014 | MarketEventPoller → ExecutionService 未接线 | GPT | 🔧 FIXED（09-13，默认关，`MARKET_EVENTS_ENABLED=1` 启用） | 阶段一 |
| P0-015 | Fill 幂等 / 双路重复记账 | GPT | ✅ **VERIFIED（09-16）**：`on_market_trade` 是唯一调用 `RiskEngine::on_fill` 的路径；`claim_trade` 位于其之前，单写锁内 check+insert 原子，并发下仅首个返回 `true`；未发现绕过 `claim_trade` 的第二条路径；`FillLedger::record` 已用 trade_id 为 key（P1-029）。**正常非空 trade_id 不会二次入账**。残余边界风险见 **P1-035** | 阶段一 |
| P0-007B | full_reconcile 只有检测、没有恢复 | GPT | 🔧 FIXED（09-13：`full_reconcile_with_recovery` + `build_recovery_plan` + `apply_recovery` + `sync_position`） | 阶段三 |
| P0-008 | Risk check-and-reserve 非原子 | GPT | 🔧 FIXED（09-13：`check_and_reserve` 原子预留 + `release_reserve` 回退 + `on_fill` 冲抵预留） | 阶段二 |
| P0-009 | Risk 输入校验 NaN/Inf/负值 | GPT | 🔧 FIXED（09-13：notional/qty NaN/Inf/负值全拒 + `RiskConfig::validate` fail-fast） | 阶段二 |
| P0-010 | Nonce 并发分配 | GPT + Gemini | 🔧 FIXED（09-13：`next_local` AtomicU64 原子递增游标 + 并发测试） | 阶段二 |
| P0-011 | Nonce 确认语义 | GPT | 🔧 FIXED（09-13：`NonceState` 状态机 Allocated/Pending，分配游标与确认解耦） | 阶段二 |
| P0-012 | Mempool capacity TOCTOU | GPT | 🔧 FIXED（09-13：`try_submit` 原子 check+reserve + 并发测试） | 阶段二 |
| P0-016 | OrderStore 键错配：恢复/成交路径用 exchange_order_id 查 client_order_id 键的 store，静默失效 | 旺财验收发现（09-13） | 🔧 FIXED（09-13：新增 `get_by_exchange_order_id` + 修 `on_market_trade`/`apply_recovery` 2 处 + 3 测试） | 阶段三后 |
| P0-017 | market_events JSON 入口「错误变 0」：`parse_f64`/`parse_timestamp` 静默把非法数据转 0.0/0，绕过 P0-009 数值安全；`attribute_order` 可返回空 order_id | 伯森先生点名（09-15，P0-009 数值安全的入口层延伸） | 🔧 FIXED（09-15：`parse_f64`/`parse_timestamp` 改 `Result` + `is_finite` 守卫，`attribute_order` 空 order_id 拦截，`poll_trades` 任一解析失败 warn+continue 跳过整条 TradeEvent，+5 测试） | 阶段三后 |
| P0-018 | RiskEngine 超仓拒单集成测试缺失（审核 P0-003：只读 `pre_check` 已测，但原子 `check_and_reserve` 拒单后 reserve 不泄漏未锁定；place_order 拒单未验证「不调 FastExecutor/不产生有效订单」） | 外部审核（09-15） | 🔧 FIXED（09-15：`check_and_reserve` 超仓/全局超限 reserve 不泄漏 2 测试 + service 层 `test_place_order_over_limit_rejected_before_executor` 验证风控拦截先于 FastExecutor） | 阶段三后 |
| P0-019 | StateSync 启动 reconciliation 集成测试缺失（审核 P0-007：正常同步→Ready / critical diff→不 Ready / unresolved→fail-closed 三场景无端到端接线测试） | 外部审核（09-15） | 🔧 FIXED（09-15：新增 `tests/p0_production_validation/state_sync_startup.rs`，wiremock mock CLOB 三端点复现 server.rs 启动对账决策链，3 场景全绿） | 阶段三后 |

### ✅ P0-015 Fill Idempotency / Double Accounting — VERIFIED（09-16）

**验证结果**（伯森先生复核，三重证据：git diff + 测试 + 调用链）：

1. `ExecutionServiceImpl::on_market_trade()` 是全仓**唯一**调用 `RiskEngine::on_fill()` 的路径，不存在第二条入账入口。
2. `FillLedger::claim_trade()` 位于 `RiskEngine::on_fill()` **之前**（service.rs:358 vs 367）。
3. `claim_trade()` 使用 `RwLock<HashSet>` 的**写锁**，在同一临界区内完成 check + insert（`seen.insert()` 返回语义），无 TOCTOU。
4. 相同 `trade_id` 在并发情况下**只有第一个调用能获得 `true`**；后续重复事件在进入 `RiskEngine::on_fill()` 前直接 `return`。
5. 未发现绕过 `claim_trade()` 直接调用 `RiskEngine::on_fill()` 的第二条路径。
6. `FillLedger::record()` 使用 `trade_id` 作为正常成交记录的唯一 key，不再以 `order_id` 覆盖不同 partial fills（P1-029 双索引）。
7. `claim_trade` → `on_fill` 之间**无 `.await` 让渡点**（`on_fill` 为同步函数），不存在并发窗口。

→ **结论：正常非空 `trade_id` 成交事件不会发生二次 RiskEngine 入账。**

**残余边界风险**（已单列 **P1-035**）：
`claim_trade("")` 当前返回 `true`，空 `trade_id` 不具备幂等保护。该问题是否构成 P0，取决于上游 `TradeEvent` 是否能够产生空 `trade_id`：
- 若交易所 API 的有效成交事件保证存在非空 trade ID → 属防御性校验问题；
- 若 API 异常响应可能产生空 ID → 应在 `poll_trades()` 入口 fail-closed，禁止空 `trade_id` 进入 `on_market_trade()`。

**旺财查证结论（09-16）**：上游**代码层面允许**空 trade_id 产生——`TradeApiResponse.id`（market_events.rs:121）与 `RemoteTrade.id`（state_sync.rs:61）均带 `#[serde(default)]`，API 缺字段时得到 `""` 且**反序列化不失败**；且 poller 层去重对空 id 双重失效（market_events.rs:286 不去重、360 不记录）。详见 P1-035。

**阶段一（已完成 09-13）**：P0-013 → P0-014 → P0-015（Trade 一致性链）。
**阶段二（已完成 09-13）**：P0-008（check-and-reserve 原子）+ P0-009（输入校验）+ P0-010/011（Nonce 并发分配 + 状态机）+ P0-012（Mempool capacity TOCTOU）。
**阶段三（已完成 09-13）**：P0-007B（full_reconcile 自动恢复）。

> ✅ **P0 实盘阻塞 9 项全部 FIXED（09-13）**，待三重证据（git diff + 测试 + 调用链）VERIFIED。
> ➕ **P0-016（09-13 验收新增）**：OrderStore 以 client_order_id 为键，但 `apply_recovery`/`on_market_trade` 用 exchange_order_id 查 store，恢复/成交对 OrderStore 更新静默失效。已 FIXED（新增 `get_by_exchange_order_id` + 修 2 处调用 + 3 测试），全绿 303 passed。
> 🔗 **审核编号映射（09-15 对齐）**：外部审核文件 `Polymarket_P0_P1_Current_Audit.md` 的 `P0-003`（超仓拒绝测试）＝本表 **P0-018**；审核 `P0-007`（startup reconciliation 集成测试）＝本表 **P0-019**；审核 `P0-004/P0-008/P0-015/P0-016` 与本表同编号一一对应。P1 编号见「三-B」。

---

## 二-C、Round 04 独立共识确认的 P0（09-17）

> 来源：`audits/round_04/audit_opencode_round_04.md` + 独立共识审查（`audits/round_04/CONSENSUS_ROUND_04.md`）。
> 状态口径：**CONFIRMED / P0**；已授权进入 `MASTER_TASKS.md` 对应任务组（`Status: TODO`）。总体 **LIVE = NO-GO**。

| 编号 | 问题 | 共识 | 任务组 |
|------|------|------|--------|
| P0-RISK-001 | 日亏熔断从未触发（`post_check` 生产零调用） | CONFIRMED / P0 | G1 |
| P0-RISK-002 | 结算窗口（2h 禁开 Buy）未接线，且未知即放行 | CONFIRMED / P0 | G1 |
| P0-RISK-003 | Gas 费保护被硬编码 `0` 绕过 | CONFIRMED / P0 → 🔧 FIXED（09-17，G1-003；待独立判 VERIFIED） | G1 |
| P0-EXEC-004 | 实时成交链不生效（`/data/trades` 无 L2 认证 + token 列表恒空 + 错误吞没） | CONFIRMED / P0 → 🔧 FIXED（09-17，G2；待独立判 VERIFIED） | G2 |
| P0-EXEC-005 | Maker 成交未按 `trader_side`/`maker_orders` 归属本方方向 | CONFIRMED / P0 → 🔧 FIXED（09-17，G3；待独立判 VERIFIED） | G3 |

> 独立审查方另确认：P1-035 维持 `FIXED / Verification Pending`，不得由实施者自证 VERIFIED。
>
> **Round 04 P1 实施登记（G4，09-17）**：`P1-RISK-006`（取消不释放预留）🔧 FIXED（G4，待 VERIFIED）；`P1-RISK-007`（后台不重建 open 预留）🔧 FIXED（G4，待 VERIFIED）；`P1-RISK-008`（成交价优于限价的预留残余）⬜→ 已由 Round 05 B1 覆盖（09-17 时需设计授权；2026-10-04 设计 B1 冻结、`ee839be` 实施 FIXED，待 VERIFIED）；`P1-EXEC-009`（未知结果订单被对账输入集排除）⬜→ 已由 Round 05 B2 覆盖（设计 B2 冻结 + DCR-001 方案 A 2026-10-04 批准，2026-10-07 实施 FIXED，待 VERIFIED）。

---

## 二-D、Round 05 P0 — R5-001 Sell 分支修正（09-18）

| 编号 | 问题 | 状态 | 关键点 |
|------|------|------|--------|
| R5-001（Sell 分支） | `check_and_reserve` 在引入 `already_reserved` 后对 **Sell 也传 `true`**（Buy 才预留）→ `future_total` 漏算 Sell 本单 notional，集中度门禁/比率被低估，与 `pre_check` 口径不一致 | ✅ **CONFIRMED**（09-18 独立审查） | `risk_engine.rs`：`already_reserved = matches!(side, Side::Buy)`。测试重做（只因 concentration 失败）：`test_sell_concentration_rejected_without_position_limit_breach`（Position/Global PASS + 集中度 FAIL，断言错误含「集中度限制」）、`test_sell_concentration_failure_does_not_release_existing_reserve`；mutation（改回 `true`）两测试必 FAILED。Rust `338 + 4 + 18 + 1` 全绿。⚠️ **Global `fmt --check`/`clippy -D warnings` = PRE-EXISTING BASELINE FAILURE**（非本项引入）；**R5-001 授权文件 `risk_engine.rs` = clean**；**不得声称 `clippy -D warnings` PASS** |

---

## 二-E、Round 05 P1 独立二审登记（2026-10-04，commit `7c75285`）

> 编号沿用 `round 5.md`（P1-006~014）；与既有「三、P1 清单」的 P1-006~010（09-10 批次）**同号不同义**，此处按 Round05 文档口径记录。
> 实施者仅登记 **FIXED / WAITING_AUTHORIZATION / BLOCKED**；**不写 VERIFIED/CLOSED**。
>
> **进度注记（2026-10-07）**：A1–A8 🔧 FIXED（commit `7c75285`）；B1 🔧 FIXED（commit `ee839be`，8 测试 + mutation 7 FAILED）；**B2 🔧 FIXED（2026-10-07，15 测试 + mutation 2×3 FAILED，durable-restart DEFERRED per DCR-001 方案 A，尚未提交）**；B3（P1-RISK-UNIT-001，最高优先）、B4、B5 ⛔ WAITING_AUTHORIZATION（B3 须先确认 proto `RiskState` 配置字段变更）；C1 BLOCKED（无 Docker）。全部 FIXED 项均待独立方三重证据 → VERIFIED，实施者不自证。

| 编号(round5) | 问题 | 状态 | 关键点 |
|---|---|---|---|
| P1-006 | Cancel 未释放 reserve / OrderStore 未同步 | 🔧 FIXED | `settle_cancel` 先活动态→Cancelled 成功再释放；client/exchange 两路径；`limit_price≤0` fail-closed；5 测试+mutation |
| P1-007 | Reconcile 未重建 open-order reserve | 🔧 FIXED（集成测试待 Docker） | 启动+后台重建失败**强制 fail-closed 不进入 READY**；`bin/server.rs` |
| P1-008 | on_fill 用 filled notional 抵扣 limit×qty reserve | 🔧 FIXED | 订单级释放按 `limit_price×增量`；成交暴露按执行价；身份/限价未知**保守持有**待对账；8 测试+mutation 7 FAILED（`fast/risk_engine.rs`、`grpc/service.rs`） |
| P1-009 | Unknown Result=Received 被 reconcile 排除 | 🔧 FIXED | `in_doubt_orders()`（Received 且无 exchange id）+ `resolve_in_doubt_orders` 唯一匹配（clientOrderId→唯一 fingerprint，互惠唯一，≥2 即 ambiguous 绝不自动挑）→ `bind_remote_order` Received→Submitted（幂等）；unresolved 保守持有预留、无 TTL 释放路径；`gate_after_reconcile` unresolved→非 READY；15 测试+mutation 2×3 FAILED（`fast/order_state.rs`、`fast/state_sync.rs`、`grpc/service.rs`、`bin/server.rs`；durable-restart DEFERRED per DCR-001 方案 A） |
| P1-010 | Snapshot absolute overwrite + event dual-write | ⛔ WAITING_AUTHORIZATION | 设计 B4 |
| P1-011 | Pagination 未处理 next_cursor | 🔧 FIXED | 三路径游标循环（推进/去重/页数上限/中间页错误）；5 测试 |
| P1-012 | parse_json_f64 invalid/missing→0.0 | 🔧 FIXED | 改 `Result`；非法恢复成交→`unresolved`；3 测试 |
| P1-013 | HMAC decode fallback raw ASCII | 🔧 FIXED | 删 fallback；空/非法 secret fail-closed；2 测试 |
| P1-014 | Global capacity 用 orders.len() | 🔧 FIXED | active-only 计数；terminal 释放容量；3 测试+mutation |
| P1-RISK-UNIT-001 | Python RiskGate shares/USDC 混淆 + 双权威 | ⛔ WAITING_AUTHORIZATION | 设计 B3（最高优先）；已从 R5-002 **剥离**（E4） |

> 基线→新：见 commit `7c75285`。

---

## 二-F、Round 05 完整源码审查与整改方案（2026-10-13）

> **来源**：外部独立审查《Polymarket Weather Trading Bot — Round 05 完整源码审查与整改方案》
> **审查日期**：2026-10-13 ｜ **基线 commit**：`99a89f84caa4643779607a0fd13531a8e689c6d6`（＝当前 HEAD）
> **总体裁决**：🔴 **LIVE = NO-GO**
> **编号口径**：保留现有 Finding ID，不因重新审查而重复创建同一问题。本节的 P0-RISK-001/002、P1-RISK-UNIT-001、P1-010、P1-009/B2、B1/P1-008、B5/R5-005、R5-009 均为既有 Finding 的**再确认或状态更新**；R5-001~R5-009 为 Round 05 整改批次编号。

### 0. 审查结论摘要

| 编号 | 问题 | 严重度 | 本次裁决 | BUG_TRACKER 既有编号 |
|------|------|--------|---------|---------------------|
| P0-RISK-001 | 日亏熔断从未触发（`post_check` 生产零调用） | 🔴 P0 | **CONFIRMED（仍开放）→ M1 进程内接线 IMPLEMENTED（2026-10-17，PARTIAL；生产源 + 持久化 BLOCKED）** | 同左（二-C，G1） |
| P0-RISK-002 | 结算窗口保护未在生产注册（2h 禁开 Buy 未接线，未知即放行） | 🔴 P0 | **CONFIRMED（仍开放）** | 同左（二-C，G1） |
| P1-RISK-UNIT-001 | Python 风控混用 shares 与 USDC（双权威 1000 vs 500） | 🟠 P1 | **CONFIRMED 开放，不能关闭** | 同左（二-E，B3） |
| P1-010 | 下单响应状态覆盖风险（非原子 R-M-W） | 🟠 P1 | **PARTIAL（B4 复核：非原子属实，覆盖机制不可达，存在可达隐患）** | 同左（二-E，B4） |
| P1-009（B2） | 未知订单匹配（in-doubt） | 🟠 P1 | **PARTIAL — 未闭环部分属 DCR-001 方案 A 已批准延期** | 同左（二-E） |
| B1 / P1-008 | 预留释放口径 | 🟢 — | **已实施 FIXED，待独立 VERIFIED** | 同左（二-E，B1） |
| B5 / R5-005 | 密钥零化 | 🟢 P1 | **已实施 FIXED，待独立 VERIFIED** | R5-005（本报告 §五） |
| R5-009 | Docker 健康检查 | 🟢 P2 | **⛔ BLOCKED — ENVIRONMENT（设计通过，待 Docker Runtime Evidence）** | 同左（二-D 关联，二-E 注记） |

**裁决要点**：本次审查为 `LIVE NO-GO`。**两条 P0（日亏熔断 + 结算窗口）仍处于「代码可能存在但生产调用链未接线」状态**，是阻止上线的唯一硬阻塞；P1 层存在风险单位不一致（可能导致误拦截与过宽双向偏差）等开放项。

---

### 一、审查环境及证据限制

| 项 | 说明 |
|----|------|
| 审查对象 | 基线 `99a89f84caa4643779607a0fd13531a8e689c6d6`（分支 `p0-blockers-2026-09-13` / `release-2026-10`） |
| 证据类型 | 源码静态审查（调用链追踪）+ 既有测试清单 + 设计文档比对 |
| **限制 1** | **本机无 Docker**（`docker` 命令不存在）→ 所有涉及容器的验收**未实机执行**，R5-009 保持 `BLOCKED — ENVIRONMENT` |
| **限制 2** | **全库 `cargo fmt --check` / `cargo clippy -D warnings` = PRE-EXISTING BASELINE FAILURE**（非本次引入）；**禁止**声称 clippy PASS，**禁止**借整改之名扩大范围清理 baseline lint |
| **限制 3** | 未做真实外网端到端（CLOB / RPC / Gamma API 实调用）；sandbox 环境只有 mock 降级路径 |
| 证据分级 | 三重证据（git diff + 测试 + 生产调用链）齐备方判 `VERIFIED`；仅代码可读 → `FIXED`；缺 Docker/外网 → `BLOCKED` |

---

### 二、P0 整改方案

#### P0-RISK-001 — 日亏熔断从未触发（`post_check` 生产零调用）

**源码证据**
- `RiskEngine::post_check()` 定义存在，但全仓检索**无生产调用点**——`service.rs::place_order` 路径只调 `pre_check` / `check_and_reserve`，成交路径 `on_fill` 亦不触发日亏判定。
- 结果：`daily_loss` 累计值虽可能被写入，但**没有任何门禁读取它并拒绝新单**。

**修改方案**
1. 在 `place_order` 的**风控预检阶段**（`check_and_reserve` 之前或之内）调用日亏门禁；
2. 日亏超限 → **FAIL-CLOSED 直接拒单**（返回 `failed_precondition`），并写 `tracing::error!` 告警；
3. 熔断状态**不得被后续 reconcile 覆盖**（与 `Halted` 闩锁同级，参照 `TradingGate::reconcile_complete` 不覆盖 Halted 的既有语义）；
4. 补「日亏超限 → 拒单」正向测试 + mutation 验证（去掉调用后测试必 FAILED）。

**验收标准**
- `grep -rn "post_check" src/` 显示**至少一处生产调用点**（非 `#[cfg(test)]`）；
- 新增测试断言：日亏累计超限后 `place_order` 返回错误且 **`FastExecutor` 未被调用**（与 P0-018 同款验证方式）；
- 三重证据齐备后由**非实施者**判 `VERIFIED`。

**M1 实施注记（2026-10-17，Human 指令「架构裁决校准、范围重定与 M1 受限实施」）**
- M1 = 进程内受控闭环：`MarketEvent::Settlement → ExecutionService::apply_settlement → FillLedger::settle_by_token_with_pnl（权威 (count, pnl_delta)，settled_at=权威 settlement_ts）→ RiskEngine::report_pnl → RiskStateInternal 投影同步`；`consume_trade_events` 接入 Settlement 分支；`post_check` 加 `#[deprecated]`（fill/settlement 路径禁用，防与 `on_fill` 重复累加仓位）。
- settlement_ts 内存态硬边界：仅当日 UTC 累加今日 DailyLossLimit；跨日迟到 → `warn!` + 跳过；`ts==0`/未来异常 → FAIL-CLOSED 拒绝。
- 测试：当日熔断闭环（place_order 被拒 + 投影同步）/ 跨日迟到隔离 / 进程内幂等 `(0, 0.0)` / 非法边界拦截 / mutation（断 `report_pnl` → 熔断测试必 FAILED，已执行并还原）；全量 **409 passed / 0 failed / 1 ignored**；clippy **0 error**。
- **整体状态 = PARTIAL (M1 In-Memory Wired; Production Source & Persistence BLOCKED)**：生产结算源（UMA 轮询 POC-1/2/3，HA-007）与跨重启持久化（HA-006）未实现，**严禁 VERIFIED / CLOSED**。
- 新登记 **P0-RISK-003**（盘中平仓 Realized PnL 缺失，见 MASTER_TASKS / 设计稿 §18.4）。

---

#### P0-RISK-002 — 结算窗口保护缺少生产注册

**源码证据**
- 结算窗口守卫（距截止 < 2h 禁开 Buy）逻辑存在于 `RiskEngine`，但**未在 `RiskConfig` / `server.rs` 生产装配中注册或启用**；
- 关键缺陷：当**结算时间未知**（`None` / 解析失败）时当前实现**放行**（fail-open），而非保守拒绝。

**修改方案**
1. 在 `server.rs` 生产装配（`RiskEngine::new(RiskConfig::default())` 处）显式注册结算窗口守卫；
2. 语义改为 **FAIL-CLOSED**：结算时间未知 → **拒绝开 Buy**（而非放行），并在错误文案中区分「已知窗口内」与「结算时间未知」；
3. 补测试三场景：窗口内拒单 / 窗口外放行 / **结算时间未知拒单**；
4. mutation 验证：把未知态改回放行 → 第三场景测试必 FAILED。

**验收标准**
- 生产装配路径可见守卫注册（非仅单测构造）；
- 三场景测试全绿 + mutation 有鉴别力；
- 非实施者三重证据判定 `VERIFIED`。

---

#### P0-RISK-004 — Settlement Poller Pre-settlement Bypasses PnL Risk Accounting

**严重性**：P0 **候选**；最终等级由独立审查依实际生产调用链确定。**修复前无生产调用者**，属**未接入生产的潜在旁路**，不得表述为已发生的生产事故。

**根因（修复前调用链，2026-10-19 实读核实）**
1. `MarketEventPoller::mark_settled`（`src/fast/market_events.rs`）对首次结算 token **先**调用 `fill_ledger.settle_by_token(token_id, outcome)`，把该市场全部 `Filled` 成交改写为 `Settled` 并回填 PnL；
2. **之后**才构造并发送 `SettlementEvent { settled_at: now_secs(), .. }` → `MarketEvent::Settlement`；
3. `consume_trade_events` → `ExecutionService::apply_settlement` → `FillLedger::settle_by_token_with_pnl`；因 fill 已被步骤 1 置 `Settled`，返回 `(0, 0.0)` → `apply_settlement` 在 `settled == 0` 处**提前返回**；
4. `RiskEngine::report_pnl` 仅在 `Ok(true)` 分支执行，**永不到达** → 结算 PnL 不进入 `DailyLossLimit`。

**权威时间戳问题（修复前）**：事件 `settled_at` 与 `settle_by_token` 内部 `settled_at` 均取 `now_secs()`，即用本地当前时间代替权威 `settlement_ts`，与设计稿 §9 / §18.3 冲突。

**强制设计约束（冻结）**
- `MarketEventPoller` **只允许**生成 / 发送结算事件，**严禁**提前调用 `fill_ledger.settle_by_token(...)` 或任何直接变更结算状态的接口。

**修复（Phase 1，2026-10-19；提交见本轮记录）**
- `MarketEventPoller` **移除** `fill_ledger` 字段与 `with_fill_ledger`；`mark_settled(token_id, outcome, settled_at)` 改为**纯事件生产者**：只广播 `MarketEvent::Settlement`，携带**调用方传入的权威 `settled_at`**，内部**不再**使用 `now_secs()`；
- `server.rs` **不再**向 poller 挂载 `FillLedger`（移除 `.with_fill_ledger(...)`）；
- **删除**死代码旁路入口 `service::settle_token` / `service::settle_fill`（全仓无调用者、非 RPC；不改 Proto/gRPC）；
- `apply_settlement` 保持**唯一**结算消费 / 风险入账入口。

**测试证据（Phase 1）**
- `market_events.rs`：`test_mark_settled_emits_only_never_settles_ledger`（**防旁路回归 mutation**：若重引入预结算 → fill 变 `Settled` → 测试 FAIL）；`test_mark_settled_idempotent_single_event`；
- `service.rs`：`test_phase1_mark_settled_end_to_end_unique_entry`（`mark_settled → 广播 → consume_trade_events → apply_settlement → FillLedger + report_pnl + 熔断拒单`）；`test_phase1_duplicate_settlement_event_no_double_pnl`；`test_phase1_illegal_settlement_event_no_partial_state`；
- 全量：`cargo test` **419 passed / 0 failed / 1 ignored**（lib 396 + bin 4 + p0_production_validation 18 + doctest 1；ignored = B2 durable-restart DEFERRED）。

**生产调用链状态（分开报告）**
- ✅ **测试路径闭环**：已由上述端到端单测覆盖；
- ❌ **生产调用链未接通**：`mark_settled` 仍**无生产调用者**；生产 Settlement 事件源（HA-007 UMA 轮询）仍 BLOCKED。**不得**宣称生产结算源已接通。

**状态**：🟢 **FIXED — Phase 1 代码级旁路已消除（2026-10-19）；最终状态待独立审查定级，严禁自行 `VERIFIED` / `CLOSED`**。剩余风险：生产结算源未接通 + 跨重启持久化（M2 / P0-3 / P0-4）未实现。`P0-RISK-001` 仍 PARTIAL；整体 **LIVE NO-GO**。

---

### 三、P1 整改方案

| 编号 | 问题 | 修改方案要点 | 前置条件 |
|------|------|-------------|---------|
| **P1-RISK-UNIT-001**（＝B3） | Python `risk_gate` 混用 shares 与 USDC；`position_notionals` 生产**从未写入**（`converter.py` 不构造、`proto.PositionEntry` 无该字段）→ 全局暴露恒为 shares 口径；两端双权威 1000（Python）vs 500（Rust） | 方案 C：**Rust 权威**，经 proto `RiskState` 下发限额配置；Python 改为纯消费方，删除本地默认 | ⚠️ **proto `RiskState` 增配置字段属冻结契约变更，须 Human 明确授权** |
| **P1-010**（＝B4） | `service.rs:1023-1043` 响应路径「`get` → 本地改副本 → `upsert`」非原子（两次取锁） | 新增 `order_state.rs::mark_submitted_and_update_fill`（单写锁原子 + 终态守卫，语义同 `apply_fill_by_exchange_order_id`）；补跨路径并发测试 | 无（但**所述「成交事件被覆盖」机制不可达**，须按下述可达隐患重述） |
| **P1-009**（＝B2） | in-doubt 解析已实现且有测试，但 `OrderStore` 为内存实现 → 启动 `snapshot_in_doubt_orders()` **恒为空** → in-doubt 约束**仅在进程存活期内成立，跨重启恒为空转** | 无需代码修复（属 DCR-001 方案 A 已批准延期，Human 2026-10-04）；**建议补文档注记**避免被误读为已闭环 | 持久化属 R2-P2 范围 |
| **B1 / P1-008** | on_fill 用 filled notional 抵扣 limit×qty reserve | 已按 `limit_price×增量` 做订单级释放（commit `ee839be`，8 测试 + mutation 7 FAILED） | 待独立 VERIFIED |
| **B5 / R5-005** | 私钥/密码未零化 | `Zeroizing<String>` 承载 `EncryptedKey::decrypt` 返回值 + `pk_bytes`/`derived_key`/`plaintext`；`manager::unlock` 作用域清零（`Cargo.toml` + `zeroize="1"`） | 待独立 VERIFIED |

**P1-RISK-UNIT-001 量化后果**（价 0.10：Python 1000 shares ≈ 100 USDC < Rust 500 USDC → **误拦截**；价 0.90：1000 shares ≈ 900 USDC > 500 USDC → **过宽**）

---

### 四、R5-001 ~ R5-009 状态汇总（Round 05 整改批次）

| 编号 | 问题 | 级别 | 状态 | 落地证据 |
|------|------|------|------|---------|
| **R5-001** | 集中度检查 TOCTOU：分母漏计 pending 预留；**Sell 分支误传 `already_reserved=true`** | 🔴 P0 | ✅ **CONFIRMED 可关闭**（2026-09-18 独立审查） | `risk_engine.rs`：`already_reserved = matches!(side, Side::Buy)`；测试重做（Test A/B/C + mutation Test D：改回 `true` → A/B 必 FAILED）；Rust `338 + 4 + 18 + 1` 全绿。**冻结语义：Buy 创建 reserve 且计算不重复加；Sell 不创建 reserve 但计算必须加、失败不得释放既有 Buy reserve**。**禁止**再修改 R5-001 代码/测试（除非新 Finding） |
| R5-002 | `MultiSourceStrategyParams` 增 `kelly_fraction`/`base_capital`，`_calculate_quantity` 改 `kelly_fraction × base_capital × 价差优势系数` | 🟠 P1 | ⏸️ **未实施**（按伯森先生指示跳过） | 「价差优势」定义与 quantity/USDC 单位口径待确认；已从 P1-RISK-UNIT-001 剥离（E4） |
| **R5-003** | `clean_forecast` 原地修改输入（违反 docstring「不修改原始对象」契约） | 🟡 P1 | 🔧 FIXED | `cleaning.py` 入口 `copy.deepcopy`；新增 `test_cleaning.py`（`cleaned is not fc` + 原对象不变） |
| **R5-004** | `AdaptiveWeighter` 最小权重语义错误 | 🟡 P1 | 🔧 FIXED | `ensemble_fusion.py`：常规归一化 → `max(w,min_weight)` → 二次归一化（超量仅从高于下限源按比例扣回）；不可行退均匀；2 测试 |
| **R5-005** | 私钥/密码未零化 | 🟡 P1 | 🔧 **FIXED**（＝B5，待独立 VERIFIED） | `zeroize="1"` + `Zeroizing<String>`；wallet 13 测试全绿 |
| **R5-006** | clippy 门禁（2 个 `approx_constant` **error**） | 🟢 P2 | 🔧 FIXED | 0 error；警告 82 → 23。⚠️ **行为修正**：`daemon.rs:88` 原 `let _ = rpc.check_health_all();`（非绑定 future，启动健康检查**实际从未执行**）改为 `.await` —— 请独立方确认符合预期。⚠️ `clippy --fix` 曾误删 `service.rs` 中仅测试使用的 `RiskConfig` import，已移入 `mod tests` 修复 |
| **R5-007** | 权益曲线年化因子硬编码 | 🟢 P2 | 🔧 FIXED | `metrics.py` 新增 `_resolve_periods_per_year`：`interval = total_hours/len(curve)`；口径采伯森先生指定式（非 `/(n-1)`）；信息不足回退 `365×4`；测试断言 6h vs 1h 采样 Sharpe 之比 = √6 |
| **R5-008** | 持仓时间用 `token_id` 字典匹配（覆盖错配） | 🟢 P2 | 🔧 FIXED | `metrics.py::_calc_avg_hold_time` 改按 token 维护 OPEN 队列 **FIFO** 一一对应；测试（同 token 两次开平 → 平均 11h，旧实现得 2h） |
| **R5-009** | 假健康检查（`sys.exit(0)` 恒真） | 🟢 P2 | ⛔ **BLOCKED — ENVIRONMENT**（设计通过） | `docker-compose.yml`：`CMD-SHELL` 扫描 `/proc/*/cmdline` **精确匹配 argv 元素** `-m` + `market_discovery`（避免误匹配 healthcheck 自身与 sh 包装）+ `start_period: 20s`。**冻结语义：Container Up ≠ Business Healthy**；entrypoint 只负责「保持容器存活 + 记录 subprocess death」，healthcheck 负责业务健康判断，Docker 负责 healthy/unhealthy。**禁止**改回 `discovery death → entrypoint exit 1 → container restart`；**禁止**在 entrypoint 内自行实现「失败三次」计数。解除需在有 Docker 的主机执行 `docs/DEPLOY_HEALTHCHECK_RUNBOOK.md` §5 五步验收并附证据 |

---

### 五、R5-009 Docker 健康检查整改（详）

```
market_discovery 正常        → container Up → health healthy
market_discovery 异常退出    → entrypoint 不立即退出 → container 继续 Up
                            → healthcheck 检查真实 market_discovery
                            → 连续失败 3 次 → health unhealthy
```

**职责划分（保持，不得回退）**
- **entrypoint**：只负责「保持容器存活 + 记录 subprocess death」
- **healthcheck**：负责「业务健康判断」
- **Docker**：负责标定 `healthy / unhealthy`

**解除 BLOCKED 的验收步骤**：在有 Docker 的主机执行 `docs/DEPLOY_HEALTHCHECK_RUNBOOK.md` §5 的 5 步实机验收，留存 `docker inspect` 健康状态证据 + 日志。

---

### 六、统一测试门禁

| 门禁 | 命令 | 期望 | 本次已知状态 |
|------|------|------|-------------|
| Rust 编译 | `cargo check --target x86_64-pc-windows-msvc` | **0 error** | ✅ 0 error |
| Rust 测试 | `cargo test --target x86_64-pc-windows-msvc` | **全绿** | ✅ **419 passed / 0 failed / 1 ignored**（lib 396 + server 4 + p0_production_validation 18 + doctest 1） |
| Rust 文档测试 | `cargo test --doc` | 全绿 | ⚠️ FAILED — `ERROR_PIPE_BUSY`(code 231) spawn `rustc.exe` 失败，**本机环境级管道耗尽，非代码缺陷**（`lib.rs:10` 不在改动范围） |
| Rust Lint | `cargo fmt --check` / `cargo clippy -D warnings` | — | ⚠️ **PRE-EXISTING BASELINE FAILURE**（非本次引入）；**禁止声称 PASS**，**禁止借整改之名扩大范围清理** |
| Python 测试 | `python -m pytest` | **全绿** | ✅ **109 passed / 0 failed / 0 error**（基线 103，+6） |
| Docker | `docker compose config` + 容器内健康探针 | 实机验收 | ⛔ **未执行**（本机无 Docker） |

> 环境：Rust `PROTOC=C:/Users/32389/tools/protoc/bin/protoc.exe` + `--target x86_64-pc-windows-msvc`；Python venv `C:\Users\32389\.workbuddy\binaries\python\envs\default\Scripts\python.exe`

---

### 七、推荐整改顺序

1. **P0-RISK-001**（日亏熔断接线）→ **P0-RISK-002**（结算窗口 FAIL-CLOSED 注册）—— 唯一硬阻塞，先闭环；
2. **P1-RISK-UNIT-001 / B3**（风险单位统一）—— **须先取得 Human 对 proto 契约变更的授权**；
3. **P1-010 / B4**（响应路径原子化 + 跨路径并发测试）；
4. **R5-009**（Docker Runtime Evidence，需有 Docker 主机）；
5. **B2 / P1-009** 补文档注记（说明启动 in-doubt 约束依赖 R2-P2 持久化、当前空转）；
6. B1/P1-008、B5/R5-005 补独立三重证据 → VERIFIED。

---

### 八、审计关闭规则

- **六态状态机**：`OPEN → FIXED → VERIFIED → CLOSED`（另 `BLOCKED` / `WAITING_AUTHORIZATION`）。**`FIXED` ≠ 修好**。
- **三重证据**：`git diff` + 测试（含 mutation 鉴别力验证）+ **生产调用链**，三者齐备且由**非实施者**判定，方可 `VERIFIED`。
- **实施者不自证**：实施者（OpenCode / 旺财）只登记 `FIXED` / `WAITING_AUTHORIZATION` / `BLOCKED`，**不写 VERIFIED / CLOSED**。
- **FAIL-CLOSED 优先**：任何「未知 / 解析失败 / 缺字段」场景一律保守拒绝，不得 fail-open。
- **冻结契约**：R5-001 代码/测试、R5-009 代码不得以任何非新 Finding 的理由改动；proto 契约变更须 Human 授权。
- **禁止以整改为名扩大范围**：不得为全库 lint 改动 `RiskConfig` 阈值 / 集中度阈值 / Position Limit / Buy-Sell 语义 / 重构 `RiskEngine` / 策略 / Kelly / 资金控制逻辑。

---

### 九、最终裁决

> 🔴 **LIVE = NO-GO**
>
> 阻塞项：**P0-RISK-001**（日亏熔断生产零调用）+ **P0-RISK-002**（结算窗口未注册且未知即放行）。
> 开放 P1：**P1-RISK-UNIT-001**（风险单位不一致，双向偏差）、**P1-010/B4**（响应路径非原子）、**P1-009/B2**（跨重启 in-doubt 空转，已批准延期）。
> 环境阻塞：**R5-009**（无 Docker Runtime Evidence）。
>
> **在 P0 两项闭环并取得独立 VERIFIED 之前，不得上线实盘。**

---

## 三、P1 清单（10 项，全部完成 09-10）

| 新编号 | 问题 | 处置 | 落地 |
|--------|------|------|------|
| P1-001 | API Key Fail Gate | ✅ 已实现 | server.rs API Key 失败 → halt + return；TradingGate halt 优先（reconcile 不覆盖） |
| P1-002 | Network Health Check | ✅ 已实现 | ClobClient.health_check()（GET /time）+ server.rs 启动健康检查 FAIL-CLOSED |
| P1-003 | Retry Backoff | ✅ 已实现 | ClobClient.get_with_retry() 指数退避（0.5s→1s→2s，5xx/网络错误重试） |
| P1-004 | API Key 流程优化 | ✅ 已实现 | create_or_derive 仅 400「已存在」时回退派生，网络/认证错误直接返回 |
| P1-005 | Order Lifecycle | ✅ 已补 | OrderState 补 mark_cancelled/rejected/expired + 4 个生命周期测试 |
| P1-006 | Fill 同步 | ✅ 已实现 | ExecutionServiceImpl.on_market_trade()：异步成交 → RiskEngine.on_fill + FillLedger + OrderStore |
| P1-007 | State 恢复机制 | ✅ 已实现 | server.rs 后台周期对账（每 30s full_reconcile）+ 差异告警 |
| P1-008 | Settlement Observation | ✅ 已补 | market_events.mark_settled 回填盈亏测试（settle_by_token 链路） |
| P1-009 | Ensemble Calibration | ✅ 已补 | test_ensemble_fusion.py 5 个测试（Brier/权重/贝叶斯收敛/CI） |
| P1-010 | Order Dedup claim 占位失败清理（P0-004 遗留） | ✅ 已实现 | OrderStore.mark_rejected + claim_or_retry；place_order 6 失败路径清理占位；4 测试全绿 |

**测试结果（09-07）**：Rust 241 单元测试 + 9 集成测试全绿；Python 5 测试全过。

> 已知限制：P1-006 的 `on_market_trade` 已实现但 `MarketEventPoller` 尚未接入启动流程（需 L2 认证的 `/data/trades` 轮询驱动），异步成交的端到端触发留待 Shadow Trading 阶段验证。

---

## 三-B、P1 待修清单（09-15 外部审核，编号对齐）

> 来源：`Polymarket_P0_P1_Current_Audit.md`（伯森先生 09-15 提供）。
> **编号口径**：沿用审核文件的 P1 编号（`P1-026` 起；审核文件 5 个未编号项按顺序续编 `P1-029`~`P1-033`）。旧 `P1-001`~`P1-010`（上方「三」）是 09-10 那批已完成的 P1，编号区间不连续但互不冲突。

| 审核编号 | BUG_TRACKER 编号 | 问题 | 状态 | 关键点 |
|---------|----------------|------|------|--------|
| P1-026 | P1-026 | Multi-partial-fill 成交量覆盖 | 🟢 FIXED（09-14） | `apply_fill(delta)` 增量累计替代绝对覆盖 `update_fill`；`on_market_trade` 改 `st.apply_fill(trade.size)`；测试 30→70→100 |
| P1-027 | P1-027 | OrderStore 并发 fill lost update | 🟢 FIXED（09-16） | 新增 `apply_fill_by_exchange_order_id()` 单写锁内完成「定位+增量+写回」，`on_market_trade` 改走该方法；+2 测试（并发 10×10=100 无 lost update + 非法增量拒绝） |
| P1-028 | P1-028 | mark_rejected 与 fill 状态竞争 | 🟢 FIXED（09-16） | `mark_rejected` 改单写锁内原子状态转换 + 终态保护（Filled/Cancelled/Rejected/Expired 不覆盖）；+2 测试（Filled 不倒退 + 并发 fill/reject 无回归） |
| P1（未编号） | P1-029 | FillLedger 多笔 fill 被覆盖 | 🟢 FIXED（09-16） | 拆双索引：`fills`（fill 级历史，key=trade_id 空则 order_id）+ `orders`（订单级聚合 `OrderFill`，累计 size/加权平均价/fee/滑点）；`record` 不再覆盖式 insert，`list/stats/to_json` 改 fill 级，`get/settle/cancel` 保持订单级；+2 测试（多笔不覆盖 + 多笔结算独立盈亏） |
| P1（未编号） | P1-030 | StateSync partial-fill recovery 只恢复第一笔 | 🟢 FIXED（09-16） | 新增 `find_trades_for_order`（返回全部 trades），`build_recovery_plan` 每笔 partial fill 生成一个 `MarkOrderFilled`（`apply_fill` 增量 + `claim_trade` 按 trade_id 去重），不再 `.find()` 只取第一笔；+2 测试（find 全部 + 多笔生成多动作） |
| P1（未编号） | P1-031 | Recovery 后 reserve 未完整重建 | 🟢 FIXED（09-16） | `risk_engine.rs` 新增 `rebuild_reserve`（skip 上限校验，恢复以远端为权威）；`service.rs` 新增 `rebuild_open_order_reserves`（用 OrderStore 的 token_id + open order price × remaining_size 按 token 聚合回填 reserved，跳过 SELL）；`server.rs` 恢复后非致命接线；+4 测试（重建计入后续检查 + 忽略非法 + SELL 跳过） |
| P1（未编号） | P1-032 | Background StateSync 不自动降级 TradingGate | 🟢 FIXED（09-16） | 后台对账发现差异/恢复动作/对账失败时，先 `reconcile_complete` 降级 Ready→Reconciling（停新单，`ensure_ready` 拦截）；恢复后重新快照 + 复核对账，一致才回 Ready，仍不一致/复核失败保持 Reconciling（FAIL-CLOSED）；halt 闩锁不被覆盖；+2 测试（降级→恢复回 Ready 全闭环 + 持续差异保持 Reconciling） |
| P1（未编号） | P1-033 | Reserve Rollback Lifecycle | 🟢 FIXED（09-16） | ① `check_and_reserve` 集中度失败后回滚预留（仅 Buy）；② HTTP 200+`success=false` 释放预留 + mark_rejected；③ 网络超时/5xx 判为「未知结果」→ `is_unknown_outcome()` 保留预留 + 返回 Pending（保守，不低估暴露），确定失败（4xx/本地）才释放；+4 测试（集中度回滚 + is_unknown_outcome 分类×2）。指纹级精确确认留待后续 |
| P1（未编号） | P1-034 | `consume_trade_events` 把 `Lagged` 当致命错误 | 🟢 FIXED（09-16） | 旧实现 `while let Ok(...)` 遇 `broadcast::RecvError::Lagged(n)` 直接退出循环且无日志 → 成交链路静默永久停摆（现场仍在交易但成交不记账）。改为 `loop + match`：`Lagged` → `tracing::error!` 告警（含丢失条数，需 StateSync 兜底）+ continue；`Closed` → 告警后 return。保留「仅消费 Trade」+「幂等由下层单点」；+3 测试（Lagged 不致命 / Closed 才退出 / 非 Trade 不记账）。**已做回归验证：还原旧实现后 `test_consume_trade_events_lagged_not_fatal` 必 FAILED**，证明测试有鉴别力 |
| P1（未编号） | P1-035 | 空 `trade_id` 绕过 fill 幂等（P0-015 残余边界风险） | 🟡 FIXED / Verification Pending（09-17 Round04 独立审查：未升 VERIFIED） | 保持 `claim_trade()` 原语义不变；`poll_trades()` 循环入口对空/空白 `t.id` 告警并丢弃；StateSync `build_recovery_plan()` 对空/空白远端 trade ID 不生成 `MarkOrderFilled`；`apply_recovery()` 再加最终 fail-closed 防线，拒绝空/空白 `trade_id` 进入 `on_market_trade`。正常成交事件必须拥有非空唯一 trade_id。全量 Rust 测试 317 + 集成 18 + 文档 1 全绿；+3 针对性测试（`test_poll_trades_drops_empty_trade_id` / `test_build_recovery_plan_skips_empty_trade_id` / `test_apply_recovery_rejects_empty_trade_id`），**已做鉴别力验证：三处守卫置否后 3 测试必 FAILED**。**Round04 结论：代码+测试在，但不得由实施者自证 → 维持 FIXED，待独立方补三重证据后升 VERIFIED** |

**P1-035 定级待伯森先生裁决**：原文判断「是否构成 P0 取决于上游能否产生空 trade_id」。查证显示代码层面**允许**空 id 产生（serde(default) 且反序列化不失败），但 API 实际是否返回无 id trade 属外部事实。鉴于后果严重（仓位无限累加）而修复成本极低（几行 fail-closed），倾向按 P0 处理；若确认 API 保证非空 id，则降为 P1 防御性校验。

**推荐修复顺序（审核给）**：
1. **OrderStore/Fill**：P1-027 → P1-028 → P1-029
2. **StateSync**：P1-030 → P1-031 → P1-032
3. **Reserve Lifecycle**：P1-033

**当前进度**：**P0-015 VERIFIED（09-16，伯森先生复核确认）**；P0 其余项已清零（09-15）；P1-026 FIXED 待伯森先生确认关闭；P1-027~033 FIXED（09-16，P1 待修批次完成）；P1-034（`consume_trade_events` Lagged 缺陷）FIXED（09-16）；**P1-035（空 trade_id 绕过幂等）🔴 待修 + 待定级**。

---

## 四、与 8/25 旧清单对照（变化追踪）

| 类型 | 项 | 说明 |
|------|-----|------|
| ✅ 对应 | P0-001/002/003/004/005/006 | 与旧 P0-01/02/03/05 等一一对应 |
| 🔻 降级 | P0-06、P0-12、P0-13、P0-14 → P1-005/006/007 | post_check、pending orders、后台循环从 P0 降到 P1 |
| ➕ 新增 | P1-001/002/003/004/008/009 | 6 项旧清单未覆盖 |
| ✅ 已验证 | 旧 P0-07（TradingGate 状态机）、P0-11（TradingGate 进 READY） | 代码闭环 + 补 7 测试全过 → **VERIFIED** |
| ✅ 已确认 | 旧 P0-10（full_reconcile 接入） | 已接入启动流程（server.rs:138-141），见 P0-007 |
| ✅ 已确认 | 旧 P0-04（FastExecutor 真实执行路径） | 已实现于 FastExecutor 15 子模块（185 tests），place_order 全链路代码闭环；真实 CLOB 下单端到端留待实盘/Shadow Trading |

---

## 五、关键风险提示 🔴

1. ~~TradingGate 相关项疑似整体消失~~ → **✅ 已验证完成**：旧 P0-07（状态机）+ P0-11（进 READY）代码闭环，补 7 个测试全过（总计 229 tests），达 VERIFIED。GPT 新清单未列是因其已判定完成，非遗漏。
2. **P0 降级到 P1 理由已记录**：post_check 成交闭环、pending orders、后台对账循环从 P0 降到 P1，理由 = 逻辑已实现且有单测，但真实成交触发依赖 L2 `/data/trades` 轮询，sandbox 无外网无法端到端验证 → 推迟到 Shadow Trading 阶段。⚠️ 资金安全相关项降级仍待 Human 显式确认归档（记录见 `MASTER_TASKS.md`「P0 → P1 降级记录」）。
3. **「已修」≠「已验证」**：P0 全部 7 项（001~007）已 VERIFIED（09-09）；P1 9 项已完成（09-07）。

---

## 六、下一步

1. 向 GPT 确认两点：P0 降级 P1 的理由、P0-04（FastExecutor 真实执行路径）去向。（TradingGate 两项已确认 VERIFIED，无需再问。）
2. 编号体系已变（P0-01 → P0-001），`MASTER_TASKS.md` 需对齐重排（待确认后执行）。
3. 授权后启动 Round 4 验证：对 16 项逐项核 git diff + 测试 + 调用链，产出 `audits/round_04/` 报告。
4. **P1 项（P1-001~009）明日进行**；P0-004 遗留「claim 占位失败清理」记 P1 一并处理。

---

## 二-G、Round 05 独立终审裁决与 Round 06 双 AI（Gemini × GPT）交叉核验清单（2026-10-14）

> **审查基线**：commit `7c75285` / `a2dde81` + 全仓代码包交叉比对。
> **状态口径**：由非实施者（独立审查 AI）完成三重证据核验，正式更新 `VERIFIED` 状态，并锁定下一阶段（Round 06）同步修复清单。
> **编号说明**：本节内容原稿标为「二-F」，因文档已存在 2026-10-13 的「二-F」章节，为**统一编号不冲突**，本节落为 **二-G**（内容未作删改）。
> **统一编号规则**：沿用既有 `<级别>-<域>-<三位序号>` 约定（如 `P0-RISK-001` / `P0-EXEC-004`）。本轮新增域：**BUYNO**（策略 / 聚合器 / Kelly 仓位）、**GAMMA**（上游市场发现）、**FORECAST**（上游气象映射）。
> ⚠️ **重要**：`B1` / `B2` **不得单独作为 Finding ID**——它们在本文档中已表示 Round 05 设计批次 B1/B2（B1＝预留释放、B2＝in-doubt 对账）。本轮两项属 B1/B2 的**二审追加发现**，已规范化为 `P1-RISK-015` / `P1-CONSIST-016`，源标签仅作别名保留。

### 1. Round 05 正式晋升 `VERIFIED` 清单（已闭环，🔒 禁止回退）

| 编号 | 模块 | 独立审查裁决 | 核验结论摘要 |
|------|------|-------------|-------------|
| **R5-001 + A7** | `fast/risk_engine.rs` | ✅ **VERIFIED** | 集中度检查分子（`market_committed`）与分母（`committed_total`）均统一为 `filled + reserved`，`Sell` 分支 `already_reserved` 判定与回滚保护严密，测试覆盖完整。 |
| **R5-002 + A8** | `multi_source.py` / `config.py` | ✅ **VERIFIED** | 指数饱和 `edge = 1 - exp(-|dev|/σ)`（采用滚动残差 σ）、USDC 层 `cap` 后除以 `cost` 转 shares、`AGG_*` 单一资本权威注入及 T1–T12 + A8 突变验证全部通过。 |
| **R5-003** | `weather_data_ingestion/cleaning.py` | ✅ **VERIFIED** | `copy.deepcopy` 兑现不可变输入契约，单测通过。 |
| **R5-004** | `strategy_engine/ensemble_fusion.py` | ✅ **VERIFIED** | 归一化后抬升最小权重并按比例扣回超量，边界退化处理正确。 |
| **R5-007 / R5-008** | `strategy_engine/backtest/metrics.py` | ✅ **VERIFIED** | 真实时间戳反推年化因子 `(last-first)/(n-1)` 及同 token FIFO 持仓时间配对均已落地并验证。 |
| **A2（P1-007）** | `bin/server.rs` / `grpc/service.rs` | ✅ **VERIFIED** | `gate_after_reconcile` 在预留重建失败或 `unresolved > 0` 时强制保持非 `Ready`（Fail-Closed）。 |
| **A4（P1-012）** | `fast/state_sync.rs` | ✅ **VERIFIED** | `parse_json_f64` 拒绝 `NaN/Inf/非法值`，异常恢复成交进入 `unresolved_orders`。 |
| **A5（P1-013）** | `clob/signing/hmac_sig.rs` | ✅ **VERIFIED** | 已移除 raw ASCII fallback，空或非法 Base64 secret 严格 Fail-Closed。 |
| **A6（P1-014）** | `fast/mempool.rs` | ✅ **VERIFIED** | 全局容量仅统计 active 订单，终态订单正确释放容量。 |

> 🔒 **以上 9 项禁止回退**（no-reopen）。任何后续改动若触碰这些文件/行为，须重新走三重证据核验。
> 📌 **本节同步覆盖「二-F」相关条目状态**：R5-001/002/003/004/007/008 由「已有实现、待测试验收」升为 **VERIFIED**；A2/A4/A5/A6 由「FIXED 待验证」升为 **VERIFIED**。

---

### 2. Round 06 待修清单（双 AI 交叉核验：核心层 + 上游同步解决）

| 统一编号 | 级别 | 问题域 | 问题描述与根因定位 | 状态 | 归属任务组 |
|---------|------|--------|-------------------|------|-----------|
| **P0-BUYNO-001** | **P0** | 策略 / 聚合器 / Kelly 仓位 | **BUY_NO 概率、市价二次取反与限价错位（双 AI 共识）**：<br>① `multi_source.py`（及偏差策略）在 `BUY_NO` 时传入 `target_price = P(YES)`，但 `market_price` 传入了 `no_price (1 - P_mkt(YES))`；<br>② `position_sizer.py:_kelly` 在 `BUY_NO` 分支对 `price` 再算一次 `1 - price`（二次取反还原成 YES 价），且未将获胜概率转为 `p_win = 1 - p`，导致真实看空信号算出 `f* < 0`、`quantity = 0`；<br>③ 下游 `AggregatedOrder` 将 `P(YES)` 直接作为 `BUY_NO` 的下单限价发往 Rust，导致挂单价与 USDC 敞口计算失真。 | ⬜ TODO | **R6-G1** |
| **P1-RISK-UNIT-001（B3）** | **P1** | Python 风控闸门 | **RiskGate 份额（Shares）与名义价值（USDC）单位混淆**：<br>`risk_gate.py` 的 `_check_position_limit` 与 `_check_global_exposure` 直接将 `order.quantity`（shares）与 `max_position_per_market`（USDC）相加比对；且 `RiskState.position_notionals` 缺少按方向成本计算的统一辅助方法。 | ⬜ TODO | **R6-G1** |
| **P0-GAMMA-001** | **P0** | 上游市场发现（`market_discovery`） | **Gamma API 字段 JSON 字符串解析失败与静默 Mock 回退**：<br>`market_discovery/models.py` 假设 `outcomes` 与 `clobTokenIds` 为原生列表，但官方 API 常返回序列化 JSON 字符串（如 `'["Yes", "No"]'`），且 V2 市场可能使用 `positionIds`；`gamma_client.py` 在解析失败或网络异常时**静默回退到 Mock 假市场**，实盘存在**误交易假 token 风险**。 | ⬜ TODO | **R6-G2** |
| **P0-FORECAST-001** | **P0** | 上游气象映射（`forecast_utils.py`） | **非降水指标返回物理量而非 [0, 1] 概率**：<br>`forecast_utils.py` 对温度返回摄氏度均值、对风速返回 m/s，后续策略却将其当作 `0~1` 概率与 `market.implied_probability` 相减计算偏差。必须根据市场阈值规则转换为概率，或对未配置阈值的非概率指标**显式跳过（Fail-Closed）**。 | ⬜ TODO | **R6-G2** |
| **P1-RISK-015**<br><sub>（源标签 `P1-B1-LATEFILL`）</sub> | **P1** | Rust 成交与撤单预留（`service.rs` / `order_state.rs`） | **撤单后迟到成交导致预留二次释放与终态倒退（B1 二审发现）**：<br>订单经 `settle_cancel` 转为 `Cancelled` 并释放全部 `remaining_size * limit_price` 预留后，若收到在途迟到 `TradeEvent`，`on_market_trade` **未检查订单是否已处于终态或剩余可释放额度**，再次按 `trade.size * limit_price` 释放预留（**偷扣同 token 其他挂单预留**），且将 `Cancelled` **倒退回** `PartialFilled/Filled`。 | ⬜ TODO | **R6-G3** |
| **P1-CONSIST-016**<br><sub>（源标签 `P1-B2-INDOUBT`）</sub> | **P1** | Rust 状态同步（`state_sync.rs` / `server.rs`） | **已立即成交的 In-Doubt 订单永久锁死 TradingGate & 指纹时间戳过严（B2/A3 二审发现）**：<br>① 下单超时处于 `Received`（无 exchange_id）的订单若**已在交易所立即全部成交**，不会出现在 `/data/orders`（open orders）中，`resolve_in_doubt_orders` 仅查 open orders 导致该单**永远 `unresolved`**，`TradingGate` **永久卡死在 `Reconciling`**；<br>② `fingerprint_match` 要求 `created_at` **秒级严格相等**，跨秒延迟即匹配失败；<br>③ `A3` 分页 `next_cursor` 直接拼接**未做 URL 编码**。 | ⬜ TODO | **R6-G3** |

**Round 06 任务组归口**

| 任务组 | 范围 | 含 |
|--------|------|-----|
| **R6-G1** | Python 策略 / 风控核心层 | P0-BUYNO-001（P0）、P1-RISK-UNIT-001（P1） |
| **R6-G2** | 上游数据链路 | P0-GAMMA-001（P0）、P0-FORECAST-001（P0） |
| **R6-G3** | Rust 执行层后置缺陷 | P1-RISK-015、P1-CONSIST-016 |

> **Round 06 新增 3 项 P0**（P0-BUYNO-001 / P0-GAMMA-001 / P0-FORECAST-001）→ 总体状态维持 🔴 **LIVE = NO-GO**。
> ⚠️ `P1-RISK-UNIT-001` 为**再登记**（非新建），沿用既有编号，详见「二-E」B3 与「二-F」§三。

---

### 3. 过时审查项防返工声明（Already Verified — 🔒 DO NOT RE-OPEN）

以下由外部早期快照审查提及的问题，在当前分支**均已修复并验证闭环**，实施者（OpenCode）**严禁重复修改**：

1. **Docker 钱包密码文件读取**：已由 `P0-002`（`server.rs:load_wallet_password`）闭环，已优先读取 `WALLET_PASSWORD_FILE`。
2. **下单前 OrderStore 原子占位去重**：已由 `P0-004` / `P1-010`（`OrderStore::claim_or_retry` 单写锁原子占位）闭环。
3. **Rust 下单预留与实时成交记账接线**：已由 `P0-008`（`check_and_reserve`）与 `P0-013/014/015`（`on_market_trade -> on_fill` + `claim_trade` 幂等）闭环。
4. **Python pytest 挂起与 fixture 缺失**：已由 `ENV-001` 与 `TST-001`（`conftest.py` + session loop）闭环，当前基线 **126 passed**。

---

## 二-H、Round 06 追加审查：Fill 事实源 / D1 持久化 / 启动恢复（2026-10-21）

> **来源**：Round 06 审查指令（Fill 事实持久化、Settlement D1 事务、成交摄取完整性、启动恢复与 Ready/Halt 门禁）
> **审查基线**：`fe53960d232ac9b1738d68a75f48ccf31cc8708c`（分支 `feature/trading-database`）
> **性质**：**设计方向已批准、待实施与验证**。本节**仅登记**审查结论与候选 Finding；**本轮不施工**。
> ⚠️ **设计批准 ≠ 代码已修复 ≠ Finding 已关闭。** `FIXED` 不等于 `VERIFIED`。
> **证据文档**：`docs/PHASE3_FILL_FACT_SOURCE_REVIEW_2026-10-20.md`（只读源码级评审报告）
> **总体状态**：🔴 **LIVE = NO-GO**（维持）

### 1. 审查范围与限制

- **已读源码**：`fast/market_events.rs`、`fast/state_sync.rs`、`grpc/service.rs`、`fast/fill_records.rs`、`fast/order_state.rs`、`bin/server.rs`、`fast/risk_engine.rs`、`fast/trading_gate.rs`、`Cargo.toml`、`db/migrations/0001_init.up.sql`、`db/tests/test_trading_schema.py`。
- **本轮未执行**：`cargo test` / `cargo clippy` / `cargo fmt --check` / `python -m pytest`；**未执行**任何数据库迁移；**未启用**生产 D1 写入；**未修改**任何生产代码。
- **证据分级**：源码级静态审查（`file:line` 可复核）＋设计推断；**未做**真实 CLOB / Data API 调用，**未做**真实 PG 集成验证。
- **未验证事项**：成交 ID 全局唯一性与稳定性、历史查询窗口与保留期限、`feeRateBps` 与实际费用关系、PG 生产可用性。

### 2. 核心事实（源码证据）

1. **Fill 事实只存在内存**：`FillLedger.fills: RwLock<HashMap>`（`fill_records.rs:319-326`）；`record` 仅写内存（`:353-368`）。`src/` 内无任何 PG 驱动使用。
2. **下单路径不写 Fill**：成交记账只经 `on_market_trade`（`service.rs:1212-1214`、`:669`）。
3. **冷启动无法重建逐笔 Fill**：`local_pending_orders` 取自内存 `OrderStore`（`server.rs:155-156`），冷启动为空；`build_recovery_plan` 只遍历 pending 集合（`state_sync.rs:1009`）；`fetch_trades` 仅在存在“消失订单”时调用（`state_sync.rs:780-786`）→ 重启后只剩聚合持仓，**逐笔 Fill 丢失**。
4. **两条成交读取路径不一致**：`state_sync.fetch_trades` 支持 `next_cursor`、≤100 页、游标不前进 fail-closed（`state_sync.rs:537-590`）；`poll_trades` **无分页**、按裸数组解析（`market_events.rs:285, 313`），与 `PaginatedResponse` 文档结论（`docs/state_sync_json_decode_investigation.md:122-144`）不一致；每 token 已知 ID 缓存上限 500 后 `clear()`（`market_events.rs:400-413`）。
5. **成交费用被丢弃**：`TradeApiResponse.feeRateBps`（`market_events.rs:165-166`）未使用；`on_market_trade` 固定 `mark_filled(price, 0.0)`（`service.rs:668`）→ **在证据补齐前不得宣称结算 PnL 精确**。
6. **结算无错误通道**：`apply_settlement -> (usize, f64)`（`service.rs:476-484`），`consume_trade_events:911-915` **丢弃返回值** → 持久化失败无法向上传播或 fail-closed。
7. **结算无生产级 ID**：`SettlementEvent` 无 `settlement_id`（`market_events.rs:110-121`）；`0001_init.up.sql:303` 明确 **POC-3 前禁止生产写入**。
8. **订单方向无权威来源**：`orders.direction` 必填且受约束（`0001:155`），但 `OrderState` 只存 `side`（`order_state.rs:59-72`）；`fill_records` 侧 Fill 携带的是**交易所** order id，与 `client_order_id` 映射依赖内存 `OrderStore`（重启即失效）→ fills 的 FK 订单行无法在重启后重建。
9. **D1 前内存不可逆**：`settle_by_token_with_pnl`（`fill_records.rs:421-457`）在同一写锁内**同时**计算 PnL 并把 Fill 置 `Settled` → 与「COMMIT 前不得改内存账务」冲突（工作区已有 `preview_settlement_pnl` / `commit_settlement` **未提交草稿**，尚未接入 `apply_settlement`）。

### 3. 新登记候选 Finding（Round 06 追加）

> 编号口径：按「统一编号规则」新增域 `FILL`；因最终级别尚未定级，**暂以候选标识 `OBS-FILL-0x` 登记**，定级后再分配正式 `P0-FILL-00x` / `P1-FILL-00x`。
> **状态一律为 `⬜ TODO（候选）`——本轮未施工、未验证。**

| 候选编号 | 建议级别 | 问题域 | 问题描述与根因定位 | 状态 | 归属 |
|---|---|---|---|---|---|
| **OBS-FILL-01** | P0 候选 | Fill 事实持久化 | Fill 事实无任何耐久来源：成交仅存内存（`fill_records.rs:319-326`），`src/` 无 PG 写入；进程退出即丢失，结算 PnL 无从重算 | ⬜ TODO | R6-F1 |
| **OBS-FILL-02** | P0 候选 | 启动恢复 | 冷启动恢复依赖内存 pending 集合（`server.rs:155-156` / `state_sync.rs:1009`），空集合时既不拉 trades 也不重建逐笔 Fill → 重启后无法保证 Fill 完整性 | ⬜ TODO | R6-F1 |
| **OBS-FILL-05** | P0 候选 | 结算错误传播 | `apply_settlement` 无错误返回且消费者丢弃结果（`service.rs:476-484, 911-915`）→ 结算失败不可重试、不可审计，且无法 fail-closed 阻断交易 | 🔧 **FIXED（代码级；待独立验证）** | R6-F2 |
| **OBS-FILL-06** | P0/P1 候选 | 订单方向权威源 | 订单方向 `BUY_YES/BUY_NO` 无持久化来源（`order_state.rs:59-72`），`orders.direction` 必填（`0001:155`）；且成交携带交易所 order id、映射依赖内存态 → 缺失方向时若以默认值填充即构成造假 | 🔧 **FIXED（代码级；待独立验证）** | R6-F2 |
| **OBS-FILL-03** | P1 候选 | 成交摄取完整性 | `poll_trades` 无分页、裸数组解析、500 条缓存清空（`market_events.rs:285, 313, 400-413`），与 `state_sync` 的分页实现不一致 → 成交漏取/重复风险 | 🔧 **FIXED（代码级；待独立验证；禁止仅凭 WireMock 关闭）** | R6-F1 |
| **OBS-FILL-04** | P1 候选 | 费用口径 | 成交 fee 固定 0、`feeRateBps` 未使用（`service.rs:668`、`market_events.rs:165-166`）→ 结算 PnL 可能系统性偏差；证据不足前不得宣称 PnL 精确 | ⬜ **TODO（候选；费用来源待验证）** | R6-F2 |

> **既有阻塞（非本轮新登记）**：`OBS-FILL-07`＝`SettlementEvent` 缺生产级 `settlement_id`，POC-3 前禁止硬编码或未经验证派生（关联 `0001_init.up.sql:303`、`settlement_pnl_risk_wiring.md` §18）。
> **任务组归口**：`R6-F1`＝Fill 事实源与启动恢复（WAL + PG 投影 + 交易所对账）；`R6-F2`＝D1 事务与结算错误通道（方向来源、费用口径、错误传播）。

### 4. 关联既有 Finding 状态（本轮**不变**）

| 编号 | 状态 | 说明 |
|---|---|---|
| `P0-RISK-001` | 🔴 **PARTIAL** | 维持；生产结算源、持久化与恢复链未获验证 |
| `P0-RISK-004` | 🟢 FIXED（待独立定级） | **不得**因广播补强标 `VERIFIED/CLOSED` |
| `P0-RISK-002` | 🔴 OPEN | 结算窗口未知即放行；Fail-Closed 接线未实施 |
| `P0-RISK-003` | 🔴 OPEN | 盘中平仓 FIFO + 剩余敞口防双计，仅设计 |

### 5. 已批准但**尚未实施**的设计方向（Round 06）

1. Fill 事实源采用 **B + A + C**：WAL + PG 投影 + 交易所对账。
2. D1 结算事务内对 `fills` 执行**幂等 UPSERT**。
3. 每笔 Fill 写入后 **fsync**。
4. 按故障类别 **fail-closed**；关键状态不确定时不得正常放行。
5. 通过**水位 + 对账**判定 Fill 完整性；历史不完整时不得普通放行。
6. **验证费用来源后**启用真实费用。
7. **下单时持久化**权威订单方向。
8. **WAL 运维规范**与实现同步交付。
9. `0002` 迁移**按职责分阶段**审查。
10. `OBS-FILL-01..06` 登记为**候选 Finding**，最终级别以影响分析与独立验证为准。
11. **暂不新增独立 Settlement spool**；优先闭合现有 PG `settlements` 状态表与可靠摄取路径。

> ⚠️ 以上 11 条**仅为设计批准**，**尚未施工**；`Phase 3 = PAUSED`，不得据此声称任何修复已完成。

### 6. 本轮强制约束（记录，实施时须遵守）

- 不修改冻结的 `db/migrations/0001_init.up.sql`；只提出并审查新的 `0002_*.up.sql` / `.down.sql`。
- Settlement 必须**同步等待** PG D1 durable COMMIT；**不得**以异步 Settlement spool 替代既有 D1 决策。
- `accounting_effects` 是日 PnL **唯一权威来源**；`pnl_records` 仅审计，**禁止双计**。
- COMMIT 结果不确定时按 `(account_id, settlement_id)` 查询；无法判定则 **Halt**。
- 启动恢复必须在 **Ready 之前**完成。
- 未经批准不得改变 `RiskConfig` 阈值、aggregator、gRPC/proto 契约或交易语义。

### 7. 验收标准（**本轮未执行**，实施后逐项验证）

- [ ] WAL fsync / 损坏 / 截断 / 重复记录 / 内容冲突 / 重放测试通过
- [ ] 成交分页、响应包装、游标与历史缺口验证完成
- [ ] PG UPSERT、外键、唯一约束、事务回滚与迁移测试通过
- [ ] 并发重复 Settlement 不产生第二笔 `accounting_effects`
- [ ] COMMIT 后崩溃恢复不重复入账
- [ ] COMMIT 结果不确定时可查询权威状态，无法判定时 Halt
- [ ] 冷启动无 pending orders 时仍能完成独立 Fill 恢复
- [ ] Fill 缺口 / PG 故障 / 持久 Halt / 关键恢复失败时不误进入 Ready
- [ ] `cargo clippy --all-targets`、`cargo test`、`python -m pytest -q` 在目标版本通过
- [ ] 独立审查者确认修复证据与 Finding 状态

### 8. 下一步

- **本轮到此为止：只登记、不施工。** 等待 Human 明确授权后按批次实施 `R6-F1`（Fill 事实源 + 启动恢复）与 `R6-F2`（D1 事务 + 错误通道）。
- 实施期间每批须：隔离 worktree → 单测 + 变异检查 → 独立审查 → 再提交。
- **状态规则不变**：`P0-RISK-001` 保持 `PARTIAL`；`P0-RISK-004` 不得 `VERIFIED/CLOSED`；新 Finding 在修复并独立验证前保持候选/进行中；**整体 LIVE NO-GO**。

---

## 二-I、MT-P3-02 实施范围与验收标准（2026-10-23 审批基线拆分）

> **来源**：`MASTER_TASKS.md` **§7.7 第三阶段（MT-P3-02）正式审批基线**（Human 2026-10-23 有条件批准）。
> **本节职责**：只承载「**实施范围与验收标准**」；审批裁决、执行边界、阶段放行条件保留在 `MASTER_TASKS.md` §7.7，避免两处维护同一份计划。
> **状态口径**：`实施状态` 由实施者填写（最多 `FIXED`）；`验收状态` **只能**由独立审查者勾选，实施者不得代勾。

### 1. 范围与验收标准

| 编号 | 实施范围 | 验收要求 | 关联候选 | 实施状态 | 验收状态 |
|---|---|---|---|---|---|
| **MT-P3-02-01** | 下单时持久化权威 `BUY_YES` / `BUY_NO`；明确来源与传递路径；禁止默认值 | 方向映射正确；缺失方向可被明确检测；覆盖正常、异常、重启恢复场景 | `OBS-FILL-06` | 🔧 FIXED | ⬜ 待独立核验 |
| **MT-P3-02-02** | 审查 `0002` 及上下迁移；清理 `spool_entry_id`；按职责拆分；核验字段/约束/索引/FK；提交回滚风险与备份要求 | `0001` 未改；新增结构仅经后续迁移；迁移可上行/下行；清理依据有记录 | `OBS-FILL-01`（部分） | 🔧 FIXED | ⬜ 待独立核验 |
| **MT-P3-02-03** | WAL 成交事实 → PG `orders` / `fills` 幂等 UPSERT（D2） | 重复重放不产生重复成交/重复账务；同身份同事实幂等；关键字段冲突明确报错不覆盖；投影成功/失败/重试/恢复状态语义清晰 | `OBS-FILL-01`、`OBS-FILL-06` | 🔧 FIXED | ⬜ 待独立核验 |
| **MT-P3-02-04** | PG 不可达/投影失败的 fail-closed 处理；WAL 事实保留；Halt 与安全重试边界 | 失败不得标记已投影；不得静默丢弃成交事实；Halt/重试边界明确可验证 | `OBS-FILL-01`、`OBS-FILL-05` | 🔧 FIXED（投影未接入运行时，接线属 MT-P3-04） | ⬜ 待独立核验 |
| **MT-P3-02-05** | 阶段测试与交付：文件清单、完整 diff、迁移内容、方向测试、UPSERT 测试、重复/冲突/重启测试、PG 故障/重试测试、命令与退出码 | 不以定向测试通过替代阶段整体结论；交付与剩余风险完整 | — | 🔧 报告已提交 | ⬜ 待独立核验 |

### 2. 实施者证据（供核验，不作为验收结论）

**证据文件**：`docs/PHASE3_MT-P3-02_IMPLEMENTATION_REPORT_2026-10-23.md`

**关键文件**

- `polymarket-rust/.../src/fast/fill_wal.rs`（WAL）
- `polymarket-rust/.../src/fast/fill_projection.rs`（PG UPSERT）
- `polymarket-rust/.../src/fast/order_state.rs`（方向）
- `polymarket-rust/.../src/grpc/service.rs`（下单方向 + 先 WAL 后内存）
- `db/migrations/0002_*.sql`、`0003_*.sql`
- `db/tests/test_trading_schema.py`

**实跑摘要（实施者自证）**

| 项 | 结果 |
|---|---|
| `cargo test`（含真实嵌入式 PG 17.11.0） | **439 passed / 1 ignored** |
| `cargo test ... fill_projection` | 5 passed |
| `cargo clippy --all-targets` | exit 0；21 lib warnings（基线一致） |
| `cargo fmt --check` | exit 1；**73 hunk**（与基线一致，无新增） |
| `python -m pytest -q` | **175 passed** |
| `git diff --check` | exit 0 |

> 实施者未执行：生产迁移、生产 Settlement 写入、真实 CLOB/Data API 调用（`feeRateBps` 语义未验证）。

### 3. 独立核验清单（仅审查者可勾选）

- [ ] 逐行复核 Git diff 与新增迁移，确认 `0001_init.up.sql` 未被修改
- [ ] 确认 `spool_entry_id` 已移除且无残留引用
- [ ] 确认方向缺失/冲突路径无任何默认值兜底
- [ ] 确认 `fills` 幂等键与订单聚合不会重复累加
- [ ] 确认冲突事实未被静默覆盖
- [ ] 确认 PG 不可达/投影失败不会把未持久化事实标记为已投影
- [ ] 确认 `cargo test` / `clippy` / `fmt` / `pytest` 结果与报告一致
- [ ] 确认未接入运行时的部分被如实标注（投影接线属 MT-P3-04）
- [ ] 确认 `OBS-FILL-03` / `OBS-FILL-06` 的定级与状态
- [ ] 确认 `P0-RISK-001` 仍 PARTIAL、`P0-RISK-004` 未 `VERIFIED/CLOSED`、整体 `LIVE NO-GO`

### 4. 状态边界

- `FIXED` ≠ `VERIFIED`；本节所有 `实施状态` 均**不构成**验收结论。
- `OBS-FILL-03`（成交分页/包装/500 边界）与 `OBS-FILL-06`（订单方向）为代码级修复，**待独立验证后定级**。
- `OBS-FILL-01` / `OBS-FILL-02` / `OBS-FILL-05` 仍有未完成部分（运行时投影接线、启动恢复门禁、结算错误通道），**保持候选/TODO**。
- `P0-RISK-001` 保持 `PARTIAL`；`P0-RISK-004` 未 `VERIFIED/CLOSED`；整体 **LIVE NO-GO**。

---

## 二-J、Round 06 追加审查：MT-P3-02 登记与 MT-P3-03 验收要求（2026-10-23）

> **来源**：Human 2026-10-23「MT-P3-02 实施报告登记与 MT-P3-03 审查任务」。
> **报告**：`docs/PHASE3_MT-P3-02_IMPLEMENTATION_REPORT_2026-10-23.md`
> **报告性质**：实施者证据，**不是独立验收**。
> **本轮性质**：**只登记问题、状态与验收要求**；未实施 MT-P3-03、未修改代码。
> **未 commit、未 push；未执行生产迁移；未启用生产 Settlement 写入。**
> **整体**：🔴 `LIVE NO-GO`。

### 1. 审查前基线核实（本次实测）

| 项 | 实测值 |
|---|---|
| 分支 | `feature/trading-database` |
| HEAD | `fe53960d232ac9b1738d68a75f48ccf31cc8708c` |
| 暂存区 | 空 |
| 已修改（未提交） | 13 个跟踪文件（`+1640 / −142`） |
| 未跟踪 | 8 个（`0002`/`0003` 迁移四件、`fill_wal.rs`、`fill_projection.rs`、两份 Phase 3 文档） |
| `git diff --check` | 退出码 0 |
| 生产迁移 / 生产 Settlement | 未执行 / 未启用 |

> 报告 HEAD 仅作参考；**独立审查必须基于当前实际工作区**重跑 `git diff` 与测试。

### 2. 实施者报告声明（自述，待独立核验）

| # | 声明 | 证据位置 | 状态 |
|---|---|---|---|
| 1 | Fill WAL：追加、`fsync`、校验、重放、冲突、轮转、受控清理 | `src/fast/fill_wal.rs` | 待独立核验 |
| 2 | 成交摄取：`poll_trades` 分页、包装、游标、去重 | `src/fast/market_events.rs` | 待独立核验 |
| 3 | 订单方向：`OrderState.direction` + 严格校验 + 下单接入 | `src/fast/order_state.rs`、`grpc/service.rs` | 待独立核验 |
| 4 | 迁移：重写 `0002`、新增 `0003` | `db/migrations/` | 待独立核验 |
| 5 | PG 投影：`FillProjectionRepo` 幂等 UPSERT | `src/fast/fill_projection.rs` | 待独立核验 |
| 6 | 测试：Rust 439 passed / 1 ignored；Python 175 passed | 实施报告 §6 | 待独立复现 |

### 3. Finding 状态（冻结口径）

| ID | 当前状态 | 禁止动作 | 说明 |
|---|---|---|---|
| `MT-P3-01` | `FIXED — PENDING INDEPENDENT REVIEW` | 不得 `VERIFIED` / `CLOSED` | 测试通过≠验收通过 |
| `MT-P3-02` | `FIXED — PENDING INDEPENDENT REVIEW` | 同上 | 同上 |
| `P0-RISK-001` | `PARTIAL` | 不得升级/关闭 | 生产结算源、生产结算身份、持久化与恢复链未闭环 |
| `P0-RISK-004` | 未 `VERIFIED/CLOSED` | 不得关闭 | 广播成功≠消费者可靠处理/持久化 |
| `OBS-FILL-03` | `FIXED（代码级；待独立验证）` | 不得仅凭 WireMock 关闭 | 真实 API 语义未验证 |
| `OBS-FILL-04` | `TODO（候选；费用来源待验证）` | 不得宣称真实费用计算完成 | `feeRateBps` 与实际费用关系未验证 |
| `OBS-FILL-06` | `FIXED（代码级；待独立验证）` | 不得关闭 | 需验证来源、持久化、缺失处理、冲突、重启 |

### 4. MT-P3-02 独立审查清单

- [ ] 1. `FillProjectionRepo` 是否真实实现**事务性、幂等 UPSERT**
- [ ] 2. `orders.filled_size` 是否**仅在首次成功插入成交**时增加
- [ ] 3. 冲突成交是否**拒绝覆盖**已有数据
- [ ] 4. 整批失败是否**可靠回滚**（无部分投影）
- [ ] 5. 订单方向 / `client_order_id` 缺失时是否**拒绝投影**
- [ ] 6. `0002` / `0003` 是否符合冻结的 `0001` 基线（未改 `0001`）
- [ ] 7. 迁移回滚是否会删除已写入的审计信息或必要状态
- [ ] 8. WAL 归档清理是否**只允许**清理已确认持久化投影的归档
- [ ] 9. `git diff` 是否包含**未被报告覆盖**的未提交/未跟踪变更
- [ ] 10. 报告测试结果是否可从**当前代码与测试配置**复现

### 5. MT-P3-03 审查任务与验收要求

| 编号 | 验收要求 | 状态 |
|---|---|---|
| **MT-P3-03-01** | D1 原子事务：`accounting_effects`、`settlements`、`fills` 同一事务原子提交 | 🔧 实施者声明 FIXED（代码 + 真实 PG 测试；待独立核验） |
| **MT-P3-03-02** | 结算幂等：`(account_id, settlement_id)` 唯一身份；重复请求、冲突内容、并发重复结算 | 🔧 实施者声明 FIXED（代码 + 真实 PG 测试；待独立核验） |
| **MT-P3-03-03** | Preview/Commit：COMMIT 前无可逆内存修改；COMMIT 后才内存提交与 `report_pnl` | 🔧 实施者声明 FIXED（代码 + 真实 PG 测试；待独立核验） |
| **MT-P3-03-04** | 错误传播：`apply_settlement` 与消费者不忽略错误、不伪装成功、不丢弃失败 | 🔧 实施者声明 FIXED（代码 + 真实 PG 测试；待独立核验） |
| **MT-P3-03-05** | 恢复与 Halt：持久化 Halt 写入、重启恢复、受控清除；普通启动不得覆盖已有 Halt | 🔧 实施者声明 FIXED（仓储 + 启动读取；整体启动门禁仍属 MT-P3-04） |

### 6. 必须提供的测试证据

- [x] 重复结算与冲突结算（`cargo test settlement_repo`，10 passed）
- [x] 并发重复结算（同上；并发仅一笔 `Applied`）
- [x] 数据库事务失败及回滚（同上；中途冲突 → effect/settlement 均无残留）
- [ ] COMMIT 后崩溃与重启恢复（仅**模拟** COMMIT 已成功但客户端收到错误 + `query_state` 恢复；真实进程崩溃/重启恢复属 MT-P3-04，未验证）
- [x] COMMIT 结果不明确时的幂等查询
- [x] 每日 PnL 不重复累计（`AlreadyApplied` 不重复 `report_pnl`）
- [x] Fill 状态、结算状态与账务效果一致性
- [x] `apply_settlement` 错误传播（`mt_p3_03` 6 passed）
- [x] 持久化 Halt 的恢复与清除约束（仓储级 + 启动读取；完整启动门禁未验证）

> 测试证据必须包含**实际命令、退出码与原始输出摘要**；未运行项须明确声明，不得引用历史结果替代。
> 本轮证据见 `docs/PHASE3_MT-P3-03_IMPLEMENTATION_REPORT_2026-10-29.md` §5（命令与退出码）。

### 7. 状态管理规则

1. 必须区分 `OPEN` / `PARTIAL` / 实施者声明 `FIXED` / 独立验证 `VERIFIED` / `CLOSED`。
2. 不得将实施者自述直接升级为 `VERIFIED`。
3. 不得因进入 MT-P3-03 而关闭 `MT-P3-01`、`MT-P3-02` 或现有 P0 Finding。
4. 生产结算身份未确认、启动恢复门禁未闭环前，整体保持 **`LIVE NO-GO`**。

### 8. 本轮结论

- 本轮**只登记**问题、状态与验收要求；**未实施 MT-P3-03**、未修改代码、未关闭任何 Finding。
- `MT-P3-01` / `MT-P3-02` = `FIXED — PENDING INDEPENDENT REVIEW`。
- `OBS-FILL-03` / `OBS-FILL-06` = 代码级 `FIXED`，**待独立验证**。
- `OBS-FILL-04` 保持候选（费用来源待验证）。
- `P0-RISK-001 = PARTIAL`；`P0-RISK-004` 未 `VERIFIED/CLOSED`；整体 **`LIVE NO-GO`**。

### 9. MT-P3-03 实施登记（2026-10-29，实施者自证，非独立验收）

> **性质**：仅登记实施者提交的证据与状态；**未**将任何 Finding 标为 `VERIFIED` / `CLOSED`。
> **报告**：`docs/PHASE3_MT-P3-03_IMPLEMENTATION_REPORT_2026-10-29.md`。

| 项 | 实施者状态 | 独立核验 |
|---|---|---|
| **MT-P3-03** | `FIXED — PENDING INDEPENDENT REVIEW` | ⬜ 待核验 |
| `MT-P3-03-01` ~ `MT-P3-03-05` | 代码 + 真实 PG 测试已完成 | ⬜ 待核验 |
| `OBS-FILL-05` | 代码级 `FIXED`（错误显式返回、消费者不再丢弃、关键故障 fail-closed） | ⬜ 待验证，**不得关闭** |
| `OBS-FILL-07`（生产 `settlement_id`） | ⬜ **未解决**（POC-3 前禁止推导） | ⬜ 阻塞 |
| `OBS-FILL-04`（费用口径） | ⬜ **仍为候选** | ⬜ 未验证 |

**实施要点**

1. `SettlementRepo` 在**单事务**内写 `settlements` / `accounting_effects` / `fills`；`(account_id, settlement_id)` 为唯一身份，重复请求 `AlreadyApplied`、内容冲突 `Conflict`（不覆盖）。
2. `apply_settlement` 返回 `Result<SettlementOutcome, SettlementError>`；PG 模式严格 `Preview（只读）→ COMMIT → 内存 commit → report_pnl`；`AlreadyApplied` 不重复 `report_pnl`。
3. 缺 `settlement_id`、成交身份/方向不完整、内容冲突、PG 不可达/DB 错误 → `Err` + 持久化 Halt（`settlement_gate_state`）；非法输入仅 `Err(InvalidInput)`，不 Halt。
4. COMMIT 结果不确定 → `query_state(account_id, settlement_id)` 判定；已 `ACCOUNTED` 则幂等恢复内存且不重复计 PnL；无法判定 → Halt + `Uncertain`。
5. 未新增 Settlement spool；重试复用 `settlements(PENDING/RETRYABLE)` 与 `attempt_count/next_attempt_at/last_error`。

**仍未完成（不得据此宣称闭环）**

- 生产 `settlement_id` 未定 → 生产 D1 结算保持 fail-closed。
- `FillProjectionRepo` 运行期接线、`fill_ingest_state` 水位、WAL/PG/对账完整性纳入 `Ready` 门禁 → **MT-P3-04**。
- 真实进程崩溃/重启恢复未验证（仅模拟 COMMIT 歧义 + 仓储级 Halt 恢复）。
- 真实 CLOB/Data API 分页与 `feeRateBps` 语义未验证。

## 二-K、Round 07：Phase 3 四文件代码审查登记（2026-10-30）

> **来源**：`C:\Users\32389\Downloads\MASTER_TASKS_P3_CODE_REVIEW.md`（逐字归档：`docs/PHASE3_CODE_REVIEW_2026-10-30.md`，SHA-256 一致）。
> **审查对象**：`settlement_repo.rs`、`fill_records.rs`、`service.rs`、`server.rs` 的既有静态审查记录。
> **性质**：审查发现 / 待验证项，**不代表均已在运行时复现**；本轮**只登记**，未修改代码、未关闭任何 Finding。
> **状态**：🔴 `LIVE NO-GO` 不变；`P0-RISK-001 = PARTIAL`；`P0-RISK-004` 未 `VERIFIED/CLOSED`。

### 1. P0（必须优先，未闭合）

| 编号 | 主题 | 关键要求（摘要） | 状态 | 来源 |
|---|---|---|---|---|
| `MT-P3-RV-001` | Settlement COMMIT ambiguity 与恢复 | 区分“明确 COMMIT 失败”与“结果不确定”；歧义时按 `(account_id, settlement_id)` 查询持久化状态；仅确认 `Accounted` 才能恢复 `AlreadyApplied`；查询失败、状态未知或内存恢复失败必须 fail-closed/Halt；`FillLedger.commit_settlement()` 错误不得被忽略；不得重复记账或重复 `report_pnl` | ⬜ TODO（未修复） | SR-001、SVC-02 |
| `MT-P3-RV-002` | `FillLedger::record()` 原子幂等 | 拒绝空 `trade_id`；相同 ID 相同内容 → Duplicate，不重复累计 order；相同 ID 不同内容 → Conflict，不覆盖原成交；seen IDs / fills / orders 聚合必须原子一致；WAL replay 的 claim 与 record 不得存在“已 claim、未写入、重放又跳过”的窗口 | ⬜ TODO（未修复） | FR-001/003/004 |
| `MT-P3-RV-003` | Preview / Commit 必须绑定相同成交快照 | Preview 生成稳定快照/摘要；Commit 校验完整成交集合身份及关键字段（`trade_id`、order identity、token、side、size、price、fee 及计算字段）；Preview→Commit 必须有可证明的并发隔离策略，不能只依赖注释；固定遍历/累加顺序，明确金额精度与规范化比较策略；成交集合不同但数量/总 PnL 相同必须拒绝 | ⬜ TODO（未修复） | FR-002/008 |
| `MT-P3-RV-004` | 生产启动必须强制 PG 与完整账务恢复 | 显式区分 production 与 paper/test；Production 下 DB URL 缺失、连接/schema 初始化失败、持久化状态无法读取，均不得 READY；Production 不得静默退化到内存结算；READY 前完成 WAL replay/completeness、Fill Projection recovery、`accounting_effects` 驱动的 runtime PnL recovery、未完成 settlement 检查/恢复、StateSync；任一必要恢复失败或结果不确定，保持非 READY | ⬜ TODO（与 MT-P3-04 重叠） | SRV-001/002 |

### 2. P1（账务完整性、状态机、运行恢复）

| 编号 | 主题 | 关键要求（摘要） | 状态 | 来源 |
|---|---|---|---|---|
| `MT-P3-RV-005` | Service `AlreadyApplied` / `Ambiguous` 路径错误处理 | `FillLedger` commit 失败必须返回错误并 Halt/保持非 READY；不得 `warn!` 后返回成功；不得重复 `report_pnl` | ⬜ TODO（未修复） | SVC-01/02 |
| `MT-P3-RV-006` | `SettlementRepo` 幂等与数据完整性 | 空 `trade_id` 拒绝并核对 DB 唯一索引；`AlreadyApplied` 比较完整 fills 集合与 settlement canonical fields；已有 `accounting_effects` 时验证 settlement 行及 `accounting_effect_id` 关联；验证 `FillFact` 的 size/price/fee/`fee_rate_bps`/`filled_at`；重复成交冲突比较 `limit_price`、`fee_rate_bps`、`filled_at` 等账务关键字段；`mark_retryable` 检查 affected rows；`mark_failed` 不得将已有 effect 的 settlement 标为 FAILED；`clear_halt` 验证授权、恢复条件和审计 | ⬜ TODO（未修复） | SR-003 ~ SR-010 |
| `MT-P3-RV-007` | 数值精度与合法性 | 不得用固定 `format!("{v:.6}")` 无差别转换所有金额/数量；为 PnL、size、price、fee、outcome 定义字段级精度、舍入与存储策略；校验 finite、范围和 side；未知 side 不得默认为 0 PnL；Preview/Commit 使用稳定顺序与规范化金额策略；先核对 DB schema/CLOB 精度，不得擅改交易语义 | ⬜ TODO（未修复） | SR-002、FR-006/007/008 |
| `MT-P3-RV-008` | `FillRecord` 生命周期与逐笔结算口径 | 核对 `FillRecord::new()` 所有调用方，确认其代表真实成交还是订单占位，未确认前不得直接改状态；统一 `settle()` 与 `settle_by_token_with_pnl()` 的逐笔 PnL 口径；找不到订单聚合不得静默跳过；明确 Filled/Settled/Cancelled 状态机，禁止非法终态转换 | ⬜ TODO（未修复） | FR-005/009/011/012 |
| `MT-P3-RV-009` | 后台 `TradingGate` 与 Recovery 收敛 | 后台对账恢复一致后必须有明确 `Reconciling→Ready` 路径；recovery 有 actions 时即使 `applied=0` 也要检查结果并执行必要复核；`apply_recovery` 区分成功/部分成功/失败；预留重建返回明确结果并校验 token 级额度；Poller 健康状态纳入统一 Ready 条件；Halt 保持闩锁语义 | ⬜ TODO（未修复） | SRV-003/004/005/010 |
| `MT-P3-RV-010` | 凭证与 `MarketEventPoller` Fail-Closed | Secret 文件未配置时才按明确策略允许 env fallback；已配置但读取失败不得静默回退；Poller 启用但 Token 列表为空/注册表失败时，按成交采集依赖决定启动失败或非 READY | ⬜ TODO（未修复） | SRV-006/007 |
| `MT-P3-RV-011` | Fill Projection 与 watermark 生产接线 | 核实 `FillProjectionRepo` 生产接线、`fill_ingest_state` watermark、启动 completeness reconciliation；若其他模块已完成，提供真实调用链和测试证据，不重复实现；重启后能证明 WAL 与 PG projection 完整一致，watermark 不越过未持久化成交 | ⬜ TODO（MT-P3-04 范围） | MT-P3-03 报告未完成项、SRV-002 |

### 3. P2（边界与审计完善）

| 编号 | 要求 | 状态 |
|---|---|---|
| SR-011 | `u64 → i64` 时间戳转换前检查范围 | ⬜ TODO |
| SR-012 | `fills_updated` 只统计真实更新 | ⬜ TODO |
| SR-013 | PG 测试隔离 schema/唯一数据，避免固定 ID 污染 | ⬜ TODO |
| FR-010 | 明确 slippage 加权口径 | ⬜ TODO |
| SRV-008/009 | 保留 Secret 读取错误上下文（不泄密）；Recovery 输出逐项 `applied/skipped/failed` | ⬜ TODO |

### 4. 与既有条目 / 任务的关系

1. `OBS-FILL-05`：仍为代码级 `FIXED`，但 `RV-001` / `RV-005` 指出残留缺陷（`AlreadyApplied` 与 Ambiguous 分支内存 commit 失败仅 `warn!` 后返回成功）→ **不得关闭**，等待修复与独立复审。
2. `MT-P3-03`：状态口径调整为 `FIXED — PENDING INDEPENDENT REVIEW`，但附注 **4 项 P0（RV-001/002/003/004）未闭合，禁止验收/关闭**。
3. `MT-P3-RV-004` / `RV-011` 与 **MT-P3-04** 高度重叠；MT-P3-04 仍未批准，其验收范围至少应覆盖这两项。
4. `RV-007`（数值精度）与 `OBS-FILL-04`（费用来源）相关但不等同；`OBS-FILL-04` 仍为候选。
5. 审查独立确认 `CHECKSUMS.txt` 中 0001 SHA 与 `schema_migrations` placeholder checksum 问题（与 MT-P3-03 报告 §8.4 一致）；**禁止修改 frozen `0001` 来掩盖**。

### 5. 关闭条件（引自审查 §5）

每项必须附：commit、修改文件、测试名称与**实际输出**、数据库/重启/并发证据、独立复审结果。
实施报告或单元测试数量**不足以**关闭 P0；`pytest` 因环境/fixture 初始化失败**不得**记为通过。

### 6. 本轮结论

- 本轮**只登记**审查发现；**未修复**、**未关闭**任何 Finding，未修改任何代码。
- 修复需**另行授权**；建议顺序 `RV-001 → RV-003 → RV-002 → RV-004 → P1`。
- P0 未闭合前，不得将 MT-P3-03 表述为“可验收”，不得声称启动恢复链路闭环。

## 二-L、Round 07b：四文件静态审查 Findings 明细（2026-10-30）

> **来源**：`C:\Users\32389\Downloads\BUGTRACKER_P3_FOUR_FILE_FINDINGS.MD`；逐字归档 `docs/PHASE3_FOUR_FILE_FINDINGS_2026-10-30.md`（SHA-256 `C8DA86AC…`，见归档文件）。
> **审查对象**：`settlement_repo.rs`、`fill_records.rs`、`service.rs`、`server.rs`。
> **性质**：基于既有源码静态审查记录；初始状态沿用源文件（默认 `OPEN` / `NEEDS-VERIFICATION`）。2026-10-30 **Batch 1 修复**的项已在表中标注 `FIXED-PENDING-REVIEW`（实施者声明，**未** `VERIFIED`/`CLOSED`），证据见 §9。
> **与 §二-K 的关系**：§二-K 为**任务级**汇总（`MT-P3-RV-001~011`）；本表为**文件级**明细（`SR/FR/SVC/SRV`）；二者为多对多映射（见 §7）。
> **状态定义**（源文件口径）：`OPEN`＝未修复；`FIXED-PENDING-REVIEW`＝实施者称已修复待复审；`NEEDS-VERIFICATION`＝依赖调用方/DB/运行时确认；`VERIFIED`＝独立复审与验收通过；`CLOSED`＝满足关闭条件并留证。

**总量**：39 项 = P0 **8** + P1 **22** + P2 **9**；其中 `OPEN` 31、`NEEDS-VERIFICATION` 8。

### 1. A. `settlement_repo.rs`

| ID | 优先级 | Finding | 状态 |
|---|---|---|---|
| `SR-001` | P0 | COMMIT 错误未充分区分确定失败与 ambiguity；真实 ambiguity 查询恢复路径需验证 | 🔧 FIXED-PENDING-REVIEW（2026-10-30 Batch 1） |
| `SR-002` | P0 | `num(f64)` 固定六位小数格式化，可能损失 PnL/size/price/fee/outcome 精度 | OPEN |
| `SR-003` | P1 | 未验证空 `trade_id`，唯一索引仅对 `trade_id <> ''` 生效 | OPEN |
| `SR-004` | P1 | `AlreadyApplied` 未比较完整 fills 集合身份 | OPEN |
| `SR-005` | P1 | 已有 `accounting_effects` 时未完整验证 settlement canonical fields 与 effect 关联 | OPEN |
| `SR-006` | P1 | `FillFact` 的 size/price/fee/`fee_rate_bps`/`filled_at` 验证不完整 | OPEN |
| `SR-007` | P1 | `mark_retryable` 未检查 UPDATE affected rows | OPEN |
| `SR-008` | P1 | `mark_failed` 未充分检查 `accounting_effects`，可能错误标记已有 effect 的 settlement | OPEN |
| `SR-009` | P1 | 重复成交冲突字段不足，缺 `limit_price`/`fee_rate_bps`/`filled_at` 等关键字段 | OPEN |
| `SR-010` | P1 | `clear_halt` 只检查 actor 非空；授权、恢复条件、审计需确认 | NEEDS-VERIFICATION |
| `SR-011` | P2 | `u64 → i64` 时间戳转换可能截断 | OPEN |
| `SR-012` | P2 | `fills_updated` 统计可能不准确 | OPEN |
| `SR-013` | P2 | 固定 account/settlement 测试 ID 且未清理，重复运行可能受旧数据影响 | OPEN |

### 2. B. `fill_records.rs`

| ID | 优先级 | Finding | 状态 |
|---|---|---|---|
| `FR-001` | P0 | 重复 `trade_id` 可能覆盖 fill 明细却再次累计 order 聚合 | 🔧 FIXED-PENDING-REVIEW（2026-10-30 Batch 1） |
| `FR-002` | P0 | Preview/Commit 只比较数量和 `actual_pnl.to_bits()`，未验证成交集合身份；并发隔离依赖调用方注释 | 🔧 FIXED-PENDING-REVIEW（2026-10-30 Batch 1） |
| `FR-003` | P1 | WAL rebuild 先 `claim_trade` 再 `record`，后续失败可能导致重放跳过成交 | 🔧 FIXED-PENDING-REVIEW（2026-10-30 Batch 1） |
| `FR-004` | P1 | fills / orders / seen_trade_ids 多锁更新不原子 | 🔧 FIXED-PENDING-REVIEW（2026-10-30 Batch 1） |
| `FR-005` | P1 | `FillRecord::new()` 创建即 `Filled`，需核对是否可能代表未成交订单 | NEEDS-VERIFICATION |
| `FR-006` | P1 | `compute_pnl()` 未知 side 返回 `0.0`，fail-open | OPEN |
| `FR-007` | P1 | size/price/fee/PnL/聚合值缺统一 finite 与范围校验 | OPEN |
| `FR-008` | P1 | 浮点 bit 比较与 `HashMap` 累加顺序可能导致账务比较不稳定 | 🔧 FIXED-PENDING-REVIEW（2026-10-30 Batch 1） |
| `FR-009` | P1 | `settle()` 与 `settle_by_token_with_pnl()` 逐笔 PnL 口径不一致 | OPEN |
| `FR-010` | P2 | `total_slippage_pct` 简单累加百分比，缺加权口径 | OPEN |
| `FR-011` | P2 | 找不到订单聚合时静默跳过 | OPEN |
| `FR-012` | P2 | settle / cancel 缺统一终态保护 | OPEN |

### 3. C. `service.rs`

| ID | 优先级 | Finding | 状态 |
|---|---|---|---|
| `SVC-01` | P0 | `AlreadyApplied` 路径 `FillLedger` commit 失败只 `warn`，仍可能返回成功 | 🔧 FIXED-PENDING-REVIEW（2026-10-30 Batch 1） |
| `SVC-02` | P0 | Ambiguous COMMIT 查询 `Accounted` 后忽略 `FillLedger` commit 错误 | 🔧 FIXED-PENDING-REVIEW（2026-10-30 Batch 1） |
| `SVC-03` | P1 | PG path `count==0` 时 `Pending/Retryable` 可能被当作成功 noop | NEEDS-VERIFICATION |
| `SVC-04` | P1 | consumer 错误路径是否可靠触发 Halt、Halt 持久化失败如何处理需验证 | NEEDS-VERIFICATION |

### 4. D. `server.rs`

| ID | 优先级 | Finding | 状态 |
|---|---|---|---|
| `SRV-001` | P0 | PG URL 缺失或 `SettlementRepo` 初始化失败仍继续启动，可能进入 READY | 🔧 FIXED-PENDING-REVIEW（2026-10-30 Batch 1） |
| `SRV-002` | P0 | 启动代码未展示 WAL/Projection/PnL/未完成 settlement 完整恢复闸门 | ⚠️ 门禁已实现；恢复链未实现（依赖 MT-P3-04）— **仍 OPEN** |
| `SRV-003` | P1 | 后台对账恢复一致但未进入复核分支时，可能无法从 `Reconciling` 回 `Ready` | OPEN |
| `SRV-004` | P1 | recovery 有 actions 但 `applied=0` 时可能跳过恢复后复核 | NEEDS-VERIFICATION |
| `SRV-005` | P1 | 预留额度重建缺明确结果/额度校验 | NEEDS-VERIFICATION |
| `SRV-006` | P1 | Secret 文件已配置但读取失败时静默回退环境变量 | OPEN |
| `SRV-007` | P1 | Poller 启用但注册表读取失败时以空 Token 列表继续 | OPEN |
| `SRV-008` | P2 | Secret 文件读取错误原因被 `.ok()` 丢弃 | OPEN |
| `SRV-009` | P2 | 启动恢复只记录动作数量，缺逐项结果 | OPEN |
| `SRV-010` | P2 | Poller 健康状态未形成统一 Ready 恢复条件 | NEEDS-VERIFICATION |

### 5. E. 跨文件依赖（源文件 §E）

1. `SR-001` ↔ `SVC-02`：Repository COMMIT ambiguity 与 Service `AlreadyApplied` **必须一起修复**。
2. `FR-001/003/004` ↔ WAL replay / Fill Projection：防止漏记或重复累计。
3. `FR-002/008` ↔ `SVC-01/02`：Preview/Commit 快照与 Service commit 处理必须闭环。
4. `SR-002` ↔ `FR-007/008`：DB 精度与 FillLedger 数值策略必须一致。
5. `SRV-001/002` ↔ POC-3：生产 DB 与完整恢复是 READY 前置；生产 `settlement_id` 未解决前仍 `LIVE NO-GO`。
6. `SRV-003/004/005/010` ↔ `TradingGate`：后台恢复、预留重建与 Ready 收敛统一验收。

### 6. F. 修复批次（源文件 §F，**未授权执行**）

| 批次 | 范围 |
|---|---|
| Batch 1（P0） | `SR-001/002`、`FR-001/002`、`SVC-01/02`、`SRV-001/002` |
| Batch 2（P1） | `SR-003~010`、`FR-003~009`、`SVC-03/04`、`SRV-003~007` |
| Batch 3（P2） | `SR-011~013`、`FR-010~012`、`SRV-008~010` |

### 7. `MT-P3-RV-*` ↔ 文件级明细映射

| 任务级（§二-K） | 文件级明细（本节） |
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
| **未映射** | `SVC-03`、`SVC-04`（`RV` 汇总未单列，须并入修复批次） |
| P2 汇总 | `SR-011~013`、`FR-010`、`SRV-008/009` |

### 8. 本轮结论

- 本节**只登记**；39 项均**未修复**（`OPEN` / `NEEDS-VERIFICATION`），**未关闭**任何 Finding，未修改代码。
- 审查新增暴露的 P0：`SR-002`（精度）、`FR-001`（order 聚合重复累计）、`SVC-01/02`（内存 commit 错误被吞）、`SRV-001`（生产可能带病 READY）。
- 关闭条件（源文件 §G）：每项须记录 commit、修改文件、测试名称与**真实输出**、数据库/重启/并发证据、独立复审结果；不得仅凭实施报告或单测数量关闭 P0；测试因环境初始化失败未执行成功**不得**记为通过。
- `LIVE NO-GO` 不变；`P0-RISK-001 = PARTIAL`；`P0-RISK-004` 未 `VERIFIED/CLOSED`。

### 9. Batch 1 修复登记（2026-10-30，实施者自证）

> 依据：`OPENCODE_INSTRUCTIONS_P3_FOUR_FILE_REMEDIATION.md` §3；仅 Batch 1。
> 报告：`docs/PHASE3_MT-P3-03_BATCH1_REMEDIATION_2026-10-30.md`。
> 状态为**实施者声明**；**不得**据此 `VERIFIED`/`CLOSED`。

| Finding | 修复要点 | 状态 |
|---|---|---|
| `SR-001` | COMMIT 错误 → `Ambiguous`；COMMIT 前失败保持确定分类；服务层逐状态处理 | FIXED-PENDING-REVIEW |
| `SVC-01` / `SVC-02` | 所有 `Accounted` 内存 commit 失败 → Halt + `LedgerCommit` | FIXED-PENDING-REVIEW |
| `FR-001` | 拒绝空 `trade_id`；`Duplicate`/`Conflict`；订单聚合不重复累计 | FIXED-PENDING-REVIEW |
| `FR-003` | 移除 claim→record 两步；WAL 重放单次原子入账 | FIXED-PENDING-REVIEW |
| `FR-004` | 单 `RwLock<LedgerInner>` 覆盖 fills/orders/seen | FIXED-PENDING-REVIEW |
| `FR-002` | Preview 稳定快照 + 摘要；Commit 全量校验 | FIXED-PENDING-REVIEW |
| `FR-008` | 稳定排序累加 + bit 摘要；无 epsilon | FIXED-PENDING-REVIEW |
| `SRV-001` | `TRADING_ENV` 显式化；production 缺 DB/仓储/Halt 不可读 → 启动失败 | FIXED-PENDING-REVIEW |
| `SRV-002` | 启动恢复**门禁**已实现；恢复链本体未实现 → production 必然 fail-closed | ⚠️ 仍 OPEN（MT-P3-04） |

**证据（2026-10-30）**

- `cargo test`（真实 PG 17.11）：**477 passed / 1 ignored / 0 failed**（lib 454 + bin 4 + p0 18 + doctest 1）。
- `cargo clippy --all-targets`：exit 0；lib 21 warnings + 19 duplicates（基线，无新增）。
- `cargo clippy --all-targets -- -D warnings`：exit 101；**仅** 21 项既有 warning，被提升为 error。
- `cargo fmt --check`：exit 1；**72 hunk**（基线 73，净 −1，无新增；逐文件见报告 §6.1）。
- `git diff --check`：exit 0。
- `pytest`：环境失败（`initdb`），不记为通过。

**待裁决**

- `SR-002`（精度）在审查 §F 属 Batch 1，但执行指令 §3 未列 → 本次未改；需确认归属。
- `SRV-002` 恢复链依赖 **MT-P3-04（未批准）**；在其完成前 production 不得启动（预期行为）。


## 二-M、Round 08：六文件源码审查 Bugtracker（2026-11-07）

> **审查范围**：`fill_records.rs`、`service.rs`、`executor.rs`、`settlement_repo.rs`、`startup_gate.rs`、`server.rs`。
> **审查方式**：实际源码静态审查；**未重新运行测试**，不代表测试已通过。
> **当前状态**：🔴 **`LIVE NO-GO`**。
> **登记性质**：初始登记 26 项全部 `OPEN`；**Batch A（2026-11-07）** 后 7 项为 `FIXED_PENDING_REVIEW`、1 项 `BLOCKED`（见 §10），其余仍 `OPEN`；未关闭任何条目。
> **总任务清单**：`MASTER_TASKS.md` **§7.11**。
> **统计**：P0 **3** / P1 **15** / P2 **8** = **26**。

### 1. 状态定义

| 状态 | 含义 |
|---|---|
| `OPEN` | 已确认问题，尚未修复 |
| `IN_PROGRESS` | 正在整改 |
| `FIXED_PENDING_REVIEW` | 实施者报告已修复，待独立审查 |
| `VERIFIED` | 源码、测试及验收证据全部通过 |
| `BLOCKED` | 被外部依赖或环境阻塞 |
| `DEFERRED` | 经批准延后 |

> **不得**仅凭实施者报告将状态改为 `VERIFIED`。

### 2. P0 — 上线阻断（3 项，均 `OPEN`）

#### P0-01 — `AlreadyApplied` 未验证成交集合身份

- **Status**：`FIXED_PENDING_REVIEW`（Batch A / 2026-11-07）｜**Priority**：P0｜**Files**：`settlement_repo.rs`、`service.rs`
- **现象**：`AlreadyApplied` 主要比较 Settlement canonical fields / PnL，未完整验证本次请求与 DB 成交集合。
- **风险**：不同 fills 集合可能被识别为同一结算，导致 DB 与内存状态不一致。
- **修复要求**：
  - 建立稳定 Fill Set Digest；
  - 覆盖 `trade_id`、`order_id`、`side`、token、price、size、fee、`filled_at`；
  - `AlreadyApplied` 完整比较持久化成交集合；
  - 不一致 → `Conflict` / Halt；
  - 不得提交内存 Preview。
- **测试**：不同 `trade_id`、相同 PnL；同集合重试；DB 缺失成交；DB 多出成交；成交字段不一致。
- **验收证据**：`[ ]` 源码 diff｜`[ ]` 定向测试｜`[ ]` 并发/重放测试｜`[ ]` 独立复审

#### P0-02 — Server 未证明接入 FillWal

- **Status**：`IN_PROGRESS`（Batch B：装配/replay/挂载/门禁已实现；completeness reconciliation 与进程级启动测试未完成）｜**Priority**：P0｜**Files**：`server.rs`、`service.rs`、`startup_gate.rs`
- **现象**：Service 默认 `fill_wal=None`；Server 启动路径未证明完成 WAL 创建、replay、reconciliation 与挂载。
- **风险**：进程崩溃时可能丢失已处理但未持久化的成交事实。
- **修复要求**：Server 创建 FillWal → replay + validation → completeness reconciliation → `Service::set_fill_wal()` → 恢复完成后才允许 READY。
- **测试**：真实 Server 装配；WAL 初始化失败；replay 失败；数据损坏；reconciliation 失败；未挂载 WAL 时阻止生产成交处理。
- **验收证据**：`[ ]` Server 装配 diff｜`[ ]` 启动集成测试｜`[ ]` 故障注入测试｜`[ ]` 独立复审

#### P0-03 — 生产 `settlement_id` 来源未证明

- **Status**：`BLOCKED`（无生产事件源/样本可证明稳定唯一 `settlement_id`；见 Batch C 报告 §3）｜**Priority**：P0｜**Files**：`service.rs` + 生产事件源
- **现象**：Service 缺少 `settlement_id` 时会 fail-closed，但未证明生产事件源提供稳定、唯一、可重放 ID。
- **修复要求**：确认字段来源；明确唯一性范围；同一事件重放 ID 稳定；不同结算周期 ID 不同；提供真实事件样本。
- **测试**：同一事件重放；进程重启后重放；不同结算周期；缺失 ID。
- **验收证据**：`[ ]` 生产事件样本｜`[ ]` ID 生成规则｜`[ ]` 重放测试｜`[ ]` 独立复审

### 3. P1 — 必须整改（15 项，均 `OPEN`）

| ID | 文件 | 问题 | 整改 | Status |
|---|---|---|---|---|
| `P1-01` | `fill_records.rs`、`service.rs` | FillLedger 与 WAL 的成交字段来源不一致 | 统一规范化 `FillFact` | FIXED_PENDING_REVIEW |
| `P1-02` | `fill_records.rs`、`service.rs`、`settlement_repo.rs` | 手续费固定为 0 | 明确权威来源、maker/taker 口径、缺失处理 | **BLOCKED**（无生产样本/权威口径） |
| `P1-03` | `settlement_repo.rs` | `mark_retryable` 未检查 affected rows | 检查 UPDATE 行数 | FIXED_PENDING_REVIEW |
| `P1-04` | `settlement_repo.rs` | `halt_persisted` 写失败仅记录日志 | 返回持久化结果，区分内存 Halt 与 durable Halt | FIXED_PENDING_REVIEW |
| `P1-05` | `startup_gate.rs` | Startup Gate 未强制必需步骤 | required steps 内置，缺失按 `Unavailable` | FIXED_PENDING_REVIEW |
| `P1-06` | `fill_records.rs` | `known_trade_matches` 忽略 `filled_at` | 统一 Duplicate 判定字段 | FIXED_PENDING_REVIEW |
| `P1-07` | `fill_records.rs`、`service.rs`、`settlement_repo.rs` | 成交字段校验不足 | finite、正数、side、订单聚合一致性检查 | FIXED_PENDING_REVIEW（`compute_pnl` 未知 side 见 `P2-05`） |
| `P1-08` | `settlement_repo.rs` | `accounting_effects` 已存在时关联校验不足 | 完整校验 Settlement 行及 `accounting_effect_id` 关联 | FIXED_PENDING_REVIEW |
| `P1-09` | `settlement_repo.rs` | 重复 `trade_id` 字段比较不足 | 补齐 `limit_price`、`filled_at`、`fee_rate_bps` 等比较 | FIXED_PENDING_REVIEW |
| `P1-10` | `settlement_repo.rs` | `clear_halt` 恢复条件不足 | 恢复条件、授权和审计 | FIXED_PENDING_REVIEW |
| `P1-11` | `server.rs` | Secret 文件读取失败静默 fallback | 已配置但读取失败时必须失败 | FIXED_PENDING_REVIEW |
| `P1-12` | `server.rs` | Token Registry 读取失败可能空列表启动 | Poller 启用时 Registry 失败或为空必须阻止启动 | FIXED_PENDING_REVIEW |
| `P1-13` | `server.rs` | PostgreSQL 使用 `NoTls` | 确认部署网络；不可信网络启用 TLS 与证书校验 | **BLOCKED**（compose 无 PG 服务，拓扑未定义） |
| `P1-14` | `settlement_repo.rs` | 数值统一六位小数可能损失精度 | 按 price / size / fee / PnL 定义字段级精度 | FIXED_PENDING_REVIEW |
| `P1-15` | `executor.rs` | `cancel()` 可能取消已成交 Fill | 仅取消未成交剩余量；已成交保持 `Filled`；全仓搜索调用方 | FIXED_PENDING_REVIEW |

### 4. P2 — 次级整改（8 项，均 `OPEN`）

| ID | Status | 文件 | 问题 | 修复要求 |
|---|---|---|---|---|
| `P2-01` | FIXED_PENDING_REVIEW | `settlement_repo.rs` | `u64 as i64` | `try_from` |
| `P2-02` | FIXED_PENDING_REVIEW | `settlement_repo.rs` | `mark_failed` 未检查行数 | 检查 affected rows |
| `P2-03` | FIXED_PENDING_REVIEW | `settlement_repo.rs` | `requested_size`/`status` 语义 | 核对投影 |
| `P2-04` | FIXED_PENDING_REVIEW | `settlement_repo.rs` | `exchange_order_id` 核对不足 | 完整核对 |
| `P2-05` | FIXED_PENDING_REVIEW | `fill_records.rs` | 未知 side 返回 0 PnL | 显式错误 |
| `P2-06` | FIXED_PENDING_REVIEW | `fill_records.rs` | WAL replay 部分失败 | 明确失败语义 |
| `P2-07` | FIXED_PENDING_REVIEW | `fill_records.rs` | `apply_recovery` 返回数量 | 逐项结果 |
| `P2-08` | FIXED_PENDING_REVIEW | `executor.rs` | warmup 返回结果被忽略 | 明确门禁策略 |

### 5. 审查中已见的 Batch 1 源码改动（**不等于独立验证通过**）

- FillLedger 多状态共用写锁；
- 空 `trade_id` 拒绝；
- 相同 `trade_id` 同内容 `Duplicate`；
- 不同内容 `Conflict`；
- Preview 只读；
- Preview / Commit 校验成交快照身份；
- PostgreSQL 单事务写 effect、settlement、fills；
- COMMIT 错误按 `Ambiguous` 处理并查询状态；
- Service 内存提交失败后 Halt；
- 缺少 `settlement_id` 时拒绝结算；
- `TRADING_ENV` 未设置默认 Production；
- Production 缺 DB / Repo / Halt 可读性时阻止启动；
- WAL / Fill Projection / PnL / Settlement Recovery 未实现时拒绝 READY。

> 以上为**静态观察**，不作为任何条目的关闭依据。

### 6. 当前恢复门禁

以下步骤仍为 `Unavailable`：

- `fill_wal_replay`
- `fill_projection_recovery`
- `runtime_pnl_recovery`
- `settlement_recovery`

**结论**：Production 应拒绝 READY；**不得**将 `Unavailable` 人为改为 `Ok`。

### 7. 与既有 ID 的近似映射（不改变各自状态）

| 本节 | 既有条目 |
|---|---|
| `P0-01` | 新增（Batch 1 `FR-002`/`FR-008` 仅覆盖内存侧，**不等同**）；关联 `RV-001`/`RV-006` |
| `P0-02` | `SRV-002` 的真实实现（门禁已有，接线未做） |
| `P0-03` | `OBS-FILL-07` / POC-3 |
| `P1-02` | `OBS-FILL-04` |
| `P1-03` | `SR-007` |
| `P1-06` | Batch 1 引入的 `known_trade_matches` 取舍 |
| `P1-07` | `FR-006`/`FR-007` |
| `P1-08` | `SR-005` |
| `P1-09` | `SR-009` |
| `P1-10` | `SR-010` |
| `P1-11` | `SRV-006` |
| `P1-12` | `SRV-007` |
| `P1-14` | `SR-002` |
| `P2-01` | `SR-011` |
| `P2-02` | `SR-008` |
| `P2-05` | `FR-006` |
| `P2-07` | `SRV-009` |

> 映射仅为定位参考；两套编号分别计数，互不替代。

### 8. 验收证据记录模板（每个 Bug 修复后填写）

| 项目 | 证据 |
|---|---|
| 修改文件 | |
| Git commit | |
| 具体 diff | |
| 新增测试 | |
| 定向测试 | |
| `cargo test` | |
| `cargo clippy --all-targets` | |
| `cargo fmt --check` | |
| `git diff --check` | |
| Python `pytest` | |
| 独立复审结论 | |
| 最终状态 | |

### 9. 上线结论

当前：🔴 **`LIVE NO-GO`**。

所有 P0 必须关闭并具备独立验证证据。**不能**以“编译成功”“测试数量增加”或“实施者报告 FIXED”代替账务一致性与恢复链验证。

### 10. Batch A 执行记录（2026-11-07，实施者自证）

> 依据：六文件整改指令 §二 Batch A。报告：`docs/PHASE3_SIX_FILE_BATCH_A_REPORT_2026-11-07.md`。
> 状态为 `FIXED_PENDING_REVIEW`，**未** `VERIFIED`。

| 项 | 证据 |
|---|---|
| 修改文件 | 新增 `src/fast/fill_identity.rs`；修改 `fill_records.rs`、`settlement_repo.rs`、`service.rs`、`fast/mod.rs` |
| Git commit | **无**（未提交） |
| 具体 diff | 工作区 `git diff` + 未跟踪 `fill_identity.rs` |
| 新增测试 | `fill_identity` 6；`settlement_repo` +5；`fill_records` +2；`service` +1 |
| 定向测试 | `settlement_repo` 16 passed（真实 PG）；`fill_identity` 6；`fill_records` 29 |
| `cargo test` | **491 passed / 1 ignored**（lib 468 + bin 4 + p0 18 + doctest 1），exit 0 |
| `cargo clippy --all-targets` | exit 0；21 lib + 19 duplicates（基线） |
| `cargo fmt --check` | exit 1；**72 hunk**（与 Batch 1 结束态一致，无新增） |
| `git diff --check` | exit 0 |
| Python `pytest` | **BLOCKED**（`initdb` 环境失败，fixture ERROR） |
| 独立复审 | ⬜ 待办 |

**状态变更**

| ID | 状态 | 备注 |
|---|---|---|
| `P0-01` | `FIXED_PENDING_REVIEW` | **实现限制**：`fills` 无 `settlement_id` 列，按 `(account, token, status='settled', settled_at)` 关联；需强 FK 时另行批准 migration |
| `P1-01` | `FIXED_PENDING_REVIEW` | WAL 与 FillLedger 共用同一 `FillFact` |
| `P1-02` | **`BLOCKED`** | 无真实手续费样本/权威口径；未改 fee 语义 |
| `P1-06` | `FIXED_PENDING_REVIEW` | 预检与 `record` 统一含 `filled_at`；缺失交易所时间时复用首次值 |
| `P1-07` | `FIXED_PENDING_REVIEW` | `compute_pnl` 未知 side 仍返回 0 → `P2-05` |
| `P1-08` | `FIXED_PENDING_REVIEW` | settlement 行 + `accounting_effect_id` 校验 |
| `P1-09` | `FIXED_PENDING_REVIEW` | 增加 `limit_price` / `filled_at` / `fee_rate_bps` 冲突字段 |
| `P1-14` | `FIXED_PENDING_REVIEW` | 字段级 scale；**outcome 修正为 4dp**（`NUMERIC(6,4)`） |

**未开始**：`P0-02`（completeness/进程级测试）、`P0-03`（BLOCKED）、`P1-13`（BLOCKED）。

### 12. Batch C 执行记录（2026-11-07，实施者自证）

> 报告：`docs/PHASE3_SIX_FILE_BATCH_C_REPORT_2026-11-07.md`。

| 项 | 证据 |
|---|---|
| 修改文件 | `fill_records.rs`、`settlement_repo.rs`、`service.rs`、`executor.rs`、`startup_gate.rs` |
| Git commit | **无**（未提交） |
| 新增测试 | `fill_records` +4；`settlement_repo` +3；`startup_gate` +1；recovery 断言更新 |
| 定向测试 | `fill_records` 33；`settlement_repo` 21（真实 PG）；`startup_gate` 15 |
| `cargo test` | **508 passed / 1 ignored**（lib 484 + bin 5 + p0 18 + doctest 1），exit 0 |
| `cargo clippy --all-targets` | exit 0；21 + 19 duplicates（基线，无新增） |
| `cargo fmt --check` | exit 1；**72 hunk**（与 Batch B 一致，无新增） |
| `git diff --check` | exit 0 |
| Python `pytest` | **BLOCKED**（initdb 环境） |
| 独立复审 | ⬜ 待办 |

**状态变更**

| ID | 状态 | 备注 |
|---|---|---|
| `P1-15` | FIXED_PENDING_REVIEW | `cancel()` 只取消订单剩余；已成交 fill 保持 `Filled`；终态保护 |
| `P2-01` | FIXED_PENDING_REVIEW | `to_ts` / ts 比较使用 `try_from` |
| `P2-03` | FIXED_PENDING_REVIEW | 投影 `requested_size/status` 语义明确；满量 → `filled` |
| `P2-04` | FIXED_PENDING_REVIEW | 已有订单 `exchange_order_id` 一致性校验（空值可填） |
| `P2-05` | FIXED_PENDING_REVIEW | `compute_pnl` → `Result`；未知 side 显式错误；两阶段结算 |
| `P2-06` | FIXED_PENDING_REVIEW | 任一 WAL 存档损坏 → 整体失败（新增测试） |
| `P2-07` | FIXED_PENDING_REVIEW | `RecoveryApplyReport` 逐项 applied/skipped/failed；server 按失败 Halt/非 READY |
| `P2-08` | FIXED_PENDING_REVIEW | warmup 失败显式 `warn!`（可降级但可观测） |
| `P0-03` | **OPEN**（证据齐备 2026-11-30；T-11 待 DEC-0012 签署后实施） | 证据包 §2：双源事件 + 派生方案满足四项验收；样本一手补采中 |
| `P1-13` | **BLOCKED** | `docker-compose` 无 PG 服务，拓扑未定义；跨网需 TLS + 依赖/证书批准 |

**证据要点**

- `P0-03`：`mark_settled_with_identity` 无调用方；poller 无结算数据源；`settlement_id` 仅消费端使用。
- `P1-13`：compose 仅 `app` + `polymorph`，无 PostgreSQL；仓库无 TLS 依赖。


### 11. Batch B 执行记录（2026-11-07，实施者自证）

> 报告：`docs/PHASE3_SIX_FILE_BATCH_B_REPORT_2026-11-07.md`。

| 项 | 证据 |
|---|---|
| 修改文件 | `settlement_repo.rs`、`startup_gate.rs`、`service.rs`、`server.rs` |
| Git commit | **无**（未提交） |
| 新增测试 | `startup_gate` +4；`settlement_repo` +2；`service` +5；`server` 密码 5 项 |
| 定向测试 | `startup_gate` 14；`settlement_repo` 18（真实 PG）；`service` 全通过；bin 5 |
| `cargo test` | **503 passed / 1 ignored**（lib 479 + bin 5 + p0 18 + doctest 1），exit 0 |
| `cargo clippy --all-targets` | exit 0；21 + 19 duplicates（基线，无新增） |
| `cargo fmt --check` | exit 1；**72 hunk**（与 Batch A 一致，无新增） |
| `git diff --check` | exit 0 |
| Python `pytest` | **BLOCKED**（initdb 环境） |
| 独立复审 | ⬜ 待办 |

**状态变更**

| ID | 状态 | 备注 |
|---|---|---|
| `P1-03` | FIXED_PENDING_REVIEW | Missing → `NotFound`；ACCOUNTED 幂等 no-op；并发 0 行 → `NotFound` |
| `P1-04` | FIXED_PENDING_REVIEW | `halt_persisted` 返回 `HaltDurability`（MemoryAndDurable / MemoryOnly） |
| `P1-05` | FIXED_PENDING_REVIEW | `REQUIRED_STEPS` 内置；缺失/重复/未知/空 steps 均拒绝 |
| `P1-10` | FIXED_PENDING_REVIEW | `clear_halt(actor, reason, recovery_confirmed)` + `system_events` 审计 + 二次清除 no-op |
| `P1-11` | FIXED_PENDING_REVIEW | 已配置 secret 读取失败/为空 → 启动失败，仅未配置才 fallback |
| `P1-12` | FIXED_PENDING_REVIEW | Registry 失败/空 token → 启动失败 |
| `P2-02` | FIXED_PENDING_REVIEW | `mark_failed` 0 行 → `NotFound`；已有 effect → `Conflict` |
| `P0-02` | **IN_PROGRESS** | WAL open/replay/恢复/挂载/require_wal/门禁已实现；**completeness reconciliation 未接线**、**进程级启动测试缺失** |

**P0-02 未完成项**

1. completeness reconciliation 需交易所成交查询（`RemoteTrade` + 历史完整性），启动流程无该数据源 → `fill_wal_replay` 仍 `Unavailable`，production 继续 fail-closed。
2. `main` 依赖钱包/CLOB/凭证，无法进程级启动；现有测试覆盖 `main` 调用的同一装配函数，不等同进程级集成测试。
3. `P0-03`、`P1-13/15`、其余 P2 未开始。


### 13. Round 06 执行记录（2026-11-12，实施者自证）

> 报告：`docs/PHASE3_ROUND06_REPORT_2026-11-12.md`；Master Task：§7.11.14。
> 未提交；未标记 `VERIFIED`；`LIVE NO-GO` 不变。

| 项 | 证据 |
|---|---|
| 修改文件 | `fill_identity.rs`、`fill_records.rs`、`fill_wal.rs`、`settlement_repo.rs`、`service.rs`、`startup_gate.rs`、`server.rs` |
| Git commit | **无**（未提交） |
| 新增/更新测试 | Digest v2（分隔符/NULL/fee_rate）、WAL 幂等与冲突、FillRecord 完整身份、空 Preview fail-closed、同 token 单 settlement、Early/Recovery Gate |
| 定向测试 | `fill_identity` 8；`fill_records` 33；`fill_wal` 7；`settlement_repo` 20（真实 PG）；`startup_gate` 20 |
| `cargo test` | **518 passed / 1 ignored**（lib 494 + bin 5 + p0 18 + doctest 1），exit 0 |
| `cargo clippy --all-targets` | exit 0；21 + 19 duplicates（基线） |
| `cargo clippy -- -D warnings` | 101；仅 21 项既有 warning |
| `cargo fmt --check` | 1；**72 hunk**（基线，无新增） |
| `git diff --check` | 0 |
| Python `pytest` | **N/A**（未改 Python 契约；历史环境 BLOCKED） |
| 独立复审 | ⬜ 待办 |

**状态变更**

| ID | 状态 | 备注 |
|---|---|---|
| `P0-01` | FIXED_PENDING_REVIEW | Digest v2（长度前缀，NULL 与 0/空串区分）；`AlreadyApplied` 通过同事务 `pnl_records` 关联成交集合；空 Preview 不再直接成功。**关联设计需复审批准** |
| `P1-01` | FIXED_PENDING_REVIEW | `FillRecord` 保留 client/direction/fee_rate_bps；WAL 索引化幂等/冲突；服务 WAL-first |
| `P1-05` | FIXED_PENDING_REVIEW | Early Gate 只查基础设施；Recovery Gate 保留 REQUIRED_STEPS + `halted` |

**待审批 / 风险**

- `pnl_records`（审计表）用于 settlement↔fill 身份关联：若审查不接受，P0-01 应回退 BLOCKED，并改为审批 `fills.settlement_id` migration。
- 同 token 仅允许一个 `ACCOUNTED settlement_id`（新增守卫）。
- WAL `conflicts_with` 收紧（含 limit_price/filled_at/fee_rate_bps）；历史异常重复会 fail-closed。
- `P1-02`、`P0-02`、`P0-03`、`P1-13` 状态不变（BLOCKED / IN_PROGRESS）。

### 14. Round 07 资金安全整改执行记录（2026-11-17，实施者自证）

> 报告：`docs/PHASE3_ROUND07_IMPLEMENTATION_REPORT_2026-11-17.md`、`..._TEST_REPORT_...`、`..._FINANCIAL_INTEGRITY_IMPACT_...`、`..._BLOCKED_ITEMS_...`、`..._COMPLETE_GIT_DIFF_...`（均为 2026-11-17）。
> Master Task：§7.11.15。未提交；未标记 `VERIFIED`；`LIVE NO-GO` 不变。
> 开工前已核对分支/HEAD/工作区：`feature/trading-database` / `fe53960`，未覆盖任何未提交改动。

| 项 | 证据 |
|---|---|
| 修改文件 | `fill_records.rs`、`settlement_repo.rs`、`fill_identity.rs`、`fill_wal.rs`、`service.rs`、`startup_gate.rs`、`server.rs` |
| Git commit | **无**（未提交） |
| 本轮新增测试 | ① `test_verify_matches_wal_detects_set_differences`（Ledger/WAL 集合多/少/异事实 4 分支）；② `test_recovery_report_distinguishes_conflict`（同 `trade_id` 异事实 → Failed + Halt + 不覆盖原成交） |
| 定向测试 | `fill_identity` 8；`fill_records` 34；`fill_wal` 7；`settlement_repo` 20（真实 PG）；`startup_gate` 20；`recovery` 19（1 ignored） |
| `cargo test` | **520 passed / 1 ignored / 0 failed**（lib 496 + bin 5 + p0 18 + doctest 1），exit 0 |
| `cargo clippy --all-targets` | exit 0；21 + 19 duplicates（基线，无新增） |
| `cargo clippy -- -D warnings` | 101；仅 21 项既有 warning |
| `cargo fmt --check` | 1；**72 hunk**（与 Round 06 结束态一致，无新增） |
| `git diff --check` | 0 |
| Python `pytest` | **未运行**（本轮未改 Python 契约；历史环境 BLOCKED） |
| 独立复审 | ⬜ 待办 |

**本轮修复要点**

1. `P0-02`：启动恢复新增 `FillLedger::verify_matches_wal(facts)` —— replay 成功不再视为恢复完整，集合摘要不一致即 Halt / production 拒绝启动。
2. `P0-02`：`apply_recovery` 的 `MarkOrderFilled` 先用完整 `FillFact` + `known_trade_matches` 判 `Duplicate` / `Conflict`；`Conflict` → `Failed` + `halt_persisted`，不再降级为 `Skipped`。
3. `P1-01`：`rebuild_from_wal_facts` 改为 `FillRecord::from_fact`，恢复时保留 `client_order_id` / `direction` / `fee_rate_bps`（该缺陷由新增测试首次运行捕获）。

**状态变更**

| ID | 状态 | 备注 |
|---|---|---|
| `P0-01` | FIXED_PENDING_REVIEW | 维持 Round 06 结论；方案 A（`pnl_records` 关联）已经用户批准，仍待独立复审 |
| `P0-02` | **IN_PROGRESS** | 新增 WAL↔Ledger 集合核对与恢复冲突语义；**交易所 completeness reconciliation、真实进程 kill 注入仍 BLOCKED**（2026-11-30：证据包 §3 解除路径已定——data-api 分页对账 + paper+SIGKILL kill 测试，见 Round 09 T-10） |
| `P0-03` | **OPEN**（DEC-0012 v4.1 APPROVED；0006 预检已清零——空库重建 `trading` 库 2026-12-02 夜） | 剩余：① 0006 回滚演练（待 OpenCode 交付 0006 up/down）；② OpenCode 按 T-11 v4.1 实施 → 审计方复审 → CLOSED。一手样本补登前生产 flag 保持 OFF |
| `P1-01` | FIXED_PENDING_REVIEW | 新增恢复路径身份一致性；WAL-first；严格 `conflicts_with` |
| `P1-02` | **BLOCKED** | `fee=0` 未验证；无手续费权威口径与样本 |
| `P1-05` | FIXED_PENDING_REVIEW | Early/Recovery Gate 拆分；`halted` 阻断 READY |

**待审批 / 风险**

- `pnl_records` 承载 settlement↔fill 身份（方案 A）：若复审不接受，`P0-01` 回退 `BLOCKED` 并申请 `fills.settlement_id` migration。
- 同 token 单 `ACCOUNTED settlement_id` 为新增业务约束，需业务确认（重新挂牌/争议改判场景）。
- WAL 冲突口径收紧：历史“同 `trade_id` 异时间/异价格”数据会在 replay 时 fail-closed。
- `P0-02` 的“WAL 自洽”**不等于**“与交易所一致”；`service.rs` 的 broadcast `Lagged` 丢事件仅依赖订单/持仓对账，不能还原逐笔成交。

### 15. Round 07 独立审计 Finding 登记（2026-11-26，`CHANGES_REQUESTED`）

> 明细：`docs/PHASE3_ROUND07_FINDINGS.md`；审计报告：`docs/PHASE3_ROUND07_INDEPENDENT_AUDIT_REPORT.md`；
> 整改指令：`docs/PHASE3_ROUND07_OPENCODE_REMEDIATION.md`；任务登记：`MASTER_TASKS.md` §7.12。
> 基线：HEAD `6c4370d`。`LIVE = NO-GO` 不变；实施者不得自行标记 `VERIFIED`。

| Finding | 等级 | 状态 | 对应任务 / 既有项 |
|---|---|---|---|
| `R7-REV-001` 同 token 不同 sid 并发竞争（无 DB 串行化、无并发测试） | P0 | **FIXED_PENDING_REVIEW**（advisory lock + 唯一索引 + 3 个真实 PG 并发用例） | `T-01`（DEC-0010 已解锁） |
| `R7-REV-002` `feeRateBps` 已解析但被丢弃，`fee=0` 硬编码 | P1（实盘阻断） | **BLOCKED**（补强证据） | `P1-02` / `T-12` |
| `R7-REV-003` WAL append/fsync 失败仅内存 Halt | P1 | **FIXED_PENDING_REVIEW**（durable Halt + `MemoryOnly` → 生命周期层 fatal 退出 + sidecar；6 项验收） | `T-02` |
| `R7-REV-004` 轮转覆盖未投影归档；安全清理零调用 | P1 | **FIXED_PENDING_REVIEW**（饱和 fail-closed + 用例；自动清理仍待投影水位） | `T-03` |
| `R7-REV-005` `effect_identity` 用 `\|` 拼接、无字符集校验 | P2 | **FIXED_PENDING_REVIEW** | `T-06`（字符集校验 + 单测通过） |
| `R7-REV-006` DACL 损坏 + 整改未入库 | P0（治理） | **VERIFIED**（审计方 2026-11-26） | 4 文件终验一致；Round 06/07 已 commit |
| `R7-REV-007` 交易所完整性对账未接线 | P1（实盘阻断） | **OPEN / IN_PROGRESS** | `P0-02` / `T-10` |
| `R7-REV-008` FillProjection 冲突校验缺 4 字段 | P2 | **OPEN** | `T-07` |
| `R7-REV-009` `CHECKSUMS.txt` 与 0001 实际哈希不符 | P2 | **FIXED_PENDING_REVIEW** | `T-05`（6/6 对拍通过；库内占位 checksum 待版本化修复） |
| `R7-REV-010` `orders` 唯一键不含 `account_id` | P2 | **OPEN**（调查完成：源码 + 测试库结构证据；migration 0005 **未实施**，待 Human 批准） | `T-08`（见 `docs/PHASE3_ROUND08_T08_ORDERS_ACCOUNT_ISOLATION_2026-11-26.md`） |
| `R7-REV-011` 成交摄取挂在 `MARKET_EVENTS_ENABLED` 之后 | P1 | **OPEN** | `T-09` |
| `R7-REV-012` FillProjection `format!("{v:.6}")` 精度风险 | P1 / 待验证 | **FIXED_PENDING_REVIEW**（`num()` → `quantize`；8 类测试） | `T-04`（见 `docs/PHASE3_ROUND08_T04_IMPLEMENTATION_REPORT_2026-11-26.md`） |

**既有大项复核（审计方结论，不改状态）**

| 项 | 审计结论 |
|---|---|
| `P0-01` | 证据支持修复有效；终验对拍一致；仍待独立复审（实施者不升级） |
| `P0-02` | WAL↔Ledger 一致性已证实；交易所对账缺口由 `R7-REV-007` 证据化，维持 `IN_PROGRESS` |
| `P0-03` | `BLOCKED` 维持，声称属实 |
| `P1-01` | 证据支持修复有效 |
| `P1-02` | `BLOCKED` 维持；新增“有字段未接线”证据 |
| `P1-05` | fail-closed 证据成立 |
| `P1-13` | `BLOCKED` 维持 |
| 测试 520 passed | **待验证**（审计方未复跑；PG 测试静默 SKIP 需门禁化） |

**本轮（2026-11-26）实施者进展**

- 已产出：`docs/design/token_settlement_invariant.md`（T-00 证据与裁决请求）；DEC-0010 已由 Human 确认同 token 单结算不变量。
- `T-01`（**FIXED_PENDING_REVIEW**）：advisory lock（长度前缀锁键）+ `(account_id, token_id)` 唯一索引（migration 0004）+ 违例 → `Conflict`；3 个真实 PG 并发用例（双 sid 20 轮 / 同 sid 幂等 / 跨账户同 token）。
- `T-02`（**FIXED_PENDING_REVIEW**）：`MemoryOnly` → 进程级 fatal 信号；`server.rs` 生命周期层写 `halt_sidecar.json` 后 `exit(70)`；消费循环停止；6 项验收测试。
- `T-04`（**FIXED_PENDING_REVIEW**）：`num()` 统一 `quantize`（DEC-0008）；8 类测试含 PG 往返；不同原始事实不合并。
- `T-03`（**FIXED_PENDING_REVIEW**）：归档饱和 fail-closed；用例通过。
- `T-05`（**FIXED_PENDING_REVIEW**）：checksum 修正；8/8 对拍通过（含 0004）。
- `T-06`（**FIXED_PENDING_REVIEW**）：身份字段字符集校验；单测通过。
- `T-08`（**FIXED_PENDING_REVIEW**）：orders 账户隔离只读调查完成（源码 + 测试库证据）；0005 草案未实施，需 Human 批准。
- 未开始：`T-07`/`T-09`/`T-10`~`T-13`（未解锁或外部依赖）。
- 详细报告：`docs/PHASE3_ROUND08_T01_IMPLEMENTATION_REPORT_2026-11-26.md`、`..._T02_...`、`..._T04_...`。

**本轮静态检查与测试**

- `cargo test`（真实 PG 17.11）：**535 passed / 1 ignored**，exit 0。
- `cargo clippy --all-targets`：exit 0（lib 21 / lib-test 19 duplicates，基线无新增）。
- `cargo fmt --check`：72 hunk（本次触碰文件 0 新增）；`git diff --check` 0。
- `python db/tests/test_migration_checksums.py`：exit 0（8/8）。
- `python -m pytest -q`：**未运行**（Python 3.14 环境缺 pytest/psycopg2/testing.postgresql）。

### 16. Round 10 T12-06 一手采样 — 审计方独立复审登记（2026-12-04）

> 复审报告：`docs/PHASE3_ROUND10_T12_FIRSTHAND_REVIEW_2026-12-04.md`；被复审：`..._T12_FIRSTHAND_2026-12-04.md`（HEAD `56d5733`）。
> 审计方独立重跑 curl（代理 `127.0.0.1:7897`）+ 字段逐项核对 + `git show 1250970` + 源码核对。**一手证据成立；`LIVE = NO-GO` 不变；`P0-03` 不关闭。**

| Finding | 等级 | 状态 | 说明 |
|---|---|---|---|
| `T12-07` `state_sync.rs` 仍调 v1 `/positions` → 410 Gone | **P1（生产阻断）** | **CONFIRMED**（审计方独立复现 v1 410 / v2 200） | `state_sync.rs:419` `"{}/positions?user={}"`，`data_api_host` 默认 `https://data-api.polymarket.com`（server.rs:321）；`RemotePosition` 仍 camelCase（`conditionId/avgPrice/currentValue/cashPnl`）。迁移 v2 需 URL + envelope + snake_case + 字段重映射（`asset→token_id`、`size→current_size`、`cashPnl→realized/unrealized/total_pnl`）+ cursor |
| `T12-08` 负风险市场 `v2/resolutions.price` 非赢家源（UMA 索引编码） | **P1（实盘阻断，设计红线）** | **CONFIRMED** | 5 个 gamma 样本全为 neg_risk 输家（`outcomePrices=["0","1"]`）；`resolutions.price="0"` 非 0/1 结果。T12-03 适配器赢家只认 CLOB `winner` / v2 `final_price`；resolutions 仅取 `tx/log` 链上复核；负风险组内唯一 `final_price=1` |
| `T12-09` P1-02 手续费口径升级 | **P2** | **CONFIRMED** | `fees.md` 一手确认公式 + 舍入（5 位小数，min 0.00001 USDC）+ 仅 taker + 费率表；报告"舍入未确认"与样本矛盾。剩余：`base_fee=1000`↔`rate` 换算、`exponent` 精确公式、逐笔 fee 需按公式计算（API 无逐笔 fee 字段） |

**状态变更**

| ID | 状态 | 备注 |
|---|---|---|
| `P0-03` | **OPEN**（不变） | 一手样本已采齐（T12-06 通过复审）；仍待 T12-03 真实适配器 + T12-04 生产者接线 + G6 复审 + Human LIVE 放行 |
| `P1-02` | **BLOCKED → OPEN（口径已升级）** | 权威公式/舍入/费率已一手确认，可解"无权威口径"；实现前仍需 base_fee↔rate、exponent 支出样本对账 |
| 新增 `T12-07` | **OPEN（P1）** | 见上表；v1 已退役，生产对账现会 410 失败 |
| 新增 `T12-08` | **OPEN（P1）** | 并入 T12-03 设计红线 |
| 新增 `T12-09` | **OPEN（P2）** | 并入 P1-02 |

**既有大项复核（不改状态）**

| 项 | 审计结论 |
|---|---|
| `T12-05` `require_settlement_identity` | 🟢 属实；默认 false、非法值 fail-closed、开启后缺身份 `halt+IdentityUnavailable`（service.rs:745）；bin 单测 8 分支 |
| `T12-01` DSN 兼容 | 🟢 属实；`Config::options` 替代 `?options=` 字符串拼接；双格式测试 |
| `T12-02` Python 0006 | 🟢 属实；`test_trading_schema.py` 补 0006 |

### 17. GPT 审查文件（CHANGES_REQUESTED）— 审计方交叉复核（2026-12-04）

> GPT 对 OpenCode T12-06 报告给出 `CHANGES_REQUESTED` 整改指令（T12-06-A~E + T12-07/T12-10）。审计方**不采信 GPT 也不采信 OpenCode**，独立交叉复核后裁决如下。`LIVE = NO-GO` 不变。

#### 17.1 关键纠错 — GPT 手续费费率表错误（已独立确证）

- GPT 指令 2.1 声称官方费率为 `Crypto=0.07 / Finance=0.04 / Politics=0.04 / Mentions=0.04 / Tech=0.04 / Economics·Culture·Weather=0.05`，并要求追溯 OpenCode 报告的 `0.01`、标记 `SOURCE NOT VERIFIED`。
- **审计方实时抓取官方 `docs.polymarket.com/trading/fees.md`（快照 `docs/samples/fees_official_live_2026-12-04.md`，2026-12-04），逐项对拍：官方费率 = OpenCode 采样，14 行完全一致；GPT 声称的 11 项中 8 项错误，`0.07` 在任何官方页面均不存在，`0.04` 仅出现在永续（Perps）按 30 天量分档、非现货类别费率。**
- **裁决**：GPT 指令 2.1 **整条剔除**；OpenCode 报告的 `0.01` 来源可确证，`SOURCE NOT VERIFIED` 标记不适用。

#### 17.2 Finding 三方对齐（GPT 定级 vs 审计方定级 vs Human）

| Finding | GPT 定级 | 审计方定级 | Human 终审 | 说明 |
|---|---|---|---|---|
| `T12-07` state_sync v1 `/positions` | P1 | **P1** | 一致 | 审计方已源码固化：`:419` v1 调用、`server.rs:321` 默认无 `/v2`、`RemotePosition` camelCase（`:37-52`） |
| `T12-08` 负风险 winner 映射 | **P2** | **P1** | **P1（2026-12-04 拍板）** | 错误赢家→错误结算=资金损失，样本已实证 `neg_risk` price 非 0/1；并入 T12-03 设计红线 |
| `T12-09` / P1-02 手续费 | P2 / P1 | **P2 / P1** | 一致 | 口径已升级（§16）；GPT 的费率表错、但"公式/舍入/费率已权威确认"方向正确 |
| `T12-10` Positions 完整性 | P1（候选） | **P1（PROPOSED，情况 B）** | 维持 PROPOSED | 见 §17.3 源码事实 |
| `P0-02` | P0 OPEN | P0 OPEN | — | 一致 |
| `P0-03` | P0 OPEN | P0 OPEN | — | 一致 |

#### 17.3 T12-10 源码事实（审计方核查，判定「情况 B」）

| GPT 担忧 | 源码事实 | 判定 |
|---|---|---|
| 只读第一页 | `fetch_positions`（`state_sync.rs:412`）已实现 cursor 分页，`MAX_PAGINATION_PAGES=100` | 不成立 |
| 410 误解释为空仓位 | `!status().is_success()` → `Err`（`:430-437`，fail-closed） | 不成立 |
| cursor 未推进 / 超页 | 均有 fail-closed 保护（`:446-454`） | ✅ |
| dust(<0.1)/archived/inactive/resolved-but-unredeemed | 源码无处理，依赖 API 端默认过滤 | ⚠️ 设计风险 |
| 去重字段 | 用 v1 `asset`，v2 是 `token_id`，迁移必须改（`:449`） | 隐患 |
| 链上余额校验 | 无（已知 P0-02 缺口） | 已知 |

**裁决**：`T12-10` = **情况 B（设计风险，源码未证明实际影响）→ 维持 `PROPOSED`，不升级**。与 GPT 一致。

#### 17.4 状态变更

| ID | 状态 | 备注 |
|---|---|---|
| `T12-08` | **OPEN（P1）** | Human 2026-12-04 拍板 P1；GPT 原定 P2 已被审计方+Human 否决 |
| 新增 `T12-10` | **PROPOSED（P1 候选）** | 情况 B；待 v2 迁移后以真实 dust/archived/inactive 样本证实是否实际漏仓 |
| `P1-02` | **OPEN（P1）** | 维持；费率表已权威确证，剩余 base_fee↔rate、exponent 待支出样本 |
| `T12-07` | **OPEN（P1）** | 维持；v1 已退役，生产对账失效 |

**既有大项复核（不改状态）**：`P0-02` OPEN、`P0-03` OPEN、`LIVE = NO-GO`。

### 18. Round 10 T-13 执行记录（2026-12-04，OpenCode，文档/核查）

> 依据：`docs/PHASE3_ROUND10_T13_REMEDIATION_2026-12-04.md`（审计方交叉复核后下发）。
> 本轮**未修改生产代码、未迁移 v1、未实施 Adapter/Producer**；未标 `VERIFIED`。

**交付物**

| # | 文件 |
|---|---|
| 1 | `docs/PHASE3_ROUND10_T12_FIRSTHAND_2026-12-04.md`（T13-05 修订：三层证据/链上字段/边界测试/archive 措辞/positions 风险/手续费） |
| 2 | `docs/PHASE3_ROUND10_T13-01_DATA_API_V2_AUDIT_2026-12-04.md`（v1 全仓清单 + state_sync 调用链 + v2 迁移设计） |
| 3 | `docs/PHASE3_ROUND10_T13-04_POSITIONS_COMPLETENESS_2026-12-04.md`（A/B/C 分析） |
| 4 | `docs/PHASE3_ROUND10_T12-08_NEGRISK_REDLINE_2026-12-04.md`（T12-08 设计红线） |
| 5 | `docs/PHASE3_ROUND10_T13-03_FEES_REVISION_2026-12-04.md`（费率表/公式/舍入/未验证项） |

**状态（与 §16/§17 一致，不新增升级）**

| ID | 状态 |
|---|---|
| `T12-07` | **OPEN（P1，CONFIRMED）**；v1 迁移 **NOT AUTHORIZED** |
| `T12-08` | **OPEN（P1）**；Adapter 实施 **NOT AUTHORIZED** |
| `T12-09` / `P1-02` | **OPEN（P2/P1）**；费率/舍入已确证，`base_fee↔rate`、`exponent`、扣取方式仍待样本 |
| `T12-10` | **PROPOSED（P1 候选，情况 B）** |
| `P0-02` / `P0-03` | **OPEN** |
| Adapter / Producer / v1 迁移 / `SETTLEMENT_PRODUCER_ENABLED` | **未授权 / OFF** |
| `LIVE` | **NO-GO** |

**验证**

- 本轮无代码改动 → 未运行 `cargo test` / `clippy` / `pytest`（不伪造结果）；`git diff --check` = 0。
- 采样与复核记录见上述文档 §7 与 `docs/samples/`（原始样本保留，未删除/覆盖）。

**未验证事项（保持 OPEN）**：`base_fee=1000↔rate`、`feeSchedule.exponent`、BUY/SELL 扣取、maker rebate 入账、争议/改判/负风险多 outcome 样本、历史链上回执（archive）、v2 仓位完整性实测（dust/archived/redeemable）。

### 19. GPT 补充指令两个新线索 — 审计方独立实证（2026-12-04）

> GPT 复核后产出补充指令（撤销错误费率表 + 新增两个源码线索）。审计方不采信，独立实证如下。

#### 19.1 线索①：分页解析器不兼容 v2 嵌套 `pagination.next_cursor`（已实证）

- `parse_paginated`（`state_sync.rs:151-165`）先试 `PaginatedResponse<T>`，读**顶层** `p.next_cursor`（`:156`）。
- `PaginatedResponse<T>`（`:117-124`）：`next_cursor` 是**顶层**字段 `#[serde(default, rename="next_cursor", alias="nextCursor")]`。
- v2 实际响应 `next_cursor` **嵌套**在 `pagination.next_cursor`（见 `docs/samples/v2_positions.json`）。
- `RemotePosition`（`:37-52`）字段 camelCase（`asset`/`conditionId`/`avgPrice`/`currentValue`/`cashPnl`）vs v2 snake_case（`token_id`/`condition_id`/`avg_price`/`current_value`/`total_pnl`）——**完全不匹配**。
- **两种失败模式**：
  1. 仅改 URL（`/positions`→`/v2/positions`）不碰 DTO → `RemotePosition` 反序列化失败 → `parse_paginated` 返回 `Err`（fail-closed，功能失效但**不静默**）；
  2. 改了 DTO 字段映射、但**漏改分页结构** → `data` 解析成功、`next_cursor` 恒为 `None` → **静默只取第一页**（最危险：不报错但数据不全）。
- **结论**：T12-07 迁移方案必须**同时**覆盖 DTO 字段重映射 + 分页结构（顶层→嵌套 `pagination.next_cursor`），且需对「静默截断」加 fail-closed 断言（如 `has_more=true` 但 `next_cursor=None` 时应报错）。

#### 19.2 线索②：远端缺失仓位 → 本地清零链路已确凿（已实证）

- `build_recovery_plan`（`state_sync.rs:1100-1107`）第 3 段：本地有、远端无的非零仓位 → 生成 `RebuildPosition { qty: 0.0, notional: 0.0 }`。
- `apply_recovery`（`service.rs:1519-1526`）：`qty.abs() < 1e-9 && notional.abs() < 1e-9` → `rs.positions.remove(token_id)`（**删除本地仓位**）+ `re.sync_position(token_id, 0.0, 0.0)`（RiskEngine 同步清零）。
- **生产调用链确凿**：`server.rs:332/338`（启动时 `full_reconcile_with_recovery` → `apply_recovery`）、`server.rs:532/586`（后台对账循环）。
- **含义**：若 v2 `/v2/positions` 因 dust(<0.1)/archived/inactive/resolved-but-unredeemed 默认过滤**漏报**真实持仓，现有链路会**真实删除本地仓位**——不再是「抽象设计风险」，而是「有确凿代码路径的风险」。

#### 19.3 对 T12-07 / T12-10 的影响

| Finding | 影响 | 状态 |
|---|---|---|
| `T12-07` | 迁移方案新增硬要求：分页结构同步改造 + 静默截断 fail-closed 断言 | **OPEN（P1）不变** |
| `T12-10` | 清零链路源码确凿（build_recovery_plan→apply_recovery→positions.remove）；**唯一缺口 = 实证 v2 默认过滤会漏报真实持仓** | **PROPOSED 不变**，但风险强度从「抽象」升为「代码确凿，待 v2 行为触发实证」 |

**实证方向（送 OpenCode）**：用已知含 dust 仓位（<0.1 token）或 archived 市场仓位的账户，对拍 `/v2/positions` 返回值 vs CLOB/链上真实仓位，验证 v2 是否漏报；若漏报 → T12-10 升级为 C（已证实缺陷）。

### 20. Round 10 T-13 交付 — 审计方全量复审（2026-12-04）

> 复审报告：`docs/PHASE3_ROUND10_T13_REVIEW_2026-12-04.md`；被复审：OpenCode commit `c2c3974`（7 files +605/−1）。
> **总体：🟢 全部通过，交付质量高**；5 份文档结论与审计方独立实证一致；`LIVE = NO-GO` 不变。

- **git 真实性**：HEAD=`c2c3974`；审计方 4 文件（T12_FIRSTHAND_REVIEW/T13_GPT_REVIEW/T13_REMEDIATION/fees_official_live）均 `??` 未被 OpenCode 改动 ✓。
- **关键细节独立核实**：v2 请求参数名 = `cursor`（openapi 确认）；`include_archived`/`filter_type`/`filter_amount`/`status` 参数存在（佐证 B1/B2/B4）。
- **审计方新增确认 B9（`user` 参数语义）**：`server.rs:56` `WALLET_ADDRESS`（通常 EOA）→ `state_sync.rs:420` `user={wallet_address}`；v2 的 `user` 语义为 proxy wallet。**EOA≠proxy → 空集合 → 触发清零**。为 OpenCode 补充、审计方此前遗漏的实质风险（B 类，待部署配置实证）。
- **复审裁决**：T12-07 P1/OPEN（迁移方案完整，NOT AUTHORIZED）；T12-08 P1/OPEN（红线准确）；T12-09/P1-02 OPEN；T12-10 PROPOSED（新增 B9）；P0-02/P0-03 OPEN；LIVE NO-GO。
- **下一步缺口**：① T12-10 升级需「v2 漏报实测」或「EOA≠proxy 实证」；② P1-02 关闭需收费成交样本；③ 争议/改判/负风险多 outcome/WS 样本待采。

### 21. GPT 审查指令两处不精确 — 审计方交叉验证（2026-12-05）

> GPT 另出一份「WorkBuddy 独立审查任务」指令（T-13 文档整改验收），§E 手续费章节新增两条「已确认规则」。审计方独立抓官方文档核实，**两条均不精确**（一条币种错、一条推断当事实）。OpenCode 的 `T13-03` 文档本身正确，**不必改动**。

#### 21.1 ① Maker rebate 币种：pUSD，非 USDC

- GPT 写：「Maker rebate 按日以 **USDC** 支付，达到 $1 才发放」。
- 官方 `https://docs.polymarket.com/programs/maker-rebates.md` 原文：
  - `Earn daily pUSD rebates by providing liquidity on Polymarket`
  - `Paid daily in pUSD: Rebates are calculated and distributed every day.`
  - `A minimum accrued rebate of $1 pUSD is required for a payout.`
- **判定**：按日 ✓、$1 门槛 ✓；**币种错**（官方 `pUSD`，非 `USDC`）。

#### 21.2 ② BUY/SELL 扣取方式：官方无表述，推断当事实

- GPT 写：「BUY 方向以 shares 收取手续费；SELL 方向以 USDC 扣取手续费」。
- 官方 `https://docs.polymarket.com/trading/fees.md` 原文：
  - `fee = C × feeRate × p × (1 - p)`，`C = number of shares traded`、`p = price of the shares`；
  - `Taker fees are calculated in USDC and vary based on the share price.`
  - **全文无任何 BUY/SELL 分方向扣取表述**。
- 官方 `https://docs.polymarket.com/trading/place-orders.md:1191` 反而给出相反线索：
  - `A market BUY's amount is the pre-fee USD notional.`（BUY 的 amount 是扣费前 **USD** 名义额，非 shares）。
- **判定**：GPT 的「BUY 收 shares / SELL 收 USDC」**官方无出处**，且与 place-orders 表述矛盾 → 属**推断当事实**，应保持「待验证」。

#### 21.3 裁决与影响

| 项 | GPT 定性 | 审计方裁决 | OpenCode `T13-03` 现状 | 是否需要改 OpenCode |
|---|---|---|---|---|
| Maker rebate $1 门槛 + 按日 | 已确认（USDC） | 门槛/按日属实，**币种改 pUSD** | 「未确认」 | 否（未验证项保留） |
| BUY/SELL 扣取方式 | 已确认（shares/USDC） | **降回待验证**，官方无出处 | 「未确认」 | 否（原本就标未验证） |

- **状态不变**：`P1-02` 仍 OPEN；`BUY/SELL 扣取`、`base_fee↔rate`、`exponent`、`rebate 币种(pUSD)/时机` 仍待一手样本。
- **OpenCode `T13-03` 维持不变**（它正确地把这两项标为「未验证」，未被 GPT 带偏）。
- **治理记录**：GPT 两次「凭记忆/推断写已确认事实」（上次费率表 0.07/0.04，本次 pUSD→USDC + BUY/SELL 扣取）。交叉验证原则再次生效：三方任何一方结论均需独立抓官方原文复核。

### 22. Round 10 T-14 采集结果（2026-12-05，OpenCode，只读）

> 报告：`docs/PHASE3_ROUND10_T14_RESULTS_2026-12-05.md`；原始样本：`docs/samples/t14-*`。未改代码；未标 VERIFIED；`LIVE = NO-GO`。

| 项 | 判定 | 关键证据 |
|---|---|---|
| A4 proxy/EOA 语义 | **已证实**机制 | 链上 `owner(0x53dd…)=0x1937…`；`/v2/positions?user=proxy` 82 行（`has_more=false`），`user=EOA` 0 行 |
| A5 链上基准 | **已证实**已上报仓位一致；未证明全量 | 20/20 `balanceOf` 与 `current_size` 一致（v2 4dp 舍入，链上 6dp）；未枚举全量 token |
| B2 `base_fee↔rate` | **已证实不存在** `rate×1e5` | rate 0.01/0.05/0.25 的 `mbf/tbf` 均为 1000；`fd.rate` 正确 |
| B3 `exponent` | **已证实存在 e=2**；公式未证实 | 6 个 `crypto_fees`、rate 0.25、e=2 市场 |
| B5 逐笔 fee | **未证实** | 无 L2 凭据（环境/`.env` 均无），未认证请求 401 |
| C1 负风险赢家 | **已证实** | 组内唯一 Yes 赢家：CLOB winner=true ↔ final_price=1.0；`resolutions.price=1e18`（非 0/1） |
| C2 争议/改判 | **已证实历史争议≠当前未决**；当前未决待样本 | `umaResolutionStatuses` 含 disputed，但 `was_disputed=false`、status=resolved |
| C4 payouts | **已证实字段按类型不同** | native v2 `payouts=[1000000,0]`+`resolved_block`；v1_ctf `payouts=null` |

- **状态不变**：`T12-07` OPEN(P1)、`T12-08` OPEN(P1)、`T12-09/P1-02` OPEN、`T12-10` PROPOSED；`P0-02/P0-03` OPEN。
- **新增事实**：官方类别费率表**非穷尽**（存在 0.25/e2 的 `crypto_fees` 市场）；不得按类别表硬编码 fee。
- **未验证**：生产 `wallet_address` 是 proxy 还是 EOA；全量链上 token 枚举；`exponent` 公式；逐笔 fee；当前未决争议样本；archive 历史回执。

### 23. Round 10 T-14 第一批 — 审计方独立复审（2026-12-05）

> 报告：`docs/PHASE3_ROUND10_T14_REVIEW_2026-12-05.md`。被复审：OpenCode commit `e044e1a`（8 项：A4/A5/B2/B3/B5/C1/C2/C4）。
> **总体结论**：🟢 **8 项全部属实，3 个实质发现确认成立**，其中 2 项**推翻/修正了审计方此前的假设**。`LIVE = NO-GO` 不变。

#### 23.1 Git 真实性核验

- HEAD = `e044e1a` ✓；审计方 6 个未跟踪文件（`T14_SAMPLING`、`T13_REVIEW`、`fees_official_live` 等）均 `??` 未被改动 ✓。
- commit 含报告 + 30 样本（`t14-*`）+ 台账，**无 `.rs` 改动** ✓。

#### 23.2 三个实质发现（推翻/修正审计方此前结论）

**发现 1：`base_fee=1000` 是废弃固定字段，不能反推 rate（否证审计方假设）**
- 审计方此前在 T-14 采集指令 T14-B2 假设里写「疑似 `1000 = rate × 1e5`」（§16 仅记为「`base_fee↔rate` 待对账」中性表述，未作该换算断言）。
- OpenCode 实证：rate=0.01/0.05/0.25 三档 `maker_base_fee=taker_base_fee=1000` **恒等**。
- **权威费率在 CLOB `fd` 字段**（`fd.r`/`fd.e`/`fd.to`）；`base_fee↔rate` 换算**无需进行**，P1-02 费率来源应以 `feeSchedule.fd` 为准，废弃 `maker/taker_base_fee`。

**发现 2：官方类别费率表非穷尽，存在 rate=0.25 / exponent=2（新发现）**
- 6 个 `feeType=crypto_fees` 市场 `fd={"r":0.25,"e":2,"to":true}`。
- P1-02 费率**不能靠官方类别表硬编码**，必须逐市场读 `fd.r/e/to`；exponent 有 `=2` 的情况，公式不能只按 `e=1` 实现。

**发现 3：`resolutions.price` 是 UMA 1e18 标度定点数（修正「索引编码」表述）**
- 更准确：它是 **UMA 1e18 标度定点数**（`price=1e18` 表示 1.0；`reproposed="69"` 是原始整数）。
- T12-08 红线不变：`resolutions.price` **无论标度如何都不得直接当 0/1 winner**，赢家只认 CLOB `winner` / v2 `final_price`。

#### 23.3 状态更新

| Finding | 更新 |
|---|---|
| `T12-10` | B9（地址语义）从「设计风险」→「**已实证：地址传错会空集合**」；但「生产 `WALLET_ADDRESS` 实际传 EOA 还是 proxy」仍未证明 → **维持 PROPOSED**，风险强度提升 |
| `P1-02` | `base_fee↔rate` 待验证项**已否证解决**（base_fee 固定 1000，读 `fd`）；**新增**「费率表非穷尽，须逐市场读 `fd.r/e/to`」+「exponent=2 公式」两项 |
| `T12-08` | 补充「price 是 1e18 标度」表述修正；红线不变 |
| 其余 | T12-07/T12-09/P0-02/P0-03 不变；迁移/Adapter/接线 NOT AUTHORIZED；LIVE NO-GO |

#### 23.4 剩余风险 / 下一步

1. B5 逐笔 fee：待伯森先生提供 L2 凭据（或确认无逐笔 fee 字段，走 `fd`+公式兜底）。
2. C2 当前未决争议样本：仍缺（历史 disputed 已采集，当前未决 `reproposed_price≠price` 缺）。
3. A5 全量 token 枚举：需链上 `balanceOf` 全量枚举才能证明「缺失=漏报」。
4. P1-02 实现前置：确认逐笔 fee 来源（`fd`+公式）后，才能写手续费核算。
