# Phase 3 — Round 07 资金完整性影响评估（2026-11-17）

- **范围**：`P0-01`、`P0-02`（可完成部分）、`P0-03`、`P1-01`、`P1-02`、`P1-05`
- **基线**：HEAD `fe53960`；全部改动未提交
- **结论**：本轮**降低了**“重复结算 / 漏记成交 / 以冲突冒充重复 / 恢复未完成即交易”四类资金风险；
  **未消除**“交易所少报成交”“手续费缺失导致净 PnL 高估”“结算身份来自上游不可证明”三类风险。
  因此 **`LIVE NO-GO` 不变**。

---

## 1. 资金路径回顾（判定基准）

```
交易所成交 → TradeEvent → FillFact（唯一规范化）→ FillWAL(append+fsync)
                                                 → FillLedger（内存幂等）
                                                 → 订单聚合 / 风控仓位
结算（oracle resolved）
  → Preview（只读：取 open fill 集合 + 计算 PnL）
  → PG 单事务：settlements + accounting_effects + pnl_records   COMMIT
  → 内存 commit（fill 标记 settled / 订单 settled）
  → report_pnl
```

资金正确性依赖三个不变量：

1. **成交事实唯一**：同一 `trade_id` 只能有一份事实，且重启后仍在。
2. **成交集合完整**：结算所用的集合必须等于真实成交集合（不少、不多）。
3. **结算幂等**：同一结算事件重复到达，不得二次计入 PnL；不同结算事件不得被误判为同一事件。

---

## 2. 逐项影响

### 2.1 `P0-01` — `AlreadyApplied` 成交集合身份（Digest v2 + `pnl_records` 关联）

| 维度 | 内容 |
|---|---|
| 修复前风险 | `AlreadyApplied` 主要比较 Settlement canonical 字段与 PnL 总额；**两组不同成交可能总额相同**，被判为“已应用”，于是 DB 与内存分叉后继续返回成功。 |
| 本轮改动 | ① Digest v2 长度前缀编码，覆盖 `trade_id`/`order_id`/`client_order_id`/`direction`/`token_id`/`side`/`limit_price`/`filled_price`/`size`/`fee`/`fee_rate_bps`/`filled_at`；NULL 与空串/0 严格区分；② `AlreadyApplied` 通过同事务 `pnl_records(realized_fill, settlement_id, fill_id)` 反查 DB 成交集合，与请求 digest **全量**比较；③ 关联缺失/额外/缺失/字段差异 → `Conflict` + Halt。 |
| 对资金的影响 | 消除“总额相同→误判同一次结算”导致的**重复计入或漏计结算**；把“不确定”转成 Halt，而不是继续交易。 |
| 未验证假设 | ① `pnl_records` 审计行**不会被清理/归档**（一旦删除，`AlreadyApplied` 恒 `Conflict` → Halt，属可用性损失，非资金损失）；② `fills.id` 主键稳定且不重排；③ 同一 settlement 的 `pnl_records` 与 `fills` 在同一事务内可见。 |
| 残余风险 | 若复审不接受“用审计表承载身份关联”，则本项结论作废（需改 `fills.settlement_id` migration）。**该设计需独立复审。** |

### 2.2 `P0-01` — 空 Preview fail-closed

| 维度 | 内容 |
|---|---|
| 修复前风险 | 内存 `preview.fills` 为空时，只要 DB 是 `ACCOUNTED` 就直接返回成功 → 重启/内存丢失后再次收到同一结算，可能**二次结算**。 |
| 本轮改动 | 空集合时调用 `preview_settled(token, outcome, settled_at)` 取内存已结算快照复核；非空则走只读 `verify_already_applied`；**仍为空且 DB `ACCOUNTED` → `Conflict` + Halt**。 |
| 对资金的影响 | 把“空集合=没事”改为“空集合必须能证明已结算”，阻断二次入账路径。 |
| 未验证假设 | 进程重启后 `preview_settled` 能恢复到与 DB 一致（依赖 `FillLedger` 由 WAL 重建，见 2.4）。若 WAL 丢事实，则会 Halt 而非静默成功——方向正确。 |

### 2.3 `P0-01` — 同 token 仅允许一个 `ACCOUNTED settlement_id`

| 维度 | 内容 |
|---|---|
| 本轮改动 | 新增守卫：同一 token 已存在 `ACCOUNTED` 结算时，第二个不同 `settlement_id` → `Conflict`。 |
| 对资金的影响 | 防止同一 token 的两个结算身份各自计一次 PnL（重复入账）。 |
| 未验证假设 | **业务上确实不存在**同一 token 多次合法结算（如重新挂牌 / 争议改判 / 分批结算）。若存在，将被误判 Conflict → Halt（安全但阻塞）。需业务确认。 |

