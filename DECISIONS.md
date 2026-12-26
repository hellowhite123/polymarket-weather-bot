# DECISIONS.md

**正式决策日志。** 已正式决策的问题，任何 AI 不得重复讨论，除非出现新证据（协议 §21）。

---

## 一、已批准决策（Approved）

### DEC-0001 — BUY_NO 的 Token 路由

- **Decision**: `BUY_NO` 使用 `no_token_id` + `Side::Buy`。
- **Reason**: YES 与 NO 是独立的 outcome token，各按自有 token_id 下单。
- **Rejected**: `BUY_NO = SELL_YES`。
- **Approved**: Human + GPT + Gemini

### DEC-0002 — gRPC 方向映射

- **Decision**: `BUY_YES → Side::Buy`，`BUY_NO → Side::Sell`。
- **Reason**: Rust 执行层 `Side` 枚举与 CLOB 下单语义对齐。
- **Approved**: 项目技术约定（执行层实现）

### DEC-0003 — 链与资产

- **Decision**: `chain_id = 137`（Polygon PoS），结算资产为 USDC。
- **Reason**: Polymarket 仅接受 Polygon PoS 主网 USDC，资金存 Profile（Gnosis Safe），签名由 EOA 完成。
- **Approved**: 平台约束

### DEC-0004 — Polymarket base64 编码变体

- **Decision**: 一律使用 **URL-safe base64 且带 padding**（`URL_SAFE`，非 `URL_SAFE_NO_PAD`）。
- **Reason**: 官方 rs-clob-client 的 L1/L2 签名密钥解码、签名输出编码均遵循此约定；用错变体导致 401。
- **Approved**: 官方 SDK 对齐 + 官方测试向量验证

### DEC-0005 — L1 EIP-712 domain 结构

- **Decision**: domain 类型串使用带 `address verifyingContract` 的 **4 字段** 结构。
- **Reason**: 与 alloy/官方 SDK 的 domain separator 编码严格一致，3 字段版本导致 400。
- **Approved**: 官方 SDK 对齐

### DEC-0006 — Kelly 仓位系数

- **Decision**: `b = (1-price)/price`（BUY_YES），`kelly_fraction = 0.25`。
- **Reason**: 防方差爆炸，保留安全边际。
- **Approved**: 策略层约定

### DEC-0007 — WAL 失败时 durable Halt 落库失败的处置（T-02 / R7-REV-003 收尾）

- **Decision**: `halt_persisted` 返回 `MemoryOnly`（持久化 Halt 写库失败）时，**进程必须停止**——fail-closed。经 GPT 交叉复审（2026-11-26 晚）细化为**两层保护**：
  1. **进程层**：MemoryOnly 升级为**进程级致命故障**，由服务主生命周期管理层负责——停止消费、关闭交易入口、触发受控进程退出、保留故障日志。**禁止在底层库中直接 `std::process::exit()`**（fatal error 向上传播）；
  2. **启动层**：重启后必须重新通过完整 Recovery Gate；在交易所完整性对账（P0-02）未解决前，**不得自动解除隔离**——人工恢复机制独立保留。
  3. 退出前 best-effort 写本地 sidecar 痕迹文件（`halt_sidecar.json`，含 trade_id/原因/时间戳）作为第三重证据。
- **Reason**: 内存 Halt 进程退出即消失；仅依赖启动检查也不可靠（本次 Halt 可能未落盘）。进程退出阻止当前进程继续犯错，但不能证明重启后数据完整——两层缺一不可。资金审计链完整性优先于进程可用性。
- **Rejected**: 仅内存 Halt + 继续运行；仅启动门禁兜底；底层库直接 exit。
- **状态裁决（GPT）**：R7-REV-003 维持 **IN_PROGRESS**；补完以上行为 + 6 项验收测试后才可进 FIXED_PENDING_REVIEW。
- **Approved**: WorkBuddy 初裁 + GPT 交叉复审强化（2026-11-26）+ **Human 追认（2026-11-26，伯森先生；有异议以 Human 裁决为准）**

### DEC-0008 — 成交金额投影规范化统一为 quantize（T-04 / R7-REV-012）

- **Decision**: 所有持久化路径（WAL Digest / settlement 校验 / fill_projection 投影）的金额文本规范化**统一使用 `fill_identity::quantize`（half-away-from-zero）**；`fill_projection` 的 `num()` 改为复用 quantize，不再使用 `format!("{:.6}")`（half-even）。GPT 交叉复审批准方案 A，但附加**实施前置核实清单**：quantize 缩放因子与有效精度、负数舍入、最大/最小边界、1e12 guard 适用范围、PG Numeric 列实际 precision/scale、f64→十进制文本精度损失。
- **必须增加的测试**：正负 half-way 边界 / 六位以上小数 / 0.0000005 极小值 / 1e12 guard 边界 / 超 guard 明确拒绝 / **PG 写入读取往返** / Digest 与 Projection 同输入一致 / 不同原始事实不得因舍入相同被错误合并。
- **红线**：规范化精度不得超过 PG 实际存储能力；列精度不足须先提迁移方案，不得静默舍入。
- **Reason**: 0.1234565 / 0.0000005 下两种舍入结果不同，分歧会进入事实比较与幂等判定 → 恢复路径 Conflict+Halt。同一成交事实必须在 Digest/WAL/Projection/Settlement 间保持统一数值语义。
- **Rejected**: 方案 B（交给 PG 舍入）——比较发生在 Rust 侧规范化文本上，PG 内部精度不改变 Rust 侧分歧；简单复制 quantize 进 num() 不算完成（须先核实边界）。
- **状态裁决（GPT）**：以 **R7-REV-012** 登记（OPEN），完成源码整改 + 真实 PG 往返 + 边界测试后才可进 FIXED_PENDING_REVIEW。
- **Approved**: WorkBuddy 初裁 + GPT 交叉复审强化（2026-11-26）+ **Human 追认（2026-11-26，伯森先生）**

### DEC-0009 — T-00 同 Token 单结算业务不变量（T-01 前置）

- **Decision**: 维持 **BLOCKED**——现有材料不足以证明 `(account_id, token_id) → 一个 ACCOUNTED settlement_id` 是正确的业务不变量。**暂不批准 T-01 实施数据库唯一约束**。证据到位前：不加全局唯一约束、不放宽现有守卫、不合并不同 Settlement ID、不伪造 Settlement ID、不把 advisory lock 的加入视为不变量已成立。允许开展不改变业务语义的技术调查与测试框架准备。
- **需要的证据清单**：Market/Condition/Token 映射（一个 Token 是否始终对应一个结算对象）；正常 Settlement 样本；争议/改判样本；分批结算样本；重放样本（ID 稳定性）；多账户样本。
- **Q5 方向性意见（GPT）**：orders 唯一键应为 `(platform, account_id, client_order_id)`——属订单身份隔离问题，与同 Token 单结算假设分离，可独立开展历史重复调查 / 外键与 UPSERT 路径检查 / Migration 0005 设计 / 多账户测试设计；实际迁移须完整检查所有订单查询、投影和引用路径。
- **Approved**: GPT 复审裁决（2026-11-26）+ **Human 追认（2026-11-26，伯森先生）**

