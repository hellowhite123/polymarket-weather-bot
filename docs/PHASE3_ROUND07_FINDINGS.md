# Phase 3 / Round 07 独立审计 Finding 明细

- **审计者**：WorkBuddy（旺财），2026-11-26
- **证据通道标注**：`【直读】` = 直接读取源码；`【旁路】` = 经 `PHASE3_ROUND07_COMPLETE_GIT_DIFF_2026-11-17.md` §2.4 整文件归档 + mtime 一致性交叉验证（DACL 损坏文件），**终验已于 2026-11-26 完成（DACL 修复后 4 文件直读，与归档结论逐项对拍一致，差异为零——见 R7-REV-006 终验记录）**
- **测试证据说明**：按委托方指示本轮未运行任何测试，所有"测试报告声称"均为待验证

---

## R7-REV-001：同 token 不同 settlement_id 的并发竞争缺少数据库级串行化与真实并发测试

- 严重等级：**P0**
- 当前状态：**VERIFIED（2026-11-26 夜，Round 08 复审：T-01 advisory lock + 0004 唯一约束 + 双 sid N=20 并发测试，审计方独立复跑 5 passed；生产前置条件见 R7-REV-001 部署清单）**
- 涉及文件：`src/fast/settlement_repo.rs`、`db/migrations/0001_init.up.sql`、`db/tests/test_trading_schema.py`
- 涉及函数：`SettlementRepo::commit_settlement`（token 守卫段）、`ensure_fill_settled`（pnl_records 关联校验段）
- 关联原始问题：P0-01 / 审计指令 R7-REV-001
- 是否影响实盘：**是（实盘准入前置条件）**

### 1. 源码证据【旁路】
`settlement_repo.rs` `commit_settlement` 开头的 token 守卫（diff 归档行 5769-5787，对应文件约 191-209 行）：

```sql
SELECT settlement_id FROM accounting_effects
  WHERE account_id = $1 AND token_id = $2 AND settlement_id <> $3
  LIMIT 1
```

事务内普通 SELECT，**无 `FOR UPDATE`、无 advisory lock、无 SERIALIZABLE/RR 隔离设置**，随后直接 INSERT。

数据库侧（`0001_init.up.sql` 直读）：
- `settlements` PK = `(account_id, settlement_id)`（:327）；`accounting_effects` PK = `(account_id, settlement_id)`（:352）；
- **不存在任何 `(account_id, token_id)` 级别的唯一约束或过滤唯一索引**；
- 唯一可拦截的数据库级约束是 `uq_pnl_fill (platform, account_id, pnl_type, fill_id) WHERE fill_id IS NOT NULL`（:388-389）。

### 2. 问题分析
- 事务 A、B（不同 settlement_id、同 token）并发：两个 token 守卫 SELECT 互相看不到未提交写入 → 双双通过（check-then-act write-skew）。
- 若两请求的成交集合重叠：B 在 `pnl_records` 关联校验处（diff 归档 5957-5975，`linked != 1 → Conflict`）被 `uq_pnl_fill` 拦截并整体回滚——**重叠场景有数据库级兜底**。
- 若成交集合不相交（理论上同 token 的两份快照几乎同时生成且 fill 集不同）：两个 effect 都提交 → **同 token 两个 ACCOUNTED 结算**（账面不双计同一笔 fill，但"同 token 单结算"不变量被破坏；此后该 token 的任何后续结算请求恒 Conflict → Halt，可用性损失）。
- 审计指令明确要求：**"两个不同 settlement_id 同时争夺同一个 (account_id, token_id)"的真实 PostgreSQL 并发测试**。现状：
  - `test_concurrent_duplicate_settlement_exactly_one_effect`（diff 归档 7082-7110）——并发但 **同一 settlement_id**（`stl-conc`），指令明言此类测试不能替代；
  - `test_different_settlement_same_token_is_rejected`（diff 归档 7756-7777）——不同 settlement_id 但**串行**（先 `await` 再提交）；
  - Python 侧 `test_d1_concurrent_accounting_effect_exactly_once`（test_trading_schema.py:923-969）——**同一 settlement_id**（`stl-d1c`）。
  - **该测试在全仓中不存在。**

### 3. 资金影响
- 重复入账：重叠 fill 场景由 `uq_pnl_fill` 兜底（需测试证实）；不相交场景会计金额不直接翻倍但不变量破坏；
- 防线正确性建立在"READ COMMITTED + 唯一索引等待 + linked-count 校验 + 事务回滚"的推理链上，**未经任何测试证实**——按本审计标准即不得宣称安全。

### 4. 测试证据
已有：同 sid 并发测试、串行双 sid 测试。缺失：指令要求的并发双 sid 同 token 测试（断言：恰一个 `CommitOutcome::Applied` / 另一个 `Conflict` / `accounting_effects` 恰一行该 token / 无孤儿 `pnl_records`）。

### 5. 整改建议（最小范围）
1. 新增并发测试（Rust，真实 PG，两个连接池、`tokio::join!`，双 sid 同 token 同 fill 集 + 不相交 fill 集两个变体）。
2. 数据库级串行化最小方案：`accounting_effects` 增加过滤唯一索引 `UNIQUE (account_id, token_id)`（新 migration 0004，需批准），并在守卫失败路径保留现 Conflict 语义。
3. 或保守方案：token 守卫改为 `pg_advisory_xact_lock(hashtext(account||token))`（不动 schema），配并发测试。

### 6. 验收条件
并发双 sid 测试两变体通过；`SELECT count(*) FROM accounting_effects WHERE account_id=$1 AND token_id=$2` 恒 ≤ 1；失败事务零残留（`pnl_records`/`fills` 无孤儿写入）。

