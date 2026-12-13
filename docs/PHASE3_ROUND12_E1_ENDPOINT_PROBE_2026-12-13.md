# E1 — 双端点可复现性（跨 RPC 身份一致）

- **日期**：2026-12-13
- **状态**：`FIXED_PENDING_REVIEW`（不判定 VERIFIED / CLOSED）
- **总闸**：`LIVE = NO-GO`（不变）
- **主端点**：`POLYGON_RPC_URL`（Alchemy Free，10 块上限）
- **副端点**：`https://polygon.drpc.org`（100 块上限）

## 1. 结论摘要

- Resolution 层：`9` 个样本，分布 `{'PASS': 9}`
- Preparation 层：`3` 个样本，分布 `{'PASS': 3}`
- `unverified`：`0`；`FAIL`：`0`；`PARTIAL`：`0`
- 主端点请求：`57`；副端点请求：`57`；合计 `114`
- 分类：每端点 `1 eth_blockNumber + 38 eth_getLogs + 18 eth_getBlockByNumber`（C-Prep 跨 7 个不同块 → 7 headers）；无重试；合计 `114`

## 2. 端点与已证归档点

- `proven_archive_point` = `75,000,000`（Human 侧实测）。
- 主端点 host：`polygon-mainnet.g.alchemy.com`（env `POLYGON_RPC_URL`，不含 key）。
- 副端点 host：`polygon.drpc.org`（字面量，无需 key）。
- `span=1000` 返回 400 属结果条数上限，**不是**归档深度证明。
- 副端点无 SLA，本轮只作交叉校验，不外推为生产可用性。

## 3. Resolution 层逐样本

| 代号 | block | 主条数 | 副条数 | 主指纹 | 副指纹 | verdict | note |
|---|---|---|---|---|---|---|---|
| A | 81662288 | 1 | 1 | `0x01241e0b3cc6a268e12d83b26a05766fb0159281b7e6d2910cbb6ca375d068b9` | `0x01241e0b3cc6a268e12d83b26a05766fb0159281b7e6d2910cbb6ca375d068b9` | **PASS** | count and full-field fingerprints equal |
| B | 66960333 | 1 | 1 | `0xe055dae828f96ddbbafbc1c2f58219114f34c47a707f4390daab2c04c5ca63f4` | `0xe055dae828f96ddbbafbc1c2f58219114f34c47a707f4390daab2c04c5ca63f4` | **PASS** | count and full-field fingerprints equal |
| C0 | 75406861 | 1 | 1 | `0x630dcd204e358a07e91c4d57bd8a695b5376a31db70c1175622733a5c493f67b` | `0x630dcd204e358a07e91c4d57bd8a695b5376a31db70c1175622733a5c493f67b` | **PASS** | count and full-field fingerprints equal |
| C1 | 75408636 | 1 | 1 | `0x7ca2aa60b0630dd8fb57281129b2f6a6887b3f3463976eefed3288545912f216` | `0x7ca2aa60b0630dd8fb57281129b2f6a6887b3f3463976eefed3288545912f216` | **PASS** | count and full-field fingerprints equal |
| C2 | 75410231 | 1 | 1 | `0x9dbd168b700df702a35f0938d3c385a8ba1bb70e4df272443af02048da4629ed` | `0x9dbd168b700df702a35f0938d3c385a8ba1bb70e4df272443af02048da4629ed` | **PASS** | count and full-field fingerprints equal |
| C3 | 75430576 | 1 | 1 | `0xd321728f25b9bad6b501793b721a214d5d42d955e8fba74c494297819e6230b0` | `0xd321728f25b9bad6b501793b721a214d5d42d955e8fba74c494297819e6230b0` | **PASS** | count and full-field fingerprints equal |
| C4 | 75430547 | 1 | 1 | `0xaf745a19d1a15e5207bfaf5db4c9e2dc3aaa7fd557e2020b712686aa45820697` | `0xaf745a19d1a15e5207bfaf5db4c9e2dc3aaa7fd557e2020b712686aa45820697` | **PASS** | count and full-field fingerprints equal |
| C5 | 75430576 | 1 | 1 | `0x932be287c2d40bead37a1ac58168d66fd6e35eeb879e315f4a2de04d9746638c` | `0x932be287c2d40bead37a1ac58168d66fd6e35eeb879e315f4a2de04d9746638c` | **PASS** | count and full-field fingerprints equal |
| C6 | 75430603 | 1 | 1 | `0x4a75855645f6444449ea9b9f3a3a66f2536917c0aa199ae2d37e94809e69a02f` | `0x4a75855645f6444449ea9b9f3a3a66f2536917c0aa199ae2d37e94809e69a02f` | **PASS** | count and full-field fingerprints equal |

## 4. Preparation 层逐样本（独立判定）

| 代号 | block/window | 主条数 | 副条数 | verdict | note |
|---|---|---|---|---|---|
| A-Prep | 66150845 | 1 | 1 | **PASS** | count and full-field fingerprints equal |
| B-Prep | 66830131 | 1 | 1 | **PASS** | count and full-field fingerprints equal |
| C-Prep | 75228842 | 7 | 7 | **PASS** | count and full-field fingerprints equal |

## 5. 归档深度风险表（相对 75,000,000）

| 样本 | 块 | 相对 75M | 风险 |
|---|---|---|---|
| A | 81662288 | after | low |
| B | 66960333 | before | high |
| C0 | 75406861 | after | low |
| C1 | 75408636 | after | low |
| C2 | 75410231 | after | low |
| C3 | 75430576 | after | low |
| C4 | 75430547 | after | low |
| C5 | 75430576 | after | low |
| C6 | 75430603 | after | low |
| A-Prep | 66150845 | before | high (oldest) |
| B-Prep | 66830131 | before | high |
| C-Prep | 75228842 | after | low |

> 本轮 12/12 样本副端点均返回相同条数/指纹，**未触发 5.2 的 `unverified` 分支**；B/A-Prep 虽早于 75,000,000，drpc 实际仍可查。上表为事前分层，不代表本轮实际剪枝。

## 6. 结论用在何处

- 本结果供 POC-3 §3 直接引用，不重跑。
- 副端点仅作交叉校验；生产仍以主端点为准。

## 7. 边界

- 只读；无交易 / 无签名 / 无私钥 / 无 PG 写入；只查已知命中块。
- 无法判定一律 `null` / `unverified`，未记 `false`；未用主端点顶替副端点。
- **归一化字段：无**。`blockTimestamp` 是 Alchemy 与 drpc 的 `eth_getLogs` 原生返回字段（已用两端点原始请求复核），非脚本补齐；`log_fingerprint` 包含原始 log（含 `blockTimestamp`），脚本未改写 `topics` / `data`。
- `scripts/poc1_uma_events.py`、`docs/samples/poc1/**`、`docs/samples/poc2/**` 零变动。
- `.env` 未提交；不含凭据。
- `LIVE = NO-GO` 不变；不判定 `VERIFIED` / `CLOSED`。
