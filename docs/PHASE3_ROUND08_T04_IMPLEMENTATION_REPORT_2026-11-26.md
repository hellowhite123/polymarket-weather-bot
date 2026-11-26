# T-04 实施报告：投影规范化统一 quantize（R7-REV-012，P2）

- **日期**：2026-11-26
- **基线**：`feature/trading-database` / HEAD `321e3d7`
- **依据**：DEC-0008（Human 追认，方案 A）+ Round 08 §3 + GPT §6/§7
- **状态**：**FIXED_PENDING_REVIEW**（待独立复审；不自行标 VERIFIED）

---

## 1. 前置核实（6 项，先于改码）

| # | 项目 | 结论与证据 |
|---|---|---|
| 1 | scale 与 DB 列对齐 | `PRICE_SCALE=6` ↔ `fills.limit_price/filled_price NUMERIC(10,6)`；`SIZE_SCALE=6` ↔ `size NUMERIC(20,6)`；`FEE_SCALE=6` ↔ `fee NUMERIC(20,6)`；`FEE_RATE_SCALE=4` ↔ `fee_rate_bps NUMERIC(10,4)`。完全对齐，无需迁移 |
| 2 | 负数舍入 | `quantize` 用 `(v*10^scale).round()`；Rust `f64::round` 对负数为 **half away from zero**。测试：`quantize(-0.1234565,6) == "-0.123457"` |
| 3 | 最大/最小边界 | `quantize` 守卫 `|v| < 1e12`；`NUMERIC(20,6)` 允许 14 位整数（≈1e14），守卫更严 → 渲染文本（≤13 位整数 + 6 位小数）不会越界。`price` 业务域 [0,1]，无风险 |
| 4 | 1e12 guard 适用字段 | 所有经 `quantize` 的字段：`limit_price` / `filled_price` / `size` / `fee` / `outcome` / `pnl` / `fee_rate_bps`（若转 f64）。`fill_projection` 本轮只对前四个调用；`fee_rate_bps` 保持整数文本 |
| 5 | f64 → 十进制文本损失点 | `quantize` 内 `(value*factor).round() as i128`：先受 f64 表示误差影响（上游已定），再精确渲染；无二次舍入。`fee_rate_bps` 为 `u64`，`to_string()` 精确；若未来 `as f64`，>2^53 bps 会失真（当前业务值远小） |
| 6 | 红线：规范化不超列宽 | 最大文本 `999999999999.999999`（20 字符）在 `NUMERIC(20,6)` 内；`NUMERIC(10,6)` 由价格域保证。**不需要迁移** |

---

## 2. 实施

- 文件：`src/fast/fill_projection.rs`
- 变更：`fn num(v) -> String { format!("{v:.6}") }` → `fn num(fact, value, scale, field) -> Result<String, ProjectionError>`，内部调用 `fill_identity::quantize`；
- 调用点按字段传 scale（price=6 / size=6 / fee=6）；
- 量化失败返回 `ProjectionError::InvalidFact`（**不静默转 0/截断**）；
- `fee_rate_bps` 保持 `u64.to_string()`（整数 bps 精确，列 `NUMERIC(10,4)` 无损）；
- 未放宽任何冲突比较；未增加小数位；未改 Schema。
- 交易语义变化：**NO**；迁移/配置：**NO / NO**。

---

## 3. 八类必测与结果

| 类 | 用例 | 结果 |
|---|---|---|
| 正负 half-way | `test_num_matches_digest_quantize`（含 `-0.1234565`） | PASS |
| 六位以上价格 | `test_pg_roundtrip_matches_quantize`（`0.1234565`） | PASS |
| 六位以上数量 | 同上（`1.0000005` → `1.000001`） | PASS |
| 极小值 | 同上（`fee=0.0000005` → `0.000001`） | PASS |
| 1e12 guard | `test_num_rejects_non_finite_and_guard`（NaN/±inf/±1e12 拒绝；9.999999e11 通过） | PASS |
| PG 往返 | `test_pg_roundtrip_matches_quantize`（写入→`::text`→与 quantize 比较） | PASS |
| Digest/Projection 一致 | `test_num_matches_digest_quantize` + 往返期望值均取自 `quantize` | PASS |
| 不同事实不合并 | `test_pg_distinct_raw_facts_not_merged`（`0.1234565→0.123457` vs `0.1234564→0.123456`；重复投影 `inserted=0/idempotent=2`） | PASS |

---

## 4. 测试结果

| 命令 | 退出码 | 结果 |
|---|---|---|
| `cargo test --lib fast::fill_projection::tests` | 0 | **9 passed** |
| `cargo test --lib`（全量，PG 17.11） | 0 | **511 passed / 1 ignored**（连续 2 次） |
| `cargo test`（全 target） | 0 | **535 passed / 1 ignored**（lib 511 + bin 5 + p0 18 + doctest 1） |
| `cargo clippy --all-targets` | 0 | 21 / 19 duplicates（基线，无新增） |
| `cargo fmt --check` | 1 | 72 hunk；本次触碰文件 **0 新增 hunk** |
| `python db/tests/test_migration_checksums.py` | 0 | 8/8 |
| `python -m pytest -q` | 未运行 | Python 3.14 缺 pytest/psycopg2/testing.postgresql |
| `git diff --check` | 0 | 干净 |

### 需要记录的观察（非本任务引入）

- 首次全量运行时（4 次中 1 次）`test_projection_concurrent_and_restart_replay_no_duplicates` 失败：
  `orders upsert 失败: db error`。该用例代码本轮未修改，单独重复 5 次及随后 2 次全量均通过。
- 判断为**既有并发投影竞争/瞬时 DB 错误**（与数值规范化无关），但**未定位根因**；建议独立登记（可能属 T-07 投影并发范围），不得据此判定 T-04 失败，也不得忽略。

---

## 5. 未解决 / 边界

1. 交易所原始精度仍无样本（P0-03/P1-02 外部依赖）；本轮只保证“输入 ≤ 系统精度时全链路一致”。
2. 超过 6 位小数的输入会被**规范化**（半值四舍五入），可能使两个原始值落到同一 6 位表示——DEC-0008 方案 A 明确接受该语义（6 位为权威精度）；`0.1234565` 与 `0.1234564` 经规范化后**仍然不同**，已测。
3. 投影并发 `orders upsert` 偶发 `db error` 未定位（见 §4）。
4. `fee_rate_bps` 未来若改为非整数 bps，需要按 `FEE_RATE_SCALE=4` 调用 quantize；当前为整数，未改。