### 7. 证据不足项
settlement_repo.rs 已于 2026-11-26 完成直读终验（与旁路结论一致：token 守卫实际 :190-208、linked-count :378-396、effect_identity :1034-1045）；并发行为推断仍未经实际运行证实。

---

## R7-REV-002：手续费字段在解析层可得却被丢弃，`fee=0` 为硬编码

- 严重等级：**P1（实盘阻断）**
- 当前状态：**BLOCKED（维持 P1-02；新增代码证据）**
- 涉及文件：`src/fast/market_events.rs`、`src/grpc/service.rs`、`src/fast/state_sync.rs`
- 涉及函数：`poll_trades`（TradeEvent 构造）、`on_market_trade`、`apply_recovery`、`RemoteTrade`
- 是否影响实盘：**是**

### 1. 源码证据【直读】
1. `market_events.rs:224-225`：`TradeApiResponse` **已解析**上游字段 `feeRateBps`（`#[serde(rename = "feeRateBps")] fee_rate_bps: String`）；
2. `market_events.rs:483-497`：`TradeEvent` 构造**完全未使用** `t.fee_rate_bps`；`TradeEvent` 结构体（123-141）无任何 fee 字段；
3. `service.rs:1178-1179`：`fee: 0.0, fee_rate_bps: None` 硬编码（`apply_recovery` 同，1339-1340）；
4. `state_sync.rs:60`：`RemoteTrade`（交易所对账源）同样不含 fee 字段。

### 2. 问题分析
手续费链路断裂点在 **TradeEvent 转换层**：上游 payload 提供的 `feeRateBps` 被解析后丢弃。P1-02 维持 BLOCKED 仍然正确（权威口径/金额/币种/舍入/返佣/样本未定），但"缺数据"的说法需修正为"**有字段、未接线**"——部分整改（字段贯穿至 FillFact）不需要上游新输入，只需口径裁决。

### 3. 资金影响
净 PnL 系统性高估、风控阈值失真——维持原评估"高（未变）"。

### 4. 测试证据
全部测试使用 `fee: 0.0 / fee_rate_bps: Some(0)` 样本（fill_wal.rs:787-788 等）；无真实 API payload 样本回放。

### 5. 整改建议
最小整改分两步：①口径裁决（业务/财务输入）；②字段贯穿（`TradeApiResponse.fee_rate_bps` → `TradeEvent` → `FillFact.fee_rate_bps`），缺失时 fail-closed（禁止进入 ACCOUNTED）——与 BLOCKED_ITEMS §2.4 建议契约一致，本轮仅确认断点位置。

### 6. 验收条件
≥3 条真实成交流水（含 0 费与收费各一）回放测试；fee 缺失时结算拒绝进入 ACCOUNTED。

### 7. 证据不足项
`feeRateBps` 在真实 payload 中是否总是非空、是否为权威值——待样本。

---

## R7-REV-003：WAL append/fsync 失败路径只做内存 Halt，不持久化

- 严重等级：**P1**
- 当前状态：**VERIFIED（2026-11-26 夜，Round 08 复审：T-02 DEC-0007 两层保护完整落地——fatal 信号底层无 exit、生命周期层 sidecar+exit(70)、fatal 粘性；审计方独立复跑 fatal 用例 5 passed + 全量 535 passed）**
- 涉及文件：`src/grpc/service.rs`、`src/fast/fill_wal.rs`
- 涉及函数：`on_market_trade`（WAL 失败分支）、`halt_persisted`
- 是否影响实盘：**是（资金事实恢复路径）**

### 1. 源码证据【直读】
`service.rs:1186-1211`：
```rust
if let Some(wal) = self.fill_wal.as_ref() {
    match wal.append_fill(&fact) {
        Ok(_) => {}
        Err(e @ WalAppendError::Conflict(_)) => { /* halt_persisted ✅ */ }
        Err(e) => {
            // FAIL-CLOSED 停新单，内存未入账
            self.trading_gate.halt(...);   // ← 仅内存 Halt，非 halt_persisted
            return;
        }
    }
}
```
对照：`halt_persisted`（service.rs:596-614）本身也是 **best-effort**——PG 写失败时返回 `MemoryOnly`，仅 error! 日志。

### 2. 问题分析
磁盘满 / IO 错误 / fsync 失败时：成交事实未持久化（正确，未入账）+ 内存停单（正确）；但 **Halt 未落库**。若进程随后退出（磁盘故障常伴随崩溃/人工重启）：
- 重启时 `settlement_gate_state` 无该 Halt 记录；
- WAL replay 正常（无该笔成交，无冲突）→ 各恢复步骤通过；
- 该笔真实成交在本地无任何痕迹，且 `reconcile_token_completeness` 未接线（R7-REV-007）→ **静默少记成交，仓位低估**。
这正是审计指令 R7-REV-003 场景 2/3/4/5 的完整链路。

### 3. 资金影响
漏记成交 → 仓位/风险敞口低估 → 结算按残缺集合计算。方向为"少算"而非"重复"，但属资金事实完整性破坏。

### 4. 测试证据
`test_wal_append_fsync_failure_and_disk_full_do_not_accept`（fill_wal.rs:794-816）仅验证"append 失败不接收"；**无**"失败后进程退出重启、Halt 状态与成交集合"的端到端测试（kill 注入本身是 P0-02 已知 BLOCKED 项）。

### 5. 整改建议
最小整改：该分支改为 `halt_persisted`（与 Conflict 路径一致）。进一步（需裁决）：`MemoryOnly` 返回时进程主动退出（fail-closed 到底），把"无法证明持久化"升级为"停机"。

