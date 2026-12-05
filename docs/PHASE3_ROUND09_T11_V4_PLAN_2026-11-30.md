# Round 09 T-11 实施指令 — settlement_id v4.1（DEC-0012 v4）

- **编制**：WorkBuddy（旺财，独立审计方）
- **执行方**：OpenCode
- **版本**：v4.1.1（2026-12-02 夜，门禁状态刷新：签署 + 预检清零已完成）
- **状态**：**PARTIALLY UNLOCKED** —— ① DEC-0012 v4 已 Human 追认 APPROVED；② 0006 预检已清零（空库重建 `dbname=trading`，migration 1–4，全表 0 行）。**仍卡 ③ 回滚演练（待 OpenCode 交付 0006 up/down）**，故 migration 与 settlements 写入路径改动仍不得开工；设计阶段测试代码可写。

---

## 0. 当前门禁与执行序（OpenCode 按此顺序交付）

| 步骤 | 内容 | 谁 | 状态 |
|---|---|---|---|
| G1 | DEC-0012 v4 签署 | Human | ✅ 2026-12-02 |
| G2 | 0006 生产预检清零 | 审计方 | ✅ 空库重建（`127.0.0.1:55433 dbname=trading`） |
| G3 | **OpenCode 交付 0005 + 0006 up/down + Rust 变更 + 测试** | OpenCode | ⏳ 本文指令 |
| G4 | 0006 回滚演练（测试库 DRY + ROLLBACK，同 0005 模式） | 审计方 | ⏳ 待 G3 |
| G5 | T-11 实施复审（diff + 独立复跑 + 复算） | 审计方 | ⏳ 待 G3 |
| G6 | P0-03 CLOSED（非实施者判定） | 审计方 | ⏳ 待 G4+G5 |

> ⚠️ **G3 含 0005**：`db/migrations/0005_orders_platform_account_client.up/down.sql` 当前**尚未落地**（DEC-0011 已批，指令见 Round 08 §7），须与 0006 一并交付，勿遗漏。0005 按 DEC-0011 已验证模式：`uq_orders_platform_client` → `uq_orders_platform_account_client(platform, account_id, client_order_id)`，两处 `ON CONFLICT` 三列化 + 多账户测试。
> ⚠️ **禁开工红线**：在 G3 交付、G4 回滚演练通过前，OpenCode **不得**在 `trading` 库执行 0006，不得改动 settlements 生产写入路径；可写设计阶段测试代码（不落库）。

## 0. 权威依据与本轮变更

DEC-0012 v4（`DECISIONS.md`）。v4 → v4.1 变更点（对应 GPT Finding）：

| Finding | 变更 |
|---|---|
| T11-GPT-001（P0） | **废弃 get-or-create CTE**，改事务内显式锁定流程（§2.2）；CTE 在 READ COMMITTED 下同语句快照可能返回零行 |
| T11-GPT-002（P0） | down.sql 增加**数据保护门禁**（§1.2）；不可逆边界明示 |
| T11-GPT-003（P0） | 追加式属性落**数据库权限层**：REVOKE UPDATE/DELETE + 触发器兜底（§1.1） |
| T11-GPT-004（P0） | 明确**事务边界与 Halt 独立持久化**（§2.4） |
| T11-GPT-005（P1） | 历史回填只读预检 SQL 已备（`db/production_precheck_0006.sql`），预检报告为零才允许迁移 |
| T11-GPT-006（P1） | 版本四分法写入 DECISIONS.md DEC-0012（文档版本/编码格式版本/算法版本/DB 字段，固定映射） |
| T11-GPT-007（P1） | `chain_id` 改 **BIGINT**（不声称通用多链；scope=polygon 见 DEC-0012） |
| T11-GPT-008（P1） | 证据字段规范扩写（§1.1 建表 + §2.3 三层证据结构） |
| T11-GPT-009（P1） | 测试锚点全量清单（§3） |

GPT 认可保留的方向不重复列举（expand-contract、两列逻辑键、Conflict+Halt、三层核验、ChainUnavailable 不退化、flag 默认 OFF、真实 PG 并发测试、非实施者判定）。

## 1. migration 0006（expand-contract，禁跳步）

`db/migrations/0006_settlement_identity.up.sql` / `.down.sql`，CHECKSUMS 更新。

### 1.1 up.sql

