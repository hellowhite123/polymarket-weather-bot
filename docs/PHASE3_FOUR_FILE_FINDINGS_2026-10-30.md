# Bugtracker — 四文件静态审查 Findings

> 文件：`settlement_repo.rs`、`fill_records.rs`、`service.rs`、`server.rs`。
> 本清单基于既有源码静态审查记录；未在本轮重新运行测试。默认 OPEN/NEEDS-VERIFICATION。总体 **LIVE NO-GO**。

状态定义：
- OPEN：发现尚未修复。
- FIXED-PENDING-REVIEW：实施者报告已修复，等待独立复审。
- NEEDS-VERIFICATION：依赖调用方、数据库或运行时行为确认。
- VERIFIED：独立复审与验收测试通过。
- CLOSED：满足关闭条件并记录证据。

## A. settlement_repo.rs

| ID | 优先级 | Finding | 状态 |
|---|---|---|---|
| SR-001 | P0 | COMMIT 错误未充分区分确定失败与 ambiguity；真实 ambiguity 查询恢复路径需验证 | OPEN |
| SR-002 | P0 | `num(f64)` 固定六位小数格式化，可能损失 PnL/size/price/fee/outcome 精度 | OPEN |
| SR-003 | P1 | 未验证空 `trade_id`，唯一索引仅对 `trade_id <> ''` 生效 | OPEN |
| SR-004 | P1 | AlreadyApplied 未比较完整 fills 集合身份 | OPEN |
| SR-005 | P1 | 已有 accounting_effects 时未完整验证 settlement canonical fields 与 effect 关联 | OPEN |
| SR-006 | P1 | FillFact 的 size/price/fee/fee_rate_bps/filled_at 验证不完整 | OPEN |
| SR-007 | P1 | `mark_retryable` 未检查 UPDATE affected rows | OPEN |
| SR-008 | P1 | `mark_failed` 未充分检查 accounting_effects，可能错误标记已有 effect 的 settlement | OPEN |
| SR-009 | P1 | 重复成交冲突字段不足，缺 limit_price/fee_rate_bps/filled_at 等关键字段 | OPEN |
| SR-010 | P1 | `clear_halt` 只检查 actor 非空；授权、恢复条件、审计需确认 | NEEDS-VERIFICATION |
| SR-011 | P2 | u64→i64 时间戳转换可能截断 | OPEN |
| SR-012 | P2 | `fills_updated` 统计可能不准确 | OPEN |
| SR-013 | P2 | 固定 account/settlement 测试 ID 且未清理，重复运行可能受旧数据影响 | OPEN |

## B. fill_records.rs

| ID | 优先级 | Finding | 状态 |
|---|---|---|---|
| FR-001 | P0 | 重复 trade_id 可能覆盖 fill 明细却再次累计 order 聚合 | OPEN |
| FR-002 | P0 | Preview/Commit 只比较数量和 `actual_pnl.to_bits()`，未验证成交集合身份；并发隔离依赖调用方注释 | OPEN |
| FR-003 | P1 | WAL rebuild 先 claim_trade 再 record，后续失败可能导致重放跳过成交 | OPEN |
| FR-004 | P1 | fills/orders/seen_trade_ids 多锁更新不原子 | OPEN |
| FR-005 | P1 | `FillRecord::new()` 创建即 Filled，需核对是否可能代表未成交订单 | NEEDS-VERIFICATION |
| FR-006 | P1 | `compute_pnl()` 未知 side 返回 0.0，fail-open | OPEN |
| FR-007 | P1 | size/price/fee/PnL/聚合值缺统一 finite 与范围校验 | OPEN |
| FR-008 | P1 | 浮点 bit 比较与 HashMap 累加顺序可能导致账务比较不稳定 | OPEN |
| FR-009 | P1 | `settle()` 与 `settle_by_token_with_pnl()` 逐笔 PnL 口径不一致 | OPEN |
| FR-010 | P2 | `total_slippage_pct` 简单累加百分比，缺加权口径 | OPEN |
| FR-011 | P2 | 找不到订单聚合时静默跳过 | OPEN |
| FR-012 | P2 | settle/cancel 缺统一终态保护 | OPEN |

## C. service.rs

| ID | 优先级 | Finding | 状态 |
|---|---|---|---|
| SVC-01 | P0 | AlreadyApplied 路径 FillLedger commit 失败只 warn，仍可能返回成功 | OPEN |
| SVC-02 | P0 | Ambiguous COMMIT 查询 Accounted 后忽略 FillLedger commit 错误 | OPEN |
| SVC-03 | P1 | PG path count==0 时 Pending/Retryable 可能被当作成功 noop | NEEDS-VERIFICATION |
| SVC-04 | P1 | consumer 错误路径是否可靠触发 Halt、Halt 持久化失败如何处理需验证 | NEEDS-VERIFICATION |

## D. server.rs

| ID | 优先级 | Finding | 状态 |
|---|---|---|---|
| SRV-001 | P0 | PG URL 缺失或 SettlementRepo 初始化失败仍继续启动，可能进入 READY | OPEN |
| SRV-002 | P0 | 启动代码未展示 WAL/Projection/PnL/未完成 settlement 完整恢复闸门 | NEEDS-VERIFICATION |
| SRV-003 | P1 | 后台对账恢复一致但未进入复核分支时，可能无法从 Reconciling 回 Ready | OPEN |
| SRV-004 | P1 | recovery 有 actions 但 applied=0 时可能跳过恢复后复核 | NEEDS-VERIFICATION |
| SRV-005 | P1 | 预留额度重建缺明确结果/额度校验 | NEEDS-VERIFICATION |
| SRV-006 | P1 | Secret 文件已配置但读取失败时静默回退环境变量 | OPEN |
| SRV-007 | P1 | Poller 启用但注册表读取失败时以空 Token 列表继续 | OPEN |
| SRV-008 | P2 | Secret 文件读取错误原因被 `.ok()` 丢弃 | OPEN |
| SRV-009 | P2 | 启动恢复只记录动作数量，缺逐项结果 | OPEN |
| SRV-010 | P2 | Poller 健康状态未形成统一 Ready 恢复条件 | NEEDS-VERIFICATION |

## E. 跨文件依赖
1. SR-001 ↔ SVC-02：Repository COMMIT ambiguity 与 Service AlreadyApplied 必须一起修复。
2. FR-001/003/004 ↔ WAL replay/Fill Projection：防止漏记或重复累计。
3. FR-002/008 ↔ SVC-01/02：Preview/Commit 快照与 Service commit 处理必须闭环。
4. SR-002 ↔ FR-007/008：DB 精度与 FillLedger 数值策略必须一致。
5. SRV-001/002 ↔ POC-3：生产 DB 和完整恢复是 READY 前置；production settlement_id 未解决前仍 LIVE NO-GO。
6. SRV-003/004/005/010 ↔ TradingGate：后台恢复、预留重建和 Ready 收敛统一验收。

## F. 修复批次
- Batch 1 P0：SR-001/002、FR-001/002、SVC-01/02、SRV-001/002。
- Batch 2 P1：SR-003~010、FR-003~009、SVC-03/04、SRV-003~007。
- Batch 3 P2：SR-011~013、FR-010~012、SRV-008~010。

## G. 关闭条件
每项需记录 commit、修改文件、测试名称与真实输出、数据库/重启/并发证据和独立复审结果。不得仅凭实施报告或单元测试数量关闭 P0。测试因环境初始化失败而未执行成功，不得记为通过。
