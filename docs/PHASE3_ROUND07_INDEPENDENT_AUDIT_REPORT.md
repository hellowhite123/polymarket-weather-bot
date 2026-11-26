# Phase 3 / Round 07 独立源码审计总报告

- **审计性质**：独立第三方代码审查（Independent Code Review）
- **审计者**：WorkBuddy（旺财）——独立审查方，不引用 OpenCode 自评作为通过依据
- **审计日期**：2026-11-26（同日完成 DACL 修复后的终验补录，见 §2 与 FINDINGS R7-REV-006）
- **审计对象**：`D:\WorkBuddyData\AI Weather`（本机真实工作区）
- **实施者**：OpenCode
- **最终判定**：**CHANGES_REQUESTED**
- **实盘判定**：**`LIVE = NO-GO`（维持，不变）**

---

## 1. 审计范围与版本

| 项 | 实测值 |
|---|---|
| 分支 | `feature/trading-database` |
| HEAD | `fe53960d232ac9b1738d68a75f48ccf31cc8708c`（2026-10-19 提交） |
| 与 origin 关系 | 领先 5 提交、落后 0 |
| 工作区 | 16 个已跟踪修改 + 30 个未跟踪文件，**Round 06/07 全部整改未提交** |
| 最近代码修改 | `service.rs` 2026-11-17 21:00:12（与状态包声称一致，无报告后漂移） |
| 审计输入 | 5 份 Round 07 材料（2026-11-17）+ `PHASE3_STATUS_PACKET_2026-11-22.md` + 治理文件（AGENTS.md / CODE_REVIEW_STANDARD.md / BUG_TRACKER.md / MASTER_TASKS.md）全部存在 |

**版本一致性**：Round 07 实施报告声称的分支/HEAD 与实际 `git rev-parse` 完全一致。

## 2. 审计方法与证据通道

1. **直接读取**：`fill_wal.rs`（959 行，全文）、`fill_records.rs`（1783 行，全文）、`fill_projection.rs`（540 行，全文）、`service.rs`（4698 行，定向精读成交/结算/恢复/消费路径）、`server.rs`（833 行全文）、`executor.rs` / `market_events.rs` / `order_state.rs` / `mod.rs`（定向）、`db/migrations/*`（全文）、`db/tests/test_trading_schema.py`（并发与 D1 测试段）、`0001_init.up.sql`（约束段全文）。
2. **旁路读取（降级证据）**：`fill_identity.rs`、`settlement_repo.rs`、`startup_gate.rs` 三个文件 **DACL 损坏、任何工具均无法读取**（连 `icacls` 都报拒绝访问）。审计经由 `docs/PHASE3_ROUND07_COMPLETE_GIT_DIFF_2026-11-17.md` §2.4 的**整文件归档内容**完成，并以文件 mtime（2026-11-12，早于归档生成时间 11-17、此后无改动）交叉验证归档与当前文件的一致性。**此通道证据等级低于直接源码读取**，终验待 DACL 修复后补做（见 Finding R7-REV-006）。**【终验更新 2026-11-26】用户已用管理员 takeown/icacls 修复 DACL，4 文件全部恢复可读并完成直读终验，与旁路归档结论逐项对拍一致（关键结论：token 守卫 :190-208、linked-count :378-396、effect_identity :1034-1045、REQUIRED_STEPS 3 项恒 Unavailable、Digest v2 编码与 quantize 测试全部吻合）——旁路通道证据等级限制解除。**
3. **调用链核查**：`reconcile_token_completeness` / `cleanup_projected_archives` / `verify_matches_wal` / `FillProjectionRepo::project` / `halt_persisted` 等关键函数在全仓的生产调用点逐一 grep 定位。
4. **测试核验**：按审计委托方指示，**本轮未实际运行任何测试命令**。测试报告（520 passed / 1 ignored、clippy 21 warnings 基线、fmt 72 hunk）一律按"待验证"处理，不作为 VERIFIED 依据。
5. **独立校验**：Migration CHECKSUMS 逐文件 SHA-256 复算（6 个文件中 5 个吻合、1 个不吻合，见 Finding R7-REV-009）。

## 3. 总体结论

**真正修复且证据充分的（推荐进入"待终验 VERIFIED"）**：

