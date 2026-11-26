# Master Task 更新指令 — Phase 3 四文件审查汇总

> 来源：`settlement_repo.rs`、`fill_records.rs`、`service.rs`、`server.rs` 的既有静态审查记录。以下均为审查发现/待验证项，不代表全部已在运行时复现。当前 **LIVE NO-GO**。未经独立复审不得标记 VERIFIED/CLOSED。

## 1. P0 — 必须优先

### MT-P3-RV-001 — Settlement COMMIT ambiguity 与恢复
来源：settlement_repo SR-001；service SVC-02。
- 区分明确 COMMIT 失败与结果不确定。
- ambiguity 时按 `(account_id, settlement_id)` 查询持久化状态。
- 只有确认 Accounted 才能恢复 AlreadyApplied；查询失败、状态未知或内存恢复失败必须 fail-closed/Halt。
- `FillLedger.commit_settlement()` 错误不得被忽略；不得重复记账或重复 `report_pnl`。
- 验收：真实 PG 测试覆盖 commit ambiguity、持久化状态查询、重启恢复、FillLedger commit 失败。

### MT-P3-RV-002 — FillLedger `record()` 原子幂等
来源：fill_records FR-001/003/004。
- 拒绝空 `trade_id`。
- 相同 ID、相同内容返回 Duplicate，不重复累计 order。
- 相同 ID、不同内容返回 Conflict，不覆盖原成交。
- seen IDs、fills、orders 聚合必须原子一致。
- WAL replay 的 claim 与 record 不得存在“已 claim、未写入、重放又跳过”的窗口。
- 验收：重复、冲突、空 ID、并发重复写入、replay 中断重跑测试；验证双索引一致。

### MT-P3-RV-003 — Preview / Commit 必须绑定相同成交快照
来源：fill_records FR-002/008。
- Preview 生成稳定快照/摘要。
- Commit 验证完整成交集合身份及关键字段：trade_id、order identity、token、side、size、price、fee 和计算字段。
- Preview→Commit 必须有可证明的并发隔离策略，不能只依赖注释。
- 固定遍历/累加顺序，明确金额精度与规范化比较策略。
- 验收：成交集合不同但数量/总 PnL 相同、Preview 后成交集变化等情况必须拒绝。

### MT-P3-RV-004 — 生产启动必须强制 PG 与完整账务恢复
来源：server SRV-001/002。
- 显式区分 production 与 paper/test。
- Production 下 DB URL 缺失、连接/schema 初始化失败、持久化状态无法读取，均不得 READY。
- Production 不得静默退化到内存结算。
- READY 前完成 WAL replay/completeness、Fill Projection recovery、`accounting_effects` 驱动的 runtime PnL recovery、未完成 settlement 检查/恢复、StateSync。
- 任一必要恢复失败或结果不确定，保持非 READY。
- 验收：分别注入 DB、WAL、projection、PnL、settlement 恢复失败，证明不能 READY。

## 2. P1 — 账务完整性、状态机和运行恢复

### MT-P3-RV-005 — Service AlreadyApplied / Ambiguous 路径错误处理
来源：SVC-01/02。
- FillLedger commit 失败必须返回错误并 Halt/保持非 READY。
- 不得 warn 后返回成功。
- 不得重复 `report_pnl`。

### MT-P3-RV-006 — SettlementRepo 幂等与数据完整性
来源：SR-003 至 SR-010。
- 空 trade_id 拒绝；核对 DB 唯一索引。
- AlreadyApplied 比较完整 fills 集合和 settlement canonical fields。
- 已有 accounting_effects 时验证 settlement 行及 `accounting_effect_id` 关联。
- 验证 FillFact size/price/fee/fee_rate_bps/filled_at。
- 重复成交冲突比较 limit_price、fee_rate_bps、filled_at 等账务关键字段。
- `mark_retryable` 检查 affected rows；`mark_failed` 不得将已有 effect 的 settlement 标为 FAILED。
- `clear_halt` 验证授权、恢复条件和审计。

