# Phase 3 / Round 07 外部复审交接包（供 GPT 审核用）

- **交接日期**：2026-11-26
- **接收方**：外部审查 AI（GPT）——预期角色：交叉复审 + 争议裁决，非实施者
- **编制方**：WorkBuddy（旺财）——独立审计方，本轮审计判定 CHANGES_REQUESTED
- **项目**：Polymarket 天气预测市场量化交易系统 —— Phase 3 交易数据库 / Rust 执行层
- **本地路径**：`D:\WorkBuddyData\AI Weather`（分支 `feature/trading-database`，HEAD `6c4370d`）
- **全局判定**：**LIVE = NO-GO（维持，未变）**

> 阅读须知：本文档自包含，无需访问本地文件即可复审。所有行号均指真实源码。
> 实施者 = OpenCode；审计方 = WorkBuddy（本文档编制者，已对全部源码直读/终验）。

---

## 1. 治理框架（复审必须遵守的规则）

来源：`AGENTS.md` + `docs/CODE_REVIEW_STANDARD.md` + `BUG_TRACKER.md`

1. **三重证据**：源码证据 + 测试证据 + 路径证据，缺一不可。
2. **六态状态机**：OPEN → IN_PROGRESS → FIXED_PENDING_REVIEW → VERIFIED → BLOCKED / CLOSED；VERIFIED 与 CLOSED 只能由**非实施者**判定。
3. **修复实施者唯一**：OpenCode 是唯一工程实施者；GPT/Gemini/WorkBuddy 仅审查与裁决。
4. **红线**：任何提交/复审不得把 FIXED_PENDING_REVIEW 写成 VERIFIED（除非三证据齐全且由非实施者判定）；不得借 commit 关闭 Finding。
5. **P0/P1/P2 判据**：P0 = 资金损失/重复入账/审计链受损；P1 = 实盘阻断的资金完整性缺口；P2 = 一致性/治理缺口。

---

## 2. 当前状态快照（2026-11-26 实测）

| 项 | 值 |
|---|---|
| 分支 / HEAD | `feature/trading-database` / `6c4370d` |
| 与 origin 关系 | 领先 12 commit（含 5 个 Round 05 存量 + 今日 7 个），**未推送** |
| 工作区 | `git status` 清零（今日完成 Round 06/07 全量入库） |
| 构建检查 | `cargo check --workspace --all-targets` exit 0（仅既有 21 项基线 warnings） |
| 测试报告（实施者声称，审计方未复跑） | 520 passed / 1 ignored（真实 PG @127.0.0.1:55433，PostgreSQL 17.11）；pytest 未运行 |
| 台账状态 | FIXED_PENDING_REVIEW 22 / IN_PROGRESS 1 / BLOCKED 3 / VERIFIED 1（R7-REV-006） |
| LIVE 判定 | **NO-GO** |

### 今日 7 个 commit（按序）

```text
baafa6e feat(db): 迁移 0002/0003（Settlement D1 + Fill Projection）+ CHECKSUMS + schema 并发测试
a692590 fix(p3): Round 06/07 资金安全整改——P0-01/P0-02/P1-01/P1-05 Rust 源码入库（16 文件，+8938/-448）
92d0cb5 docs(m2): BUG_TRACKER/MASTER_TASKS 台账 + 设计文档
c47b593 docs(p3): Round 06/07 实施/测试/资金影响/BLOCKED/完整 diff 交付文档
90bed15 docs(p3): 历史批次审查/实施文档归档（14 份）
9efbef1 docs(audit): Round 07 独立第三方源码审计交付（5 份）+ 状态交接包
6c4370d docs(audit): M-R7-002 验收登记——R7-REV-006 判定 VERIFIED
```

---

## 3. Round 06/07 整改内容（实施者产出，审计方已核实）

### 3.1 新增核心模块（6 个新文件，全部今日入库）