### DEC-0010 — 同 Token 单结算业务不变量：Human 确认，T-01 全量解锁

- **Decision**: Human（伯森先生，2026-11-26）书面确认：**同一 `(account_id, token_id)` 只允许一个 ACCOUNTED settlement_id** 为业务不变量——不存在重新挂牌 / 争议改判 / 分批结算等合法多结算场景（无上游书面反证，以本确认为准）。T-01 解除 BLOCKED，按 GPT Q3 认可的技术方案全量实施：
  1. transaction-level advisory lock，全结算写入路径采用**一致锁键与锁协议**（锁键 = hash(account_id, token_id)，`pg_advisory_xact_lock`）；
  2. 数据库唯一约束作为**最终防线**：`uq_accounting_effects_account_token ON accounting_effects(account_id, token_id)`（部分索引，视语义定 WHERE 子句），migration 0004 + CHECKSUMS 登记；
  3. **真实 PostgreSQL 双 settlement_id 并发测试**先行（恰一 Applied、另一 Conflict），通过后再应用唯一约束；
  4. 现有 token 守卫 check-then-act 保留（防御纵深，advisory lock 兜并发、唯一约束兜一切）。
- **Reason**: T-00 证据来源不可得（无交易所上游文档/样本渠道）；Human 作为业务责任方确认不变量；技术方案满足 DEC-0009 的全部前提（不变量确认 + 一致锁协议 + 约束粒度一致 + 真实并发测试）。
- **Rejected**: 维持 BLOCKED 无限期等待上游证据；只加 advisory lock 不加唯一约束（放弃最终防线）。
- **生效条件**: 双 sid 并发测试在真实 PG 通过 + 审计方复审通过后，R7-REV-001 方可 VERIFIED；LIVE 判定不因本决策单独改变。
- **Approved**: Human 裁决（2026-11-26，最终裁决）+ GPT 技术方案背书

### DEC-0011 — migration 0005：orders 唯一键加 account_id（Human 批准，预检+演练先行）

- **Decision**: Human（伯森先生，2026-11-26 夜）批准 migration 0005：`uq_orders_platform_client` → `uq_orders_platform_account_client (platform, account_id, client_order_id)`；两处 `ON CONFLICT` 同步三列化；多账户测试补齐。**生产执行门禁**：生产库重复预检（同测试库 SQL）必须在生产迁移前运行并清零。
- **预检与回滚演练（审计方在测试库执行，2026-11-26 夜，先于实施）**：现有重复 0、跨账户冲突 0、空/NULL 0；单事务内 `DROP CONSTRAINT + CREATE UNIQUE INDEX(3列)` 原子换约束成功；新索引放行跨账户同 client_order_id、拒绝同账户重复（23505）；ROLLBACK 后旧约束恢复、零残留。**模式已验证，OpenCode 按此实施**（详见 `docs/PHASE3_ROUND08_TASKS_2026-11-26.md` §7）。
- **Rejected**: 直接改 0001 约束（已应用迁移冻结）；只加索引不 drop 旧约束（两个唯一约束并存会让 ON CONFLICT 二义）。
- **Approved**: Human 批准（2026-11-26 夜）+ 审计方演练证据

### DEC-0012 — settlement_id 派生方案（v4.1，**Human 追认 APPROVED**）

- **状态**：`APPROVED`（2026-12-02 夜，Human 伯森先生追认）。**裁决链**：WorkBuddy 初裁（v1 草案）→ GPT 三轮设计复审 + 一轮方案审查（均 `CHANGES_REQUESTED`，逐轮闭环 v2 → v3 → v4 → v4.1）→ Human 追认（采纳审计方建议，方案层 P0 全部正面闭环后免第四轮直接签署；残余风险由实施复审兜底）。
- **生效边界**：身份派生设计即刻生效；**生产写入路径仍受两道门禁**——① migration 0006 生产预检（`db/production_precheck_0006.sql`）清零 + 审计方回滚演练；② OpenCode 按 T-11 v4.1 实施后审计方独立复审。一手样本补登前 paper 可测、生产 feature flag 保持 OFF。
- **根因改造（v3 起）**：settlement_id 降级为派生标识；**逻辑结算身份 = `(account_id, condition_id)`**（v4 修正：winner 不是身份的组成部分，而是身份建立时确定的**不可变结果**）。
- **v4 修正 1 — 逻辑唯一键（DEC12-005，P0）**：唯一索引 `uq_settlements_account_condition(account_id, condition_id)`。同 (account, condition) 重放同 winner → 幂等返回既有 sid；同 (account, condition) 不同 winner → Conflict + Halt。GPT 三轮指出 v3 三列键允许同 condition 不同 winner 并存两行——v4 修正；跨账户 winner 冲突由 condition_resolutions 全局拦截。
- **v4 修正 2 — uint256 边界（Q2-001）**：去前导零后**字符串比较**——长度 <78 通过、>78 拒绝、=78 与最大值字典序比较 `115792089237316195423570985008687907853269984665640564039457584007913129639935`，大于即拒；原始输入上限 128 字节。
- **v4 修正 3 — ver 编码（Q2-002）**：`ver` 固定为 ASCII `"PMSET1"`，恰 6 字节、无 NUL/换行/BOM；与 DB 固定映射：`"PMSET1"` ↔ `id_algo_version = 1`（代码常量 + migration 注释）；文档版本（v4）与算法版本正交。
- **v4 修正 4 — 字段规范补全（Q2 其他）**：condition_id 仅 ASCII、拒绝前后空格、拒绝 Unicode hex、至多一个可选 `0x`/`0X` 前缀、去前缀后恰 64 hex；winning_asset_id 仅 ASCII 0-9、拒绝 `+`/`-`/小数/科学计数法。
- **v4 修正 5 — 身份解析原子化（Q3-003/Q4-001）**：get-or-create 单语句 CTE：`INSERT ... ON CONFLICT (account_id, condition_id) DO NOTHING RETURNING ...` UNION `SELECT ... WHERE (account_id, condition_id)=($1,$2)`，同事务返回既有行并**比对 winner**：一致→幂等返回既有 sid；不同→Conflict+Halt。**禁止 `ON CONFLICT DO UPDATE` 覆盖 winner**；命中其他唯一约束识别为异常路径，不得当作幂等重放。
- **v4 修正 6 — condition 级最终性（DEC12-004/007，Q4 全套）**：
  - `condition_resolutions` 主键升级为 `(chain_id, protocol, condition_id)`（Q4-004；当前范围 polygon + polymarket-clob 常量写入，未来多链身份域已明确）；
  - 并发原子性：同 get-or-create 模式，冲突读既有行比对 winner，不同则 Halt + 保留双方证据；最终行**不可覆盖**；
  - 失败语义红线：ws 断线→保留候选重连补取；gamma 超时→退避重试不结算；**链上 RPC 不可用→不写最终结果，绝不退化为"两 API 一致即放行"**；两 API 不一致→暂停该市场；链上与 API 不一致→Halt+留证；终态后相同结果→幂等；终态后不同 winner→Halt+人工；
  - 证据持久化：新增**追加式** `condition_resolution_events`（只插不改；chain_id/合约地址/condition_id/tx_hash/区块高度/区块哈希/log_index/核验时间/最终性判断依据/CLOB 原始事件/gamma 原始响应/链上证据）；`condition_resolutions.raw_evidence JSONB` 仅作摘要。