### 2.4 `P0-02` — WAL 幂等 / 冲突 / 恢复集合核对

| 维度 | 内容 |
|---|---|
| 修复前风险 | ① 重复 append 同一事实会让 replay 重复计数；② 同 `trade_id` 异事实可能被静默当重复；③ replay “成功”但 Ledger 少/多几条，无任何校验。 |
| 本轮改动 | ① WAL 内建事实索引：同身份同事实 → Duplicate（不追加），异事实 → `WalAppendError::Conflict`；② `FillRecord::from_fact` 统一构造，恢复不再丢 `client/direction/fee_rate_bps`；③ 启动时 `verify_matches_wal(facts)` 比较 WAL 集合与 Ledger 集合的规范化 digest，不一致 → Halt，production 拒绝启动；④ 服务层 **WAL 先于内存**。 |
| 对资金的影响 | 消除“重复成交→仓位/成本重复累加”和“恢复少几条→仓位低估、结算按残缺集合计算”两类直接资金错误；把集合不一致变为拒绝交易。 |
| 未验证假设 | WAL 文件只由本进程追加，不被外部截断/改写；`filled_at` 为秒级且同一事实两侧一致。 |
| 残余风险（阻断关闭） | **交易所侧完整性未对账**：WAL 可以“自洽且完整地记录了错误集合”（例如进程在收到成交前就崩溃、或订阅丢消息）。此时 Ledger 与 WAL 完全一致，但都少于真实成交 → 仓位低估、结算少算。**必须由 completeness reconciliation 补齐，当前 BLOCKED。** |

### 2.5 `P0-02` — Recovery 冲突语义

| 维度 | 内容 |
|---|---|
| 修复前风险 | `apply_recovery` 的 `MarkOrderFilled` 对同 `trade_id` 异事实返回 `Skipped(duplicate)`，等同于“放过”，订单仍可能被标记成交/沿用旧事实。 |
| 本轮改动 | 先用 `FillFact`（含 OrderStore 的 client/direction/limit_price）+ `known_trade_matches` 判定：`Some(true)` → Skipped；`Some(false)` → **Failed + `halt_persisted`**；`None` → 走正常入账并要求最终确实入账，否则 Failed。 |
| 对资金的影响 | 恢复过程不再把“账实不符”降级为“重复”，避免以错误事实继续运行；Halt 保证不会在分歧状态下下单/结算。 |

### 2.6 `P1-01` — 身份字段贯穿

| 维度 | 内容 |
|---|---|
| 本轮改动 | `FillRecord` 保留 `client_order_id` / `direction` / `fee_rate_bps`；WAL、Ledger、PG 重复检查使用同一字段集合；价格按 **bit 级**比较（非 epsilon）；判重顺序 WAL 先于 Ledger。 |
| 对资金的影响 | 防止“价格差 1e-9 被视为相同”导致的成交合并；防止 `fee_rate_bps` 差异被忽略（一旦手续费接入，费率不同即事实不同）。 |
| 未验证假设 | `market_id` / `outcome` / `pnl` **不属于**逐笔成交身份（由 token 映射/结算派生）。该边界已在本轮报告中明确，需复审确认。 |
| 副作用 | 口径收紧后，历史“同 trade_id 但时间/价格不同”的异常数据会在 replay 时 fail-closed。属预期行为，但会造成存量数据启动失败。 |

### 2.7 `P1-05` — Early / Recovery Gate 分离

| 维度 | 内容 |
|---|---|
| 修复前风险 | 单一 gate 容易被“基础设施就绪”满足，从而在恢复（WAL/Projection/PnL/Settlement）未完成时进入 READY；Halt 状态也可能不阻断 READY。 |
| 本轮改动 | `evaluate_early_startup` 只检查 env / DB URL / Repository / Gate 可读；`evaluate_startup` 保留 5 项 `REQUIRED_STEPS` 并追加 `halt_active`；server 顺序为 Early → 仓储 → 持久 Halt → 恢复 → Recovery Gate → READY。 |
| 对资金的影响 | 保证“未完成恢复就绝不允许交易”，避免在成交集合不完整时接受新单并结算。 |
| 未验证假设 | 启动顺序在真实二进制中不被绕过（当前只有装配函数级测试，进程级未验证）。 |

### 2.8 `P1-02` — 手续费（BLOCKED）