### 6. 验收条件
故障注入测试：fsync 失败 → 断言 `settlement_gate_state.halted=true`；模拟重启 → 断言启动时恢复 Halt、不进入 READY。

### 7. 证据不足项
无（源码直读；测试待新增后运行）。

---

## R7-REV-004：WAL 归档轮转不检查投影水位；安全清理函数生产零调用

- 严重等级：**P1**（触发条件较远但违反"未投影数据不得清理"红线）
- 当前状态：**VERIFIED（2026-11-26 晚复审：T-03 fail-closed 拒轮转 + 独立复跑测试通过）**
- 涉及文件：`src/fast/fill_wal.rs`
- 涉及函数：`rotate_locked_if_needed`、`cleanup_projected_archives`
- 是否影响实盘：是（长期运行后）

### 1. 源码证据【直读】
`fill_wal.rs:589-632`：轮转逻辑 `for idx in (1..max_archives).rev() { rename(.idx → .idx+1) }` 后 `rename(active → .1)`。槽位全满（`DEFAULT_MAX_RETAINED_ARCHIVES=32`）时，`rename(.31→.32)` **无条件覆盖**最旧归档 `.32` 的内容（`std::fs::rename` 替换已存在目标）。轮转全程**不读取投影水位**。
`fill_wal.rs:634-655`：`cleanup_projected_archives(durable_projected_seq)` 是带水位校验的安全清理（`last_seq <= durable_projected_seq` 才删）——但**全仓生产调用为零**（grep 实证：仅定义与测试）。

### 2. 问题分析
- 投影水位目前**不存在**（`fill_ingest_state` 未实现、FillProjection 未接线，MT-P3-04）。
- 32×64MB ≈ 2GB 成交量后，每次轮转都会丢掉最旧归档的 WAL 事实；若其中有未投影（必然，因为投影没接线）事实 → **耐久成交事实静默丢失** → 重放集合不完整 → 仓位/PnL 错误。
- Windows 上 `rename` 替换已存在文件的行为本身可用（rust `std::fs::rename` 使用替换语义），因此不会报错停机——是**静默丢失**而非 fail-closed。

### 3. 资金影响
恢复集合不完整 → 结算按残缺集合计算 → 少算 PnL。

### 4. 测试证据
`test_wal_rotation_and_safe_cleanup`（fill_wal.rs:890-911）只测 6 次轮转 + `cleanup_projected_archives` 的行为；**无** 32 槽饱和轮转测试、无"轮转丢未投影数据"的反例测试、无 Windows 长路径/进程中断恢复测试（审计指令 R7-REV-004 要求的场景全部缺失）。

### 5. 整改建议
最小整改：轮转前检查最旧归档是否已投影（需投影水位表，依赖 MT-P3-04）；过渡期保守方案：轮转饱和时返回 `Err`（fail-closed 停新单）而非覆盖。禁止为修轮转而删未投影 WAL。

### 6. 验收条件
32 槽饱和轮转测试（断言：未投影归档不被覆盖 / 或 append 返回 Io 错误 fail-closed）；Windows MSVC 下进程中断后重启 replay 完整性测试。

### 7. 证据不足项
无（源码直读）。

---

## R7-REV-005：effect_identity() 使用 `|` 分隔符编码，无字符集校验与碰撞测试

- 严重等级：**P2**
- 当前状态：**VERIFIED（2026-11-26 晚复审：T-06 字符集校验 + 反例测试，独立复跑通过；编码原则不一致部分按原建议不强制改编码）**
- 涉及文件：`src/fast/settlement_repo.rs`
- 涉及函数：`effect_identity`
- 是否影响实盘：间接（当前用途碰撞后果有限）

### 1. 源码证据【旁路】
`effect_identity`（diff 归档 6613-6624，文件约 1035-1046 行）：
```rust
let raw = format!("{}|{}|{}|{}|{}|{}", account_id, settlement_id, token_id, outcome, settlement_ts, pnl_delta);
Ok(format!("eff-{}", &sha256_hex(raw.as_bytes())[..32]))
```
`validate_request` 不拒绝字段含 `|`；无碰撞测试。

### 2. 问题分析
- 字段含 `|` 时存在编码歧义（如 account="a|b" 与 settlement_id="c" vs account="a" 与 settlement_id="b|c" 拼出同一 raw）。
- 缓解：`effect_identity` 仅作 `settlements.accounting_effect_id` 的派生对照值（同一请求在两处独立计算后比对），**非数据库唯一键**（唯一键是 `(account_id, settlement_id)`）；account/token 实际取值为地址/数字串，不含 `|`；settlement_id 上游字符集未知（P0-03 未决）。
- 与 Digest v2 的长度前缀编码原则**不一致**——审计指令要求核实这一点，结论：是。

### 3. 资金影响
低（当前用途下碰撞不改变唯一性判定）；若未来 effect_id 被用作唯一键则升级。

### 4. 测试证据
无碰撞测试。

### 5. 整改建议
最小整改二选一：`validate_request` 拒绝 account/token/settlement_id 含 `|` 或控制字符；或改长度前缀编码（与 fill_set_digest 同法）。并补碰撞测试。

### 6. 验收条件
含 `|` 的字段被拒绝（或编码无歧义）的单元测试。

### 7. 证据不足项
settlement_id 真实字符集（待上游 P0-03 材料）。

---

## R7-REV-006：4 个核心文件 DACL 损坏不可读 + Round 06/07 全部整改未提交版本控制