- **v4 修正 7 — migration 0006 策略（DEC12-006，expand-contract）**：① 先加可空列；② 回填（**生产库结算表预期零行**——LIVE=NO-GO 未上线，须预检证实；非零则逐行人工核对、禁止猜测填充）；③ 重复逻辑身份与冲突 winner 预检；④ 双版本共存测试（先部署新代码再收紧约束）；⑤ 置 NOT NULL + 建唯一索引；⑥ 备份 + 回滚演练 + 迁移后核验；⑦ 禁止旧版本程序写入无身份列数据。
- **事件源（三层）**：CLOB `market_resolved`（opt-in，实时）+ gamma-api（补漏/交叉）+ 链上最终状态（权威核验）；不采用先到先得。
- **最终性状态机**：争议中/提议变化=候选，不产生结算事实；与已持久化结果冲突→Halt+人工冲正，禁止自动第二笔、禁止改写历史 PnL。
- **勘误**：初版将 0004 索引误述为三列；实际两列 `uq_accounting_effects_account_token(account_id, token_id)`（`0004_account_token_unique.up.sql:8-9`）+ token 守卫查其他 sid（`settlement_repo.rs:207-225`）+ 23505→Conflict（`:336-341`）+ 双 sid N=20 并发测试（`:1581-1654`）。GPT 三轮维持"暂定勘误、待源码独立复核"，维持勘误结论。
- **依据**：`docs/PHASE3_P0-02_P0-03_EVIDENCE_2026-11-30.md` §7/§8；实施指令 `docs/PHASE3_ROUND09_T11_V4_PLAN_2026-11-30.md`。
- **分层门禁**：设计方向有条件认可 → 测试代码可写 → paper 接入待一手样本 → 真实 Settlement / 生产 Feature Flag / P0-03 解除均不批准。
- **实施门禁**：migration 0006 先经审计方生产预检 + 回滚演练（同 0005 模式）；T-11 按 v4 实施，审计方独立复审。
- **实施门禁（签署后仍须满足）**：migration 0006 生产预检（`db/production_precheck_0006.sql`）清零 + 审计方回滚演练 → OpenCode 按 T-11 v4.1 实施 → 审计方独立复审（diff + 独立复跑 + 复算）→ P0-03 方可关 CLOSED。
- **版本四分法（T11-GPT-006，2026-12-02 补）**：① DEC 文档版本（v4/v4.1…，论证迭代，不影响身份）；② 编码格式版本 `ver` 字符串（当前 `"PMSET1"`，6 字节 ASCII）；③ Settlement ID 算法版本（当前 `1`）；④ DB 字段 `id_algo_version`。**固定映射**：`"PMSET1"` ↔ `1`，写为代码常量 + migration 注释；DEC 文档升版**不得**改变既有 settlement_id 身份；编码格式升级（→`"PMSET2"`）才 bump ③④，且仅影响新逻辑键（§v4 修正 1 机制天然阻断旧键重派生）。
- **chain 范围（T11-GPT-007，2026-12-02 补）**：`condition_resolutions.chain_id` 用 **BIGINT**；DEC-0012 适用范围明确为 **Polygon（chain_id=137）单链 + Polymarket CLOB 单协议**；未来多链/多协议扩展须新 migration 并升级主键语义，不得声称通用多链。
- **实施指令**：T-11 v4.1（`docs/PHASE3_ROUND09_T11_V4_PLAN_2026-11-30.md`，2026-12-02 闭环 GPT 方案审查 T11-GPT-001~009：废弃 get-or-create CTE 改显式锁定流程、down.sql 数据保护门禁、追加式权限层 REVOKE+触发器、事务边界与 Halt 独立持久化、预检 SQL、版本四分法、chain_id BIGINT、证据字段规范、全量测试锚点）；生产预检 SQL `db/production_precheck_0006.sql`。

---

## 二、技术约定（已生效，待正式批准归档）

以下为项目现行技术约定，已在代码中落地，建议经 Human 确认后升格为正式决策：

| ID | 约定 | 说明 |
|----|------|------|
| C-001 | 滑点定义 | `|成交价 - 下单价| / 下单价`（始终 ≥0）；手续费 `fee_rate_bps` 默认 0 |
| C-002 | Welford 在线算法 | 滚动 μ/σ，O(1) 内存 |
| C-003 | IQR 离群点检测 | 仅用于温度；降水是零膨胀分布，不适用 IQR |
| C-004 | 临近修正时间权重 | `1 - hours_to_deadline/window`，距截止 <0.5h 置信度衰减 |
| C-005 | 临近修正信号有效期 | 30 分钟（vs 预报偏差策略 5 分钟） |
| C-006 | 历史统计混合权重 | `max(0.15, min(0.85, 1 - lead_hours/200))`，信号有效期 1 小时 |
| C-007 | 风控两阶段 | 预检（熔断/结算/亏损）→ 仓位 → 后检（仓位/暴露） |
| C-008 | 仓位硬限制 | 时间窗口 2h + 3 级熔断 + UMA 争议 + Gas 保护 |
| C-009 | Python pb2 包内导入 | 重新生成后 `import polymarket_pb2` 改为 `from . import polymarket_pb2` |

---

## 决策编号规则

`DEC-XXXX` 为正式批准决策；`C-XXX` 为技术约定（候选）。新决策按顺序递增编号，记录 Decision / Reason / Rejected / Approved 四要素。

---

## 三、DEC-0013 — 工业化验收基线（APPROVED — 2026-12-12 Human 追认）

