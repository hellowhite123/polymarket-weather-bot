# 同 Token 单结算业务不变量 —— 证据与裁决请求

- **文档编号**：T-00（对应 Finding `R7-REV-001` 前置决策）
- **日期**：2026-11-26
- **编写**：OpenCode（实施者）
- **状态**：**OPEN / 等待业务证据**（未实施任何依赖该假设的数据库约束）
- **结论先行**：现有代码**假定**“同一 `(account_id, token_id)` 一生只能有一个 `ACCOUNTED settlement_id`”，但该假设**没有上游样本支持**，且在上游 `settlement_id` 来源未定时（P0-03 BLOCKED）无法被生产数据验证。**在 Q1–Q6 答复前，不得新增 `(account_id, token_id)` 唯一索引。**

---

## 1. 当前代码事实（直读，2026-11-26）

### 1.1 守卫实现是 check-then-act

`polymarket-rust/polymarket-rust/src/fast/settlement_repo.rs:188-208`：

```sql
SELECT settlement_id FROM accounting_effects
 WHERE account_id = $1 AND token_id = $2
   AND settlement_id <> $3
 LIMIT 1
```

- 普通 `SELECT`，**无 `FOR UPDATE`、无 advisory lock、无 SERIALIZABLE**；
- 查不到 → 继续 INSERT `settlements` / `accounting_effects` / `pnl_records`；
- 查到 → `SettlementRepoError::Conflict`（调用方 Halt）。

### 1.2 数据库层没有任何 `(account_id, token_id)` 唯一性

`db/migrations/0001_init.up.sql`：

| 表 | 约束 | 行号 |
|---|---|---|
| `settlements` | `PK (account_id, settlement_id)` | :327 |
| `accounting_effects` | `PK (account_id, settlement_id)` + FK 到 settlements | :352-355 |
| `pnl_records` | `uq_pnl_fill (platform, account_id, pnl_type, fill_id) WHERE fill_id IS NOT NULL` | :388-389 |
| `fills` / `positions` | 有 token 维度索引，无结算唯一约束 | :274-298 |

**结论**：唯一能兜底的是 `uq_pnl_fill`——它只能保证“同一笔 fill 不被两次挂到 realized_fill”，**不能**保证“同一 token 只有一个 settlement”。

### 1.3 并发下的真实缺口（审计 R7-REV-001）

- 两个事务（不同 `settlement_id`、同 `account_id`、同 `token_id`）在 READ COMMITTED 下互相看不到未提交行 → 守卫双双通过；
- 若两份成交集合**有重叠**：后提交者会在 `pnl_records` 关联校验（`linked != 1 → Conflict`）或 `uq_pnl_fill` 上失败 → 整体回滚，**该场景有兜底**；
- 若两份成交集合**不相交**：两个 effect 都能提交 → 同 token 出现两个 `ACCOUNTED` 结算，**不变量被破坏**；虽不直接双计同一笔 fill，但此后该 token 的任何结算请求恒 `Conflict` → 永久 Halt。

### 1.4 `settlement_id` 目前没有生产来源

- `market_events.rs:706-713`：`mark_settled()` 固定传 `None`；
- 全仓无生产调用方；Poller 无结算查询（见 `PHASE3_ROUND07_BLOCKED_ITEMS_2026-11-17.md` §1）；
- `service.rs:893-906`：缺失即 `Err`（fail-closed）。

**推论**：T-00 不确认，T-01 唯一约束就无法定义；即便定义了，也无法用真实事件验证其对错。

### 1.5 Schema 里已有的映射结构（但生产未写入）

| 表 | 含义 | 生产写入 |
|---|---|---|
| `markets(market_ref)` | `market_ref = Polymarket condition_id`（:42-45） | **无**（仅 `db/tests` 使用） |
| `market_tokens(platform, token_id, market_id, outcome)` | token → market 映射，PK `(platform, token_id)`（:70-73） | **无** |
| `settlements.token_id` | 结算按 token 记录（:310） | 未接线 |

即：**“Market / Condition / Token”的映射在 Schema 层存在，但运行时并未维护**，因此当前无法从本地数据回答“一个 token 是否属于可重新挂牌的市场”。

---

## 2. 假设若错误的后果

| 真实语义 | 当前守卫的行为 | 后果 |
|---|---|---|
| 一个 token 一生只结算一次 | 正确拦截第二个 sid | 无 |
| 争议改判（0.5 → 1.0）使用**同一个** `settlement_id` | `AlreadyApplied` 内容比较失败 → `Conflict` + Halt | 合法改判被拒；需人工介入，且无法自动恢复 |
| 争议改判使用**新** `settlement_id` | 守卫拒绝 → `Conflict` + Halt | 同上；且第二笔 PnL 永不入账（少算/错账） |
| 分批结算（同一 token 多个结算事件） | 第二笔起恒拒绝 | 后续结算永久阻塞 |
| 上游重放时 `settlement_id` 不稳定 | 每来一次都被当作新结算 → 可能重复入账或守卫误杀 | 双向错账 |
| 同一 `settlement_id` 被用于多个 token | `settlements PK (account_id, settlement_id)` 冲突 | 第二 token 无法结算 |