- 严重等级：**P0（审计基础设施 / 工程治理）**
- 当前状态：**VERIFIED（2026-11-26 审计方判定：DACL 已修复 + 终验对拍差异为零 + Round 06/07 全部 commit 入库，三证据齐全；判定人旺财，非实施者）**
- 涉及文件：`fill_identity.rs`、`settlement_repo.rs`、`startup_gate.rs`、`pg_test_support.rs`（DACL）；整个工作区（未提交）
- 是否影响实盘：间接但重大

### 1. 源码证据【直读】
- `Get-Content` / Read 工具 / `icacls` 对上述 4 文件全部"拒绝访问"；同目录 `fill_wal.rs` ACL 正常（`OWNER RIGHTS:(F)`）——与已知 sandbox-cli 损坏 `.rs` 文件 DACL 问题吻合；
- `git status`：HEAD 为 2026-10-19，Round 06/07 的 6 个新 Rust 文件 + 迁移 0002/0003 + 16 个修改**全部未提交**。**这 4 个不可读文件没有任何受版本控制的副本**——当前状态下若磁盘/DACL 问题恶化，P0-01 的核心实现可能不可恢复。
- 本审计的旁路通道（diff 归档）依赖实施者文档，若归档有误无法对拍。

### 1b. 终验记录（2026-11-26，DACL 修复后直读，审计者：旺财）

用户以管理员执行 takeown/icacls 后 4 文件全部恢复可读，直读全文并与旁路归档结论逐项对拍：

| 终验对象 | 直读实测 | 旁路归档声称 | 对拍 |
|---|---|---|---|
| `fill_identity.rs` | 长度前缀编码（:141-178 `push_str`/`push_opt_str`）；quantize half-away-from-zero + 1e12 守卫（:196-208）；NULL/空串区分、`\|` 碰撞、重复 trade_id 拒绝测试（:327-385） | 同口径 | ✅ 一致 |
| `settlement_repo.rs` token 守卫 | :190-208 check-then-act SELECT（`WHERE account_id=$1 AND token_id=$2 AND settlement_id<>$3 LIMIT 1`），普通 SELECT 无 FOR UPDATE/advisory lock | 归档行 5769-5787 同实现 | ✅ 一致 |
| `settlement_repo.rs` linked-count | :378-396 `count(*) … fill_id=$3 AND settlement_id=$4`，`linked != 1 → Conflict` | 归档 5957-5975 | ✅ 一致 |
| `settlement_repo.rs` effect_identity | :1034-1045 `format!("{}|{}|{}|{}|{}|{}")` + sha256 截断 32 | 归档 6613-6624 | ✅ 一致 |
| `settlement_repo.rs` validate_already_applied | :890-1032 DB/请求双侧 CanonicalFill 规范化 → `fill_set_digest` 全量摘要比较 + `digest_hint` | "全量摘要比较" | ✅ 一致 |
| `startup_gate.rs` | REQUIRED_STEPS 5 项（:22-28）；recovery_steps() 3 项恒 Unavailable（:281-292）；测试断言 blockers=3（:505-521） | 同口径 | ✅ 一致 |
| `pg_test_support.rs` | DROP SCHEMA public CASCADE + 0001/0002/0003 顺序应用（:20-42，OnceCell 单次） | 同口径 | ✅ 一致 |

附带核查：`validate_request`（settlement_repo.rs:859-876）前置校验 `client_order_id` 非空与 `direction ∈ {BUY_YES, BUY_NO}`（FillIdentity 错误兜底），`ensure_fill_settled` 的 `unwrap()`（:1053-1054）有前置保证，**不构成新 Finding**（防御深度可议，不升级）。

**终验结论**：归档与实际源码差异为零；所有基于【旁路】通道的 Finding（R7-REV-001/005/006/010 相关证据）证据等级恢复为直读级。文件可读性问题已解除；**未提交 Git 部分维持**（见整改建议 3）。

### 2. 问题分析
资金安全代码的"存在性"本身不受保护；审计三证据要求中的源码证据链受损。

### 3. 资金影响
间接（可恢复性/可审计性）。

### 4. 测试证据
不适用。

### 5. 整改建议
1. ~~用户以管理员身份执行 `takeown` + `icacls /grant`~~ **已完成（2026-11-26）**；
2. ~~文件恢复可读后立即核验内容与 diff 归档一致~~ **已完成（2026-11-26 终验对拍一致，见 §1b）**；
3. **尽快 commit**（保持 `LIVE = NO-GO` 标注不关闭任何 Finding 的前提下）——建议按状态包 §8 的"可提交候选"清单执行。

### 6. 验收条件
4 文件可读、`git status` 清零（或仅剩已知未提交项归零）、构建通过。

### 7. 证据不足项
无。

---

## R7-REV-007：交易所成交完整性对账未接线（P0-02 缺口的直接代码证据）

- 严重等级：**P1（P0-02 的组成部分，实盘阻断）**
- 当前状态：**OPEN（对应 P0-02 维持 IN_PROGRESS）**
- 涉及文件：`src/fast/fill_wal.rs`、`src/grpc/service.rs`、`src/bin/server.rs`
- 涉及函数：`reconcile_token_completeness`、`consume_trade_events`
- 是否影响实盘：**是**

### 1. 源码证据【直读】
- `reconcile_token_completeness`（fill_wal.rs:704-769）实现完整（Gap/Unknown/Complete 三态 + 测试），但**生产调用点为零**（grep 全仓：仅测试调用）；
- `server.rs:159-163`：`wal_step` 即使 replay+集合核对通过也显式 `Unavailable("completeness reconciliation BLOCKED")` → production Recovery Gate 必拒（正确的 fail-closed）；
- `service.rs:1603-1608`：broadcast `Lagged(n)` → 告警后 `continue`（丢弃事件），日志自述"依赖 StateSync 对账兜底"，而 StateSync 只对账订单/持仓、**不还原逐笔成交**（blocked-items 报告已承认，源码一致）。