| 项 | 独立证据 |
|---|---|
| P0-01 Digest v2 | 长度前缀编码（`fill_identity.rs`）+ 碰撞/NULL/fee_rate 测试齐全（证据通道：diff 归档 + 2026-11-26 直读终验，对拍一致） |
| P0-01 方案 A 关联 | 同一 D1 事务写 `pnl_records`；`validate_already_applied` 全量集合摘要比较；关联缺失/额外/字段差异 → Conflict（diff 归档 + 直读终验，对拍一致） |
| P0-01 空 Preview fail-closed | `service.rs:918-939` 空 Preview → `preview_settled` 复核 → `settle_without_pending_fills`（DB ACCOUNTED 且内存无事实 → Conflict + Halt，service.rs:779-789）——直接源码证实 |
| P0-02 WAL 幂等/冲突/恢复核对 | `fill_wal.rs` 事实索引 + fsync 失败回滚；`verify_matches_wal` 于 `server.rs:156` 启动接线；`FillRecord::from_fact` 全字段保留——直接源码证实 |
| P1-01 身份贯穿 | `fact_mismatches` 全字段 bit 级比较（fill_records.rs:902-938）；`conflicts_with` 同口径（fill_wal.rs:101-163）——直接源码证实 |
| P1-05 Recovery Gate | `REQUIRED_STEPS` 5 项中 `fill_projection_recovery`/`runtime_pnl_recovery`/`settlement_recovery` 恒为 Unavailable（startup_gate.rs，直读终验 2026-11-26：recovery_steps() :281-292，测试 `current_recovery_steps_block_production` 断言 blockers=3）+ `server.rs:450-470` production 必拒——**production 当前无法进入 READY，fail-closed 无绕过路径** |

**虚报或声称与事实不符的**：未发现" FIXED 谎报"。实施报告对缺口（投影未接线、对账未接、kill 测试未做、pytest 未跑）的登记与源码事实一致——如实，但按标准仍为 FIXED_PENDING_REVIEW，**无一项可标 VERIFIED**（三证据中"测试证据"本轮未独立复跑；原"3 个核心文件证据通道降级"限制已于 2026-11-26 终验解除）。

**仍存在的实质问题**：见 §4 与 `PHASE3_ROUND07_FINDINGS.md`（11 项新 Finding）。

## 4. Finding 摘要（详见 FINDINGS 文件）

| ID | 严重度 | 状态 | 一句话结论 |
|---|---|---|---|
| R7-REV-001 | **P0** | **VERIFIED（2026-11-26 夜，T-01）** | advisory lock（锁键长度前缀）+ migration 0004 唯一约束 + 双 sid N=20 并发测试；审计方独立复跑 5 passed；生产部署前置：历史预检/锁窗口/回滚演练 |
| R7-REV-002 | P1（实盘阻断） | BLOCKED | `feeRateBps` 在解析层可得却被 TradeEvent 转换丢弃（market_events.rs:483-497），`fee: 0.0` 硬编码；P1-02 维持 BLOCKED 且证据更实 |
| R7-REV-003 | P1 | **VERIFIED（2026-11-26 夜，T-02）** | DEC-0007 两层保护完整落地：fatal 信号底层无 exit、生命周期层 sidecar+exit(70)；独立复跑 5 passed |
| R7-REV-004 | P1 | **VERIFIED（2026-11-26 晚）** | 轮转饱和 fail-closed 拒写（fill_wal.rs:603-614），独立复跑测试通过；残余清理接线归 MT-P3-04 |
| R7-REV-005 | P2 | **VERIFIED（2026-11-26 晚）** | 字符集校验 + 5 反例测试（T-06），独立复跑通过；编码风格差异按原建议接受 |
| R7-REV-006 | **P0（审计基础设施）** | VERIFIED（2026-11-26） | DACL 已修复 + 直读终验对拍一致 + Round 06/07 已分 6 个 commit 入库（baafa6e…9efbef1，git status 清零，cargo check exit 0）——三证据齐全，审计方判定 |
| R7-REV-007 | P1 | OPEN | `reconcile_token_completeness` 仅测试调用、生产零接线；`Lagged(n)` 丢弃事件仅靠不还原逐笔成交的 StateSync 兜底（P0-02 完整性缺口的直接证据链） |
| R7-REV-008 | P2 | OPEN | `fill_projection.rs` 已存在 fill 的冲突校验不比较 `limit_price`/`fee_rate_bps`/`direction`/`filled_at`（settlement 路径比较 11 字段，投影路径仅 8） |
| R7-REV-009 | P2 | **VERIFIED（2026-11-26 晚）** | 登记值已修正为 e1402c25…（审计方独立复算一致）+ 纯标准库对拍脚本 6/6 |
| R7-REV-010 | P2 | OPEN | `orders` 唯一键 `(platform, client_order_id)` 不含 `account_id`（0001:182）+ 投影 ON CONFLICT 同键（跨账户同 client_order_id 会挂错订单）；多账户测试覆盖 orders 缺失 |
| R7-REV-011 | P2 | OPEN | 成交摄取整链路挂在非默认开关 `MARKET_EVENTS_ENABLED=1` 之后（server.rs:669-742）；生产漏配 → 无成交入账（30s StateSync 只对订单/持仓） |
| R7-REV-012 | P2 | **VERIFIED（2026-11-26 夜，T-04）** | num() 复用 quantize + 前置核实 6 项 + 8 类测试含 PG 往返；独立复跑 9 passed |
| R7-REV-013 | P2 | OPEN | 投影并发测试间歇性 `orders upsert db error`（4 全量 1 败），根因未定位；投影接线前必须定位 |

