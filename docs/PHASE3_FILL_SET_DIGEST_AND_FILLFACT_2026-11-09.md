# Fill Set Digest / FillFact 实现说明

- **日期**：2026-11-09
- **范围**：`src/fast/fill_identity.rs`、`src/fast/fill_wal.rs`、`src/fast/fill_records.rs`、`src/fast/settlement_repo.rs`、`src/grpc/service.rs`
- **状态**：`FIXED_PENDING_REVIEW`（实施者自证，未独立复审）
- **总体**：🔴 `LIVE NO-GO`

---

## 1. 设计目标

同一笔成交在三处必须能被**稳定判定为同一事实**：

```text
Market TradeEvent
   └─ FillFact（唯一规范化事实）
        ├─ FillWal.append_fill（耐久）
        ├─ FillRecord::from_fact（内存账本）
        └─ PostgreSQL fills（D1 投影）

Settlement AlreadyApplied
   ├─ 本次请求 req.fills → CanonicalFill[] → digest
   └─ DB 已持久化 fills  → CanonicalFill[] → digest
        两者必须逐字段、逐笔、顺序无关地完全一致
```

---

## 2. `FillFact`（`fill_wal.rs`）

### 2.1 结构

```rust
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FillFact {
    pub account_id: String,
    pub trade_id: String,
    pub exchange_order_id: String,
    pub client_order_id: Option<String>,
    pub direction: Option<String>,
    pub token_id: String,
    pub side: String,
    pub limit_price: f64,
    pub filled_price: f64,
    pub size: f64,
    pub fee: f64,
    pub fee_rate_bps: Option<u64>,
    pub filled_at: u64,
}
```

### 2.2 `validate()` 不变量

- `account_id` / `trade_id` / `exchange_order_id` / `token_id` 非空；
- `side ∈ {BUY, SELL}`；`direction` 若存在必须是 `BUY_YES` / `BUY_NO`；
- 价格/数量/费用必须 finite；`limit_price > 0`、`filled_price > 0`、`size > 0`、`fee >= 0`；
- `filled_at != 0`。

> WAL `append_fill` 在写盘前调用 `validate()`；`FillRecord::record()` 再做一层同类校验。

### 2.3 两个身份相关函数

| 函数 | 用途 | 口径 |
|---|---|---|
| `payload_sha256()` | WAL 单行记录校验（`WalRecord.sha256`） | `serde_json` 序列化整条 fact 后 SHA-256 |
| `conflicts_with(other)` | WAL replay 时同 `(account, trade_id)` 冲突检测 | epsilon `1e-9`；比较 token/exchange/side/price/size/fee/`client_order_id`/`direction` |

> ⚠️ `conflicts_with` **未比较** `limit_price`、`filled_at`，且价格用 epsilon；与 Settlement digest 的严格口径**不一致**（见 §7）。

---

## 3. `CanonicalFill`（`fill_identity.rs`）

### 3.1 结构

```rust
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct CanonicalFill {
    pub trade_id: String,
    pub order_id: String,        // exchange_order_id
    pub client_order_id: String,
    pub direction: String,       // 空串表示未知
    pub token_id: String,
    pub side: String,
    pub limit_price: String,     // 定点文本
    pub filled_price: String,
    pub size: String,
    pub fee: String,
    pub filled_at: i64,
}
```

派生 `Ord` 用于**稳定排序**：排序键覆盖全部字段，因此集合比较不受遍历顺序影响。

### 3.2 字段级精度

```rust
pub const PRICE_SCALE: u32 = 6;    // NUMERIC(10,6)
pub const SIZE_SCALE: u32 = 6;     // NUMERIC(20,6)
pub const FEE_SCALE: u32 = 6;      // NUMERIC(20,6)
pub const OUTCOME_SCALE: u32 = 4;  // NUMERIC(6,4)
pub const PNL_SCALE: u32 = 6;      // NUMERIC(20,6)
```

### 3.3 量化算法