### 2. 问题分析
"WAL 与 Ledger 一致 ≠ 与交易所一致"在代码中的体现完整；剩余缺口是外部依赖（只读成交流水 API + 水位持久化）。

### 3. 资金影响
漏收成交不可检测 → 仓位低估（BLOCKED 项，维持）。

### 4. 测试证据
`test_reconcile_completeness_detects_missing_and_unknown`（fill_wal.rs:914-958）覆盖纯函数行为；无生产接线测试（因为未接线）。

### 5. 整改建议
维持 BLOCKED_ITEMS §3.2 的建议契约（水位 + remote-window 对账）；接线后 `fill_wal_replay` 步骤才允许 Ok。

### 6. 验收条件
启动时 `missing_local` / `extra_local` 判定接入 `fill_wal_replay` 步骤；含丢事件注入的端到端测试。

### 7. 证据不足项
交易所 API 可得性（外部条件）。

---

## R7-REV-008：fill_projection 冲突校验字段集不完整（4 个身份字段缺席）

- 严重等级：**P2**（该路径当前未接线；接线前应修复）
- 当前状态：**OPEN**
- 涉及文件：`src/fast/fill_projection.rs`
- 涉及函数：`FillProjectionRepo::project`（已存在 fill 的校验分支）
- 是否影响实盘：暂否（未接线）；接线后是

### 1. 源码证据【直读】
`fill_projection.rs:290-348`：`ON CONFLICT DO NOTHING` 后的校验只比较 8 字段（order_id / client_order_id / exchange_order_id / side / token_id / filled_price / size / fee），**不比较 `limit_price`、`fee_rate_bps`、`direction`、`filled_at`**——而这四项都参与了 WAL/Ledger 的成交身份。
对照：settlement 路径 `ensure_fill_settled`【旁路】的校验包含全部 11 字段（含 `limit_price IS NOT DISTINCT FROM`、`filled_at`、`fee_rate_bps`）。

### 2. 问题分析
审计指令 §12 第 6-9 项检查点的答案均为"否"。上游 WAL 会拦截同 trade_id 异字段事实，因此实际触发面窄；但 DB 层作为持久权威应自洽，不能以"上游会拦"替代。

### 3. 资金影响
低（当前）；接线后若发生 DB 行与 WAL 事实字段级不一致将静默放行。

### 4. 测试证据
现有投影测试覆盖幂等/冲突/批量原子/并发/重启，**无**"同 trade_id 异 limit_price/fee_rate_bps/direction/filled_at"变体。

### 5. 整改建议
校验 SQL 补齐 4 字段（与 ensure_fill_settled 对齐）；补 4 个反例测试。

### 6. 验收条件
4 个字段差异各自触发 `ConflictingFill`。

### 7. 证据不足项
无。

---

## R7-REV-009：Migration CHECKSUMS 登记值与文件实际哈希不符（0001_init.up.sql）

- 严重等级：**P2**（schema 治理）
- 当前状态：**VERIFIED（2026-11-26 晚复审：T-05 修正登记值 + 审计方独立复算 e1402c25… 与 manifest 一致 + 对拍脚本 6/6 通过）**
- 涉及文件：`db/migrations/CHECKSUMS.txt`、`db/migrations/0001_init.up.sql`
- 是否影响实盘：否（治理）

### 1. 源码证据【直读】
独立复算（Get-FileHash SHA256）：`0001_init.up.sql` 实际 `e1402c25…`，登记 `7aacb461…`；其余 5 文件（0001.down / 0002 up+down / 0003 up+down）全部吻合。已排除 EOL 干扰：`git hash-object` 与 `git rev-parse HEAD:file` 相等（blob 与工作区一致）、无 autocrlf 换写；0002 文件 0 个 CR 字节。

### 2. 问题分析
0001 的登记值自登记起就与文件字节不符（可能是登记时计算的是旧版本内容后文件又被改写而未更新登记）。`schema_migrations` 表内 INSERT 的 checksum 是占位串（'sha256:see-db/migrations/CHECKSUMS.txt'），双通道都不具备真实校验能力。

### 3. 资金影响
无直接；Schema 变更审计链受损。

### 4. 测试证据
`test_schema_migrations_record_versions` 只验证版本行存在，不校验哈希。

### 5. 整改建议
重算并更新登记值；`schema_migrations` 写入真实哈希（或至少 CHECKSUMS 与库内一致化）；把哈希校验纳入迁移测试。

### 6. 验收条件
6 个文件哈希全部对拍通过；含哈希校验的测试加入 `db/tests`。

### 7. 证据不足项
登记值为何不符（历史原因无法溯源）。

---

## R7-REV-010：orders 唯一键不含 account_id，跨账户订单归属风险

- 严重等级：**P2**（当前单账户部署风险低）
- 当前状态：**OPEN**
- 涉及文件：`db/migrations/0001_init.up.sql:182`、`src/fast/fill_projection.rs`、`src/fast/settlement_repo.rs`（旁路）
- 是否影响实盘：暂否

### 1. 源码证据【直读】
`uq_orders_platform_client UNIQUE (platform, client_order_id)`（0001:182）；`fill_projection.rs:194` 的 `ON CONFLICT (platform, client_order_id)`；ensure_fill_settled【旁路】同键。schema 测试有多账户系列（trade/settlement/positions/signals，test_trading_schema.py:1052-1102），**orders 无多账户同 client_order_id 测试**。

### 2. 问题分析
两账户使用同一 client_order_id 时，投影会命中对方订单行（DO UPDATE 仅 updated_at），fill 挂到别人的 order_id——跨账户账务污染。DB-HA-4 已把 account_id 纳入 fills/settlements/effects 唯一键，orders 是漏网者。