| 文件 | 行数 | 职责 | 对应项 |
|---|---|---|---|
| `src/fast/fill_identity.rs` | 387 | Digest v2 成交集合摘要：**长度前缀编码**（`"FILLS"|version:u16|count:u32|每字段 len:u32+bytes`），CanonicalFill 12 字段，NULL/空串严格区分，quantize half-away-from-zero + 1e12 守卫 | P0-01 |
| `src/fast/fill_wal.rs` | 959 | FillWAL：JSONL + SHA-256 校验 + fsync + 事实索引幂等 append，失败回滚 set_len | P0-02 / P1-01 |
| `src/fast/settlement_repo.rs` | 2267 | 结算 D1 事务（settlements+accounting_effects+pnl_records 同事务）、方案 A 审计关联、token 守卫、幂等/冲突/Ambiguous 语义 | P0-01 / P1-03/04/07~10/14 |
| `src/fast/startup_gate.rs` | 663 | Early Gate（仅基础设施）/ Recovery Gate（REQUIRED_STEPS 5 项）分离；未实现步骤显式 Unavailable | P1-05 |
| `src/fast/fill_projection.rs` | 540 | FillProjection PG 投影（**生产未接线**，MT-P3-04） | P0-02 组成 |
| `src/fast/pg_test_support.rs` | 42 | 真实 PG 测试 schema 初始化 | 测试设施 |

### 3.2 Digest v2 与方案 A（两个需外部裁决的设计决策）

**决策 ① —— Digest v2 编码**：成交集合摘要放弃分隔符拼接，改长度前缀编码；版本号（u16=2）写入哈希输入。身份字段 12 个：trade_id/order_id/client_order_id/direction/token_id/side/limit_price/filled_price/size/fee/fee_rate_bps/filled_at。测试覆盖：字段逐一敏感性、分隔符碰撞（`"x|y"`）、NULL/空串区分、重复 trade_id 拒绝。

**决策 ② —— 方案 A（已获用户批准，但待外部复审确认合法性）**：`fills` 表无 `settlement_id` 列（Schema v3.1 冻结，不加列不迁移），改用审计表 `pnl_records(pnl_type='realized_fill', settlement_id, fill_id)` 在同一 D1 事务内建立 settlement↔fill 关联；`AlreadyApplied` 时用该关联反查 DB 已持久化成交集合，与请求集合做 Digest 全量比较，不一致 → Conflict。

### 3.3 既有项修复要点（审计方直读证实）

- **P0-01 空 Preview fail-closed**：空 Preview → `preview_settled()` 复核 → DB ACCOUNTED 且内存无事实 → Conflict + Halt（service.rs:918-939, 779-789）。
- **P0-02 WAL↔Ledger 一致**：`verify_matches_wal` 启动接线（server.rs:156），不一致 → Halt / production 拒绝启动。
- **P1-01 身份贯穿**：`fact_mismatches` 全字段 bit 级比较（fill_records.rs:902-938）。
- **P1-05 production fail-closed**：`recovery_steps()` 中 `fill_projection_recovery` / `runtime_pnl_recovery` / `settlement_recovery` 三项**恒 Unavailable**（startup_gate.rs:281-292）→ production 启动必被 Recovery Gate 拒绝（当前无法进入 READY，正确的 fail-closed）。

---

## 4. 独立审计结论（2026-11-26，WorkBuddy）

**最终判定：CHANGES_REQUESTED；LIVE = NO-GO 维持。实施者无虚报，但 11 项新 Finding 成立。**