- **Decision**: 采用「3 条立册 + 2 条引用补丁 + 10 条 PROPOSED 挂起」三层结构，不把 15 条验收目标静默定级为正式决策。
  - **立册（3 条）**：
    - **D-02 风险预算**：瞬时敞口红线 10,000 USDC（绝对上限，触达即全面降仓/熔断）/ 正常目标敞口 5,000 / 单市场硬上限 2,000（受总敞口约束）；单市场 2,000 ≤ 目标 5,000 ≤ 红线 10,000。**敞口口径 = 资金占用口径 Σ(持仓数量 × 成交价)**，三层统一。**日亏 PnL 口径 = 已实现口径**（UTC 当日）：Settlement PnL + 盘中平仓（SELL）Realized PnL − 实际发生手续费；**不含浮亏**（unrealized 仅告警，不触发熔断）；日界线为 UTC 日；同一日累计器顺序累加，幂等由 FillLedger 权威 settlement_id / trade_id 保证；为 P0-RISK-003[Intraday] 后续实施的强制约束。删除「累计损失预算」表述。
    - **D-07 恢复目标**：RPO=0 = 本地已确认事实零丢失（WAL+PG crash-safe）；RTO≤5 分钟；恢复不完整则 Halt。交易所侧同步延迟另设 SLA（归 G4 数据源门），不叫 RPO。
    - **D-09 告警最小集**（2026-12-12 T-23 立册）：资金安全最小集 9 类 + 6 类盲区（钱包余额异常 / Allowance 不足 / Fill 状态不一致 / 市场争议改判 / 备份失败 / 告警通道失效）+ 每条 runbook + owner；分级响应 Critical 立即通知 / High ≤15min / Medium 24h / Low 计划处理，**Critical 不得统一 24h**；告警通道失效必须由独立第二通道心跳监护。
  - **引用 + 补丁（2 条，已生效）**：
    - **D-03**：引用 `DEC-0003`（Polygon PoS / 结算资产 USDC）；补资产角色矩阵（记账 / 交易抵押 / 手续费 / rebate / 换算）。maker rebate 按日以 **pUSD** 支付（官方原文，$1 门槛）；BUY/SELL 实际扣取资产仍待一手样本，不得写成已确认；不得因 rebate 用 pUSD 推断抵押资产也是 pUSD。
    - **D-08**：引用 `DEC-0012` v4.1 最终性状态机；补 F-12 三层证据（候选市场结果 → UMA 争议/改判状态 → 链上结算证据）。赢家映射唯一合法来源仍是 CLOB `winner` / v2 `final_price`；`resolutions.price` 无论标度不得当 0/1 winner。
  - **PROPOSED 挂起（10 条）**：D-01、D-04、D-05、D-06、D-10、D-11、D-12、D-13、D-14、D-15。留在 `docs/PHASE3_INDUSTRIAL_GRADE_ACCEPTANCE_2026-12-05.md` 作目标，标「待 IG-REV 整改 + 独立复审」，不进正式决策日志。
  - **D-06 特别说明**：F-10（敞口口径）已于 2026-12-12（T-23）闭合；剩余阻塞仅 F-14（密钥/Allowance 攻击模型确认），D-06 维持挂起。
- **三项 Human 裁定（2026-12-12，T-23，定稿）**：
  1. **F-10 敞口口径 + 热/冷钱包对齐**：敞口 = 资金占用口径 Σ(持仓数量 × 成交价)；单市场 2,000 / 目标 5,000 / 红线 10,000 三层统一；热钱包 ≤2,500 = 运营资金上限（泄露损失上限），目标 5,000 由冷→热补位流程保障，补位 runbook（触发阈值 / 审批方式 / 单次限额）列为 IG-05 演练必备项，具体参数属运营配置，不在本裁定范围。
  2. **D-02 日亏 PnL 口径**：已实现口径，UTC 当日累计 Settlement PnL + 盘中平仓（SELL）Realized PnL − 实际发生手续费；不含浮亏；日界线为 UTC 日；同一日累计器顺序累加，幂等由 FillLedger 权威 settlement_id / trade_id 保证；为 P0-RISK-003[Intraday] 后续实施的强制约束。
  3. **D-09 告警最小集升格**：6 类盲区全部纳入；Critical 不得统一 24h；告警通道失效由独立第二通道心跳监护；DEC-0013 结构更新为「3 立册（D-02 / D-07 / D-09）+ 2 引用补丁 + 10 挂起」。
- **Reason**: Human 2026-12-08 裁定否决「5 条 / 15 条」二选一；按可逆性与证据成熟度分层，避免把未闭合的运营/托管目标写成正式决策，也避免把已定稿的 D-02/D-07 继续悬空。2026-12-12 伯森先生追认三项裁定（F-10 敞口口径、D-02 日亏口径、D-09 告警最小集升格），DEC-0013 正式立册。
- **Rejected**: 5 条全量纳入；15 条全量挂起；把 D-06 列入立册；把 15 条静默定级。
- **Approved**: `APPROVED`（2026-12-08 Human 裁定结构 + 2026-12-12 伯森先生追认，指令 T-23）。独立复审由 WorkBuddy 执行。
- **边界**: 本决策不改变 `LIVE = NO-GO`、`P0-02[R10]` 原状态、`P0-03[R10]` BLOCKED、`T12-08` P1/OPEN、Settlement Producer OFF；不产生任何 `VERIFIED` / `CLOSED`。
- **依据**: `docs/PHASE3_INDUSTRIAL_GRADE_REVIEW_WORKBUDDY_2026-12-06.md` §10/§11/§11.6；`docs/PHASE3_ROUND11_T15_DOC_REVISION_2026-12-08.md` §2；`docs/PHASE3_ROUND11_T15_REVIEW_2026-12-08.md`（APPROVE）；T-23 指令（2026-12-12）。


## 四、

### DEC-0014 — 链上结算事件身份规范 v1（`chain_settlement_event_id`，APPROVED — 2026-12-13 审计方签发）

- **签发日**：2026-12-13
- **依据**：`2f2ee73` / `9b59e20` / `9fd7023`
- **复审记录**：`docs/PHASE3_ROUND12_POC3_REVIEW_2026-12-13.md` §6.1 / §8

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

| 层 | 表 | 标识 |
|---|---|---|
| 账本层 | `settlements(account_id, condition_id)` | `settlement_id "stl-…"` |
| 状态层 | `condition_resolutions(chain_id,protocol,cid)` | `+ settled_by_event_id` |
| 证据层 | `condition_resolution_events`（追加式） | `chain_settlement_event_id` |

改判链路：证据追加第 2 条 `cse_id` → 状态层同键比对 winner 不一致 → Conflict + Halt + 留证 → 人工冲正 → 账本层不产生第二笔。