### 3. 资金影响
多账户部署时 P0 级；当前单账户（'default'/钱包地址）下 P2。

### 4. 测试证据
缺失（如上）。

### 5. 整改建议
migration 0004（需批准）：唯一键改 `(platform, account_id, client_order_id)`；两个 ON CONFLICT 子句同步。或至少先补测试暴露该行为。

### 6. 验收条件
双账户同 client_order_id 各自成立订单的测试通过。

### 7. 证据不足项
无。

---

## R7-REV-011：成交摄取链路挂在非默认开关之后（部署治理）

- 严重等级：**P2**
- 当前状态：**OPEN**
- 涉及文件：`src/bin/server.rs:666-742`
- 是否影响实盘：**是（部署配置）**

### 1. 源码证据【直读】
`MARKET_EVENTS_ENABLED=1` 未设置时整段 MarketEventPoller + `consume_trade_events` 不装配。30s StateSync 对账循环无条件运行（server.rs:479-663），但它只对订单/持仓，不补逐笔成交。

### 2. 问题分析
生产部署若漏配该开关：下单照常、成交不记账（WAL 空、FillLedger 空）、结算按空集合处理，仅 StateSync 差异告警降级。这是登记在案的待决设计（路径 A/B 归属，MASTER_TASKS），非缺陷，但**必须**在实盘部署清单中作为强制配置项，且建议在 production 下缺省开启或启动时强校验。

### 3. 资金影响
漏配 → 漏记成交（同 R7-REV-003 后果）。

### 4. 测试证据
无生产模式下"开关缺失即拒绝启动"的测试。

### 5. 整改建议
production 且 `MARKET_EVENTS_ENABLED≠1` 时：启动日志 critical 告警 + Recovery Gate 增加显式步骤或部署清单强制项。

### 6. 验收条件
production 漏配开关的行为测试（显式告警或拒绝启动）。

### 7. 证据不足项
无。

---

## 既有大项的独立复核结论（不重复立项，汇总归档）

| 项 | 独立复核结论 | 关键证据 |
|---|---|---|
| P0-01（Digest v2 + 方案 A + 空 Preview） | **证据支持修复有效**；终验已完成（2026-11-26，对拍一致） | 【旁路→终验】fill_identity.rs 编码+测试；【旁路→终验】settlement_repo.rs 单事务关联+全量比较；【直读】service.rs:909-939/996-1008 空 Preview fail-closed |
| P0-02（WAL/Ledger/Recovery） | 部分：WAL↔Ledger 一致性已证实（直读），交易所对账缺口证实（R7-REV-007） | verify_matches_wal 接线 server.rs:156；reconcile 零生产调用 |
| P0-03（settlement_id 来源） | BLOCKED 维持，声称属实 | mark_settled 固定 None（market_events.rs:706-712）；消费端 fail-closed（service.rs:896-906） |
| P1-01（身份贯穿） | 证据支持修复有效 | 【直读】fact_mismatches 全字段 bit 级；from_fact 保留 3 字段；WAL 先于内存（service.rs:1186-1215） |
| P1-02（手续费） | BLOCKED 维持 + R7-REV-002 新证据 | 见上 |
| P1-05（Early/Recovery Gate） | 证据支持 fail-closed；production 无法 READY | 【旁路→终验】REQUIRED_STEPS 3 项恒 Unavailable；【直读】server.rs:450-470 |
| P1-13（TLS） | BLOCKED 维持 | NoTls 硬编码：fill_projection.rs:16,106；settlement_repo.rs【旁路→终验，NoTls 于 :141-144 实见】同 |
| 测试 520 passed | **待验证**（本轮未复跑；PG 测试静默 SKIP 需门禁化） | fill_projection.rs:404-407 等 SKIP 模式 |

---

# 第二轮复审记录（2026-11-26 晚，审计方：旺财）

OpenCode 按 `OPENCODE_REMEDIATION §0` 执行 T-02/T-03/T-05/T-06 并提交（92a4986/17ef82e/f84b30d/61ae84f + f9cf7ef 台账）。审计方独立复审结论：

| Finding | 实施 | 审计方独立验证 | 判定 |
|---|---|---|---|
| R7-REV-003 | T-02：WAL 失败分支改调 `halt_persisted`（service.rs:1196-1215），新增 `test_wal_failure_persists_durable_halt`（真实 PG，失败即 panic 不 SKIP） | ① diff 直读：失败分支 durable Halt 落库 + MemoryOnly 仅告警；② 独立复跑该测试 vs 本机 PG 17.11@55433 → **1 passed**；③ GPT 裁决：DEC-0007 两层保护（进程层 fatal shutdown + 启动层人工恢复隔离）未实施完成，**维持 IN_PROGRESS** | **IN_PROGRESS（GPT 裁决）** |
| R7-REV-004 | T-03：轮转前检查 `.max_archives` 存在即拒绝（`WalAppendError::Io("归档饱和…")`），测试覆盖饱和拒写/事实完整/清理后恢复 | ① diff 直读：检查位于 fsync 后、rename 前，位置正确；② 独立复跑 `test_wal_rotation_refuses_to_overwrite_unprojected_archive` → **ok**；③ 残余"自动清理接线"属 MT-P3-04 投影水位方案，不在本 Finding 范围 | **VERIFIED** |
| R7-REV-005 | T-06：`validate_identity_charset` 拒绝 `\|`/控制字符（settlement_repo.rs:788-796），5 组反例 + 正常值放行测试 | ① diff 直读：校验挂在 `validate_request` 对 3 个字符串身份字段生效（数值字段不可能含分隔符，防护完备）；② 独立复跑 `test_validate_request_rejects_ambiguous_identity_fields` → **1 passed** | **VERIFIED** |
| R7-REV-009 | T-05：CHECKSUMS.txt 0001 登记值改为 e1402c25…；新增纯标准库对拍脚本（登记值/文件集合双向核对） | ① 审计方独立复算 0001 SHA-256 = `e1402c25…` 与 manifest **MATCH**；② `python db/tests/test_migration_checksums.py` → **OK 6/6** | **VERIFIED** |