```rust
pub fn quantize(value: f64, scale: u32, field: &str) -> Result<String, String> {
    // 1) 拒绝 NaN/Inf
    // 2) 拒绝 |v| >= 1e12
    // 3) v * 10^scale 后 round（half away from zero）
    // 4) 用 i128 定点渲染成固定小数位字符串
}
```

- 用**定点整数**渲染，避免 `format!("{:.6}")` 在不同路径产生差异；
- `-0.0` 归一为 `0.000000`；
- `quantize_text()` 用于 DB `NUMERIC::text`（先 parse 再走同一量化）。

### 3.4 两个构造入口

| 入口 | 来源 |
|---|---|
| `from_fact(&FillFact)` | 本次结算请求（内存 Preview） |
| `from_db_parts(...)` | `fills` + `orders.direction` 查询结果 |

两者产出同一结构、同一精度，保证“请求侧 vs DB 侧”可比。

---

## 4. Fill Set Digest

```rust
pub fn fill_set_digest(fills: &mut [CanonicalFill]) -> Result<String, String> {
    fills.sort();                       // 全字段稳定排序
    let mut seen = BTreeSet::new();
    for f in fills {
        if f.trade_id.trim().is_empty() { return Err("空 trade_id"); }
        if !seen.insert(f.trade_id.as_str()) { return Err("重复 trade_id"); }
    }
    Ok(digest_sorted(fills))
}
```

摘要文本格式：

```text
fills-v1|<count>|
<trade_id>|<order_id>|<client_order_id>|<direction>|<token_id>|<side>|
<limit_price>|<filled_price>|<size>|<fee>|<filled_at>;
...（按排序逐行）
```

最后 `sha256_hex(...)`。

**性质**

- 顺序无关（排序后摘要）；
- 覆盖身份 + 账务关键字段 + 精度规范化后的金额文本；
- 空集合 / 重复 `trade_id` 直接拒绝（不产生“看似合法”的摘要）；
- `digest_hint(db, req)` 仅用于 `Conflict` 日志（缺失/多余 `trade_id` 前 5 条）。

---

## 5. 使用链路

### 5.1 成交入账（`service.rs::on_market_trade`）

```rust
let fact = FillFact { /* 限价取 OrderStore，缺失回退成交价；
                        filled_at 优先交易所时间，缺失复用首次值 */ };

// 1) 先写 WAL（若挂载）→ append + fsync
wal.append_fill(&fact)?;

// 2) 同一 fact 生成内存记录（不再用 mark_filled 的 now）
let rec = FillRecord::from_fact(&fact);

// 3) 原子入账（去重 + 明细 + 订单聚合）
self.fill_ledger.record(rec)?;
```

`FillRecord::from_fact` 保留 `limit_price`、`filled_at`、`fee`，滑点按限价计算，状态 `Filled`。

### 5.2 `AlreadyApplied` 校验（`settlement_repo.rs`）

```text
1) effect 内容一致（token / outcome / settlement_ts / pnl_delta）
2) settlement 行存在且 ACCOUNTED；accounting_effect_id 与派生 effect 一致
3) 查询 DB 已持久化成交集合：
   SELECT f.trade_id, f.exchange_order_id, f.client_order_id,
          COALESCE(o.direction, ''), f.token_id, f.side,
          COALESCE(f.limit_price::text,'0'), f.filled_price::text,
          f.size::text, f.fee::text,
          EXTRACT(EPOCH FROM f.filled_at)::bigint
     FROM fills f LEFT JOIN orders o ON o.order_id = f.order_id
    WHERE f.platform='polymarket' AND f.account_id=$1 AND f.token_id=$2
      AND f.status='settled' AND f.settled_at=$3
4) 两侧 CanonicalFill → fill_set_digest
5) digest 不一致 → Conflict（含 digest_hint）→ Service Halt
```

只有 digest 完全一致才返回 `AlreadyApplied`；`Conflict` 不会继续提交内存 Preview。

---

## 6. 不变量总结

