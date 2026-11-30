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

### DEC-0012 — settlement_id 派生方案（v3 修订，待 GPT 三轮复审 + Human 签署）

- **状态**：`v2 → v3 REVISED`（2026-11-30，GPT 二轮三项实质问题闭环）。**v3 未签署前禁止用派生 ID 写生产**。
- **根因改造**：settlement_id 降级为派生标识；**逻辑结算键 `(account_id, condition_id, winning_asset_id)` 为唯一身份**（settlements 层唯一索引正面保证跨版本身份，不再依赖 Token 守卫兜底）。
- **Decision**（v3 编码）：`canonical_payload = u32be(len(ver)) ‖ ver ‖ u32be(len(cid)) ‖ cid_norm ‖ u32be(len(wid)) ‖ wid_norm`；`settlement_id = "stl-" + hex(sha256(canonical_payload))`（全长 64 hex）。规范化精确规范：condition_id 去可选 `0x` 前缀、恰 64 hex（小写）；winning_asset_id 纯数字串、去前导零字符串规范化（免溢出）、≤78 位（uint256 上限）、拒绝全零；非法输入拒绝派生 fail-closed。
- **跨版本身份（Q3 闭环）**：migration 0006 —— `settlements` 增列 `condition_id`/`winning_asset_id`/`id_algo_version`，唯一索引 `uq_settlements_account_logical(account_id, condition_id, winning_asset_id)`；写入 `ON CONFLICT DO NOTHING`、命中返回既有行 sid；算法升级只影响新逻辑键，旧行身份永不重写。验收：同逻辑键新旧算法 sid 并发/顺序写入汇聚同一行。
- **Condition 级最终性（Q4 闭环）**：新增 `condition_resolutions(condition_id PK, winning_asset_id, finality_source, finalized_at, raw_evidence)`；三层核验（ws + gamma 一致 + 链上 UMA/Conditional Tokens 终态）通过才落行；改判（同 condition 不同 winner）→ upsert 冲突 → Halt + 人工冲正（Runbook），Settlement 写入前置校验该表行存在且 winner 一致。0004 Token 守卫保留为 accounting 层防线，不承担跨版本职责。
- **事件源（三层）**：CLOB `market_resolved`（opt-in，实时）+ gamma-api（补漏/交叉）+ 链上最终状态（权威核验）。裁决：两源一致→进入最终核验；单源→暂缓重查；冲突→Halt 保留原始数据；长时不一致→人工；不采用先到先得。
- **最终性状态机**：争议中/提议变化=候选，不产生结算事实；与已持久化结果冲突→Halt+人工冲正，禁止自动第二笔、禁止改写历史 PnL。
- **勘误**：初版将 0004 索引误述为三列；实际两列 `uq_accounting_effects_account_token(account_id, token_id)`（`0004_account_token_unique.up.sql:8-9`）+ token 守卫查其他 sid（`settlement_repo.rs:207-225`）+ 23505→Conflict（`:336-341`）+ 双 sid N=20 并发测试（`:1581-1654`）。GPT Finding DEC12-001 经代码实证不存在，降级为文档勘误。
- **依据**：`docs/PHASE3_P0-02_P0-03_EVIDENCE_2026-11-30.md` §7（v2 对拍）、§8（v3 精确规范）。
- **分层门禁**：设计方向有条件认可 → 测试代码可写 → paper 接入待接口一手样本 → 真实 Settlement / 生产 Feature Flag / P0-03 解除均不批准。一手样本补登前生产写路径全关。
- **实施门禁**：migration 0006 须先经审计方生产预检 + 回滚演练（同 0005 模式），且 OpenCode T-11 按 v3 实施后经审计方复审。
- **生效条件**：GPT 三轮复审无实质异议 + Human 签署 + T-11 实施 + 审计方复审通过。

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