```
① ALTER TABLE settlements ADD COLUMN condition_id TEXT,
                                ADD COLUMN winning_asset_id TEXT,
                                ADD COLUMN id_algo_version BIGINT;
② 回填（可验证来源，禁推测；预检报告见 T11-GPT-005，全零映射缺口才可继续）；
③ DO 块断言（违反即迁移失败）：
   - 三列全行非空（本步后 SET NOT NULL 前先断言）；
   - 无重复 (account_id, condition_id)；无同 (account_id, condition_id) 不同 winner；
④ SET NOT NULL（三列）；
⑤ CREATE UNIQUE INDEX uq_settlements_account_condition ON settlements (account_id, condition_id);
⑥ CREATE TABLE condition_resolutions (
      chain_id         BIGINT       NOT NULL DEFAULT 137,
      protocol         TEXT         NOT NULL DEFAULT 'polymarket-clob',
      condition_id     TEXT         NOT NULL,
      winning_asset_id TEXT         NOT NULL,
      finality_source  TEXT         NOT NULL,
      finalized_at     TIMESTAMPTZ  NOT NULL,
      raw_evidence     JSONB        NOT NULL,
      PRIMARY KEY (chain_id, protocol, condition_id)
   );
   CREATE TABLE condition_resolution_events (
      seq BIGSERIAL PRIMARY KEY,
      chain_id BIGINT NOT NULL, protocol TEXT NOT NULL, condition_id TEXT NOT NULL,
      event_kind TEXT NOT NULL,               -- candidate/finalized/winner_conflict/...
      verified_at TIMESTAMPTZ NOT NULL,
      finality_basis TEXT,
      -- 三层证据（原始 + 规范化结果分离，见 2.3）：
      clob_source  TEXT, clob_raw JSONB, clob_fetched_at TIMESTAMPTZ,
      gamma_source TEXT, gamma_raw JSONB, gamma_fetched_at TIMESTAMPTZ,
      contract_addr TEXT, tx_hash TEXT,
      block_number BIGINT, block_hash TEXT, log_index INT,
      chain_verified_at TIMESTAMPTZ, finality_rule_ver TEXT,
      normalized_result JSONB               -- 规范化核验结果（与原始分离）
   );
   -- 追加式保障（T11-GPT-003）：
   REVOKE UPDATE, DELETE ON condition_resolution_events FROM app_role;
   REVOKE UPDATE, DELETE ON condition_resolutions    FROM app_role;  -- 最终 winner 不可覆盖
   CREATE TRIGGER events_no_mutate BEFORE UPDATE OR DELETE ON condition_resolution_events
   FOR EACH ROW EXECUTE FUNCTION abort_mutation();  -- belt-and-braces，防权限误配
   -- 注：candidate 事件不建外键指向 condition_resolutions（允许早于终态行存在）；
   -- 追加式表不设 UPDATE/DELETE 业务路径；TRUNCATE 仅 owner（默认）。
⑦ 单事务包裹 ④⑤⑥；CHECKSUMS.txt 追加。
```

> 角色名以仓库现有连接配置为准（`app_role` 为占位）；若现状单角色，migration 先 `CREATE ROLE` 并切换连接用户，或至少完成 REVOKE 并附权限核验测试。

### 1.2 down.sql（数据保护门禁，T11-GPT-002）

```sql
DO $$
DECLARE n_events BIGINT; n_res BIGINT; n_newcols BIGINT;
BEGIN
  SELECT count(*) INTO n_events FROM condition_resolution_events;
  SELECT count(*) INTO n_res    FROM condition_resolutions;
  SELECT count(*) INTO n_newcols FROM settlements
    WHERE condition_id IS NOT NULL OR winning_asset_id IS NOT NULL OR id_algo_version IS NOT NULL;
  IF n_events > 0 OR n_res > 0 OR n_newcols > 0 THEN
    RAISE EXCEPTION '0006 down blocked: business data exists (events=%, resolutions=%, settlement cols=%). Migration 0006 irreversible after data written; use forward-fix.', n_events, n_res, n_newcols;
  END IF;
END $$;
-- 仅当全零时执行逆序 DROP（触发器/索引/表/NOT NULL/列）
```

**不可逆边界明示**：0006 一旦产生任何 settlement 身份行 / condition 终态行 / 事件证据行，down 永久拒绝——回退策略为前向修复（新 migration 修正），不得删表。

## 2. Rust 实施

### 2.1 `fast/settlement_identity.rs`（v4 不变，纯函数）

规范化 + 派生 + `const ALGO_VER_STR="PMSET1" / ALGO_VER_INT=1`（版本映射见 DECISIONS.md T11-GPT-006 节）。

### 2.2 `settlement_repo.rs` 改造 — 显式锁定流程（T11-GPT-001，废弃 CTE）

```
BEGIN
  pg_advisory_xact_lock(hashtextextended('sik:account:condition:' || $1 || ':' || $2));  -- 身份锁
  SELECT settlement_id, winning_asset_id INTO row FROM settlements
    WHERE account_id=$1 AND condition_id=$2;
  IF NOT FOUND:
      INSERT settlements(...) VALUES (...);   -- 唯一索引兜底；23505→异常路径（非幂等重放）
      → Created(sid)
  ELSE:
      IF row.winning_asset_id = $3 → Existing{sid}
      ELSE → Conflict(WinnerMismatch)          -- 调用方 Halt
  -- 锁序固定：身份锁(本步) → 'len:account:token' 记账锁(2.4)，全仓一致防死锁
  -- 继续：condition 终态校验 → token 守卫 → 记账链（原逻辑不变）
COMMIT
```