**裁决（DECISIONS.md DEC-0007/0008）**：
1. **DEC-0007**：`halt_persisted` 返回 MemoryOnly 时进程必须优雅退出（非零退出码）+ best-effort 本地 sidecar 痕迹——资金审计链完整性优先于进程可用性。T-02 按此收尾。
2. **DEC-0008**：投影路径 `num()` 统一复用 `quantize`（half-away-from-zero），废弃 `format!("{:.6}")` half-even——消除恢复路径 Conflict+Halt 的舍入分歧。T-04 按此实施。
3. ~~**T-01（R7-REV-001）仍 BLOCKED**：需用户业务证据~~ **已解锁（2026-11-26 晚，DEC-0010）：Human 确认同 token 单结算业务不变量，T-01 按 advisory lock + 一致锁协议 + 双 sid 并发测试 + 唯一约束（migration 0004）全量实施。**

**待用户提供（Q3，转发自 OpenCode T-00 调查 + 审计方 Q2/Q5）——第 1 项已由 Human 于 2026-11-26 晚确认（DEC-0010），第 2/3 项仍缺**：
- ~~同一 token 是否存在合法多结算场景~~ **✅ 已确认（DEC-0010）：不存在；同 token 单结算为业务不变量，T-01 全量解锁**。
- settlement_id 上游样本（字段格式、字符集、唯一性/重放语义）——P0-03 依赖（仍缺；不影响 T-01 工程实施）。
- 多账户共用 client_order_id 是否预期发生？决定 R7-REV-010 是否升 P1 并做 migration 0005。

复审人：旺财（WorkBuddy），判定均基于独立复跑/复算，未引用实施者自报结果。

## R7-REV-012：投影路径与 Digest 路径数值规范化舍入规则不一致（GPT 复审登记，2026-11-26 晚）

- 严重等级：**P2**（进入事实比较与幂等判定后升级为资金完整性问题）
- 当前状态：**VERIFIED（2026-11-26 夜，Round 08 复审：T-04 num() 复用 quantize + 前置核实 6 项 + 8 类测试含真实 PG 往返；审计方独立复跑 fill_projection 9 passed + 全量 535 passed）**
- 涉及文件：`src/fast/fill_projection.rs`（`num()`）、`src/fast/fill_identity.rs`（`quantize`）
- 是否影响实盘：间接（当前投影未接线；接线后恢复路径必然触发 Conflict+Halt）

### 1. 源码证据【直读】
OpenCode T-04 调查（`PHASE3_ROUND07_T04_PRECISION_VERIFICATION_2026-11-26.md`）实锤差异：

| 输入 | `format!("{:.6}")`（half-even） | `quantize`（half-away-from-zero） |
|---|---|---|
| 0.1234565 | 0.123456 | 0.123457 |
| 0.0000005 | 0.000000 | 0.000001 |

同一 FillFact 经投影路径与 Digest 路径规范化出不同文本 → 集合摘要比较必然失败 → Conflict + Halt（fail-closed 的可用性损失）。

### 2. 整改要求（DEC-0008 全文，含 GPT 附加约束）
统一 `FillFact → Digest → WAL → PG Projection` 的量化规则为 quantize；实施前必须核实缩放因子/有效精度/负数行为/边界/1e12 guard 适用范围/PG 列 precision/scale/f64 转换损失；**规范化精度不得超过 PG 实际存储能力，不足须先提迁移方案**；8 类测试含 PG 写入读取往返与"不同原始事实不得因舍入相同被错误合并"。

---

## GPT 交叉复审记录（2026-11-26 晚，第三轮）

GPT 对 OpenCode 实施报告 + WorkBuddy 复审记录作出裁决，与审计方初裁对照：

| 项 | WorkBuddy 初裁 | GPT 裁决 | 最终状态 |
|---|---|---|---|
| T-02 / R7-REV-003 | FIXED_PENDING_REVIEW（主体复审通过） | **维持 IN_PROGRESS**：两层保护（进程层 fatal shutdown，禁底层 exit + 启动层人工恢复隔离）未实施 | IN_PROGRESS（以 GPT 为准） |
| T-04 / 精度 | DEC-0008 方案 A | 批准 A + 实施前置核实清单 + 8 类测试 + PG 精度红线；登记 R7-REV-012 | R7-REV-012 OPEN |
| T-00 / T-01 | BLOCKED 待用户证据 | 维持 BLOCKED + 6 项证据清单 + 允许不改业务语义的技术准备 | BLOCKED |
| T-03 / T-05 / T-06 | 已 VERIFIED（独立复跑） | 接受为"可交独立复审"，认可审计方已完成的独立复跑 | 维持 VERIFIED |
| 测试报告口径 | — | 523 passed 仅作实施者报告；**fmt 72 hunk 须核实基线**；pytest 未运行必须在交付报告中保留 | 已核实，见下 |

### 审计方对 GPT 两点要求的独立核实

