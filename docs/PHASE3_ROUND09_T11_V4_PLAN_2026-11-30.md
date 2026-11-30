# Round 09 T-11 实施指令 — settlement_id v4（DEC-0012 v4）

- **编制**：WorkBuddy（旺财，独立审计方）
- **执行方**：OpenCode
- **生效前置（缺一不可）**：① DEC-0012 v4 经 GPT 四轮复审无实质异议 + Human 签署；② migration 0006 经审计方生产预检 + 回滚演练（同 0005 模式，脚本交付审计方复跑）。
- **状态**：PREPARED / **GATED（前置未满足前禁止开工改库）**。设计阶段测试代码可写，migration 与 settlements 写入路径改动须待门禁解除。

---

## 0. 权威依据

DEC-0012 v4（`DECISIONS.md`）+ `docs/PHASE3_P0-02_P0-03_EVIDENCE_2026-11-30.md` §7/§8。本文只列实施要求，不重复设计论证。

## 1. migration 0006（expand-contract，禁止跳步）

文件：`db/migrations/0006_settlement_identity.up.sql` / `.down.sql`，CHECKSUMS 更新。

```
① ALTER TABLE settlements ADD COLUMN condition_id TEXT,
                                ADD COLUMN winning_asset_id TEXT,
                                ADD COLUMN id_algo_version INTEGER;      -- 全部可空
② 回填：UPDATE settlements SET ... FROM 既有可推导来源；
   无法可靠映射的行必须单独列出交审计方，禁止猜测填充；
③ 预检（同库内 DO 块断言，违反即迁移失败）：
   - settlements 全行 condition_id/winning_asset_id/id_algo_version 非空；
   - 无重复 (account_id, condition_id)；无同 (account_id, condition_id) 不同 winner；
④ SET NOT NULL（三列）；
⑤ CREATE UNIQUE INDEX uq_settlements_account_condition ON settlements (account_id, condition_id);
⑥ CREATE TABLE condition_resolutions (
      chain_id        SMALLINT      NOT NULL DEFAULT 137,   -- polygon
      protocol        TEXT          NOT NULL DEFAULT 'polymarket-clob',
      condition_id    TEXT          NOT NULL,
      winning_asset_id TEXT         NOT NULL,
      finality_source TEXT          NOT NULL,               -- 摘要
      finalized_at    TIMESTAMPTZ   NOT NULL,
      raw_evidence    JSONB         NOT NULL,
      PRIMARY KEY (chain_id, protocol, condition_id)
  );
  CREATE TABLE condition_resolution_events (                -- 追加式，只插不改
      seq BIGSERIAL PRIMARY KEY,
      chain_id SMALLINT NOT NULL, protocol TEXT NOT NULL, condition_id TEXT NOT NULL,
      event_kind TEXT NOT NULL,          -- candidate/finalized/conflict/candidate_superseded...
      tx_hash TEXT, block_number BIGINT, block_hash TEXT, log_index INTEGER,
      verified_at TIMESTAMPTZ NOT NULL, finality_basis TEXT,
      clob_raw JSONB, gamma_raw JSONB, chain_raw JSONB
  );
⑦ 单事务包裹 ④⑤⑥；CHECKSUMS.txt 追加两条。
```

**down.sql**：逆序 DROP 索引/表/NOT NULL/列。回滚演练证据（DRY + ROLLBACK 恢复核验）随交付提交。

## 2. Rust 实施

### 2.1 新模块 `fast/settlement_identity.rs`（纯函数，无副作用）

- `normalize_condition_id(&str) -> Result<String, IdentityError>`：仅 ASCII；拒绝前后空格；至多一个可选 `0x`/`0X`；去前缀后恰 64 位 hex（小写化后校验）；拒绝 Unicode。
- `normalize_winning_asset_id(&str) -> Result<String, IdentityError>`：非空、仅 ASCII 0-9、原始 ≤128 字节、拒绝 `+`/`-`/小数/科学计数；字符串去前导零；全零拒绝；长度 <78 通过、>78 拒绝、=78 与常量 `UINT256_MAX_DEC`（见 DEC-0012 v4，逐字 hardcode + 单元测试断言其等于 2^256-1 的字符串）字典序比较。
- `canonical_payload(ver, cid, wid) -> Vec<u8>`：`u32be(len(ver))‖ver‖u32be(len(cid))‖cid‖u32be(len(wid))‖wid`（len=UTF-8 字节数）。
- `derive_settlement_id(cid_norm, wid_norm) -> String`：`"stl-" + hex(sha256(...))` 全长 64 hex；`const ALGO_VER_STR: &str = "PMSET1"; const ALGO_VER_INT: i32 = 1;`（映射写常量与注释）。
- 全部错误 fail-closed：返回 Err，不产生 ID。