| ID | 严重度 | 状态 | 一句话结论 |
|---|---|---|---|
| R7-REV-001 | **P0** | OPEN | 同 token 双 settlement_id 守护为事务内 check-then-act SELECT（settlement_repo.rs:190-208，无 FOR UPDATE/advisory lock），DB 无 `(account_id, token_id)` 唯一约束；**并发双 settlement_id 测试全仓缺失**（现有并发测试均为同一 settlement_id） |
| R7-REV-002 | P1（实盘阻断） | BLOCKED | `feeRateBps` 解析层可得（market_events.rs:224-225）却被 TradeEvent 构造丢弃（:483-497），`fee: 0.0` 硬编码（service.rs:1178-1179）→ 净 PnL 系统性高估 |
| R7-REV-003 | P1 | OPEN | WAL append/fsync 失败路径仅**内存** halt（service.rs:1198-1208），非 Conflict 路径不调 `halt_persisted`；重启后 Halt 丢失、该笔成交永久缺失 |
| R7-REV-004 | P1 | OPEN | WAL 轮转饱和后无条件覆盖最旧归档、不查投影水位（fill_wal.rs:589-632）；`cleanup_projected_archives` 生产零调用 → 未投影事实可被轮转丢弃 |
| R7-REV-005 | P2 | OPEN | `effect_identity()` 用 `|` 拼接 + sha256 截断（settlement_repo.rs:1034-1045），与 Digest v2 编码原则不一致，无字符集校验/碰撞测试 |
| R7-REV-006 | P0（基础设施） | **VERIFIED（2026-11-26）** | ~~4 文件 DACL 损坏 + 全部未提交~~ → 已修复 + 直读终验对拍差异为零 + 7 commit 入库（三证据齐全，非实施者判定） |
| R7-REV-007 | P1 | OPEN | `reconcile_token_completeness` 实现完整但**生产零调用**（fill_wal.rs:704-769，仅测试调用）；`Lagged(n)` 丢事件仅靠不还原逐笔成交的 StateSync 兜底（service.rs:1603-1608） |
| R7-REV-008 | P2 | OPEN | fill_projection 已存在 fill 冲突校验仅比较 8 字段（:290-348），缺 limit_price/fee_rate_bps/direction/filled_at（settlement 路径比较 11 字段，两条路径口径不一致） |
| R7-REV-009 | P2 | OPEN | CHECKSUMS.txt 中 `0001_init.up.sql` 登记值（7aacb461…）与实际 SHA-256（e1402c25…）不符；其余 5 文件吻合（已排除 EOL 干扰，git hash-object 对拍） |
| R7-REV-010 | P2 | OPEN | `orders` 唯一键 `(platform, client_order_id)` 不含 account_id（0001:182）+ 投影 ON CONFLICT 同键 → 跨账户同 client_order_id 会挂错订单；orders 无多账户测试 |
| R7-REV-011 | P2 | OPEN | 成交摄取整链路挂在非默认开关 `MARKET_EVENTS_ENABLED=1` 之后（server.rs:669-742）；生产漏配 → 无成交入账（30s StateSync 只对订单/持仓） |

**观察项（未单列）**：`limit_price` 回退成交价参与身份（service.rs:1162-1166，恢复期可能 WAL Conflict，fail-closed 方向）；`quantize` f64 ≥9×10⁹ 超 2^53 精度（守卫 1e12 偏宽，理论性）；`settlement_digest` 失败回退 `"invalid"` 哨兵（不可达路径）。

### 4.1 DACL 事件与终验（R7-REV-006 升 VERIFIED 的依据）

审计期间 4 个核心文件（fill_identity/settlement_repo/startup_gate/pg_test_support）Windows DACL 损坏不可读，经实施者 `COMPLETE_GIT_DIFF §2.4` 整文件归档旁路完成初审；随后用户管理员执行 takeown/icacls 修复，审计方 4 文件全文直读终验，**与归档结论逐项对拍差异为零**（token 守卫 :190-208、linked-count :378-396、effect_identity :1034-1045、REQUIRED_STEPS 3 项恒 Unavailable、Digest v2 编码与测试全部吻合）。另核实 `validate_request`（:859-876）前置校验 client_order_id/direction，`ensure_fill_settled` 的 `unwrap()`（:1053-1054）有前置保证，未升 Finding。

---

## 5. 四大 BLOCKED 项（外部无法解，需上游/用户输入）

| ID | 缺口 | 解除条件 |
|---|---|---|
| P0-02（部分） | 交易所 completeness reconciliation 无只读成交流水 API/凭证/历史窗口保证；OS 级 kill 注入未做（生产二进制依赖钱包私钥无法启动） | 只读 API + 历史窗口保证 + 可启动测试环境 |
| P0-03 | 生产端无 `settlement_id` 字段/样本/生产者；`mark_settled` 固定 None（market_events.rs:706-712） | 上游字段 + 样本 + 唯一性/重放语义 |
| P1-02 | 无手续费权威口径（maker/taker、计费基数、精度、返佣） | 费率来源 + 口径 + 样本 + 缺失策略 |
| P1-13 | `NoTls` 硬编码（fill_projection.rs:16,106、settlement_repo.rs:141-144）；docker-compose 无 PG 服务 | 网络拓扑 + 证书 + 依赖批准 |

