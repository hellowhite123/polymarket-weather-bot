# DEC-0012 v3 — GPT 三轮复审送审（2026-11-30）

- **编制**：WorkBuddy（旺财，独立审计方）
- **目的**：闭环 GPT 二轮剩余三项实质问题（Q2 规范化补全 / Q3 跨版本身份 / Q4 Condition 级最终性），请做三轮复审
- **背景自包含**：Polymarket 天气预测市场量化交易系统；自包含，无需读仓库。前两轮背景：初版 `CHANGES_REQUESTED` → v2 采纳 Q1/Q2/Q5/Q6、DEC12-001 经代码实证降级为勘误 → 二轮认可方向但剩三项实质问题。

---

## 一、二轮三项问题的 v3 闭环

### 1. Q2：整数解析、接受范围、字节编码规范（精确版）

**condition_id 规范化**：
- 可选 `0x`/`0X` 前缀（去除后校验）；去除后必须**恰为 64 个 hex 字符**（先整体转小写再校验 0-9/a-f），否则拒绝；
- `cid_norm` = 64 位小写无前缀 hex，UTF-8 字节数恒为 64。

**winning_asset_id 规范化**：
- 必须为非空纯 ASCII 数字串；**字符串级去前导零**（不转整数，天然免溢出）；去零后为空（原值全零）→ 拒绝（fail-closed）；
- 值域：去零后长度 ≤ 78 位十进制（uint256 上限 ≈1.1579×10^77，共 78 位），超长拒绝；
- `wid_norm` = 去零后的十进制串。

**编码**：
```
canonical_payload = u32be(len(ver)) ‖ ver ‖ u32be(len(cid)) ‖ cid_norm ‖ u32be(len(wid)) ‖ wid_norm
```
- `len` 一律为 **UTF-8 字节数**、u32 大端 4 字节定长；哈希输入为 UTF-8 字节串；
- `settlement_id = "stl-" + hex(sha256(canonical_payload))`，全长 64 hex。

### 2. Q3：真正的跨版本身份识别与幂等（不再依赖 Token 守卫兜底）

**根因改造**：身份 = 逻辑结算键 `(account_id, condition_id, winning_asset_id)`；settlement_id 只是该身份的派生标识。

- migration 0006：`settlements` 增列 `condition_id TEXT NOT NULL`、`winning_asset_id TEXT NOT NULL`、`id_algo_version INTEGER NOT NULL`；新唯一索引 `uq_settlements_account_logical(account_id, condition_id, winning_asset_id)`；
- 写入：`INSERT ... ON CONFLICT (account_id, condition_id, winning_asset_id) DO NOTHING`；冲突命中 → **返回既有行的 settlement_id**（身份以持久化行存储为准，永不重算）；
- 效果：算法升级只影响**新**逻辑键的派生；同一逻辑键永远一行、一个身份。Token 守卫与 0004 两列索引保留为 accounting 层第二、三道防线，但不再承担跨版本职责；
- 验收测试：同一逻辑键分别以旧算法（v1/v2 截断式）与新算法（v3）派生 sid，并发 + 顺序双模式写入，断言汇聚同一行、返回同一 sid、accounting 恰一 Applied、零孤儿审计行。

### 3. Q4：Condition 级最终性保护（同 condition 不同 winner 的改判）

新增表 `condition_resolutions`：

```
condition_id      TEXT PRIMARY KEY,     -- cid_norm
winning_asset_id  TEXT NOT NULL,        -- wid_norm
finality_source   TEXT NOT NULL,        -- 三层核验证据摘要
finalized_at      TIMESTAMPTZ NOT NULL,
raw_evidence      JSONB NOT NULL        -- 双方原始事件留痕
```

**状态机**：
- 候选（争议中/提议变化/单源结果）→ 只更新候选状态，不写 condition_resolutions，不产生 Settlement；
- ws + gamma 结果一致 **且** 链上最终状态（UMA/Conditional Tokens）确认 → upsert condition_resolutions；
- upsert 时既有行 winner **不同** → Halt 该市场结算 + 保留双方原始证据 + 人工冲正流程（Runbook：人工冲正、审计记录、资金差异核对）；禁止自动第二笔、禁止改写历史 PnL；
- Settlement 写入前置条件：condition_resolutions 行存在且 winner 与事件一致。

正面覆盖改判场景：同 condition 翻 winner 在 **condition 层**被拦截，先于 account/token 层——避免 W1、W2 两个不同 token 各自走通守卫、形成两笔"各自合法"的结算。

## 二、请三轮复审输出

1. Q2 精确规范是否有遗漏的接受/拒绝情形；
2. Q3 逻辑键唯一索引方案是否彻底（含升级迁移期间新旧数据混存的过渡策略是否需要补充）；
3. Q4 condition_resolutions 状态机是否有绕过面（如链上核验失败的重试语义）；
4. 总结论：【无实质异议，可提交 Human 签署】/【仍有实质异议，逐条列出】。

## 三、实施门禁声明（不因复审轮次放松）

- migration 0006 实施前：审计方生产预检 + 回滚演练（同 0005 已验证模式）；
- OpenCode T-11 按 v3 实施，审计方独立复审（diff + 独立复跑测试 + 复算）；
- 一手样本（§5 采样作业）补登前：真实 Settlement / 生产 Feature Flag 不批准，P0-03 不解除。