- **边界**：本决策为身份规范，不改变 DEC-0013 的边界，不改变 LIVE = NO-GO，不解除 P0-02[R10] / P0-03[R10] / T12-08 任何门禁，不构成任何实盘授权。

---

## 五、

### DEC-0015 — NEX-P0 适配决策与分级授权边界（APPROVED — 2026-12-18 Human 正式入册）

- **Decision**：将 `docs/PLAN_NEX_P0_adaptation.md` 的 NEX-001～004 及 D1～D4 正式入册，任务真源登记于 `MASTER_TASKS.md` §7.15.7；P0 目标硬截止为 **2026-12-29**。既有四项裁决保留：
  1. **D1 / NEX-003 双轨模型**：MATCHED 仅做风险敞口与可用库存占位，CONFIRMED 才进入真实账本与已实现 PnL，FAILED 幂等自动冲销并联动撤销关联在途挂单；去重升级为 `(trade_id, status)` 复合键与单向状态跃迁。
  2. **D2 / NEX-002 allowance 预检**：启动时同时执行链上 `eth_call` 与 CLOB `GET /balance-allowance` 只读双通道检查，任一失败或不达标均 Fail-Closed；授权与缓存刷新只由人工独立运维流程执行，交易引擎不得自动代发 `approve` 或代调缓存刷新。
  3. **D3 / NEX-001 探测深度**：整体方案仍为 Step 1 静态元数据比对 + Step 2 极端限价 Post-Only 挂撤单；**每一次 Step 2 都必须另行逐次显式授权**，本决策不构成任何挂单或撤单授权。
  4. **D4 / 范围**：P0 四项以 12-29 为目标；NEX-001B 属签名适配与交易语义变更，须经单独质询、立项和授权，且遵守计划所载 12-29 前不得合入主干的边界。