> 注意：`settlements` 的主键设计（`account_id + settlement_id`，不含 token）本身就隐含“**sid 在账户内唯一，且一个 sid 只对应一个 token**”。这与“一个 token 可能有多个 sid”并不矛盾（1:N），但与“一个 sid 覆盖多个 token”矛盾。该语义同样需要上游确认。

---

## 3. 需要业务方回答的 6 个问题（T-00 必答）

| # | 问题 | 需要的形式 |
|---|---|---|
| Q1 | Market / Condition / Token / Settlement 的映射关系：一个 condition 是否恒定对应 fixed YES/NO token？token 是否会在同一 condition 下重建？ | 文字 + 一条真实事件中的 `conditionId` / `tokenId` 对照 |
| Q2 | 同一 token 是否可能**重新挂牌**（re-listing）并再次结算？ | 是/否 + 样本（若有） |
| Q3 | 是否存在**争议改判**（UMA dispute，0.5 → 最终 1.0/0.0）？改判时上游是“同一 settlement 事件被更新”还是“发出新事件”？ | 两种样本各一条（若有） |
| Q4 | 是否存在**分批结算**（同一 token 多个结算事件）？ | 是/否 + 样本 |
| Q5 | 同一 token 是否可能产生多个**合法** `settlement_id`？若会，唯一性范围应是什么：`(account, token)` / `(account, token, round)` / `(account, condition)`？ | 明确结论 |
| Q6 | 上游事件**重放**（网络重试、服务重启后补拉）时，同一结算的 `settlement_id` 是否逐字节相同？ | 是/否 + 重放样本 |

### 3.1 样本最小集合（请提供原始 payload 或数据库行）

1. **正常结算** 1 条：包含 `settlement_id`、`conditionId`、`tokenId`、`outcome`、`settled_at`（UTC）。
2. **重复下发** 1 条：与 #1 同 `settlement_id`。
3. **争议/改判** 1 条（若存在）：改判前后的两条事件。
4. **同一 token 第二次结算**（若存在）。
5. **同一 condition 的 YES/NO 两个 token** 的结算事件（用于确认 sid 粒度是 token 还是 condition）。

合格样本必须能让审查者独立回答：**“给定这两个 payload，系统能否判断它们是同一结算？”**

---

## 4. 决策矩阵（收到答复后照此实施）

### Case A：一个 token 一生一个结算（Q2/Q3/Q4/Q5 均为“否/唯一”）

- 不变量成立；
- T-01 可实施：`pg_advisory_xact_lock(hashtextextended(account||':'||token, 0))` + **数据库唯一索引** `UNIQUE (account_id, token_id)`（新 migration `0004`，需 Human 批准）；
- 仍需补并发双 sid 测试（两个变体）。

### Case B：一个 token 可多次合法结算（重新挂牌 / 改判 / 分批）

- 不变量错误，**禁止**加 `(account, token)` 唯一索引；
- 守卫必须改为显式状态机，例如：
  - 以 `(account_id, condition_id, round)` 为唯一性；
  - 或“同一 token 允许多个 sid，但 `settlement_ts` / `outcome` 必须单调（后事件 supersede 前事件）”，并记录 `superseded_by`；
- 该方案会触及 Schema（新列/新唯一键）与 `AlreadyApplied` 语义，**需单独立项与审批**，不得夹带在 T-01 中。

### Case C：仍无法确认

- 维持现有守卫（fail-closed，宁可 Halt 不双记）；
- T-01 **只做**：并发测试（记录现状行为）+ advisory lock（不改 Schema、不引入新不变量）；
- 唯一索引继续挂起，状态登记为 `BLOCKED (T-00)`。

---

## 5. 本文件对现有状态的声明

- 本文件**未修改任何代码、Schema、迁移或测试**；
- 未运行任何测试；
- 未将任何 Finding 标为 `VERIFIED` / `CLOSED`；
- `LIVE = NO-GO` 不变；
- T-01 保持 `OPEN`，等待 Q1–Q6 与样本。

---

## 6. 供业务/审计方只读核查的 SQL（生产库，只读）

```sql
-- 1) 是否存在同一 account+token 的多个 ACCOUNTED 结算
SELECT account_id, token_id, count(*) AS n,
       array_agg(settlement_id ORDER BY settlement_ts) AS sids
  FROM accounting_effects
 GROUP BY account_id, token_id
HAVING count(*) > 1;

-- 2) 同一 condition 下的 token 结算分布（需 markets/market_tokens 已填充）
SELECT mt.market_id, s.token_id, count(*) AS n
  FROM settlements s
  JOIN market_tokens mt ON mt.token_id = s.token_id
 WHERE s.status = 'ACCOUNTED'
 GROUP BY mt.market_id, s.token_id
 ORDER BY mt.market_id, s.token_id;

-- 3) 结算事件时间线（判断是否存在改判/分批）
SELECT token_id, settlement_id, outcome, settlement_ts, status
  FROM settlements
 ORDER BY token_id, settlement_ts;
```

> 若生产库尚无 `ACCOUNTED` 记录（当前极可能如此，因为 P0-03 未接线），以上查询只能证明“无历史反例”，**不能证明不变量成立**——必须依赖上游语义与样本。