---

## 6. 请 GPT 裁决的争议清单（本轮复审核心诉求）

按影响排序，每项给出双方立场：

**Q1（最高优先）方案 A 合法性**：用审计表 `pnl_records` 承载 settlement↔fill 身份关联（同一 D1 事务写入 + `AlreadyApplied` 全量 Digest 反查），是否可接受？
- 支持方（实施者）：不改冻结 Schema；事务内原子；`uq_pnl_fill` 部分唯一索引（WHERE fill_id IS NOT NULL）兜底重复。
- 质疑方（审计方）：审计表承担业务语义；`linked-count` 校验 `count(*)==1` 依赖同事务可见性，若未来有非 settlement 路径写 `realized_fill` 会误伤；备选方案 B 是 migration 加 `fills.settlement_id`（SQL 草案已在 BLOCKED_ITEMS §1.5，未执行）。
- 裁决选项：维持 A / 切换 B / A+补充约束。

**Q2「同 token 单结算」业务假设**：代码强制同一 token 仅一个 ACCOUNTED settlement_id（:188-208 守卫）。是否存在"重新挂牌 / 争议改判 / 分批结算"等合法多结算场景？若有，守卫会错误拒绝合法结算。

**Q3 R7-REV-001 整改方案选型**：数据库级串行化用哪个？(a) 部分唯一索引 `uq_accounting_effects_token ON accounting_effects(account_id, token_id) WHERE ...`（现有 PK 是 (account_id, settlement_id)，需新索引）；(b) advisory lock（`pg_advisory_xact_lock(hashtext(account_id||token_id))`）；(c) 事务内 `SELECT ... FOR UPDATE` 锁 settlements 行。审计方倾向 (a)+(b) 组合；请评估。

**Q4 R7-REV-005 effect_identity 是否需要升级到长度前缀编码**：`|` 拼接的 6 个输入中 3 个数值字段 + account_id/settlement_id/token_id（hex/uuid 类），实际碰撞空间极小。审计方判 P2 仅因"与 Digest v2 原则不一致 + 无测试"。是否值得投入？（审计方建议随 T-04 顺手加字符集校验 + 碰撞测试，不强制改编码。）

**Q5 R7-REV-010 orders 唯一键**：改 `(platform, account_id, client_order_id)` 需 migration 0005（锁表风险低，orders 当前数据量小）。是否批准？不改的话多账户隔离依赖应用层，风险接受度？

**Q6 R7-REV-011 MARKET_EVENTS_ENABLED 默认值**：治理裁决——production 默认开启（代码改动）还是维持显式配置 + 部署清单强制检查（文档约束）？

**Q7 WAL 口径收紧副作用确认**：历史"同 trade_id 异时间/异价格"数据在 replay 时会 fail-closed（conflicts_with bit 级比较）。确认接受该行为（宁可拒绝启动也不静默合并）？

---

## 7. 复审操作建议

1. 若认可审计结论 → 回复各 Q1-Q7 裁决 + 对 CHANGES_REQUESTED 判定的异议（如有）。
2. 若发现审计误报 → 指出具体 Finding ID + 推理依据（可要求补充行号/代码段，编制方可提供任意源码片段）。
3. 裁决后流程：裁决进入 DECISIONS.md → OpenCode 按 `OPENCODE_REMEDIATION §0`（T-01: R7-REV-001 → T-02: R7-REV-003 → T-03: R7-REV-004 → T-04: R7-REV-009/005 → T-05: R7-REV-008/010 → T-06: R7-REV-011）实施 → 审计方复审。
4. 测试复验：GPT 如需测试证据，可要求审计方在下一轮复跑 `cargo test`（本轮按用户指示未跑，520 passed 为实施者自报，全部记"待验证"）。

— 编制：旺财（WorkBuddy），2026-11-26。审计报告原文：`docs/PHASE3_ROUND07_INDEPENDENT_AUDIT_REPORT.md` / `_FINDINGS.md`（均已入库 9efbef1）。