- **当前授权**：2026-12-18 Human 仅批准执行 **NEX-001 Step 1** 的公共只读 HTTP GET、本地静态代码比对及 `scripts/` / `docs/` 证据落盘。NEX-001 Step 2、NEX-001B、NEX-002、NEX-003、NEX-004 均为已登记 TODO，**不因正式入册而自动取得实施授权**。
- **补充实施授权（2026-12-18，Human 确认范围）**：批准在独立 worktree `.slim/worktrees/nex-p0-repair`、本地分支 `omos/nex-p0-repair` 中按 **NEX-004 → NEX-002 → NEX-003** 实施文档既定修复及测试。NEX-001B 仍须先质询并单独立项；Step 2 仍未授权；不执行合并或推送，既有 N1 未提交改动不得覆盖。实施结果仍须完整 diff、验证证据与 Human Review，不直接构成 VERIFIED / CLOSED。
- **Reason**：NEX 外部变更存在明确硬截止，需要把已定决策纳入唯一任务/决策真源；同时将“计划批准”与“工程实施/资金操作授权”分离，避免入册被解释为批量放行。
- **Rejected**：把 P0 入册视为四项全部开工；把 Step 1 只读授权扩展到 Step 2；由主交易引擎自动 approve；未经单独质询启动 NEX-001B；以网络失败或静态预判冒充实测通过。
- **Approved**：D1～D4 为 2026-12-16 Human 裁决；2026-12-18 Human 批准正式入册及上述窄授权。
- **NEX-002/003 实施细化（2026-12-18，Human“按推荐继续”）**：NEX-002 使用 `NEX_PREFLIGHT_TOKEN_IDS` 提供逐 token 的 V2 `CONDITIONAL-V2` 缓存检查，Production 缺失或无法验证即 Halt；NEX-003 的 FAILED 仅自动撤销 `trade.order_id` 对应且仍活动的本方订单，远端确认后才改本地状态，失败即 Halt，禁止 `cancel_all` 扩大范围；额外允许修改 `fast/state_sync.rs` 以读取并透传真实 trade.status，禁止恢复时伪造 MATCHED。所有外部撤单仅以 mock 测试，不在本环境执行真实资金操作。
- **边界**：`LIVE = NO-GO` 不变；不产生任何 `VERIFIED` / `CLOSED`，不解除既有资金、风控、迁移、复审或推送门禁。
- **NEX-004 合入/状态补充（2026-12-24，Human 确认，优先于 2026-12-18 初始边界）**：Human 接受 WorkBuddy 独立 review（APPROVE WITH COMMENTS，无阻塞）并授权仅将 NEX-004（`fast/order_state.rs`）以 worktree 提交 `3b1131a` 合入本地 `feature/trading-database`（ff-only，线性历史）；仍不 push，不合入 NEX-002/003，不改变 `LIVE = NO-GO`；NEX-004 终态倒退子项记 VERIFIED（Verified By：WorkBuddy 独立 review + Human 接受，2026-12-24），不标 CLOSED；P1-RISK-015 因预留二次释放仍 OPEN 保持 PARTIAL。
- **NEX-002 合入/状态补充（2026-12-24，Human 确认，优先于 2026-12-18 初始边界及同日 NEX-004 补充中“不合入 NEX-002”的时点表述）**：Human 接受 WorkBuddy 独立 review（APPROVE WITH COMMENTS，无阻塞；0 Critical/Major/Minor，仅 4 个 Nit）并授权将 NEX-002（7 个文件，commit `d5e4b12`）合入本地 `feature/trading-database`（ff-only，线性历史）；仍不 push；NEX-002 代码/测试/调用链子项记 VERIFIED（Verified By：WorkBuddy 独立 review + Human 接受，2026-12-24），不标 CLOSED；Production 因 `CONDITIONAL-V2` 缓存阈值未证实固定 `Unverified`、启动必然 Halt（预期 fail-closed，不代表生产可用），`LIVE = NO-GO` 不变；NEX-003 仍未合入；NegRiskAdapter、Deposit Wallet/signature_type=3、P1-AUTH-QUERY-001 与非阻塞 Nit 加固均留后续，详见 `BUG_TRACKER.md` §49 / `MASTER_TASKS.md` §7.15.7。
- **TST-002 修复/合入补充（2026-12-24，Human 确认）**：修复新空集群并行迁移 0006 CREATE ROLE app_role 竞态；在测试侧引入进程级共享迁移锁 `MIGRATION_LOCK`/`acquire_migration_lock()`，5 条迁移 setup 路径共用，移除模块内 SETUP；不改 `0006`/`CHECKSUMS.txt`/生产逻辑；修复提交 `c4fd3ec` 以 `--ff-only` 合入本地 `feature/trading-database`；TST-002 记 ✅ VERIFIED（不标 CLOSED）；仍不 push；后续如支持 nextest/多进程并发同 DSN 再评估 PG advisory lock。
- **NEX-003 独立 review 接受与整改补充（2026-12-25，Human 裁决 D1-A～D9-A；优先于 2026-12-18 初始边界中 NEX-003 尚未实施的时点表述）**：WorkBuddy 独立只读 review 对隔离 worktree `nex-p0-repair`（分支 `omos/nex-p0-repair`）的 NEX-003 实现给出 APPROVE WITH COMMENTS（0 Critical / 0 Major / 0 Minor / 4 Nit），Human 2026-12-25 接受 review 并逐项裁决：
  - **D1-A（冻结 reviewed commit）**：被审提交冻结为 `7cb1bf4`（parent `fc9c611`，15 files，+9458/−673），不可变；后续整改仅以叠加提交追加——`2a047f5`（D4-A/D6-B/D7-A）、`bdd29a4`（D8-A）、`d3a0e75`（docs 记录 review 接受、决策与 follow-up 证据）、`c23383e`（D6-B FAILED 审计回放/幂等修复）；主分支未合入。
  - **D2-A（范围扩容与独立表设计）**：批准范围扩容并追认文件 `src/bin/server.rs`（仅接线/配置解析）、`fast/trade_lifecycle.rs`（新增，`BoundedTradeStateMap`，复合键 `(trade_id, status)`）、`fast/mod.rs`、`fast/pg_test_support.rs`、`db/migrations/CHECKSUMS.txt`、`fast/settlement_repo.rs`、`examples/fill_recovery_harness.rs`、`.gitattributes`、`.env.example`；批准独立 `fill_lifecycle` 表设计（migration `0008_fill_lifecycle.up/down.sql`，PK `(platform, account_id, trade_id)`，`status CHECK IN ('matched','confirmed','failed')`，索引 `idx_fill_lifecycle_account`）与独立生命周期 WAL `TradeLifecycleWal`；仅 confirmed 复用既有 `fills` 投影，明确取代草案 `fills.status` / `pending_fills`；既有 fills 12 字段比对不变（lifecycle 状态另经 `fill_lifecycle` 独立校验）；不改 proto / RiskConfig 阈值含义 / `cancel_all`。
  - **D3-A（pending 超龄阈值）**：接受 `NEX003_PENDING_MAX_AGE_SECS` 默认 300 秒（仅未设置时生效）；显式空/0/负数/非整数/溢出 → fail-closed Halt；已文档化于 `docs/PLAN_NEX_P0_adaptation.md` 与 `.env.example`。
  - **D4-A / D6-B / D7-A / D8-A（follow-up 整改）**：均已实现于叠加提交——`2a047f5`：FAILED 已应用路径写结构化 warn 告警（`alert="strategy_reevaluate_pending_orders"`）与既有 `system_events` durable 审计行（component `fill_lifecycle`，event_type `trade_failed_reversal`，severity `warning`，payload 含 account/trade/order/token/side/size/outcome/status/action/freed_size/freed_notional）；harness reset 列表纳入 `0008_fill_lifecycle`，24 笔基准复跑 `SUMMARY no_duplicates=true pnl_not_double_counted=true all_snapshots_equal=true`（failures 用例均 true），但 `recover_once` 仍为 legacy confirmed 路径、不覆盖 pending 恢复（已知边界）；`bdd29a4`：`.gitattributes` 增 `*.sql text eol=lf`，worktree 迁移 LF，checksum 测试 16/16 通过；follow-up 后 focused Rust 测试 8+10 通过、`cargo check` exit 0。**D4 限制**：代码库内无策略层消费者，实际重评估须由外部策略层消费日志/查询 `system_events`（follow-up）。**D6-B 审计回放/幂等（`c23383e`）**：`system_events` 写入改为事务内 `pg_advisory_xact_lock`（key `fill_lifecycle:trade_failed_reversal:{account_id}:{trade_id}`）+ `INSERT ... WHERE NOT EXISTS`（按 `component='fill_lifecycle'` / `event_type='trade_failed_reversal'` / `payload->>'account_id'` / `payload->>'trade_id'` 去重）；Duplicate FAILED 重投补写（`source='duplicate_backfill'`，不发告警）与启动时从 lifecycle WAL Failed 终态回放补齐（`source='replay'`）；`source=live|duplicate_backfill|replay`；不可得 `freed_size`/`freed_notional` 等字段及回放专有字段写 JSON `null`（回放非空字段仅 `account_id`/`trade_id`/`status`/`source`）；启动回放/审计写库失败 fail-closed（Halt + 启动返回 Err）；无新 migration、无 DB unique index。**边界**：崩溃窗口靠 Duplicate 重投或下次启动回放补齐；若既无重投且 lifecycle WAL 丢失则无法重构。**独立门禁（非实施者编排器，2026-12-25）**：`cargo check --offline --target x86_64-pc-windows-msvc` exit 0；全量 `cargo test --offline --target x86_64-pc-windows-msvc` exit 0 = 704 passed / 0 failed / 1 ignored（lib 655 + server 14 + p2p 34 + doctest 1）；`pytest -q --ignore=db/tests` exit 0 = 163 passed；`pytest -q db/tests/test_migration_checksums.py` exit 0 = 1 passed（16/16 LF 哈希）；全量 `pytest -q` 仍因本地 `testing.postgresql` / `initdb.exe` 路径 CRLF/换行在 `db/tests` setup 报错（环境问题，与代码无关；不声称通过）。**follow-up 独立 diff review**：结论 APPROVE WITH COMMENTS；其 major 审计回放 finding 已由 `c23383e` 修复；剩余 minor/nit（额外定向测试覆盖、审计行无 DB unique index、`.gitattributes` 仅 `*.sql`）记为非阻塞已知边界。
  - **D5-A（pending 浮动 PnL 豁免）**：NEX-003 延后/豁免 unrealized/pending PnL 计算与看板，不实施且不得声称已实现；pending trade 仅保留风控/敞口/库存占用、`pending_trades` 跟踪与 pending 超龄告警。
  - **D9-A（状态口径）**：canonical 状态 `FIXED`；`FIXED_PENDING_REVIEW` 为历史别名 ≡ `FIXED`；`OPEN` ≡ `TODO`；`VERIFIED` 仍仅由非实施者判定。NEX-003 当前记 🟢 `VERIFIED`（不标 CLOSED；已合入并完成非实施者独立门禁，见下方「NEX-003 合入/VERIFIED 补充」；早期「未合入/未推送/未 VERIFIED」为 2026-12-25 合入前时点表述）。
  - **边界（2026-12-25 合入前时点口径）**：`LIVE = NO-GO` 不变；不产生任何自宣 `VERIFIED` / `CLOSED`；本记录不授权 push 或 merge——NEX-003 合入（`--ff-only`）须 Human 授权；非实施者独立全量 Rust/Python 门禁已复跑（`cargo check` exit 0；`cargo test` 704 passed / 0 failed / 1 ignored；`pytest -q --ignore=db/tests` 163 passed；`pytest -q db/tests/test_migration_checksums.py` 1 passed，16/16 LF 哈希；全量 `pytest -q` 的 `db/tests` 仍为本地 `testing.postgresql` / `initdb.exe` 路径 CRLF/换行 setup 环境项，不声称通过）；follow-up 提交（`2a047f5`/`bdd29a4`）至 `c23383e` 的独立 diff review 已完成（APPROVE WITH COMMENTS；major 审计回放项已由 `c23383e` 修复；剩余 minor/nit 为非阻塞已知边界）；合入前须清理主 checkout 未跟踪旧 `docs/NEX_003_REVIEW_2026-12-25.md`；`origin/feature/trading-database` 现为 `fc9c611`，仅 worktree 提交 `7cb1bf4`/`2a047f5`/`bdd29a4`/`d3a0e75`/`c23383e` 未推送（均在 `omos/nex-p0-repair`）；当时仍未合并、未推送、未 VERIFIED/CLOSED。详见 `docs/NEX_003_REVIEW_2026-12-25.md` §8 与 `BUG_TRACKER.md` §49 / `MASTER_TASKS.md` §7.15.7。