### 2.2 `settlement_repo.rs` 改造

- 新增 `resolve_settlement_identity(tx, account_id, cid, wid) -> Result<IdentityResolution>`：单语句 CTE
  `INSERT ... ON CONFLICT (account_id, condition_id) DO NOTHING RETURNING settlement_id, winning_asset_id`
  UNION ALL `SELECT settlement_id, winning_asset_id FROM settlements WHERE account_id=$1 AND condition_id=$2`；
  返回 `Created(sid)` / `Existing{sid, winner}`。调用方在**同一事务**比对 winner：不同 → `Conflict` + 上层 Halt。
- `SettlementCommitRequest` 增加 `condition_id`/`winning_asset_id` 字段；`commit_settlement` 事务序列改为：advisory lock → **resolve_settlement_identity**（winner 比对）→ condition_resolutions 终态校验 → 原 token 守卫/记账链不变。
- 全仓仅本函数写 `settlements`/`accounting_effects` 的约束不破；命中 settlement_id 唯一冲突走异常路径，不得归入幂等重放。

### 2.3 新模块 `fast/condition_resolution.rs`

- `record_candidate(...)`：只写 `condition_resolution_events`（candidate），不改 condition_resolutions。
- `finalize(tx, ...) -> Result<FinalityOutcome>`：三层核验（ws+gamma 一致 **且** 链上终态确认）通过才执行 condition_resolutions get-or-create CTE；冲突且 winner 不同 → 返回 `Conflict(WinnerMismatch{existing, incoming})`，调用方 Halt 该市场 + 双份证据落 events 表。
- **红线**：链上核验不可用 → 返回 `ChainUnavailable`，调用方退避重试，**绝不降级为两 API 一致即放行**；禁止任何 `ON CONFLICT DO UPDATE` 覆盖 winner。
- 失败语义按 DEC-0012 v4 修正 6 的表实现为显式枚举。

### 2.4 生产者（T-11 主体）

- settlement 生产者消费双源事件 → 规范化（2.1）→ 候选/终态状态机（2.3）→ 身份解析与结算（2.2）。Feature flag `SETTLEMENT_PRODUCER_ENABLED`（默认 off）守住生产写路径；paper 可开。

## 3. 测试要求（全部真实 PG，禁止 SKIP；交付附 pytest 声明与退出码）

| 测试 | 断言 |
|---|---|
| settlement_identity 单测 | 每条规范化规则的正反例（含 78 位全 9 超限、恰好等于 UINT256_MAX 通过、前导零、`0x`/`0X`、空格、Unicode、非数字） |
| 身份 get-or-create | 同键同 winner 重放 → 同一 sid；同键不同 winner → Conflict+Halt；跨账户同 condition 互不阻塞 |
| 并发 | 同 (account, condition) 双 winner N=20 并发恰一成功；不同 (account, condition) 全成功；零孤儿行 |
| 跨版本 | 同输入旧式 sid（截断 32hex）与新式 sid 写入汇聚同一行、返回既有 sid |
| condition 终态 | 候选不产生 settlement；链上不可用不放行（注入 RPC 故障断言 `ChainUnavailable` 且无终态行）；终态后不同 winner → Halt + 双份 evidence 落 events 表且既有行不被覆盖 |
| 三层核验 | 仅两 API 一致但链上不符 → 拒绝 |
| migration 0006 | 预检断言通过；down 回滚演练 |
| 全量回归 | cargo test 全绿 + fmt 80 hunk 基线新增 0 + CHECKSUMS 吻合 |

## 4. 禁止事项

- 未过门禁先改 migration / settlements 写入路径；
- 以测试通过代替一手样本（P0-03 解除仍需 §5 采样补登）；
- 自行将 Finding 标记 VERIFIED/CLOSED（六态机制，非实施者判定）。

## 5. 交付物

diff（分项 commit，禁 `git add .`）+ 测试输出 + migration 正反演练证据 + 本指令 §3 逐条对照表。