1. 任何进入 WAL / FillLedger / PG 的成交都必须有非空 `trade_id`。
2. 同一 `trade_id`：事实一致 → `Duplicate`（不重复累计）；不一致 → `Conflict`。
3. 结算请求与 DB 的成交集合必须逐笔一致（身份、限价、成交价、数量、费用、方向、时间）。
4. 集合比较与插入顺序无关；金额比较走字段级定点文本，不用 epsilon。
5. 任一步不一致 → fail-closed（Halt / 拒绝 READY）。

---

## 7. 已知限制（复审重点）

| 项 | 说明 |
|---|---|
| **DB 无 `fills.settlement_id`** | Schema v3.1 冻结；当前按 `(account, token, status='settled', settled_at)` 关联成交集合。依赖“每个 token 只结算一次”；多周期结算需新 migration。 |
| **WAL `conflicts_with` 口径更宽** | epsilon 比较，且不比较 `limit_price` / `filled_at`；与 Settlement digest 不一致。 |
| **`filled_at` 回退语义** | 交易所时间缺失时使用首次本机接收时间；该值本质是接收时间。 |
| **量化范围** | `|v| < 1e12`；NUMERIC 舍入为 half-up，Rust `round` 为 half-away-from-zero，恰好 `.5` 的边界理论差 1 LSB。 |
| **模块文档过期** | `fill_identity.rs` 顶部仍写“price/size/fee/outcome/pnl 均 6 位”，实际 `OUTCOME_SCALE = 4`；建议修正注释。 |
| **`fee` 仍固定 0** | `P1-02` BLOCKED：无权威手续费来源/样本；digest 忠实覆盖 fee=0，但不代表 PnL 精确。 |

---

## 8. 相关测试

### 8.1 `fill_identity`（6 项）

- `quantize_rounds_half_away_from_zero`
- `quantize_uses_field_scale_for_outcome`
- `quantize_text_matches_numeric_rendering`
- `digest_is_order_independent`
- `digest_detects_each_identity_field`
- `duplicate_trade_ids_are_rejected`

### 8.2 `fill_records`（33 项，节选）

- `test_fill_record_from_fact_preserves_identity_fields`
- `test_record_duplicate_does_not_double_count_order`
- `test_record_conflict_does_not_overwrite`
- `test_record_rejects_empty_trade_id`
- `test_record_concurrent_duplicate_inserts_once`

### 8.3 `settlement_repo`（21 项，真实 PG，节选）

- `test_already_applied_requires_identical_fill_set`
- `test_already_applied_rejects_extra_db_fill`
- `test_already_applied_rejects_effect_link_mismatch`
- `test_duplicate_trade_conflict_covers_limit_price`
- `test_numeric_precision_is_field_scaled_in_db`

### 8.4 `service`（节选）

- `test_batch_a_duplicate_without_exchange_time_reuses_filled_at`
- `test_batch_b_service_uses_mounted_wal`

---

## 9. 运行方式

```powershell
$env:TRADING_DATABASE_URL="postgresql://postgres@127.0.0.1:55433/postgres"
cargo test --target x86_64-pc-windows-msvc settlement_repo -- --nocapture
cargo test --target x86_64-pc-windows-msvc fill_identity -- --nocapture
```

> 无 `TRADING_DATABASE_URL` 时 PG 测试会跳过（部分仅打印 `SKIP`），不能据此宣称通过。

---

## 10. 复审检查点

1. `CanonicalFill` 字段是否完整覆盖“账务关键事实”；是否需要把 `fee_rate_bps` 纳入 digest（当前未纳入）。
2. 是否接受 `(settled_at, token)` 关联；若不接受，需提出 `fills.settlement_id` migration 方案（需批准）。
3. 是否要求 WAL `conflicts_with` 与 `fill_set_digest` 统一口径。
4. `filled_at` 回退值是否需在落库时标注“本地接收时间”。
5. `quantize` 与 PG `NUMERIC` 的 `.5` 边界策略是否可接受。

> 本节实现状态为 `FIXED_PENDING_REVIEW`；未标记 `VERIFIED`，整体仍 `LIVE NO-GO`。