### MT-P3-RV-007 — 数值精度与合法性
来源：SR-002；FR-006/007/008。
- 不得用固定 `format!("{v:.6}")` 无差别转换所有金额/数量。
- 为 PnL、size、price、fee、outcome 定义字段级精度、舍入和存储策略。
- 校验 finite、范围和 side；未知 side 不得默认为 0 PnL。
- Preview/Commit 使用稳定顺序和规范化金额策略。
- 先核对 DB schema/CLOB 精度，不得擅改交易语义。

### MT-P3-RV-008 — FillRecord 生命周期与逐笔结算口径
来源：FR-005/009/011/012。
- 核对 `FillRecord::new()` 所有调用方，确认其代表真实成交还是订单占位；未确认前不得直接改状态。
- 统一 `settle()` 与 `settle_by_token_with_pnl()` 的逐笔 PnL 口径。
- 找不到订单聚合不得静默跳过。
- 明确 Filled/Settled/Cancelled 状态机，禁止非法终态转换。

### MT-P3-RV-009 — 后台 TradingGate 与 Recovery 收敛
来源：SRV-003/004/005/010。
- 后台对账恢复一致后，必须有明确 Reconciling→Ready 路径。
- recovery 有 actions 时，即使 applied=0，也要检查结果并执行必要复核。
- `apply_recovery` 区分成功、部分成功、失败。
- 预留重建返回明确结果并校验 token 级额度。
- Poller 健康状态纳入统一 Ready 条件；Halt 保持闩锁语义。

### MT-P3-RV-010 — 凭证与 MarketEventPoller Fail-Closed
来源：SRV-006/007。
- Secret 文件未配置时才按明确策略允许 env fallback；已配置但读取失败不得静默回退。
- Poller 启用但 Token 列表为空/注册表失败时，按成交采集依赖决定启动失败或非 READY。

### MT-P3-RV-011 — Fill Projection 与 watermark 生产接线
来源：MT-P3-03 报告未完成项，关联 SRV-002。
- 核实 FillProjectionRepo 生产接线、`fill_ingest_state` watermark、启动 completeness reconciliation。
- 若其他模块已完成，提供真实调用链和测试证据，不重复实现。
- 验收：重启后能证明 WAL 与 PG projection 完整一致，watermark 不越过未持久化成交。

## 3. P2 — 边界与审计完善
- SR-011：u64→i64 时间戳转换前检查范围。
- SR-012：`fills_updated` 只统计真实更新。
- SR-013：PG 测试隔离 schema/唯一数据，避免固定 ID 污染。
- FR-010：明确 slippage 加权口径。
- SRV-008/009：保留 Secret 读取错误上下文（不泄密）；Recovery 输出逐项 applied/skipped/failed。

## 4. 全局冻结约束
- 不修改冻结的 `db/migrations/0001_init.up.sql`。
- 新 migration 单独审查 schema、索引、约束、checksum、升级/回滚。
- 不改 RiskConfig 阈值、aggregator、gRPC/proto contract 或交易语义，除非先获批准。
- 不新增独立 Settlement spool；沿用现有 PG settlements 与 retry state。
- D1 顺序：Preview（只读）→ PostgreSQL 单事务 COMMIT（accounting_effects、settlements、相关 fills）→ 内存 commit → `report_pnl`。
- COMMIT 前不得不可逆修改 FillLedger/FillStatus/daily PnL/risk state。
- `accounting_effects` 是 daily PnL 持久化权威；`pnl_records` 仅审计。
- SELL FIFO 成本基础；BUY fills 减少 `open_size`；最终结算只应用剩余 open shares。
- 生产 `settlement_id` 来源（POC-3）未解决前，不得 hardcode/猜测，保持 LIVE NO-GO。
- 核对 `CHECKSUMS.txt` 中 0001 SHA 与实际文件、`schema_migrations` placeholder checksum；不得改 frozen 0001 来掩盖问题。

## 5. 关闭条件
每项必须附 commit、修改文件、测试名称与实际输出、数据库/重启/并发证据、独立复审结果。实施报告或单元测试数量不足以关闭 P0。Python pytest 因环境/fixture 初始化失败不得记为通过。
