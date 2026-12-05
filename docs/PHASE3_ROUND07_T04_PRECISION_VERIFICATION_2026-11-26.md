# T-04 / R7-REV-012 精度核实记录（2026-11-26）

- **基线**：`feature/trading-database` / HEAD `6c4370d`
- **状态**：**已核实，问题成立；未修改代码**（等待规范化规则裁决）
- **结论**：`FillProjection` 的 `format!("{v:.6}")` 与 `FillFact` 身份规范化使用**不同舍入规则**（银行家舍入 vs 四舍五入远离零），在 6 位小数边界上会把同一笔成交投影成与 Digest 不同的字符串 → 结算时 `Conflict` + Halt。**不是静默重复入账，但会阻塞合法结算。**

---

## 1. 当前实现（直读）

| 位置 | 事实 |
|---|---|
| `src/fast/fill_projection.rs:362-364` | `fn num(v: f64) -> String { format!("{v:.6}") }`，用于 `size` / `limit_price` / `filled_price` / `fee`（:168-171）；`fee_rate_bps` 直接 `to_string()`（:172） |
| `src/fast/fill_identity.rs:31-41` | `PRICE_SCALE=6`、`SIZE_SCALE=6`、`FEE_SCALE=6`、`FEE_RATE_SCALE=4`、`OUTCOME_SCALE=4` |
| `src/fast/fill_identity.rs:196-208` | `quantize` 使用 `(value * 10^scale).round()` —— **half away from zero**；并有 1e12 量级守卫 |
| `fill_identity.rs:260-264` | 测试明确断言 `quantize(0.1234565, 6) == "0.123457"`、`quantize(0.0000005,6) == "0.000001"` |

数据库列精度（`0001_init.up.sql` / `0003_m3_fill_projection.up.sql`）：

| 列 | 类型 | 有效小数位 |
|---|---|---|
| `fills.limit_price` | `NUMERIC(10,6)` | 6 |
| `fills.filled_price` | `NUMERIC(10,6)` | 6 |
| `fills.size` | `NUMERIC(20,6)` | 6 |
| `fills.fee` | `NUMERIC(20,6)` | 6 |
| `fills.fee_rate_bps` | `NUMERIC(10,4)` | 4 |

> PostgreSQL `numeric` 的舍入是 **half away from zero**，与 `quantize` 一致，与 Rust 的 `{:.6}` 不一致。

---

## 2. 实验证据

用 `rustc 1.97.1` 对同一批值分别计算 `format!("{v:.6}")` 与 `(v*1e6).round()/1e6`：

| 输入 | `format!("{:.6}")`（投影） | `quantize`（Digest） | 一致 |
|---|---|---|---|
| `0.1234565` | `0.123456` | `0.123457` | ❌ |
| `0.0000005` | `0.000000` | `0.000001` | ❌ |
| `1.2345675` | `1.234568` | `1.234568` | ✅ |
| `2.675` | `2.675000` | `2.675000` | ✅ |
| `1.0000005` | `1.000001` | `1.000001` | ✅ |

复现命令（不依赖仓库）：

```rust
for v in [0.1234565_f64, 0.0000005, 1.2345675, 2.675, 1.0000005] {
    println!("{v:.17} fmt={:.6} quantize={:.6}",
        v, (v * 1_000_000.0).round() / 1_000_000.0);
}
```

---

## 3. 影响链路

1. WAL / FillLedger 保存 `f64` 原值（JSON 序列化保留完整精度）；
2. `FillProjection::project` 用 `num()` 先舍入到 6 位再写 PG（PG 列本身也是 6 位）；
3. 结算 `AlreadyApplied` / `verify_already_applied` 从 DB 读回文本 → `quantize_text`（half away）生成 `CanonicalFill`；
4. 请求侧 `CanonicalFill` 由 Ledger 的 `f64` → `quantize`（half away）生成；
5. **在 6 位半值边界上，步骤 2 写入的值与步骤 4 的期望值相差 1 个最小单位** → Digest 不等 → `Conflict` + Halt。

因此：

- **不会**产生“重复入账”或“静默改价”；
- 会**阻塞**该笔结算（fail-closed），需要人工介入；
- 若上游价格/数量存在 7 位以上精度且恰好落在半值上，触发概率非零；
- 若上游精度始终 ≤6 位，则当前路径不触发，但规则仍不一致，属潜在缺陷。

**交易所原始精度未知**（无真实 payload 样本），无法判断触发概率，故不能以“实际不会发生”关闭。

---

## 4. 可选修复（未实施，等待裁决）

| 方案 | 内容 | 优点 | 风险 |
|---|---|---|---|
| **A（推荐）** | `num()` 改为调用 `fill_identity::quantize(v, 6, field)`，与 Digest 使用同一规则 | 规则单一、与 PG numeric 一致、改动小 | 半值边界结果会变化（`0.1234565 → 0.123457`），需回归 |
| B | `num()` 传完整精度文本，由 PG `numeric` 舍入 | 不引入 Rust 侧规则 | 依赖 PG 解析（指数格式/超长小数），且 WAL 与 DB 文本仍可能不同 |
| C | 提高 `fills` 列精度或改 Schema | 保留更多精度 | 违反冻结 Schema，且无交易所精度证据，**不采纳** |

> 无论选哪种，都必须补一个“超过 6 位小数”的真实 PG 往返测试（写入 f64 → 投影 → 读回 → Digest 比较），并明确 `size/price/fee/fee_rate_bps` 的字段级规范化规则。

---

## 5. 本文件声明

- 未修改任何代码、Schema 或测试；
- 未将 `R7-REV-012` 标为修复；
- 建议等级维持 **P1（待验证→已确认规则不一致，触发条件依赖上游精度）**。