1. **fmt hunk 基线**：审计方用临时 worktree 在 `6c4370d` 基线独立运行 `cargo fmt --check` → 基线 **80 hunk**，当前 HEAD 亦 **80 hunk**，**本轮新增 0**。历史报告"72 hunk"计数不准（差异自 Round 06/07 报告期即存在），已要求 OpenCode 在交付报告中更正口径为 80。
2. **pytest 未运行**：已登记为交付限制，不得以 Rust 测试结果替代；本机 Python 3.14 缺 pytest/psycopg2 属环境缺口，需在交付报告中保留声明。

### 待 Human 追认
~~DEC-0007 / DEC-0008 / DEC-0009 三项裁决均标注"待 Human 追认"；若 Human 有异议，以 Human 裁决为最终。~~
**已追认（2026-11-26 晚，伯森先生）：DEC-0007 / DEC-0008 / DEC-0009 正式生效，有异议以 Human 裁决为准。** OpenCode 可无条件按 DEC-0007/0008 实施 T-02 收尾与 T-04。

---

## R7-REV-013：投影并发测试间歇性失败——orders upsert db error（OpenCode 观察登记，审计方确认）

- 严重等级：**P2**（投影路径 fail-loud：WAL 与 Ledger 不受影响；接线生产前必须定位）
- 当前状态：**OPEN**
- 涉及文件：`src/fast/fill_projection.rs`（投影 orders upsert 段）、测试 `test_projection_concurrent_and_restart_replay_no_duplicates`
- 是否影响实盘：间接（投影未接线；表现为测试 flake，根因未定位）

### 1. 源码证据
OpenCode T-04 实施期间观察（2026-11-26）：全量运行 4 次中 1 次失败，报 `orders upsert 失败: db error`；该用例代码本轮未改动；单跑 5 次 + 全量 3 次均通过。审计方 Round 08 复审全量 1 次通过，未复现。

### 2. 问题分析
间歇性 DB 错误 + 并发投影场景 → 疑似并发 upsert 竞争（死锁/连接回收/事务冲突），根因未定位。不得按 flake 忽略——投影接线生产后同类竞争会表现为投影失败（fail-loud 但影响可用性）。

### 3. 整改建议
独立任务定位：失败时记录完整 PG error（SQLSTATE/ detail）；复现器（循环并发投影 N 次）；检查死锁日志。可能落在 R7-REV-008（投影校验补字段）同一改造窗口。

---

# Round 08 复审记录（2026-11-26 夜，审计方：旺财）

OpenCode 按 `PHASE3_ROUND08_TASKS_2026-11-26.md` 交付 T-01/T-02/T-04/T-08（496a8c8/321e3d7/cbf3ca9/1f4bd98 + d8e57d3 审计包）。审计方独立复审：

| 任务 | Finding | 审计方独立验证 | 判定 |
|---|---|---|---|
| T-01 并发串行化 | R7-REV-001 (P0) | ① diff 直读（advisory lock 位置/锁键长度前缀/23505→Conflict/三层防御保留/写入路径盘点"仅一处 INSERT"经 git grep 确认）；② migration 0004 内容直读 + checksum 对拍 8/8（独立运行）；③ 独立复跑 `test_concurrent_*` **5 passed**（含双 sid N=20、同 sid 幂等、跨账户不冲突） | **VERIFIED** |
| T-02 Fatal Shutdown | R7-REV-003 (P1) | ① diff 直读（`fatal_shutdown.rs` 底层无 exit；server.rs 生命周期层 sidecar tmp+fsync+rename → exit(70)；fatal 粘性首因优先；消费循环检测点）；② 独立复跑 `fatal` 用例 **5 passed** | **VERIFIED** |
| T-04 quantize 统一 | R7-REV-012 (P2) | ① diff 直读（num() 按字段 scale 复用 quantize、InvalidFact 不静默、未放宽比较）；② 独立复跑 fill_projection **9 passed**（含 PG 往返）；③ 前置核实 6 项结论与审计方掌握的 scale↔DB 列宽一致 | **VERIFIED** |
| T-08 只读调查 | R7-REV-010 (P2) | git grep 独立确认全仓仅 2 处 `ON CONFLICT (platform, client_order_id)`（fill_projection.rs:198 / settlement_repo.rs:1118），与报告一致；0001:182 唯一键及 schema 注释"client_order_id 全局唯一"确认（注释声称的不变量恰是调查质疑点，已记录）；测试库跨账户错挂 1 行实证 | 调查核实通过；**Finding 维持 OPEN**（migration 0005 待 Human 批准） |

**全量复核**：`cargo test`（真实 PG 17.11@55433）独立复现 **535 passed / 1 ignored / 0 failed**（lib 511 + bin 5 + p0 18 + doctest 1）；`cargo fmt --check` = **80 hunk = 基线 80，新增 0**（实施者"本轮触碰文件 0 新增"声明经审计方全量计数验证为真）；checksum 对拍 8/8。

**过程事件**：复审期间 `fatal_shutdown.rs`（OpenCode 新建）DACL 损坏（sandbox-cli 二次发作，os error 5），用户 takeown/icacls 修复后完成复跑。已建议 OpenCode 增加作业后新建文件可读性自检。

**部署前置条件（不阻塞 VERIFIED，上线前必须完成）**：
1. migration 0004 生产执行前：历史重复预检 SQL（OpenCode 审计包 §3.5 已给）、锁窗口评估、回滚演练；
2. T-02 exit(70) 运维预案（supervisor 拉起循环防护、告警接入）由部署方确认；
3. DEC-0008 舍入归并的业务接受度（两个第 7 位小数不同的原始值可规范化为同一 6 位值，仅影响投影/Digest 身份，不影响金额存储精度）——记录备案。

复审人：旺财（WorkBuddy），全部判定基于独立复跑/复算/diff 直读，未引用实施者自报结果。