- **NEX-003 合入/VERIFIED 补充（2026-12-25，Human 确认；优先于上文 2026-12-18 初始边界、D9-A 及边界段中「未合入/未推送/未 VERIFIED」的合入前时点表述）**：Human 接受 WorkBuddy 独立 review（APPROVE WITH COMMENTS，无阻塞）并授权合入；主 checkout 未跟踪旧 `docs/NEX_003_REVIEW_2026-12-25.md` 已备份至 `C:\Users\32389\AppData\Local\Temp\opencode\main_stale_NEX_003_REVIEW_2026-12-25.md` 并移除；主分支 `feature/trading-database` 以 `git merge --ff-only omos/nex-p0-repair` 线性合入 `fc9c611..3e8bbfb`（6 commits：`7cb1bf4`/`2a047f5`/`bdd29a4`/`d3a0e75`/`c23383e`/`3e8bbfb`；本状态文档提交在其后）；worktree `nex-p0-repair` 与 `omos/nex-p0-repair` 已快进至主分支最新 tip（含本状态文档提交）。NEX-003 记 🟢 **VERIFIED**（Verified By：WorkBuddy 独立 review + Human 接受（2026-12-25）+ 独立门禁（Rust full 704 passed / 0 failed / 1 ignored；Python gate 163 passed；checksum 16/16 LF hashes）），**不标 CLOSED**；`LIVE = NO-GO` 不变；该时点不 push——`feature/trading-database` 当时领先 `origin/feature/trading-database`（`fc9c611`）7 commits；**后续（2026-12-25）**：该 7 commits（`fc9c611..79b4f64`，含状态文档提交 `79b4f64`）已推送至 `79b4f64`（`origin/feature/trading-database` 现为 `79b4f64`），见下方推送批准补充；全量 `pytest -q` 的 `db/tests` 仍为本地 `testing.postgresql`/`initdb.exe` 路径 CRLF/换行 setup 环境边界，不声称通过。`P1-RISK-015` 总体保持 PARTIAL（NEX-004 终态倒退子项 + NEX-003 预留二次释放子项均 VERIFIED；其余子项未变）。详见 `docs/NEX_003_REVIEW_2026-12-25.md` §8.2、`BUG_TRACKER.md` §49、`MASTER_TASKS.md` §7.15.7。
- **P1-GAMMA-002 修复授权与实施记录（2026-12-25，Human 授权；优先于 2026-12-18 初始边界中 NEX 范围与「未改代码」的时点表述）**：Human 2026-12-25 在 NEX-003 之后授权 P1-GAMMA-002 作为独立 P1 任务实施（主 checkout `feature/trading-database` 基线 `79b4f64`；不改 Rust / `strategy_engine` / 交易与白名单行为；不执行任何真实挂单/撤单/签名/资金操作；不 push；不触碰隔离 worktree `.slim/worktrees/nex-p0-repair`）。**范围**：`market_discovery/gamma_client.py`、`test_market_discovery.py` 及任务/缺陷/决策文档（任务真源见 `MASTER_TASKS.md` §7.15.8）。**为何 `tag_id=84`**：2026-12-18 NEX-001 只读实测 `tag=weather` 与 `tag_slug=weather` 均 HTTP 200 但返回足球盘，仅 `tag_id=84` 返回天气盘（`docs/NEX_001_STEP1_READ_ONLY_2026-12-18.md` §7.4）；2026-12-25 经授权代理只读复核 `GET https://gamma-api.polymarket.com/markets?tag_id=84&limit=20&active=true&closed=false` → HTTP 200、20 条天气/气候/灾害类盘。**实现**：请求改发 `tag_id`（`WEATHER_TAG_ID = 84`），构造参数 `tag` 改为 `tag_id` 且旧 `tag=` 不再被接受（fail-loud）；**响应断言策略**：响应项带 `tags` 时仅在 tag `id==84` 或 `slug`/`label`/`name` 含 weather/climate 时放行且显式标签优先；无 `tags` 时按 `question`/`slug` 关键词（含 `WEATHER_EVENT_TYPES` 及 hottest/storm/hurricane/earthquake/volcano/meteor/disaster 等）兜底；混合页跳过非天气项并 warning，非空页无任何天气项即抛 `GammaUnavailableError`（默认 fail-closed），仅显式 `allow_mock_fallback` 时返回 `is_mock=True` 的 mock；空列表报错与分页逻辑保持。**无 `tags` 字段注意事项**：2026-12-25 实测 `tag_id=84` 响应项及嵌套 `events` 均无 `tags` 字段（也无 `category`），故类别断言不能只依赖 `tags`；关键词兜底为启发式，属已知边界：可能误放行含 heat/storm/thunder/hurricane/cyclone 等词的非天气盘（例如 "Miami Heat"、"Oklahoma City Thunder"、"Carolina Hurricanes"、"Seattle Storm"、"Iowa State Cyclones"），也可能误过滤未命中词表的真实天气/气候盘（例如 "tropical depression"、"precipitation"、"sunny"）；2026-12-25 只读 20 条样本中 measles 条目（`Will there be at least 10000 measles cases in the U.S. in 2026?`）被有意过滤（19/20 通过）；mock 降级由构造参数 `allow_mock_fallback=True` 或环境变量 `ALLOW_MOCK_FALLBACK=1/true/yes` 触发（环境变量存在时覆盖构造参数；默认 fail-closed）。**基线行号更正**：修复前 `79b4f64` 的 `gamma_client.py` 实际为 `:45` `tag: str = "weather"`、`:52` `self.tag = tag`、`:112-114` `params` 中 `"tag": self.tag`（旧稿 `:133-139` 有误）。**状态（授权/实施时点）**：P1-GAMMA-002 为 🟡 `FIXED`（待独立审查 / Human 接受；未 VERIFIED；不标 CLOSED）；`LIVE = NO-GO` 不变；未 push。**后续（2026-12-25）**：独立复审 APPROVE WITH COMMENTS + Human 接受后已记 🟢 `VERIFIED`（不标 CLOSED；批准推送），见下方「P1-GAMMA-002 / NEX-001-S1 复审接受与推送批准补充」。详见 `MASTER_TASKS.md` §7.15.8、`BUG_TRACKER.md` §49。
- **NEX-001-S1 复跑补充（2026-12-25，Human 选择方案 B；不改变 DEC-0015 既定授权边界）**：2026-12-18 NEX-001 Step 1 的测量数据因样本过期与常量行号漂移（NEX-002 合入）已陈旧，Human 在 2026-12-25 选择 **B：重跑只读比对以刷新证据**，授权在 `feature/trading-database` @ `8facac0` 上仅执行公共只读 GET（显式代理 `http://127.0.0.1:7897`）与本地只读检查，写入范围仅 `docs/` 与 `scripts/`。复跑已完成：共 15 次 GET 调用（curl exit 全 0）——12 次有效 GET 均 HTTP 200（CLOB `/time`、Gamma `tag_id=84` 列表、3 个单市场、3 个以正确 YES token 请求的生产 `/book`、4 份官方文档），另 3 次因操作者畸形 `token_id` 的 `/book` 请求返回 HTTP 404（已记录、未隐藏；修正 YES token 后重调均 HTTP 200），BLOCKED 0 次；Gamma `tag_id=84` 列表 100 条全 `v2`、均为 2026-12-25 新建；3 个新样本单市场样本 17 个 provenance 字段（与列表一致），生产 `/book` 实测 11 字段且含 `version=v2`。报告：`docs/NEX_001_STEP1_RERUN_2026-12-25.md`；证据：`docs/samples/nex001/`（`manifest.json`、`samples_2026-12-25.json`、`book_<id>.json`、`docs_evidence_2026-12-25.json`）。复跑结论：签名路径与生产 v2 不兼容的静态结论不变；NEX-002 的 V2/V3 常量仅用于 allowance 预检、不参与签名；`get_exchange_address` 生产签名调用 7 处 + 域预热 1 处（旧报告计入的 `executor.rs:777` 现为测试代码）；`gamma_client.py` 的 `tag_id=84` 已由 P1-GAMMA-002 修复（其状态不变）。**复跑时点 Step 1 状态为 `FIXED_PENDING_REVIEW`（未 VERIFIED，待 Human Review）；后续（2026-12-25）经独立 review APPROVE WITH COMMENTS + Human 接受后记 🟢 `VERIFIED`（仅 Step 1；不标 CLOSED），见下方补充；NEX-001 整体仍未关闭；NEX-001 Step 2 与 NEX-001B 仍未授权、未执行、未触碰；未改源码/proto/迁移/策略；该复跑提交本身未 push；旧报告 `docs/NEX_001_STEP1_READ_ONLY_2026-12-18.md` 原样保留。** 本补充仅记录复跑与证据指针，不更改 2026-12-18 的 D1～D4、`LIVE = NO-GO` 边界或任何既有决策文本。
- **P1-GAMMA-002 / NEX-001-S1 复审接受与推送批准补充（2026-12-25，Human 确认；优先于上文 2026-12-25 记录中「待独立审查 / 未 VERIFIED / 未 push」的时点表述）**：Human 2026-12-25 接受独立复审结论（APPROVE WITH COMMENTS）并作如下裁决：
  1. **P1-GAMMA-002**：记 🟢 **VERIFIED**（Verified By：独立复审 APPROVE WITH COMMENTS（2026-12-25）+ 独立门禁（`test_market_discovery.py` 20 passed；Python gate `pytest -q --ignore=db/tests` 169 passed；checksum 1 passed）+ Human 接受（2026-12-25）），**不标 CLOSED**；残余风险 / 限制保留：响应无 `tags`/`category` 时关键词判定为启发式（可误放行 "Miami Heat"/"Oklahoma City Thunder"/"Carolina Hurricanes"/"Seattle Storm"/"Iowa State Cyclones" 等，可误过滤 "tropical depression"/"precipitation"/"sunny" 等），2026-12-25 只读 20 条样本中 measles 条目（`Will there be at least 10000 measles cases in the U.S. in 2026?`）被有意过滤（19/20 通过），mock 降级仅由构造参数 `allow_mock_fallback=True` 或环境变量 `ALLOW_MOCK_FALLBACK=1/true/yes` 触发（环境变量存在时覆盖构造参数；默认 fail-closed），未做真实网络端到端验证；全量 `pytest -q` 的 `db/tests` 仍为本地 `testing.postgresql`/`initdb.exe` 环境项，不声称通过；`LIVE = NO-GO` 不变。证据：`MASTER_TASKS.md` §7.15.8、`BUG_TRACKER.md` §49。
  2. **NEX-001-S1（复跑）**：**仅 Step 1** 记 🟢 **VERIFIED**（Verified By：2026-12-25 重跑 + 独立 review APPROVE WITH COMMENTS + Human 接受（2026-12-25））；证据：`docs/NEX_001_STEP1_RERUN_2026-12-25.md`、`docs/samples/nex001/`；旧报告 `docs/NEX_001_STEP1_READ_ONLY_2026-12-18.md` 原样保留（SHA-256 未变）作为 2026-12-18 历史证据。**NEX-001 整体仍未关闭**；Step 2（NEX-001-S2）与 NEX-001B 仍 `TODO（未授权）`、未执行；`LIVE = NO-GO` 不变。
  3. **推送批准**：`origin/feature/trading-database` 现为 `79b4f64`（此前 `fc9c611..79b4f64` 7 commits 已推送）；本次批准推送批次为 `c02b2c5`、`8facac0`、`f5b92e2`、`3a9f67d` 及本状态 docs 提交（共 5 commits，`79b4f64..HEAD`），**尚未推送**，待编排器/Human 实际执行 `git push` 后核对 `origin/feature/trading-database == HEAD`。`P1-RISK-015` 总体保持 PARTIAL；`NEX-003` 保持 🟢 VERIFIED（不标 CLOSED）。
   **后续（2026-12-25）**：已实际推送至 `85afa11`，`origin/feature/trading-database == HEAD`（核对通过）。