| 维度 | 内容 |
|---|---|
| 现状 | 生产路径成交构造处 `fee: 0.0`、`fee_rate_bps: None`（`service.rs:1178-1179`、`1339-1340`、`1760`、`1951`）；`fee_rate_bps` 仅在 Digest 输入侧解析（`974-977`），未从交易所费率计算。 |
| 对资金的影响 | 已实现 PnL = 毛 PnL。若真实存在 taker fee，则**已实现 PnL 与权益被系统性高估**；基于 PnL 的风控阈值/仓位限制会**低估**真实风险。 |
| 为何不改 | 无权威费率口径（maker/taker、按 notional 还是按 shares、四舍五入、返佣、结算币种），无真实样本可验证；擅自取值会制造新的错误。 |
| 保护措施 | `fee` 与 `fee_rate_bps` 已进入 Digest/WAL 身份；一旦接入，历史记录会因字段不同而 `Conflict`（可检测，而非静默混用）。 |
| 结论 | **BLOCKED**，不得以 `fee=0` 视为已修复。 |

### 2.9 `P0-03` — 结算身份（BLOCKED）

| 维度 | 内容 |
|---|---|
| 现状 | `MarketEventPoller::mark_settled_with_identity(token, outcome, settled_at, Option<String>)` 存在，但唯一调用方 `mark_settled` 固定传 `None`；Poller 消费的行情/结算事件中无 `settlement_id` 字段。 |
| 对资金的影响 | 没有稳定唯一 ID 时，无法区分“同一结算重放”与“新结算”，只能靠 `(token, settled_at, outcome)` 近似。近似判定一旦出错：重复 → 二次入账；不同 → 漏结算。 |
| 当前处理 | 消费端在缺失 ID 时 fail-closed（拒绝 D1 持久化路径）。**这保护了资金，但使生产无法完成结算。** |
| 结论 | **BLOCKED**，需上游字段/样本；详见 `PHASE3_ROUND07_BLOCKED_ITEMS_2026-11-17.md`。 |

---

## 3. 汇总：风险变化

| 风险 | 本轮前 | 本轮后 | 依据 |
|---|---|---|---|
| 重复成交导致仓位/成本重复累加 | 中高 | **低** | WAL 索引幂等 + Ledger 幂等 + 集合摘要核对 |
| 恢复缺失成交导致仓位低估 | 高 | **中**（仅剩“交易所少报”这一类） | `verify_matches_wal` 只能保证 WAL↔Ledger 一致 |
| 同一结算重复入账 | 中高 | **低** | Digest v2 + 集合全量比较 + 空 Preview fail-closed |
| 两笔不同结算被误判同一 | 中 | **低** | `pnl_records` 关联 + 同 token 单 settlement 守卫 |
| 恢复期以冲突冒充重复继续运行 | 中 | **低** | `apply_recovery` Conflict → Failed + Halt |
| 恢复未完成即 READY | 中 | **低** | Early/Recovery Gate 拆分 + `halted` 阻断 |
| 手续费缺失导致净 PnL 高估 | 高 | **高（未变）** | `P1-02` BLOCKED |
| 结算身份不可证明 | 高 | **高（未变）** | `P0-03` BLOCKED |
| 交易所少报成交 | 高 | **高（未变）** | `P0-02` reconciliation BLOCKED |

---

## 4. 未验证假设清单（复审重点）

1. `pnl_records` 行**永久保留**且不可被业务清理；否则 `AlreadyApplied` 恒 Conflict。
2. `fills.id` 稳定、不复用、不重排；`fill_id` 可跨重启引用。
3. `preview_settled` 的内存快照与 DB `ACCOUNTED` 状态同源（依赖 WAL 重建完整性）。
4. 同一 token 不存在合法多次结算。
5. 生产所有成交路径 `fee=0`（即当前假设手续费为零）——**该假设本身未被验证**。
6. `filled_at` 秒级精度、两侧同源；价格可 bit 级对齐（f64 序列化往返无损）。
7. WAL 文件仅本进程追加，无外部截断/轮转。
8. 判定“重复”时不依赖本机时钟。
9. 结算金额精度：`outcome` 4 位小数、其余 6 位小数；超出精度会被拒绝而非静默截断。

---

## 5. 结论

- 本轮把 4 类**可复现的账务错误**转化为“拒绝交易 / Halt”，方向与实盘资金安全一致。
- 仍有 3 类**外部不可证**风险（交易所少报、手续费缺失、结算身份缺失），全部 BLOCKED。
- 在任何一项 BLOCKED 关闭并由独立审查确认之前，**不得开启真实资金交易**。
