# Round 10 T-12 进度报告（2026-12-03）

- **分支 / HEAD（提交前）**：`feature/trading-database` / `2de3193`
- **依据**：`docs/PHASE3_ROUND10_T12_PRE_G6_2026-12-03.md`
- **状态**：T12-01 / T12-02 / T12-05 已完成；T12-03 / T12-04 仍依赖一手样本（BLOCKED）；T12-06 需用户网络执行。`P0-03` 仍 OPEN；`LIVE = NO-GO`。

---

## T12-01 测试 DSN 兼容（T11-G5-002）

- **问题**：测试用 `format!("{base}?options=…")` 注入 search_path，仅支持 URL；libpq 关键字 DSN 失败。
- **修复**：
  - `SettlementRepo::from_config(Config, max)`：`from_conn_str` 解析后委托；测试用 `Config::options` 设置 search_path。
  - `resolution_producer::schema_pool`、`settlement_repo::identity_fixture` 改为解析 Config + `.options(...)`。
- **测试**：`test_repo_accepts_url_and_libpq_dsn`（真实 PG，URL 与 libpq 各跑一次）→ 通过。
- **状态**：FIXED_PENDING_REVIEW。

## T12-02 Python 迁移清单补 0006（T11-G5-003）

- `db/tests/test_trading_schema.py` 的 `UP_MIGRATIONS` / `DOWN_MIGRATIONS` 加入 0006。
- **限制**：本机 pytest 环境不可用（未运行）；Python 测试中直接插入 `settlements` 的用例在恢复环境后需补 identity 列，本轮仅按指令对齐清单。
- **状态**：FIXED_PENDING_REVIEW。

## T12-05 `require_settlement_identity` 生产开关

- 新增环境变量 `TRADING_REQUIRE_SETTLEMENT_IDENTITY`（默认 `false`）。
- 解析规则：`0/false/空` → 关闭；`1/true`（忽略大小写、可带空格）→ 开启；其他值 → 启动失败（fail-closed）。
- 开启后 service 对缺 `condition_id/winning_asset_id` 的结算事件：`halt_persisted` + `IdentityUnavailable`。
- **与生产者开关的先后**：必须**先**上线 `SETTLEMENT_PRODUCER_ENABLED`（生产者提供身份/终态），再开启本门禁；否则所有旧事件会 fail-closed。当前生产者尚未接线（T12-04 BLOCKED）。
- **测试**：`require_settlement_identity_flag_semantics`（bin 单测）→ 通过。
- **状态**：FIXED_PENDING_REVIEW。

---

## 未完成 / 阻塞

| 任务 | 状态 | 原因 |
|---|---|---|
| T12-03 真实适配器 | **BLOCKED** | 需要 CLOB `market_resolved` / Gamma / 链上一手 payload 样本；禁止以 fake 宣称完成 |
| T12-04 生产者接线 + `SETTLEMENT_PRODUCER_ENABLED` | **BLOCKED** | 依赖 T12-03；无真实 source 可接 |
| T12-06 一手样本 4 条 curl | **待用户** | 需用户网络执行并补登证据包 §5 |

---

## 测试证据

| 命令 | 退出码 | 结果 |
|---|---|---|
| `cargo test`（全 target，真实 PG 17.11） | 0 | **561 passed / 1 ignored**（lib 536 + bin 6 + p0 18 + doctest 1） |
| `test_repo_accepts_url_and_libpq_dsn` | 0 | 1 passed |
| `cargo clippy --all-targets` | 0 | 21 / 19 duplicates（基线） |
| `cargo fmt --check` | 1 | 72 hunk（无新增） |
| `python db/tests/test_migration_checksums.py` | 0 | 10/10 |
| `python -m pytest -q` | 未运行 | 缺 pytest/psycopg2/testing.postgresql |

## 结论

- G6 前置仍**未满足**：缺真实适配器、生产者接线、一手样本。
- 已完成项只登记 `FIXED_PENDING_REVIEW`，未标 `VERIFIED`。
