# Round 09 T-11 G3 完成报告（2026-12-03）

- **分支 / HEAD（提交前）**：`feature/trading-database` / `512586f`
- **状态**：G3 代码交付完成，交 **G4 复跑 + G5 全量复审**；`P0-03` 仍 OPEN（需一手样本）；`LIVE = NO-GO`。
- **依据**：`docs/PHASE3_ROUND09_T11_V4_PLAN_2026-11-30.md`（v4.1.1）、DEC-0012 v4。

---

## 1. 提交清单（按序）

| Commit | 内容 |
|---|---|
| `8fe2410` | 0005 orders 账户隔离（已复审） |
| `68de85b` | 0006 settlement identity schema（已复审/演练） |
| `0c6e4ae` | `condition_resolution`：三层证据、显式锁、winner 不可覆盖 |
| `419ddde` | `settlement_repo` 派生身份解析 + 终态门禁 |
| `144bc79` | `SettlementEvent` 透传 condition/winner + 身份门禁开关 |
| `512586f` | `resolution_producer` 三层核验状态机（事件源可注入） |
| 本次 | 0006 接入测试 schema + 测试夹具迁移（见 §2） |

## 2. 本次变更（0006 接线 + 夹具迁移）

1. `pg_test_support::ensure_schema` 应用 0006 → 测试库具备 identity 列、终态表、触发器。
2. 结算测试 `request()` 携带 `condition_id/winner`（由 sid seed 派生确定性 64-hex condition）。
3. 新增测试夹具：
   - `SettlementRepo::commit_settlement_seeded`（`#[cfg(test)]`）：预置 `condition_resolutions` 后提交；
   - `seed_test_finality`（`#[cfg(test)]`）；
   - `set_force_request_settlement_id`（`#[cfg(test)]`）：既有测试沿用请求 sid，避免全量改写断言。
4. Service 测试（`#[cfg(test)]`）：旧调用未提供身份时，由 sid 派生确定性 condition + winner，并预置终态；**生产构建不含该分支**。
5. 一条手工插入 `settlements(PENDING)` 的测试补齐 identity 列。
6. 生产路径保持：事件提供 `condition_id/winning_asset_id` → 派生 sid + 终态校验；缺失时 `require_settlement_identity` 可 fail-closed（默认关闭，待生产开启）。

## 3. 测试证据

| 命令 | 退出码 | 结果 |
|---|---|---|
| `cargo test`（全 target，真实 PG 17.11） | 0 | **559 passed / 1 ignored**（lib 535 + bin 5 + p0 18 + doctest 1） |
| `cargo test --lib fast::settlement_repo::tests` | 0 | 29 passed |
| `cargo test --lib resolution_producer` | 0 | 4 passed |
| `cargo test --lib condition_resolution` | 0 | 3 passed |
| `cargo test --lib test_identity_` | 0 | 4 passed |
| `cargo clippy --all-targets` | 0 | 21 / 19 duplicates（基线） |
| `cargo fmt --check` | 1 | 72 hunk（无新增） |
| `python db/tests/test_migration_checksums.py` | 0 | 10/10 |
| `python -m pytest -q` | 未运行 | 缺 pytest/psycopg2/testing.postgresql |

> 已知 flake：`test_projection_concurrent_and_restart_replay_no_duplicates`（`R7-REV-013`，OPEN）偶发 `orders upsert 失败: db error`；本轮全量为绿。

## 4. 仍未完成 / 外部依赖

1. **真实事件适配器**：CLOB `market_resolved` / Gamma / 链上 `eth_getLogs` 适配器需要一手 payload 样本；当前 `ResolutionSource` 仅有测试 fake。
2. **生产者接线**：尚未加入 server 主循环与 `SETTLEMENT_PRODUCER_ENABLED` 开关（需 1 完成后）。
3. **`require_settlement_identity` 生产开启**：需生产者上线后启用；否则旧事件仍走过渡路径（0006 NOT NULL 会拒绝无身份写入）。
4. **Python 迁移清单**仍为 0001–0005（pytest 环境不可用，未改）；恢复环境后需补 0006 并更新 schema 测试。
5. **P0-03 解除**：需 §5 一手样本补登 + 审计方 G6 判定。

## 5. 测试专用缝（审计需知）

- `#[cfg(test)]` 的 `force_request_settlement_id` 与 service 身份注入/终态播种**只在单元测试构建存在**；发布构建（非 test）不包含，生产仍强制派生身份 + 终态校验。
- 派生 sid 与终态门禁由隔离 schema 的身份测试单独覆盖（不依赖上述缝）。
