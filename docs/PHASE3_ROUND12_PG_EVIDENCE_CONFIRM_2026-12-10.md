# PG 运行时证据确认 — P0-01[R10] G1 前置闭合（2026-12-10）

- **确认方**：WorkBuddy（独立审计）
- **对象**：OpenCode「PG 运行时证据」提交（HEAD `9669f7e`，便携版 PG 17.9）
- **性质**：审计方**独立复跑**确认，非采信报告文字

---

## 0. 确认结论

**✅ 三项确认全部通过：**

1. **P0-01 G1 前置已闭合**——3 项 `already_applied` + 全量 22 项 PG 依赖测试均已真实执行（审计方亲跑）。
2. **RUST-SKIP-001 按建议登记**——设 env 即真跑（本轮证明）；无 env 时框架仍会静默 skip（框架隐患另行排期，不阻塞 P0-01）。
3. **PG 环境保留**——建议保留至 MT-P3-04 授权复用（G1 账务门、T12 系列均需 PG）；测试会自建 schema，互不污染。

---

## 1. 审计方独立复跑（非采信报告）

| 项 | OpenCode 报告 | 本审计独立复跑 | 一致 |
|---|---|---|---|
| already_applied 3 项 | 3 passed | **3 passed，finished 0.65s，无 SKIP** | ✅ |
| lib 全量 | 536 passed | **536 passed，finished 6.17s** | ✅ |
| bin/server | 6 passed | 6 passed | ✅ |
| p0_production_validation | 18 passed | 18 passed | ✅ |
| doc-test | 1 passed | 1 passed | ✅ |
| 合计 | 561 passed / 1 ignored / 0 failed | **561 / 1 / 0** | ✅ |
| `SKIP: TRADING_DATABASE_URL` 计数 | 0 | **0**（grep -c 实测） | ✅ |

**关键甄别点**：之前本机无 PG 时同类测试 `finished in 0.00s`（瞬过假阳性）；本轮 lib 全量 **6.17s**、already_applied **0.65s**——有真实执行耗时的量级差异，假阳性已排除。

唯一 ignored = `test_b2_durable_restart_recovery_deferred`（DCR-001 方案 A 合规延期项，非异常）。

---

## 2. 状态落账

| 项 | 结果 |
|---|---|
| P0-01[R10] | ✅ VERIFIED 维持；**G1 关闭前置已闭合**（运行时证据齐备） |
| RUST-SKIP-001 | 按建议登记：框架隐患另行排期（SKIP 显式化 / CI 强制 env），不阻塞 P0-01 |
| PG 环境 | **保留**（供 MT-P3-04 / G1 账务门复用）；审计后如需清理：`pgctl stop` + 删 `%TEMP%\opencode\pg17` 即可整体移除 |

---

## 3. 当前全局状态

```text
LIVE              NO-GO
历史 P0           7 项 VERIFIED + P0-01[R10] 关闭（G1 前置已闭合）
剩余 P0           RISK-001（UMA+MT-P3-04）/ RISK-002 / RISK-003[Intraday]（需授权）
                  P0-02[R10] IN_PROGRESS（PG 现已可用，可推进）/ P0-03[R10] BLOCKED（外部输入）
G1 账务门         PG 运行时前置已闭合；剩 completeness reconciliation（B5 凭据）+ MT-P3-04 授权
RUST-SKIP-001     框架隐患另行排期（不阻塞）
T18-FC-001/002    已闭合（BUYNO 链）/ T17-FC-001 待排期（None→0.5）
```

**PG 环境到位后立即解锁的下一步**：P0-02[R10]（FillWal 装配 completeness）的集成测试现在可以真实执行——其 IN_PROGRESS 的两项子任务（completeness reconciliation 与进程级启动测试）中，后者已具备运行条件。
