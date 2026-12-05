# T13-04 Positions 完整性风险分析（2026-12-04）

- **性质**：ANALYSIS ONLY；不改代码
- **基线**：`feature/trading-database` / HEAD `56d5733`
- **结论**：**A（已证明完整）** 仅限“分页/错误处理”层面；**B（设计风险）** 覆盖默认过滤、dust、archived、redeemable、token 映射与本地清零；**C（已证明缺陷）目前没有**。
- `T12-10` 维持 **PROPOSED**，不得升级为已证实生产 Bug。

---

## 1. 调用链（源码证据）

```text
server.rs:331  full_reconcile_with_recovery(...)   // 启动
server.rs:338  service.apply_recovery(&recovery)
server.rs:532  full_reconcile_with_recovery(...)   // 30s 循环
server.rs:586  svc.apply_recovery(&recovery)
  └─ state_sync.rs:772  fetch_positions()          // GET v1 /positions
  └─ state_sync.rs:799  reconcile_positions()
  └─ state_sync.rs:801  build_recovery_plan()
        ├─ 1082-1093：远端有 → 差异 > 1.0 → RebuildPosition(qty=remote.size)
        └─ 1095-1104：**本地有、远端无 → RebuildPosition(qty=0)**（本地清零）
  └─ service.rs:1512-1529：qty=0 → risk_state.positions.remove + RiskEngine.sync_position(0,0)
```

## 2. A 类：已证明完整（有代码+测试证据）

| 项 | 证据 |
|---|---|
| cursor 分页循环 | `state_sync.rs:412-458`；`test_a3_fetch_positions_paginates_two_pages`（2051） |
| 重复 cursor → fail-closed | `state_sync.rs:449-451`；`test_a3_cursor_not_advancing_fails_closed`（2085） |
| 最大页数保护 | `MAX_PAGINATION_PAGES=100`（:148）；超出 → Err（:457） |
| 非 2xx → Err（不是空仓） | `state_sync.rs:432-439` 返回 `Err(status, body)`；`test_a3_...`（2137）断言“中间页 HTTP 错误不得返回不完整结果” |
| v1 410 当前行为 | 实测 410；代码路径 → `Err`；启动 `server.rs:334` 直接失败；30s 分支不执行 `apply_recovery` |
| 本地清零代码存在且已接线 | `build_recovery_plan` 1095-1104 + `apply_recovery` 1512-1529 + server 338/586 |

> 结论：**“410 被当成空仓”不成立**。当前是 fail-closed（可用性失败），不是静默清仓。

## 3. B 类：设计风险（未证明实际影响）

| # | 风险 | 机制 | 触发条件 |
|---|---|---|---|
| B1 | **默认过滤** | v2 `/v2/positions` 文档称 `status` 默认 OPEN；未显式查询的内容（`REDEEMABLE`/`CLOSED`/`MERGEABLE`）不会出现在远端集合 | 迁移到 v2 后若沿用默认参数 |
| B2 | **archived / inactive** | v2 有 `include_archived`（默认 false）；archived 市场仓位可能不返回 | 用户在 archived 市场仍有持仓 |
| B3 | **resolved-but-unredeemed winner** | 已结算但未赎回的 winner 可能属于 `REDEEMABLE` 而非 OPEN | 本地有仓位、远端默认集合无 → 清零 |
| B4 | **dust position** | v2 提供 `filter_type/filter_amount`；若服务端默认或后续设置阈值，极小仓位可能不返回 | 本地仓位小于过滤阈值 |
| B5 | **token 字段映射** | v2 使用 `token_id`，当前 DTO 使用 `asset`；若迁移只改字段名但漏 alias/映射，仓位键不一致 | v2 迁移时 |
| B6 | **嵌套分页** | 当前 `parse_paginated` 只读顶层 `next_cursor`；v2 在 `pagination.next_cursor` | 迁移后若未改 parser → **只取第一页且不报错**（若 DTO 可解析） |
| B7 | **本地清零无完整性门禁** | `build_recovery_plan` 对“远端缺失”不看过滤/分页是否完整，直接 qty=0 | 远端集合不完整 |
| B8 | **tolerance 不适用于清零** | 重建有 `>1.0` 容差；清零路径只要 `local_qty != 0` 就触发 | 微小残留仓位 |
| B9 | **`user` 参数语义** | 代码传 `wallet_address`；v2 文档使用 proxy wallet（`user`） | EOA 与 proxy 不一致时返回空集合 |
| B10 | **部分快照** | 若任何一页失败，现有实现整体 Err（A 级保护）；但迁移设计若改成“尽力而为”会引入风险 | 迁移实现选择 |

> 以上均为**设计层**风险：有源码机制与官方字段支持，但**没有**生产运行证据证明“已发生误清零”。

## 4. C 类：已证明缺陷

**无。**

要升级 B→C，必须至少提供：

1. 生产/回放环境的一次完整调用链日志：`fetch_positions` 成功返回但集合缺失某本地仓位；
2. 随后 `build_recovery_plan` 生成 `RebuildPosition(qty=0)`；
3. `apply_recovery` 实际执行并改变 `RiskEngine` 仓位；
4. 证明远端确实存在该仓位（用另一独立查询/链上余额对照），排除“真实已平仓”。

## 5. 与 T12-10 的关系

- `T12-10` 的原始命题是“positions 完整性可能被过滤/分页破坏并导致本地清零”。
- 当前证据支持：**机制存在（代码）**、**官方默认过滤存在（文档）**、**尚无实际触发证据**。
- 因此状态维持 `PROPOSED`；不得写成 “已确认 Bug”，也不得关闭。

## 6. 建议（不实施）

1. 迁移 v2 时**显式**传 `status`（覆盖 OPEN/REDEEMABLE，是否含 CLOSED/MERGEABLE 需裁决）、`include_archived=true`；
2. 分页必须读到 `pagination.next_cursor=null`，任何一页失败 → 整体失败；
3. **完整性证明后才允许清零**：新增“快照完整”标志，未证明时只告警/保持 Reconciling；
4. dust 过滤语义必须先证明“远端不返回 = 真实零”，否则不清零；
5. 清零动作写审计日志（token、旧值、来源快照 ID、过滤参数）。
