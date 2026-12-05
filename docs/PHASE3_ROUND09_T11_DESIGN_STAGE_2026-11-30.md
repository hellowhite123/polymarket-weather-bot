# Round 09 T-11 设计阶段进展（2026-11-30）

- **指令**：`docs/PHASE3_ROUND09_T11_V4_PLAN_2026-11-30.md`（`PREPARED / GATED`）
- **执行方**：OpenCode
- **基线**：`feature/trading-database` / HEAD `bba8dc9`
- **门禁结论**：**未解除**——DEC-0012 v4 仅完成 GPT 三轮复审（文档明确“待四轮 + Human 签署”）；migration 0006 尚无审计方生产预检/回滚演练证据。
- **因此本轮仅实施指令允许的“设计阶段测试代码”**，未触碰 migration 0006、`settlements` 写入路径、`condition_resolution`、生产者。

---

## 1. 已完成（门禁内）

新增纯函数模块 `polymarket-rust/src/fast/settlement_identity.rs`（**无生产调用方**）：

| 函数 / 常量 | 行为 |
|---|---|
| `normalize_condition_id` | 仅 ASCII；拒绝前后/内部空白；至多一个 `0x`/`0X`；去前缀后恰 64 hex；小写归一 |
| `normalize_winning_asset_id` | 仅 ASCII 数字；原始 ≤128 字节；拒绝 `+/-/.`/科学计数；去前导零；全零拒绝；78 位与 `UINT256_MAX_DEC` 字典序比较 |
| `canonical_payload` | `u32be(len)‖bytes` × 3（ver/cid/wid） |
| `derive_settlement_id` | `"stl-" + sha256(payload)`；**返回 Result**，拒绝未规范化输入（fail-closed） |
| `ALGO_VER_STR` / `ALGO_VER_INT` | `"PMSET1"` / `1` |
| `UINT256_MAX_DEC` | `2^256-1` 十进制常量（78 位） |

> 与指令签名差异：指令写 `derive_settlement_id(...) -> String`，实现为 `-> Result<String, IdentityError>`，以满足同节“全部错误 fail-closed：返回 Err，不产生 ID”。该差异需审计确认。

`src/fast/mod.rs` 仅增加 `pub mod settlement_identity;`。

## 2. 测试（对应指令 §3 第 1 行）

命令：`cargo test --lib settlement_identity`
结果：**10 passed / 0 failed**，exit 0。

覆盖：

- `0x`/`0X`、大小写、63/65 位、非 hex、前后/内部空白、Unicode、双重前缀；
- winner 前导零归一、全零拒绝、`+/-/./e` 拒绝、非 ASCII；
- uint256 边界：恰好最大值通过、最大值+1 拒绝、79 位拒绝、78 位较小值通过、>128 字节拒绝；
- 载荷长度前缀与字段边界差异；
- 已知向量：`cid=64×"a"`、`wid="123"` → `stl-ae798c335de962ec17fd0746428a46f51eacafd9709ee5070a49b986723eb6d4`（Python hashlib 独立计算）；
- 派生拒绝未规范化输入（大写 cid、`0x` 前缀、前导零 winner、空 winner）。

## 3. 未实施（门禁禁止）

| 项 | 原因 |
|---|---|
| migration 0006（列/回填/预检/索引/两张表） | 四轮复审 + Human 签署未完成；0006 预检/回滚演练未做 |
| `settlement_repo` 身份解析改造 | 属 `settlements` 写入路径 |
| `condition_resolution.rs` 状态机/证据表写入 | 依赖 0006 Schema |
| settlement 生产者 / `SETTLEMENT_PRODUCER_ENABLED` | 同上 |
| 任何 Finding 状态变更 | 非实施者判定；`P0-03` 维持 OPEN/BLOCKED |

## 4. 静态检查

| 命令 | 退出码 | 结果 |
|---|---|---|
| `cargo test --lib settlement_identity` | 0 | 10 passed |
| `cargo clippy --all-targets` | 0 | 21 / 19 duplicates（基线） |
| `cargo fmt --check` | 1 | 72 hunk；新文件 **0 hunk** |
| `python -m pytest -q` | 未运行 | 环境缺 pytest/psycopg2/testing.postgresql |

## 5. 解除门禁所需（请审计/Human 提供）

1. DEC-0012 v4 的 **GPT 第四轮复审书面结论**（无实质异议）；
2. **Human 签署**记录；
3. migration 0006 的**审计方生产预检 + 回滚演练**（同 0005 模式：DRY、锁窗口、ROLLBACK 零残留）；
4. 一手样本补登计划（指令 §5）——不阻塞设计阶段，但阻塞 P0-03 解除。

拿到 1–3 后，我按指令 §1/§2/§3 全量实施并分项提交。
