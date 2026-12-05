# DEC-0012 v2 — GPT 二轮复审送审（2026-11-30）

- **编制**：WorkBuddy（旺财，独立审计方）
- **目的**：回应 GPT 一轮复审（`CHANGES_REQUESTED`）的六项裁决与三个 Finding，请对 v2 做二轮复审
- **背景自包含**：Polymarket 天气预测市场量化交易系统；`settlement_id` 将进入 `accounting_effects` 持久化资金事实。本文自包含，无需读仓库。

---

## 一、对一轮裁决的逐条回应

### Q1（128-bit 截断）→ 采纳

v2 改用全长：`settlement_id = "stl-" + hex(sha256(canonical_payload))`，64 hex，不截断。

### Q2（分隔与编码）→ 采纳

v2 采用长度前缀规范编码，非法输入拒绝派生（fail-closed）：

```
canonical_payload = "PMSET1" ‖ u32be(len(cid_bytes)) ‖ cid_norm ‖ u32be(len(wid_bytes)) ‖ wid_norm
```

- `len` 为**字节数**、u32 大端定长整数；哈希输入为 UTF-8 字节串。
- `cid_norm`：condition_id 统一小写、去 `0x` 前缀、校验恰为 64 位 hex；
- `wid_norm`：winning_asset_id 按十进制正整数解析、拒绝前导零/空串/非法字符；
- 任一字段校验失败 → 拒绝派生并告警，**不产出 settlement_id**。

### Q3（跨版本幂等）→ 采纳

- `settlements` 表新增 `id_algo_version` 列；旧持久化 ID 永不重写；
- 版本升级不得制造同一事实的第二身份：**token 守卫与两列唯一索引均不看 settlement_id**（见 Q4 实证），新算法产出的新 sid 对同 `(account, token)` 仍被拒；
- 算法升级前做新旧算法映射兼容性测试（同一输入对产出/校验）。

### Q4（最终性 + DEC12-001）→ 最终性采纳；DEC12-001 经代码实证不存在

**对 DEC12-001 的实证回应**（请 GPT 重点复核本节）：

你方对 0004 索引的描述来自我方初版文档的**错误表述**，非实际代码。实测如下（请按仓库路径自行复核）：

| 检查项（你方要求） | 实际代码证据 |
|---|---|
| 事务锁是否接入所有结算写入路径 | `commit_settlement` 是 `accounting_effects` 唯一写入函数（代码注释 `全仓仅本函数写 accounting_effects，锁协议单点`，`settlement_repo.rs:188-202`）；事务开头取 `pg_advisory_xact_lock(hashtextextended('len:account:token'))` |
| Token 守卫是否查该 (account, token) 的**所有**既有 settlement（而非只查相同 sid） | 是。`settlement_repo.rs:207-225`：`SELECT settlement_id FROM accounting_effects WHERE account_id=$1 AND token_id=$2 AND settlement_id <> $3` —— 显式排除自身后查**其他** sid，命中即 `Conflict` |
| 数据库是否有真正防止同 token 多结算的最终约束 | 是。migration 0004 实际为**两列**唯一索引 `uq_accounting_effects_account_token(account_id, token_id)`（`db/migrations/0004_account_token_unique.up.sql:8-9`），与 settlement_id 无关地拒第二行；23505 在 `:336-341` 映射为 `Conflict` |
| 并发不同 settlement_id 测试是否覆盖 | 是。`test_concurrent_different_settlement_ids_same_token_exactly_one_wins`（`:1581-1654`）：双 sid 同 (account, token)，20 轮，断言恰一 Applied/一 Conflict、恰 1 行 effect、失败 sid 零孤儿审计行；另有同 sid 幂等并发测试与跨账户放行测试 |

结论：初版文档把索引误述为三列 `(account_id, token_id, settlement_id)`——**那个假想索引确实防不住不同 sid，但你方复审的若是真实代码，则缺口不存在**。该误述已在证据包 §2 勘误。我方承担此描述错误的责任。

**最终性状态机（采纳你方建议）**：争议中/提议变化 = 候选状态，不产生结算事实；最终结果三层核验一致才生成 Settlement；与已持久化结果冲突 → Halt + 人工冲正（Runbook 覆盖：人工冲正流程、审计记录、资金差异核对），禁止自动第二笔、禁止改写历史成交与 PnL。

### Q5（双源冲突裁决）→ 采纳

不采用「先到先得」。v2 事件源升级为三层：

| 层 | 角色 |
|---|---|
| CLOB `market_resolved`（opt-in） | 实时事件通知 |
| gamma-api | 状态补漏与交叉验证 |
| 链上最终状态（UMA / Conditional Tokens） | 权威核验 |

裁决规则：两 API 源一致 → 进入链上最终核验；仅一源有结果 → 暂缓、重查；两源冲突 → Halt 该市场结算、保留双方原始数据；长时不一致 → 人工。仅两 API 一致不构成充分条件，须过链上核验。

### Q6（一手证据与分层批准）→ 采纳

| 层次 | 决定 |
|---|---|
| 设计方向 | 有条件认可 |
| 测试代码 | 可写 |
| paper 接入 | 待接口一手样本补齐后 |
| 真实 Settlement | 不批准 |
| 生产 Feature Flag | 不批准 |
| P0-03 解除 | 不解除 |

一手样本（真实 `market_resolved` 消息、对应 gamma 记录、UMA 终态、链上事件、重放/重启测试、争议市场样本）补登前，全部生产写路径保持关闭。

## 二、三个 Finding 处置

| Finding | 处置 |
|---|---|
| DEC12-001（P0） | **经代码实证不存在** → 降级为审计文档勘误（证据包 §2 已更正，DECISIONS.md DEC-0012 已记）。如你方对 Q4 实证表仍有异议，请指出具体代码行 |
| DEC12-002（P1） | 采纳：三层源 + 链上核验 + 冲突裁决规则已写入 v2，并将写入 T-11 实施指令 |
| DEC12-003（P1） | 采纳：跨版本身份兼容机制已写入 v2（Q3） |

## 三、请二轮复审输出

1. v2 公式与规范化编码是否仍有歧义或绕过面；
2. 对我方 Q4 实证表的复核结论：是否认可 DEC12-001 降级为勘误；
3. 总结论：【无实质异议，可提交 Human 签署】/【仍有实质异议，逐条列出】。