另记录观察项（不单列 Finding）：`limit_price` 回退成交价参与身份字段（service.rs:1162-1166）可能导致恢复期 WAL Conflict（fail-closed 方向，可用性损失）；`quantize` f64 乘法在 ≥9×10⁹ 超出 2^53 精度（守卫上限 1e12 偏宽，理论性）；`settlement_digest` 失败回退 `"invalid"` 哨兵值与真实摘要可能误比较（不可达路径）。

## 5. 资金风险判定

| 风险 | 本轮独立评估 | 依据 |
|---|---|---|
| 同一成交重复入账 | **低**（WAL 索引 + Ledger 原子幂等 + uq_pnl_fill） | 直接源码 |
| 同 token 重复结算 | **中**（应用层 check-then-act；DB 无 token 级约束；并发测试缺失） | R7-REV-001 |
| 漏记成交（WAL 失败/丢事件/崩溃） | **中高**（fail 路径 Halt 不持久 + 无交易所对账兜底） | R7-REV-003 / 007 |
| 手续费缺失致净 PnL 高估 | **高（未变，BLOCKED）** | R7-REV-002 |
| 结算身份不可证明 | **高（未变，BLOCKED）** | P0-03 维持 |
| 恢复不完整即 READY | **低**（Recovery Gate fail-closed 已证实） | 直接源码 |
| 轮转丢未投影 WAL 事实 | **低-中**（需 32×64MB 成交量才触发，但违反红线） | R7-REV-004 |

## 6. 测试情况

- 本轮按委托方指示**未运行任何测试命令**：cargo test / clippy / fmt / pytest / git diff --check 均为**待验证**。
- 测试报告声称 520 passed / 1 ignored（真实 PG @127.0.0.1:55433）；其中 `test_verify_matches_wal_detects_set_differences` 曾先失败后修复（真实缺陷暴露记录，可信度较高）。
- 测试覆盖缺口（源码级确认）：**R7-REV-001 要求的并发双 settlement_id 测试不存在**；`pg_test_support` 相关测试在 `TRADING_DATABASE_URL` 缺失时静默 SKIP（fill_projection.rs:404-407 等模式）——CI 无 PG 时会静默缩水，需在验收门禁中强制"跳过=失败"。
- pytest 未运行（实施报告已如实标注）。

## 7. LIVE 判定

**`LIVE = NO-GO`（维持）**。理由链：

1. R7-REV-001 为 P0 级 OPEN（并发结算守护未经数据库级串行化证实、必需测试缺失）。
2. 四大阻断项未解除：P0-02（交易所 completeness reconciliation 零接线，R7-REV-007 实证）、P0-03（settlement_id 无上游来源）、P1-02（手续费，且发现字段在解析层可得而被丢弃）、P1-13（`NoTls` 硬编码于 `fill_projection.rs:16,106` 与 settlement_repo）。
3. R7-REV-003/004 为资金事实恢复路径的 fail-closed 缺口。
4. R7-REV-006：核心资金安全代码仍不受版本控制（DACL 已修复、终验完成；Round 06/07 未提交 Git 维持）。
5. 本轮未独立复跑任何测试。

**下一轮最小整改顺序**：见 `PHASE3_ROUND07_OPENCODE_REMEDIATION.md` §0。

## 8. 与实施者报告的差异清单

| 实施者声称 | 独立审计结果 |
|---|---|
| P0-01 FIXED_PENDING_REVIEW | **属实**，证据充分（3 个核心文件旁路通道已由 2026-11-26 直读终验收讫，对拍一致） |
| P0-02 IN_PROGRESS（reconciliation BLOCKED） | **属实**（R7-REV-007 给出更硬的证据：函数生产零调用） |
| P0-03 BLOCKED | **属实**（mark_settled 固定 None，market_events.rs:706-712） |
| P1-02 BLOCKED | **属实 + 新证据**（feeRateBps 解析后被丢弃，R7-REV-002） |
| P1-05 FIXED_PENDING_REVIEW | **属实**（production 无法 READY，fail-closed 证实） |
| 测试 520 passed | **待验证**（本轮未复跑；PG 测试静默 SKIP 风险需门禁化） |
| "FillWAL 归档轮转与安全清理"（fill_wal 测试存在） | **测试存在但生产行为有缺口**（R7-REV-004：轮转不查水位、安全清理无人调用） |
| 报告称 fill_wal.rs 931 行 | 实测 959 行（文档行数统计误差，非实质问题） |
| CHECKSUMS.txt 已登记 | **0001 校验和不符**（R7-REV-009） |

— 审计者：旺财（WorkBuddy），2026-11-26
