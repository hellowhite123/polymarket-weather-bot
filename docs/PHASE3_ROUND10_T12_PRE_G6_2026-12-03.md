# Round 10 T-12 指令 — G6 前置缺口包（2026-12-03）

- **编制**：WorkBuddy（旺财，独立审计方）
- **执行方**：OpenCode
- **状态**：G4 + G5 已通过；**本指令补齐进入 G6 的前置缺口**。完成后审计方做 G6 复审。
- **硬边界**：不得关闭 P0-03；不得自证 VERIFIED/CLOSED；`LIVE = NO-GO` 不变；生产 `SETTLEMENT_PRODUCER_ENABLED` 默认 OFF。

---

## 0. 当前状态回顾

- DEC-0012 v4.1 已 Human APPROVED；0006 预检清零（空库 `trading`，migration 1–5）+ 回滚演练通过。
- G5 全量复审通过（559 tests 独立复现；代码与 v4.1 一致）。
- **剩余 6 项**（下面 T12-01~06）落地后，G6（P0-03 关闭）才可启动。

## 1. 执行序与任务

| # | 任务 | 优先级 | 依赖 |
|---|---|---|---|
| T12-01 | 测试 helper DSN 格式兼容（T11-G5-002） | P2 | 无 |
| T12-02 | Python 迁移清单补 0006（T11-G5-003） | P2 | 无 |
| T12-03 | 真实 CLOB/Gamma/链上适配器（`ResolutionSource` 生产实现） | P0（G6 硬条件） | 用户一手样本 |
| T12-04 | 生产者接入 server 主循环 + `SETTLEMENT_PRODUCER_ENABLED` | P1 | T12-03 |
| T12-05 | `require_settlement_identity` 生产启用开关 | P1 | 无 |
| T12-06 | 一手样本采集登记（4 条 curl，用户网络执行） | P0（证据升级） | 用户 |

## 2. 任务明细

### T12-01 测试 DSN 兼容（T11-G5-002）
- 现状：`resolution_producer.rs::schema_pool` 用 `format!("{base}?options=...")` 注入 search_path，**假设 `TRADING_DATABASE_URL` 为 URL 格式**；libpq 关键字格式（`host=… port=…`）下 9 个 PG 测试误报 "db error"。
- 要求：`tokio_postgres::Config` 解析 DSN 后，通过 `.options()` / `.search_path()` 显式设置，而非字符串拼 `?options=`；或统一 `dsn()` 返回 URL 格式并在 README/测试注释声明。**两法取其一，需在真实 PG 下 libpq 与 URL 双格式各跑一遍证明兼容。**

### T12-02 Python 迁移清单补 0006（T11-G5-003）
- `db/tests/test_trading_schema.py` 迁移列表（当前至 0005）补齐 `0006_settlement_identity.up/down.sql`。
- `CHECKSUMS.txt` 已含 0006（10/10），此项仅为 Python 层 schema 测试对齐。

### T12-03 真实适配器（G6 硬条件）
- 实现 `ResolutionSource` 的生产实现：CLOB market 频道 `market_resolved`（opt-in）+ gamma-api 轮询 + 链上（UMA/Conditional Tokens）终态读取。
- **红线不变**：链上核验不可用 → 仅候选（`ChainUnavailable`），绝不以两 API 一致放行；链上不一致 → `ChainMismatch` + 留证。
- 字段映射以 `docs/PHASE3_P0-02_P0-03_EVIDENCE_2026-11-30.md` §2/§5 为准；**一手样本到位前不得宣称完成**。

### T12-04 生产者接线 + flag
- 生产者接入 server 主循环（轮询/事件驱动二选一，注明取舍）；`SETTLEMENT_PRODUCER_ENABLED` 环境开关，**默认 OFF**；开启后按 DEC-0012 v4.1 三层核验状态机运行。

### T12-05 require_settlement_identity 启用开关
- 现有 `require_settlement_identity`（默认 false）挂到配置项（env/config），生产启用后旧事件（无 condition/winner）→ `halt_persisted` + `IdentityUnavailable`（fail-closed）。
- 交付说明：开关语义、默认值、与 `SETTLEMENT_PRODUCER_ENABLED` 的先后关系。

### T12-06 一手样本（用户网络执行，补登证据包 §5）
- 4 条 curl 采样（gamma 已结算市场 / data-api trades / CLOB trades 文档 / market_resolved 事件），结果补登 `docs/PHASE3_P0-02_P0-03_EVIDENCE_2026-11-30.md` §5，把字段名/格式证据从"二手文档"升级为"一手"。

## 3. 交付要求（沿用既有闸门）

- 分项 commit，禁 `git add .`；不改动已合入 migration；不覆盖未提交文件。
- 测试锚点全量：`cargo fmt --check`（G3 新增/改动文件须干净）/ `cargo clippy --all-targets` / `cargo test`（真实 PG，禁 SQLite / 禁 SKIP）/ `python db/tests/test_migration_checksums.py` / `python -m pytest -q`（不可用须明示"未执行"）/ `git diff --check`。
- 附命令、退出码、原始输出。

## 4. 禁止事项

- 以 fake 事件源宣称 T12-03 完成；以测试通过代替一手样本；
- 生产 flag 默认改 ON；自行将 Finding 标记 VERIFIED/CLOSED。

## 5. 完成后

审计方做 G6 复审（真实适配器代码复审 + 接线复审 + 一手样本字段核对 + 全量复跑）。P0-03 关闭仍需：一手样本齐 + 真实适配器 + 生产者接线 + 生产开关就绪 + G6 复审通过 + Human 最终放行（LIVE 判定另行裁决）。