`condition_resolutions` 终态写入用**同构锁定流程**（锁键 `'crk:chain:protocol:condition'`，SELECT → INSERT → winner 比对 → 冲突 Halt + 双份证据落 events）。唯一索引仍是最终防线，但正确性由锁 + SELECT 保证，不依赖 ON CONFLICT 语义。

### 2.3 `fast/condition_resolution.rs`（三层证据结构，T11-GPT-008）

- `record_candidate`：仅 INSERT events（candidate），clob/gamma 原始 + source 标识 + fetched_at 入列；**无终态行要求、无外键**。
- `finalize`：
  1. ws 与 gamma 规范化结果一致，且链上核验通过（contract_addr/tx_hash/block_number/block_hash/log_index/chain_verified_at/finality_rule_ver 齐全）；
  2. 2.2 同构锁定流程写 condition_resolutions；winner 冲突 → 双份证据（既有行 raw_evidence + incoming 全部原始）追加 events（winner_conflict）→ 返回 Conflict；
  3. **红线**：链上不可用 → `ChainUnavailable` 退避重试，绝不以两 API 一致放行；禁止 `ON CONFLICT DO UPDATE`。
- 三层证据字段即 1.1 ⑥ 列；`normalized_result` 存规范化核验结果（cid_norm/wid_norm/各层结论），与 raw 分离。

### 2.4 事务边界与 Halt 独立持久化（T11-GPT-004）

- **单 Settlement 事务原子域**：身份解析（2.2 锁定流程）→ condition 终态校验 → `'len:account:token'` 锁 + token 守卫 → `accounting_effects` / `pnl_records` 写入 → COMMIT。任一步冲突 → **整个事务回滚**（不允许半成品）。
- **Halt 独立持久化**：Halt 记录（含 winner_conflict 证据）写入**独立小事务**（独立连接，不在 Settlement 事务内），先于 Settlement 事务 abort 提交——Settlement 回滚不影响 Halt 落库。复用既有 halt 持久化路径。
- **证据事件**：candidate / winner_conflict 事件各自独立事务追加（追加式表）。
- **COMMIT 歧义**：沿用既有契约——调用方 `query_state` 以稳定业务键 `(account_id, condition_id)` + `(account_id, token_id)` 查询恢复，禁止盲目重试。
- **顺序不变**：Preview → PG COMMIT → 内存 commit → report_pnl。

## 3. 测试要求（真实 PG，禁 SKIP / 禁 SQLite；附命令+退出码+原始输出）

锚点全量（T11-GPT-009）：`cargo fmt --check` / `cargo clippy --all-targets` / `cargo test` / `python -m pytest -q`（未执行须明示"未执行"，禁标记通过）/ `git diff --check`，加下表行为测试：

| 测试 | 断言 |
|---|---|
| settlement_identity 单测 | 正反例全覆盖（78 位全 9 拒、恰=UINT256_MAX 通过、前导零、`0x`/`0X`、空格、Unicode、非数字） |
| 身份锁定流程并发 | 同键同 winner N=20 → 单 Created 余 Existing、恰 1 行；同键双 winner N=20 → 恰一成功一 Conflict+Halt；**不存在零行返回路径**（锁后 SELECT 必命中或自插） |
| 锁序 | 身份锁先于记账锁，多对并发无死锁（超时检测） |
| 跨版本 | 旧式截断 sid 与新式 sid 同键写入汇聚既有行 sid |
| 追加式权限（app_role 连接实测） | INSERT/SELECT 可；UPDATE/DELETE 被拒（permission denied）；触发器二次拦截 |
| down 门禁 | 空表 → down 成功；造 1 行 events → down 抛异常、数据完好 |
| 事务边界 | winner 冲突注入 → Settlement 事务零残留、无孤儿 accounting_effects/pnl_records；Halt 记录独立可查；COMMIT 歧义模拟 → query_state 恢复无重复记账 |
| condition 终态 | 候选不产生 settlement；注入链上 RPC 故障 → ChainUnavailable、无终态行；两 API 一致但链上不符 → 拒绝；终态后异 winner → Halt + 双份 evidence 落 events、既有行未覆盖 |
| migration 0006 | 预检断言通过 + down 正反演练 |
| 全量回归 | cargo test 全绿 + fmt 80 hunk 基线新增 0 + CHECKSUMS 吻合 |

## 4. 禁止事项

- 未过门禁先改 migration / settlements 写入路径；恢复 get-or-create CTE 作为主路径；
- 以测试通过代替一手样本（P0-03 解除仍需采样补登）；
- 自行将 Finding 标记 VERIFIED/CLOSED（六态机制，非实施者判定）。

## 5. 交付物

diff（分项 commit，禁 `git add .`）+ §3 全锚点命令/退出码/原始输出 + migration 正反演练证据 + 预检报告（T11-GPT-005 六行，须全零或已列清单）。
