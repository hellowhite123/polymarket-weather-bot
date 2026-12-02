# Migration 0006 生产预检报告（2026-12-02，本机配置执行）

- **执行**：WorkBuddy（旺财，独立审计方）
- **目标库**：本机 `127.0.0.1:55433` `dbname=postgres`（zonky PG 17，`pgdata_r7b`；已应用 migration 1–4，未应用 0005）
- **方式**：`db/run_precheck_0006.py`（逐语句只读校验 + 会话级 read_only），全程零写入
- **对应**：T11-GPT-005 六行预检要求

## 六行结果

| # | 检查项 | 结果 |
|---|---|---|
| ① | 历史 Settlement 总数 | **43** |
| ② | 可可靠映射记录数 | **0**（无 condition_id/winning_asset_id 来源列，见 ⑥） |
| ③ | 无法映射记录（settlement_id 清单） | 43 条全为 `stl-*` 合成 ID（`stl-extra`/`stl-a-0`/`stl-fillset`…），**无一条含 condition/winner 语义** |
| ④ | 重复逻辑身份 (account_id, token_id) | **0**（0004 两列唯一索引生效） |
| ⑤ | 同 (account, token) 多 settlement_id | **0** |
| ⑥ | settlements 现有列 | 无 `condition_id`/`winning_asset_id`；含 `settlement_id/platform/account_id/token_id/outcome/pnl_delta/status/uma_tx_hash/block_number/…` |

## 关键结论

1. **43 行 settlements 全部为 paper/测试合成数据**（settlement_id 形如 `stl-a-0`、`stl-fillset`，由历轮测试与 0005 演练产生），**不含 condition_id/winning_asset_id**，按 T11-GPT-005「禁止猜测填充」原则，**全部不可回填映射**。
2. 系统从未 LIVE（NO-GO），这 43 行非生产资金事实。
3. accounting_effects 无重复、无同 (account, token) 多 sid——0004 防线正常。

## 处置建议（待 Human 裁决，旺财不擅自执行）

- **推荐**：迁移 0006 目标库按**全新空库**初始化（或迁移前对 settlements/accounting_effects/fills 等做**备份后清空**）。理由：43 行为可弃测试数据，非资金事实；强回填只会制造虚假 condition/winner。
- **不推荐**：为 43 行测试数据设计回填映射（成本高、无价值、违反"禁推测填充"）。
- **红线**：无论选哪条，先 `pg_dump` 备份该库；清空操作须用户显式授权。

## 待办（两件，卡 T-11 门禁）

1. 用户裁决上述处置（清空 or 空库重建）。
2. 审计方在测试库执行 0006 回滚演练（同 0005 模式）。
