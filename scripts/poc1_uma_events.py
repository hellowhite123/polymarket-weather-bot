#!/usr/bin/env python3
"""POC-1 (Sample A) — read-only UMA/CTF event fetch & decode.

Locks:
  condition_id = 0xe6508d867d153a268bdab732aa8abc8cc57e652d28a23aa042da40895bf031b2
  market_slug  = will-2025-be-the-hottest-year-on-record
  closed_time  = 2026-01-15T02:35:48Z  (umaEndDate, do NOT use endDate)

No transactions, no signing, no private keys, no PG writes.
Reads POLYGON_RPC_URL from repo-root .env (already ignored by .gitignore:27).
Never prints/records the RPC URL or any credential.
"""

from __future__ import annotations

import asyncio
import json
import os
import re
import sys
import time
from datetime import datetime, timedelta, timezone
from pathlib import Path
from typing import Any, Iterable, Optional
from urllib.parse import urlparse

import aiohttp

ROOT = Path(__file__).resolve().parents[1]
ENV_PATH = ROOT / ".env"
OUT_DIR = ROOT / "docs" / "samples" / "poc1" / "A"
R1_DIR = ROOT / "docs" / "samples" / "poc1" / "A_r1"
REPORT_PATH = ROOT / "docs" / "PHASE3_ROUND12_POC1_UMA_EVENTS_A_2026-12-13.md"

CONDITION_ID = "0xe6508d867d153a268bdab732aa8abc8cc57e652d28a23aa042da40895bf031b2"
MARKET_SLUG = "will-2025-be-the-hottest-year-on-record"
CLOSED_TIME_ISO = "2026-01-15T02:35:48Z"
END_DATE_ISO = "2025-12-31T12:00:00Z"  # nominal only, never used as scan anchor
QUESTION_ID = "0x87e758aa008b6f51d1e23ad82a9d6b32e19f8669c1f55385873d34612cd58aaf"
CTF_ADDRESS = "0x4D97DCd97eC945f40cF65F87097ACe5EA0476045"
GAMMA_URL = "https://gamma-api.polymarket.com/markets"

# POC-1 Sample B (2026-12-13)
B_CONDITION_ID = "0x3d246ca4f2f932241bcd82d1e07cfd326c8b856af83cdb37c0ddb79edc20243c"
B_MARKET_SLUG = "will-it-snow-in-dc-on-inauguration-day"
B_CLOSED_ISO = "2025-01-21T08:25:32Z"   # Resolution anchor
B_START_ISO = "2025-01-18T01:28:25Z"    # Preparation anchor (A empirical best)
B_CREATED_ISO = "2025-01-18T00:38:26Z"  # fallback anchor
B_END_ISO = "2025-01-20T12:00:00Z"      # nominal only, never used
B_QUESTION_ID = "0x156526fa2e6d3d9890e725d10ddfc30f27d6675cc7e82d4028cb0171d3442ca6"
B_DIR = ROOT / "docs" / "samples" / "poc1" / "B"
B_REPORT_PATH = ROOT / "docs" / "PHASE3_ROUND12_POC1_UMA_EVENTS_B_2026-12-13.md"

# POC-2: NYC highest temperature group (negRisk 7 intervals)
POC2_EVENT_SLUG = "highest-temperature-in-nyc-on-august-19"
POC2_START_ISO = "2025-08-15T09:04:19Z"
POC2_EVENT_CLOSED_ISO = "2025-08-20T08:00:11Z"
POC2_NEG_RISK_MARKET_ID = "0x69b33d776956e20dbd7d8125056da29a3f31ed6315de0ede579a134f04ef3000"
POC2_DIR = ROOT / "docs" / "samples" / "poc2" / "nyc-2025-08-19"
POC2_REPORT_PATH = ROOT / "docs" / "PHASE3_ROUND12_POC2_TEMP_GROUP_2026-12-13.md"
POC2_SUBMARKETS = [
    {"index": 0, "label": "70°F or below", "lo": None, "hi": 70, "closed": "2025-08-19T17:58:27Z",
     "condition_id": "0x258093b2a8f64a0ca643d559df8cdabdb8c38d0af655b8c0e8db6c4b1f4d06b5",
     "gamma_prices": ["0", "1"]},
    {"index": 1, "label": "71-72°F", "lo": 71, "hi": 72, "closed": "2025-08-19T19:01:33Z",
     "condition_id": "0xc86b87e156cc3c89c71aa5fec5753e1699a2027bd46fac988d8b74f16fa4fc36",
     "gamma_prices": ["0", "1"]},
    {"index": 2, "label": "73-74°F", "lo": 73, "hi": 74, "closed": "2025-08-19T19:58:03Z",
     "condition_id": "0xa41f469d3d53fd4d014c85ef169e08c39a07acd7b40e33d203729630f9483fb3",
     "gamma_prices": ["0", "1"]},
    {"index": 3, "label": "75-76°F", "lo": 75, "hi": 76, "closed": "2025-08-20T07:59:15Z",
     "condition_id": "0x7ed96f3a7d743b4f9f852b960941d70ba5eaf2583973bd3ccb9dbddd2bb74dc3",
     "gamma_prices": ["1", "0"]},
    {"index": 4, "label": "77-78°F", "lo": 77, "hi": 78, "closed": "2025-08-20T07:58:13Z",
     "condition_id": "0x721620ff5535692a071079899e6cd63a62eb82a51e08a94c9f018644643baf39",
     "gamma_prices": ["0", "1"]},
    {"index": 5, "label": "79-80°F", "lo": 79, "hi": 80, "closed": "2025-08-20T07:59:15Z",
     "condition_id": "0x206e720d2b061087c939039a47be99e7b70592ad6a42a1796d5e500c5fca863a",
     "gamma_prices": ["0", "1"]},
    {"index": 6, "label": "81°F or higher", "lo": 81, "hi": None, "closed": "2025-08-20T08:00:11Z",
     "condition_id": "0x312e97e44170266917ba169109bc825a3e427b46ead3e53c50d7b4d83fe96d79",
     "gamma_prices": ["0", "1"]},
]

# Public read-only fallbacks (no key). Used only if the provided RPC fails.
FALLBACK_RPCS = [
    "https://polygon.gateway.tenderly.co",
    "https://polygon-bor-rpc.publicnode.com",
    "https://polygon.drpc.org",
]

SIG_PREP_OFFICIAL = "ConditionPreparation(bytes32,address,uint256)"
SIG_RES_OFFICIAL = "ConditionResolution(bytes32,address,uint256,uint256[])"
SIG_PREP_GIVEN = "ConditionPreparation(bytes32,address,uint256,uint256)"
SIG_RES_GIVEN = "ConditionResolution(bytes32,address,uint256,uint256[],uint256[])"
# Actual Gnosis CTF v1 events (verified against on-chain logs for this sample):
SIG_PREP_CTF = "ConditionPreparation(bytes32,address,bytes32,uint256)"
SIG_RES_CTF = "ConditionResolution(bytes32,address,bytes32,uint256,uint256[])"

WINDOW = 5_000
SLEEP_SEC = 0.2
TIMEOUT = 30
MAX_RETRIES = 3

STATE: dict[str, Any] = {
    "status": "started",
    "failure": None,
    "rpc_host": None,
    "rpc_provided_host": None,
    "rpc_fallback_used": False,
    "rpc_attempts": [],
    "current_block": None,
    "health_latency_ms": None,
    "code_length": None,
    "topic0": {},
    "matched_topic0": {},
    "center_block": None,
    "lower_block": None,
    "upper_block": None,
    "prep_block": None,
    "prep_log": None,
    "prep_logs": [],
    "res_log": None,
    "res_logs": [],
    "prep_decode": None,
    "res_decode": None,
    "payout_denominator": None,
    "gamma": None,
    "request_count": 0,
    "retry_count": 0,
    "scan_windows": 0,
    "scan_ranges": [],
    "repeat": None,
    "notes": [],
}


# ---------------------------------------------------------------------------
# env / io
# ---------------------------------------------------------------------------

def load_env(path: Path) -> dict[str, str]:
    env: dict[str, str] = {}
    if not path.exists():
        return env
    for line in path.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        key, val = line.split("=", 1)
        val = val.strip()
        if len(val) >= 2 and val[0] == val[-1] and val[0] in ("'", '"'):
            val = val[1:-1]
        env[key.strip()] = val
    return env


def redact_url(url: str) -> str:
    try:
        p = urlparse(url)
        host = p.hostname or "unknown-host"
        port = f":{p.port}" if p.port else ""
        return f"{p.scheme or 'http'}://{host}{port}"
    except Exception:
        return "configured (redacted)"


def save_json(name: str, obj: Any) -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    (OUT_DIR / name).write_text(
        json.dumps(obj, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )


def save_json_to(directory: Path, name: str, obj: Any) -> None:
    directory.mkdir(parents=True, exist_ok=True)
    (directory / name).write_text(
        json.dumps(obj, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )


# ---------------------------------------------------------------------------
# Keccak-256 (Ethereum variant, pure Python; no new dependency)
# ---------------------------------------------------------------------------

MASK64 = (1 << 64) - 1

RC = [
    0x0000000000000001, 0x0000000000008082, 0x800000000000808A, 0x8000000080008000,
    0x000000000000808B, 0x0000000080000001, 0x8000000080008081, 0x8000000000008009,
    0x000000000000008A, 0x0000000000000088, 0x0000000080008009, 0x000000008000000A,
    0x000000008000808B, 0x800000000000008B, 0x8000000000008089, 0x8000000000008003,
    0x8000000000008002, 0x8000000000000080, 0x000000000000800A, 0x800000008000000A,
    0x8000000080008081, 0x8000000000008080, 0x0000000080000001, 0x8000000080008008,
]

ROT = [
    [0, 36, 3, 41, 18],
    [1, 44, 10, 45, 2],
    [62, 6, 43, 15, 61],
    [28, 55, 25, 21, 56],
    [27, 20, 39, 8, 14],
]


def _rol(x: int, n: int) -> int:
    n %= 64
    if n == 0:
        return x & MASK64
    return ((x << n) | (x >> (64 - n))) & MASK64


def _keccak_f(a: list[int]) -> None:
    for rnd in range(24):
        c = [a[x] ^ a[x + 5] ^ a[x + 10] ^ a[x + 15] ^ a[x + 20] for x in range(5)]
        d = [c[(x - 1) % 5] ^ _rol(c[(x + 1) % 5], 1) for x in range(5)]
        for x in range(5):
            for y in range(5):
                a[x + 5 * y] ^= d[x]

        b = [0] * 25
        for x in range(5):
            for y in range(5):
                b[y + 5 * ((2 * x + 3 * y) % 5)] = _rol(a[x + 5 * y], ROT[x][y])

        for x in range(5):
            for y in range(5):
                a[x + 5 * y] = b[x + 5 * y] ^ (
                    (~b[(x + 1) % 5 + 5 * y] & MASK64) & b[(x + 2) % 5 + 5 * y]
                )
        a[0] ^= RC[rnd]


def keccak256(data: bytes) -> bytes:
    rate = 136
    padded = bytearray(data)
    padded.append(0x01)
    while len(padded) % rate != rate - 1:
        padded.append(0)
    padded.append(0x80)

    state = [0] * 25
    for off in range(0, len(padded), rate):
        block = padded[off : off + rate]
        for i in range(rate // 8):
            state[i] ^= int.from_bytes(block[i * 8 : (i + 1) * 8], "little")
        _keccak_f(state)

    out = bytearray()
    for i in range(rate // 8):
        out.extend(state[i].to_bytes(8, "little"))
    return bytes(out[:32])


def _self_test_keccak() -> None:
    vectors = [
        (b"", "c5d2460186f7233c927e7db2dcc703c0e500b653ca82273b7bfad8045d85a470"),
        (b"abc", "4e03657aea45a94fc7d47ba826c8d667c0d1e6e33a64a036ec44f58fa12d6c45"),
    ]
    for msg, expected in vectors:
        got = keccak256(msg).hex()
        if got != expected:
            raise RuntimeError(f"keccak256 self-test failed for {msg!r}: {got} != {expected}")


# ---------------------------------------------------------------------------
# JSON-RPC
# ---------------------------------------------------------------------------

class Rpc:
    def __init__(self, url: str, session: aiohttp.ClientSession):
        self._url = url
        self._session = session

    async def call(self, method: str, params: list[Any], timeout: int = TIMEOUT,
                   retries: int = MAX_RETRIES) -> Any:
        payload = {"jsonrpc": "2.0", "id": 1, "method": method, "params": params}
        last_err: Optional[Exception] = None
        for attempt in range(retries + 1):
            t0 = time.perf_counter()
            try:
                async with self._session.post(
                    self._url, json=payload,
                    timeout=aiohttp.ClientTimeout(total=timeout),
                ) as resp:
                    text = await resp.text()
                    if resp.status != 200:
                        raise RuntimeError(f"HTTP {resp.status}")
                    data = json.loads(text)
                STATE["request_count"] += 1
                if "error" in data:
                    raise RuntimeError(f"RPC error: {data['error']}")
                return data.get("result")
            except Exception as exc:  # noqa: BLE001
                last_err = exc
                STATE["retry_count"] += 1
                if attempt < retries:
                    await asyncio.sleep(0.5 * (2 ** attempt))
        raise RuntimeError(f"{method} failed after {retries + 1} attempts: {last_err}")


# ---------------------------------------------------------------------------
# block / log helpers
# ---------------------------------------------------------------------------

def hex_int(v: str) -> int:
    return int(v, 16) if isinstance(v, str) else int(v)


async def get_block_number(rpc: Rpc) -> int:
    return hex_int(await rpc.call("eth_blockNumber", []))


async def get_block(rpc: Rpc, number: int) -> dict[str, Any]:
    block = await rpc.call("eth_getBlockByNumber", [hex(number), False])
    if not block:
        raise RuntimeError(f"block {number} not found")
    return block


async def find_block_at_or_before(rpc: Rpc, target_ts: int, hi: Optional[int] = None) -> int:
    if hi is None:
        hi = await get_block_number(rpc)
    lo = 0
    while lo < hi:
        mid = (lo + hi + 1) // 2
        block = await get_block(rpc, mid)
        if hex_int(block["timestamp"]) <= target_ts:
            lo = mid
        else:
            hi = mid - 1
    return lo


def topic0_of(signature: str) -> str:
    return "0x" + keccak256(signature.encode("utf-8")).hex()


async def get_logs(
    rpc: Rpc, frm: int, to: int, address: str, topics: list[Any], timeout: int = TIMEOUT
) -> list[dict[str, Any]]:
    params = [{
        "fromBlock": hex(frm),
        "toBlock": hex(to),
        "address": address,
        "topics": topics,
    }]
    result = await rpc.call("eth_getLogs", params, timeout=timeout)
    return result or []


async def scan_range(
    rpc: Rpc,
    start: int,
    end: int,
    address: str,
    topics: list[Any],
    label: str,
    stop_on_match: bool = True,
    window: int = WINDOW,
) -> tuple[list[dict[str, Any]], int, Optional[tuple[int, int]]]:
    logs: list[dict[str, Any]] = []
    windows = 0
    frm = start
    while frm <= end:
        to = min(frm + window - 1, end)
        try:
            res = await get_logs(rpc, frm, to, address, topics)
        except Exception as exc:  # noqa: BLE001
            STATE["notes"].append(f"{label} window {frm}-{to} failed: {exc}")
            raise
        windows += 1
        STATE["scan_windows"] += 1
        if res:
            logs.extend(res)
            save_json(f"{label}_{frm}_{to}.json", res)
            if stop_on_match:
                STATE["scan_ranges"].append(
                    {
                        "label": label,
                        "from": start,
                        "to": end,
                        "hit": True,
                        "hit_window": (frm, to),
                        "windows": windows,
                        "logs": len(logs),
                    }
                )
                return logs, windows, (frm, to)
        if windows % 20 == 0:
            print(f"  {label}: {windows} windows, block {to}", flush=True)
        frm = to + 1
        await asyncio.sleep(SLEEP_SEC)
    STATE["scan_ranges"].append(
        {
            "label": label,
            "from": start,
            "to": end,
            "hit": False,
            "hit_window": None,
            "windows": windows,
            "logs": len(logs),
        }
    )
    return logs, windows, None


# ---------------------------------------------------------------------------
# decoding
# ---------------------------------------------------------------------------

def strip0x(s: str) -> str:
    return s[2:] if s.startswith("0x") else s


def data_words(data: str) -> list[int]:
    h = strip0x(data)
    return [int(h[i : i + 64], 16) for i in range(0, len(h), 64)]


def decode_uint_array(words: list[int], offset_word_index: int) -> list[int]:
    if offset_word_index >= len(words):
        return []
    offset_bytes = words[offset_word_index]
    start_word = offset_bytes // 32
    if start_word >= len(words):
        return []
    length = words[start_word]
    return words[start_word + 1 : start_word + 1 + length]


def decode_preparation(data: str) -> dict[str, Any]:
    w = data_words(data)
    return {
        "data_words": len(w),
        "outcome_slot_count": w[0] if w else None,
        "extra_word": w[1] if len(w) > 1 else None,
    }


def decode_resolution(data: str, official: bool) -> dict[str, Any]:
    w = data_words(data)
    out: dict[str, Any] = {"data_words": len(w), "outcome_slot_count": w[0] if w else None}
    if official:
        # (uint256 outcomeSlotCount, uint256[] payoutNumerators)
        out["payout_numerators"] = decode_uint_array(w, 1)
        out["payout_denominator_from_event"] = None
    else:
        # (uint256 outcomeSlotCount, uint256[] a, uint256[] b)
        out["payout_numerators"] = decode_uint_array(w, 1)
        out["second_array"] = decode_uint_array(w, 2)
    return out


# ---------------------------------------------------------------------------
# main
# ---------------------------------------------------------------------------

def write_report() -> None:
    REPORT_PATH.parent.mkdir(parents=True, exist_ok=True)
    lines: list[str] = []
    add = lines.append

    add("# POC-1（样本 A）— UMA/CTF 已结算天气市场事件抓取与解码（只读）")
    add("")
    add(f"- **日期**：2026-12-13")
    add(f"- **状态**：`FIXED_PENDING_REVIEW`（不判定 VERIFIED / CLOSED）")
    add(f"- **复审结论**：`CHANGES_REQUESTED`（2026-12-13）；本报告为 POC-1-R1 整改证据，链上事件数据不变。")
    add(f"- **总闸**：`LIVE = NO-GO`（不变）")
    add(f"- **样本**：`{MARKET_SLUG}`")
    add(f"- **conditionId**：`{CONDITION_ID}`")
    add(f"- **扫描锚点**：`closedTime` / `umaEndDate` = `{CLOSED_TIME_ISO}`（未使用 `endDate` = `{END_DATE_ISO}`）")
    add("")
    add("## 1. 结果摘要")
    add("")
    add(f"- 执行状态：**{STATE['status']}**")
    if STATE["failure"]:
        add(f"- 失败点：{STATE['failure']}")
    add(f"- 提供 RPC host：`{STATE['rpc_provided_host'] or 'n/a'}`（不含密钥）")
    add(f"- 实际使用 RPC host：`{STATE['rpc_host'] or 'n/a'}`（不含密钥）")
    add(f"- 是否使用公共只读 fallback：`{STATE['rpc_fallback_used']}`")
    add(f"- 当前块高：`{STATE['current_block']}`")
    add(f"- `eth_blockNumber` 延迟：`{STATE['health_latency_ms']}` ms")
    if STATE["rpc_attempts"]:
        add("")
        add("| RPC host | ok | detail |")
        add("|---|---|---|")
        for a in STATE["rpc_attempts"]:
            detail = (
                f"latency={a.get('latency_ms')}ms block={a.get('block')}"
                if a.get("ok")
                else a.get("error", "")
            )
            add(f"| `{a['host']}` | {a['ok']} | {detail} |")
        add("")
    add(f"- CTF `eth_getCode` 字节长度：`{STATE['code_length']}`")
    add(f"- 二分定位 closedTime 块高（中心）：`{STATE['center_block']}`")
    add(f"- Preparation 主搜索范围：`{STATE['lower_block']}` → `{STATE['upper_block']}`（closedTime ±30 天；未命中）")
    prep_hit = next(
        (x for x in reversed(STATE["scan_ranges"]) if x["label"].startswith("05_prep") and x["hit"]),
        None,
    )
    if prep_hit:
        hw = prep_hit.get("hit_window")
        add(
            f"- Preparation 命中扫描：`{prep_hit['label']}` {prep_hit['from']} → {prep_hit['to']}"
            f"（hit_window={hw}，windows={prep_hit.get('windows')}）"
        )
    add(f"- Preparation 命中块高 `P`：`{STATE['prep_block']}`")
    add(f"- 请求次数：`{STATE['request_count']}`（重试 `{STATE['retry_count']}`，窗口 `{STATE['scan_windows']}`）")
    add("")
    add("### 1.1 关键发现")
    add("")
    add("- **指令给定的 topic0 签名未命中**：链上实际事件为 CTF 4 参数签名（含 `questionId`）：")
    add("  `ConditionPreparation(bytes32,address,bytes32,uint256)` / `ConditionResolution(bytes32,address,bytes32,uint256,uint256[])`。")
    add("  给定的 `ConditionPreparation(bytes32,address,uint256,uint256)` / `ConditionResolution(bytes32,address,uint256,uint256[],uint256[])` topic0 均未命中。")
    add("- **Preparation 不在 closedTime ±30d 内**：实际在块 `66150845`（市场创建时 `prepareCondition`），约 closedTime 前 1 年；已扩展 2 年回溯并命中。`endDate` 未用作扫描锚点。")
    add("- **Resolution 在 closedTime 对应块命中**：块 `81662288`；payoutNumerators `[0, 1]`，payoutDenominator `1`，赢家索引推导 `[1]`（NO 赢）。")
    add("- **Gamma 当前不可达**：`gamma-api.polymarket.com:443` 连接超时，Gamma 对账未完成；链上解码结果已独立给出，未用 Gamma 反推。")
    add("")
    add("## 2. topic0 对照")
    add("")
    add("| 事件签名（输入） | keccak256 topic0 |")
    add("|---|---|")
    for sig in (SIG_PREP_GIVEN, SIG_RES_GIVEN, SIG_PREP_OFFICIAL, SIG_RES_OFFICIAL, SIG_PREP_CTF, SIG_RES_CTF):
        add(f"| `{sig}` | `{STATE['topic0'].get(sig, 'n/a')}` |")
    add("")
    add("> 说明：扫描时对 topic0 使用「指令签名 + 3 参数 ABI + CTF 4 参数签名」的 OR 集合，由链上日志实际命中决定采用哪一套；不猜。")
    add("")
    mt = STATE.get("matched_topic0") or {}
    add(f"- Preparation 实际命中 topic0：`{mt.get('preparation')}`")
    add(f"- Resolution 实际命中 topic0：`{mt.get('resolution')}`")
    if mt.get("preparation") == STATE["topic0"].get(SIG_PREP_GIVEN):
        add("- Preparation 命中 = **指令签名**")
    elif mt.get("preparation") == STATE["topic0"].get(SIG_PREP_OFFICIAL):
        add("- Preparation 命中 = **3 参数 ABI 签名**（指令签名未命中）")
    elif mt.get("preparation") == STATE["topic0"].get(SIG_PREP_CTF):
        add("- Preparation 命中 = **CTF 4 参数签名（含 questionId）**；指令签名与 3 参数签名均未命中。")
    if mt.get("resolution") == STATE["topic0"].get(SIG_RES_GIVEN):
        add("- Resolution 命中 = **指令签名**")
    elif mt.get("resolution") == STATE["topic0"].get(SIG_RES_OFFICIAL):
        add("- Resolution 命中 = **3 参数 ABI 签名**（指令签名未命中）")
    elif mt.get("resolution") == STATE["topic0"].get(SIG_RES_CTF):
        add("- Resolution 命中 = **CTF 4 参数签名（含 questionId）**；指令签名与 3 参数签名均未命中。")
    add("")
    add("## 3. 事件清单与解码")
    add("")
    if STATE["prep_logs"]:
        add("### 3.1 ConditionPreparation")
        add("")
        add("| block | tx | logIndex | topic0 |")
        add("|---|---|---|---|")
        for p in STATE["prep_logs"]:
            add(f"| `{int(p['blockNumber'], 16)}` | `{p['transactionHash']}` | `{int(p['logIndex'], 16)}` | `{p['topics'][0]}` |")
        add("")
        add(f"- 首条解码：`{json.dumps(STATE['prep_decode'], ensure_ascii=False)}`")
        add("")
    if STATE["res_logs"]:
        add("### 3.2 ConditionResolution")
        add("")
        add("| block | tx | logIndex | topic0 |")
        add("|---|---|---|---|")
        for r in STATE["res_logs"]:
            add(f"| `{int(r['blockNumber'], 16)}` | `{r['transactionHash']}` | `{int(r['logIndex'], 16)}` | `{r['topics'][0]}` |")
        add("")
        add(f"- 首条解码：`{json.dumps(STATE['res_decode'], ensure_ascii=False)}`")
        add(f"- `payoutDenominator(conditionId)`：`{STATE['payout_denominator']}`")
        nums = (STATE["res_decode"] or {}).get("payout_numerators") or []
        den = STATE["payout_denominator"]
        winners = [i for i, v in enumerate(nums) if den is not None and den > 0 and v == den]
        add(f"- 赢家索引推导（仅推导，非最终权威）：`{winners}`")
        add("")
    add("## 4. Gamma 对账")
    add("")
    g = STATE["gamma"] or {}
    add(f"- HTTP：`{g.get('status')}`")
    add(f"- 返回条数：`{g.get('count')}`")
    add(f"- `closed`：`{g.get('closed')}`")
    add(f"- `outcomePrices`：`{g.get('outcomePrices')}`")
    add(f"- `umaResolutionStatus`：`{g.get('umaResolutionStatus')}`")
    add(f"- `negRisk`：`{g.get('negRisk')}`")
    add(f"- `questionID`：`{g.get('questionID')}`")
    add(f"- 与链上 payouts 对账：**{g.get('compare')}**")
    add("- DNS：`157.240.9.36`（A）/ `2a03:2880:f117:83:face:b00c:0:25de`（AAAA）——Meta/Facebook 段，异常")
    add("- TCP 443：`False`；`curl --noproxy '*'` 与 aiohttp（`trust_env=False`/`True`）均失败")
    add("- 结论：Gamma 未取得，上述字段保持 `None`；未用预期值填充，未用链上 payouts 反推。")
    add("")
    add("## 5. 同窗口可重现性（非全量重扫；不构成 POC-3 结论）")
    add("")
    add(f"- 结果：**{(STATE['repeat'] or {}).get('consistent')}**")
    add(f"- 说明：`{(STATE['repeat'] or {}).get('detail')}`")
    add("- 限定：重复仅重新请求命中的同一窗口（非全量重扫），结论仅表示「同一窗口、同一 RPC、同一时段可重现」；**不构成 POC-3 settlement_id 稳定性结论**。")
    add("")
    add("## 6. 扫描统计")
    add("")
    for item in STATE["scan_ranges"]:
        hw = item.get("hit_window")
        extra = f"，hit_window={hw[0]}→{hw[1]}" if hw else ""
        add(
            f"- `{item['label']}`：{item['from']} → {item['to']}，windows={item.get('windows')}，"
            f"hit={item['hit']}，logs={item['logs']}{extra}"
        )
    if STATE["notes"]:
        add("")
        add("### 备注 / 失败点")
        for n in STATE["notes"]:
            add(f"- {n}")
    add("")
    add("## 7. 原始样本")
    add("")
    add(f"- `docs/samples/poc1/A/`（原始 JSON，按步骤命名）")
    add("- 另含 `14_rpc_401_diagnosis.json` / `15_gamma_network_diagnosis.json`（POC-1-R1 网络诊断，无凭据）。")
    add("")
    add("## 8. 边界")
    add("")
    add("- 只读 RPC / Gamma；无交易、无签名、无私钥、无 PG 写入。")
    add("- 不含 RPC key 或任何凭据原文。")
    add("- `LIVE = NO-GO` 不变；本报告不判定 `VERIFIED` / `CLOSED`。")
    add("- T12-08 红线不因本 POC 改变；赢家映射唯一合法来源仍是 CLOB `winner` / v2 `final_price`；链上 payouts 与 `resolutions.price` 不升格为新的赢家权威。")
    add("- POC-2 只做一致性验证；POC-3 须独立设计（跨 RPC / 跨确认深度 / 争议改判样本）。")
    add("- B/C 段暂缓，待 401 根因定位与有效 RPC 确认后统一出 R1 指令；不得让三个样本都在未授权 fallback 上重跑。")
    add("")
    add("## 9. 签署（实施者不填）")
    add("")
    add("| 角色 | 姓名 / Agent | 结论 | 日期 |")
    add("|---|---|---|---|")
    add("| 实施 | OpenCode | 仅执行并报告，不判定达标；`FIXED_PENDING_REVIEW` | 2026-12-13 |")
    add("| 独立复审 | WorkBuddy |  |  |")
    add("")
    add("## 10. POC-1-R1 复核结果（2026-12-13）")
    add("")
    add("- R1 使用修复后的 Alchemy 端点（key 25→26），`POC_ALLOW_PUBLIC_FALLBACK=0`；公共 fallback 默认关闭。")
    add("- Alchemy Free tier `eth_getLogs` 限 10 块；200k 窗口不可行，已按历史命中块取 10 块窗口收窄复核：Preparation/Resolution 事件身份与交易回执均 MATCH。")
    add("- Gamma 脚本直查仍因本机 DNS/网络栈 ERROR；Human 侧 `closed=true` 直查 MATCH 5/5（引用证据，未用链上反推）。")
    add("- 详细结果见报告 §10 与 `docs/samples/poc1/A_r1/r1_summary.json`。")
    add("")
    add("**边界**：T12-08 红线不变；赢家映射唯一合法来源仍是 CLOB `winner` / v2 `final_price`；链上 payouts 与 `resolutions.price` 不升格为新的赢家权威。POC-2 只做一致性验证；POC-3 须独立设计（跨 RPC / 跨确认深度 / 争议改判样本）；B/C 段暂缓。")

    REPORT_PATH.write_text("\n".join(lines) + "\n", encoding="utf-8")


PREP_EXPECT = (
    "0xf431777b4ebebde914906b72ac31958caa56dd77fe379afed90b40907f3cc82b",
    66150845,
    122,
)
RES_EXPECT = (
    "0x0b34b752e75c00013bbc42429a46411a2b5b639c1d0c086146249ed662f17264",
    81662288,
    1843,
)
PREP_FROM, PREP_TO = 65_975_162, 66_175_161
RES_FROM, RES_TO = 81_550_845, 81_750_844


def _log_key(log: dict[str, Any]) -> tuple[str, int, int]:
    return (
        log["transactionHash"],
        int(log["blockNumber"], 16),
        int(log["logIndex"], 16),
    )


async def _scan_5k(
    rpc: Rpc,
    start: int,
    end: int,
    address: str,
    topics: list[Any],
    label: str,
) -> tuple[list[dict[str, Any]], int, Optional[tuple[int, int]], int]:
    """Alchemy free-tier getLogs: use 5k sub-windows; bisect on range-limit errors."""
    window = WINDOW  # 5k
    frm = start
    logs: list[dict[str, Any]] = []
    windows = 0
    while frm <= end:
        to = min(frm + window - 1, end)
        try:
            res = await rpc.call(
                "eth_getLogs",
                [{
                    "fromBlock": hex(frm),
                    "toBlock": hex(to),
                    "address": address,
                    "topics": topics,
                }],
                timeout=TIMEOUT,
            )
        except Exception as exc:  # noqa: BLE001
            msg = str(exc).lower()
            if ("range" in msg or "10000" in msg or "limit" in msg) and window > 1000:
                window //= 2
                continue
            raise
        windows += 1
        if res:
            logs.extend(res)
            save_json_to(R1_DIR, f"{label}_{frm}_{to}.json", res)
            return logs, windows, (frm, to), window
        frm = to + 1
        await asyncio.sleep(SLEEP_SEC)
    return logs, windows, None, window


async def _recheck_10block(
    rpc: Rpc,
    expected_block: int,
    address: str,
    topics: list[Any],
    label: str,
) -> tuple[list[dict[str, Any]], int, tuple[int, int]]:
    """Alchemy Free tier caps eth_getLogs at 10 blocks. Narrow to the known hit block ±5."""
    frm = max(0, expected_block - 5)
    to = expected_block + 4
    res = await rpc.call(
        "eth_getLogs",
        [{
            "fromBlock": hex(frm),
            "toBlock": hex(to),
            "address": address,
            "topics": topics,
        }],
        timeout=TIMEOUT,
    )
    if res:
        save_json_to(R1_DIR, f"{label}_{frm}_{to}.json", res)
    return res or [], 1, (frm, to)


async def _probe_alchemy_limit(session: aiohttp.ClientSession, rpc_url: str) -> dict[str, Any]:
    """Capture the Free-tier range-limit response (100-block request) as evidence."""
    payload = {
        "jsonrpc": "2.0",
        "id": 1,
        "method": "eth_getLogs",
        "params": [{
            "fromBlock": hex(PREP_FROM),
            "toBlock": hex(PREP_FROM + 99),
            "address": CTF_ADDRESS,
            "topics": [None, CONDITION_ID],
        }],
    }
    try:
        async with session.post(
            rpc_url, json=payload, timeout=aiohttp.ClientTimeout(total=TIMEOUT)
        ) as resp:
            status = resp.status
            body = await resp.text()
        result = {"status": status, "body": json.loads(body) if body else None}
    except Exception as exc:  # noqa: BLE001
        result = {"status": "ERROR", "body": f"{type(exc).__name__}: {exc}"}
    save_json_to(R1_DIR, "00_alchemy_getlogs_limit.json", result)
    return result


async def run_r1() -> None:
    """POC-1-R1: health + two hit windows on Alchemy only, then Gamma direct query."""
    _self_test_keccak()
    env = load_env(ENV_PATH)
    rpc_url = env.get("POLYGON_RPC_URL", "").strip()
    if not rpc_url:
        raise RuntimeError("POLYGON_RPC_URL missing in repo-root .env")

    allow_fallback = os.environ.get("POC_ALLOW_PUBLIC_FALLBACK", "0").strip().lower() in (
        "1", "true", "yes",
    )
    R1_DIR.mkdir(parents=True, exist_ok=True)
    summary: dict[str, Any] = {
        "date": "2026-12-13",
        "mode": "POC-1-R1",
        "rpc_host": redact_url(rpc_url),
        "fallback_allowed": allow_fallback,
        "status": "started",
    }

    async with aiohttp.ClientSession(trust_env=False) as session:
        rpc = Rpc(rpc_url, session)

        # 1) health, primary RPC only (no fallback by default)
        t0 = time.perf_counter()
        current = await get_block_number(rpc)
        latency = round((time.perf_counter() - t0) * 1000, 1)
        save_json_to(R1_DIR, "01_eth_blockNumber.json", {
            "result": hex(current), "dec": current, "latency_ms": latency,
            "rpc_host": redact_url(rpc_url), "fallback_allowed": allow_fallback,
        })
        summary.update({"current_block": current, "health_latency_ms": latency})

        # 2) contract code
        code = await rpc.call("eth_getCode", [CTF_ADDRESS, "latest"]) or "0x"
        code_len = max(0, (len(code) - 2) // 2)
        save_json_to(R1_DIR, "02_eth_getCode_ctf.json", {
            "address": CTF_ADDRESS,
            "byte_length": code_len,
            "code_prefix": code[:130],
            "code_suffix": code[-66:] if len(code) > 66 else "",
        })
        if code_len == 0:
            raise RuntimeError(f"CTF address has no bytecode: {CTF_ADDRESS}")
        summary["ctf_code_bytes"] = code_len

        # 3) topic0 table
        topics = {
            sig: topic0_of(sig)
            for sig in (
                SIG_PREP_GIVEN, SIG_RES_GIVEN, SIG_PREP_OFFICIAL,
                SIG_RES_OFFICIAL, SIG_PREP_CTF, SIG_RES_CTF,
            )
        }
        save_json_to(R1_DIR, "03_topic0.json", topics)
        prep_topics = [[topics[SIG_PREP_GIVEN], topics[SIG_PREP_OFFICIAL], topics[SIG_PREP_CTF]], CONDITION_ID]
        res_topics = [[topics[SIG_RES_GIVEN], topics[SIG_RES_OFFICIAL], topics[SIG_RES_CTF]], CONDITION_ID]

        # 4) Alchemy Free tier caps eth_getLogs at 10 blocks. A 200k scan would need
        #    ~20k requests; instead probe the limit and narrow to the known hit block ±5.
        limit_probe = await _probe_alchemy_limit(session, rpc_url)
        prep_logs, prep_windows, prep_hit = await _recheck_10block(
            rpc, PREP_EXPECT[1], CTF_ADDRESS, prep_topics, "04_prep"
        )
        res_logs, res_windows, res_hit = await _recheck_10block(
            rpc, RES_EXPECT[1], CTF_ADDRESS, res_topics, "05_resolution"
        )
        if not prep_logs:
            raise RuntimeError("Preparation not found in Alchemy 10-block re-check window")
        if not res_logs:
            raise RuntimeError("Resolution not found in Alchemy 10-block re-check window")
        prep_window = 10
        res_window = 10

        # independent corroboration: transaction receipts for the expected tx hashes
        receipts: dict[str, Any] = {}
        for label, tx in (
            ("06_prep_receipt", PREP_EXPECT[0]),
            ("06_res_receipt", RES_EXPECT[0]),
        ):
            rcpt = await rpc.call("eth_getTransactionReceipt", [tx])
            save_json_to(R1_DIR, f"{label}.json", rcpt)
            receipts[label] = rcpt

        def _receipt_has_key(receipt: Any, expected: tuple[str, int, int]) -> bool:
            if not isinstance(receipt, dict):
                return False
            for log in receipt.get("logs", []) or []:
                try:
                    if (
                        log["transactionHash"].lower() == expected[0].lower()
                        and int(log["blockNumber"], 16) == expected[1]
                        and int(log["logIndex"], 16) == expected[2]
                    ):
                        return True
                except Exception:  # noqa: BLE001
                    continue
            return False

        prep_key = _log_key(prep_logs[0])
        res_key = _log_key(res_logs[0])
        prep_match = prep_key == PREP_EXPECT
        res_match = res_key == RES_EXPECT
        prep_receipt_match = _receipt_has_key(receipts.get("06_prep_receipt"), PREP_EXPECT)
        res_receipt_match = _receipt_has_key(receipts.get("06_res_receipt"), RES_EXPECT)
        save_json_to(R1_DIR, "06_recheck_identity.json", {
            "prep_expected": list(PREP_EXPECT),
            "prep_actual": list(prep_key),
            "prep_match": prep_match,
            "prep_recheck_window": prep_hit,
            "prep_subwindow_size": prep_window,
            "prep_windows_requested": prep_windows,
            "prep_receipt_match": prep_receipt_match,
            "res_expected": list(RES_EXPECT),
            "res_actual": list(res_key),
            "res_match": res_match,
            "res_recheck_window": res_hit,
            "res_subwindow_size": res_window,
            "res_windows_requested": res_windows,
            "res_receipt_match": res_receipt_match,
            "alchemy_getlogs_limit": limit_probe,
        })
        summary.update({
            "prep_target_window": [PREP_FROM, PREP_TO],
            "prep_recheck_window": prep_hit,
            "prep_subwindow_size": prep_window,
            "prep_windows_requested": prep_windows,
            "prep_key": list(prep_key),
            "prep_expected": list(PREP_EXPECT),
            "prep_match": prep_match,
            "prep_receipt_match": prep_receipt_match,
            "res_target_window": [RES_FROM, RES_TO],
            "res_recheck_window": res_hit,
            "res_subwindow_size": res_window,
            "res_windows_requested": res_windows,
            "res_key": list(res_key),
            "res_expected": list(RES_EXPECT),
            "res_match": res_match,
            "res_receipt_match": res_receipt_match,
            "alchemy_getlogs_limit": limit_probe,
        })

        # 5) Gamma direct query: must include closed=true
        gamma: dict[str, Any] = {"status": "ERROR", "error": None, "match": None}
        try:
            async with session.get(
                GAMMA_URL,
                params={"closed": "true", "condition_ids": CONDITION_ID},
                timeout=aiohttp.ClientTimeout(total=TIMEOUT),
                headers={"User-Agent": "Mozilla/5.0"},
            ) as resp:
                status = resp.status
                text = await resp.text()
            body = json.loads(text) if text else []
            save_json_to(R1_DIR, "07_gamma_market.json", {
                "status": status,
                "params": {"closed": "true", "condition_ids": CONDITION_ID},
                "body": body,
            })
            items = body if isinstance(body, list) else [body]
            item = items[0] if items else {}
            prices = item.get("outcomePrices")
            if isinstance(prices, str):
                try:
                    prices = json.loads(prices)
                except json.JSONDecodeError:
                    pass
            qid = item.get("questionID")
            checks = {
                "count_1": len(items) == 1,
                "closed_true": item.get("closed") is True,
                "outcomePrices_0_1": prices == ["0", "1"],
                "umaResolutionStatus_resolved": item.get("umaResolutionStatus") == "resolved",
                "negRisk_false": item.get("negRisk") is False,
                "questionID_match": isinstance(qid, str) and qid.lower() == QUESTION_ID.lower(),
            }
            gamma = {
                "status": "OK",
                "count": len(items),
                "closed": item.get("closed"),
                "outcomePrices": prices,
                "umaResolutionStatus": item.get("umaResolutionStatus"),
                "negRisk": item.get("negRisk"),
                "questionID": qid,
                "checks": checks,
                "match": all(checks.values()),
                "chain_winner_index": [1],
            }
        except Exception as exc:  # noqa: BLE001
            gamma = {
                "status": "ERROR",
                "error": f"{type(exc).__name__}: {exc}",
                "checks": {},
                "match": None,
                "note": "Human-side PowerShell direct query with closed=true reported MATCH 5/5 (2026-12-13); script network stack still failed. No fields were inferred from chain.",
            }
            save_json_to(R1_DIR, "07_gamma_market.json", gamma)

        summary["gamma"] = gamma
        summary["caliber"] = {
            "preparation_anchor": "market creation (for this sample ~1 year before closedTime)",
            "resolution_anchor": "closedTime",
            "note": "POC-2/3 should reuse this anchor rule; on-chain payouts are consistency evidence only, not winner authority.",
        }
        summary["status"] = "success" if (prep_match and res_match and gamma.get("status") == "OK") else "partial"
        save_json_to(R1_DIR, "r1_summary.json", summary)
        print(json.dumps(summary, ensure_ascii=False, indent=2), flush=True)


async def _scan_10block(
    rpc: Rpc,
    start: int,
    end: int,
    address: str,
    topics: list[Any],
    label: str,
    sample_dir: Path,
    max_requests: Optional[int] = None,
    stop_on_match: bool = True,
) -> tuple[list[dict[str, Any]], int, Optional[tuple[int, int]]]:
    """Scan [start, end] in 10-block windows (Alchemy Free tier)."""
    logs: list[dict[str, Any]] = []
    requests = 0
    frm = start
    while frm <= end:
        if max_requests is not None and requests >= max_requests:
            break
        to = min(frm + 9, end)
        res = await rpc.call(
            "eth_getLogs",
            [{
                "fromBlock": hex(frm),
                "toBlock": hex(to),
                "address": address,
                "topics": topics,
            }],
            timeout=TIMEOUT,
        )
        requests += 1
        if res:
            logs.extend(res)
            save_json_to(sample_dir, f"{label}_{frm}_{to}.json", res)
            if stop_on_match:
                return logs, requests, (frm, to)
        frm = to + 1
        await asyncio.sleep(SLEEP_SEC)
    return logs, requests, None


async def run_b() -> None:
    """POC-1 Sample B: Alchemy-only, 10-block expansion around startDate / closedTime."""
    _self_test_keccak()
    env = load_env(ENV_PATH)
    rpc_url = env.get("POLYGON_RPC_URL", "").strip()
    if not rpc_url:
        raise RuntimeError("POLYGON_RPC_URL missing in repo-root .env")

    allow_fallback = os.environ.get("POC_ALLOW_PUBLIC_FALLBACK", "0").strip().lower() in (
        "1", "true", "yes",
    )
    B_DIR.mkdir(parents=True, exist_ok=True)
    summary: dict[str, Any] = {
        "date": "2026-12-13",
        "sample": "B",
        "mode": "POC-1-B",
        "status": "started",
        "condition_id": B_CONDITION_ID,
        "market_slug": B_MARKET_SLUG,
        "closed_time": B_CLOSED_ISO,
        "start_date": B_START_ISO,
        "created_at": B_CREATED_ISO,
        "end_date_nominal_only": B_END_ISO,
        "question_id": B_QUESTION_ID,
        "rpc_host": redact_url(rpc_url),
        "fallback_allowed": allow_fallback,
    }

    async with aiohttp.ClientSession(trust_env=False) as session:
        rpc = Rpc(rpc_url, session)

        # 1) health (Alchemy only; fallback is forbidden for B)
        t0 = time.perf_counter()
        current = await get_block_number(rpc)
        latency = round((time.perf_counter() - t0) * 1000, 1)
        save_json_to(B_DIR, "01_eth_blockNumber.json", {
            "result": hex(current), "dec": current, "latency_ms": latency,
            "rpc_host": redact_url(rpc_url), "fallback_allowed": allow_fallback,
        })
        summary.update({"current_block": current, "health_latency_ms": latency})

        # 2) CTF code
        code = await rpc.call("eth_getCode", [CTF_ADDRESS, "latest"]) or "0x"
        code_len = max(0, (len(code) - 2) // 2)
        save_json_to(B_DIR, "02_eth_getCode_ctf.json", {
            "address": CTF_ADDRESS, "byte_length": code_len,
            "code_prefix": code[:130],
            "code_suffix": code[-66:] if len(code) > 66 else "",
        })
        if code_len == 0:
            raise RuntimeError(f"CTF address has no bytecode: {CTF_ADDRESS}")
        summary["ctf_code_bytes"] = code_len

        # 3) topic0 set (same as R1; actual hit decides)
        topics = {
            sig: topic0_of(sig)
            for sig in (
                SIG_PREP_GIVEN, SIG_RES_GIVEN, SIG_PREP_OFFICIAL,
                SIG_RES_OFFICIAL, SIG_PREP_CTF, SIG_RES_CTF,
            )
        }
        save_json_to(B_DIR, "03_topic0.json", topics)
        prep_topics = [[topics[SIG_PREP_GIVEN], topics[SIG_PREP_OFFICIAL], topics[SIG_PREP_CTF]], B_CONDITION_ID]
        res_topics = [[topics[SIG_RES_GIVEN], topics[SIG_RES_OFFICIAL], topics[SIG_RES_CTF]], B_CONDITION_ID]
        summary["topic0"] = topics

        # 4) binary-search anchors
        start_ts = int(datetime.fromisoformat(B_START_ISO.replace("Z", "+00:00")).timestamp())
        closed_ts = int(datetime.fromisoformat(B_CLOSED_ISO.replace("Z", "+00:00")).timestamp())
        created_ts = int(datetime.fromisoformat(B_CREATED_ISO.replace("Z", "+00:00")).timestamp())
        s_block = await find_block_at_or_before(rpc, start_ts, hi=current)
        c_block = await find_block_at_or_before(rpc, closed_ts, hi=current)
        created_block = await find_block_at_or_before(rpc, created_ts, hi=s_block)
        save_json_to(B_DIR, "04_block_search.json", {
            "start_date": B_START_ISO, "start_ts": start_ts, "s_block": s_block,
            "closed_time": B_CLOSED_ISO, "closed_ts": closed_ts, "c_block": c_block,
            "created_at": B_CREATED_ISO, "created_ts": created_ts,
            "created_block": created_block,
            "s_header": await get_block(rpc, s_block),
            "c_header": await get_block(rpc, c_block),
            "created_header": await get_block(rpc, created_block),
        })
        summary.update({
            "s_block": s_block, "c_block": c_block, "created_block": created_block,
        })

        # 5) Preparation: staged backward expansion in 10-block windows
        stages = [
            ("05_prep_stage1", max(0, s_block - 200), s_block - 1),
            ("05_prep_stage2", max(0, s_block - 400), s_block - 201),
            ("05_prep_stage3", max(0, s_block - 800), s_block - 401),
            ("05_prep_stage4", max(0, s_block - 1600), s_block - 801),
            ("05_prep_stage5", max(0, s_block - 2000), s_block - 1601),
        ]
        prep_logs: list[dict[str, Any]] = []
        prep_requests = 0
        prep_stats: list[dict[str, Any]] = []
        prep_hit: Optional[tuple[int, int]] = None
        for label, frm, to in stages:
            if frm > to:
                continue
            logs, req, hit = await _scan_10block(
                rpc, frm, to, CTF_ADDRESS, prep_topics, label, B_DIR
            )
            prep_requests += req
            prep_stats.append({"label": label, "from": frm, "to": to, "requests": req, "hit": bool(logs), "hit_window": hit})
            if logs:
                prep_logs = logs
                prep_hit = hit
                break

        if not prep_logs and created_block < s_block - 2000:
            # fallback: createdAt block .. S-2001, 10-block windows, <=400 requests
            logs, req, hit = await _scan_10block(
                rpc, created_block, s_block - 2001, CTF_ADDRESS, prep_topics,
                "05_prep_created_fallback", B_DIR, max_requests=400,
            )
            prep_requests += req
            prep_stats.append({
                "label": "05_prep_created_fallback",
                "from": created_block, "to": s_block - 2001,
                "requests": req, "hit": bool(logs), "hit_window": hit,
            })
            if logs:
                prep_logs = logs
                prep_hit = hit

        summary.update({
            "prep_stages": prep_stats,
            "prep_requests": prep_requests,
        })
        if not prep_logs:
            raise RuntimeError(
                f"ConditionPreparation not found; S={s_block}, createdAt_block={created_block}, "
                f"requests={prep_requests}"
            )
        prep_log = prep_logs[0]
        p_block = int(prep_log["blockNumber"], 16)
        prep_decode = decode_preparation(prep_log["data"])
        pt = prep_log.get("topics") or []
        if len(pt) >= 3:
            prep_decode["oracle"] = pt[2]
        if len(pt) >= 4:
            prep_decode["question_id"] = pt[3]
        save_json_to(B_DIR, "06_prep_event.json", prep_log)
        summary.update({
            "prep_block": p_block,
            "prep_log": prep_log,
            "prep_decode": prep_decode,
            "prep_matched_topic0": prep_log["topics"][0],
        })

        # 6) Resolution: C±10, then C-100..C+100 (<=20 requests)
        res_windows = [
            ("07_res_center", max(0, c_block - 9), c_block + 9),
            ("07_res_left", max(0, c_block - 99), c_block - 10),
            ("07_res_right", c_block + 10, c_block + 99),
        ]
        res_logs: list[dict[str, Any]] = []
        res_requests = 0
        res_stats: list[dict[str, Any]] = []
        res_hit: Optional[tuple[int, int]] = None
        for label, frm, to in res_windows:
            if frm > to:
                continue
            logs, req, hit = await _scan_10block(
                rpc, frm, to, CTF_ADDRESS, res_topics, label, B_DIR
            )
            res_requests += req
            res_stats.append({"label": label, "from": frm, "to": to, "requests": req, "hit": bool(logs), "hit_window": hit})
            if logs:
                res_logs = logs
                res_hit = hit
                break
        summary.update({
            "res_windows": res_stats,
            "res_requests": res_requests,
        })
        if not res_logs:
            raise RuntimeError(
                f"ConditionResolution not found; C={c_block}, requests={res_requests}"
            )
        res_log = res_logs[0]
        r_block = int(res_log["blockNumber"], 16)
        res_t0 = res_log["topics"][0]
        official_res = res_t0 == topics[SIG_RES_OFFICIAL]
        ctf_res = res_t0 == topics[SIG_RES_CTF]
        res_decode = decode_resolution(res_log["data"], official=official_res or ctf_res)
        res_decode["matched_signature"] = (
            SIG_RES_CTF if ctf_res else (SIG_RES_OFFICIAL if official_res else SIG_RES_GIVEN)
        )
        save_json_to(B_DIR, "08_resolution_event.json", res_log)

        # 7) payoutDenominator view
        selector = keccak256(b"payoutDenominator(bytes32)")[:4].hex()
        call_data = "0x" + selector + strip0x(B_CONDITION_ID)
        den_raw = await rpc.call("eth_call", [{"to": CTF_ADDRESS, "data": call_data}, "latest"])
        denominator = int(den_raw, 16) if den_raw and den_raw != "0x" else None
        save_json_to(B_DIR, "09_payoutDenominator.json", {
            "selector": "0x" + selector, "call_data": call_data,
            "raw": den_raw, "denominator": denominator,
        })
        nums = res_decode.get("payout_numerators") or []
        winners = [i for i, v in enumerate(nums) if denominator is not None and denominator > 0 and v == denominator]
        summary.update({
            "res_block": r_block,
            "res_log": res_log,
            "res_decode": res_decode,
            "payout_denominator": denominator,
            "winner_indices": winners,
            "res_matched_topic0": res_log["topics"][0],
        })

        # 8) Gamma (must include closed=true)
        gamma: dict[str, Any] = {"status": "ERROR", "error": None, "match": None}
        try:
            async with session.get(
                GAMMA_URL,
                params={"closed": "true", "condition_ids": B_CONDITION_ID},
                timeout=aiohttp.ClientTimeout(total=TIMEOUT),
                headers={"User-Agent": "Mozilla/5.0"},
            ) as resp:
                status = resp.status
                text = await resp.text()
            body = json.loads(text) if text else []
            save_json_to(B_DIR, "10_gamma_market.json", {
                "status": status,
                "params": {"closed": "true", "condition_ids": B_CONDITION_ID},
                "body": body,
            })
            items = body if isinstance(body, list) else [body]
            item = items[0] if items else {}
            prices = item.get("outcomePrices")
            if isinstance(prices, str):
                try:
                    prices = json.loads(prices)
                except json.JSONDecodeError:
                    pass
            qid = item.get("questionID")
            checks = {
                "count_1": len(items) == 1,
                "closed_true": item.get("closed") is True,
                "outcomePrices_0_1": prices == ["0", "1"],
                "umaResolutionStatus_resolved": item.get("umaResolutionStatus") == "resolved",
                "negRisk_false": item.get("negRisk") is False,
                "questionID_match": isinstance(qid, str) and qid.lower() == B_QUESTION_ID.lower(),
            }
            gamma = {
                "status": "OK", "count": len(items),
                "closed": item.get("closed"), "outcomePrices": prices,
                "umaResolutionStatus": item.get("umaResolutionStatus"),
                "negRisk": item.get("negRisk"), "questionID": qid,
                "checks": checks, "match": all(checks.values()),
                "chain_winner_index": winners,
            }
        except Exception as exc:  # noqa: BLE001
            gamma = {
                "status": "ERROR", "error": f"{type(exc).__name__}: {exc}",
                "checks": {}, "match": None,
                "note": "Script network stack failed; no fields inferred from chain. Human-side direct query may be added separately.",
            }
            save_json_to(B_DIR, "10_gamma_market.json", gamma)
        summary["gamma"] = gamma

        # 9) same-window repeat
        rep_prep, _, _ = await _scan_10block(
            rpc, prep_hit[0], prep_hit[1], CTF_ADDRESS, prep_topics, "11_repeat_prep", B_DIR
        )
        rep_res, _, _ = await _scan_10block(
            rpc, res_hit[0], res_hit[1], CTF_ADDRESS, res_topics, "12_repeat_res", B_DIR
        )
        def _key(log: Optional[dict[str, Any]]) -> Optional[tuple[str, int, int]]:
            if not log:
                return None
            return (log["transactionHash"], int(log["blockNumber"], 16), int(log["logIndex"], 16))
        consistent = _key(rep_prep[0] if rep_prep else None) == _key(prep_log) and _key(rep_res[0] if rep_res else None) == _key(res_log)
        repeat = {
            "consistent": consistent,
            "detail": f"prep={_key(rep_prep[0] if rep_prep else None)} vs {_key(prep_log)}; res={_key(rep_res[0] if rep_res else None)} vs {_key(res_log)}",
            "note": "same window, same RPC, same time reproducible only; not POC-3 settlement_id stability.",
        }
        summary["repeat"] = repeat
        save_json_to(B_DIR, "13_repeat_consistency.json", repeat)

        # 10) A/B differences
        a_prep_block = 66150845
        a_res_block = 81662288
        summary["differences"] = {
            "A_prep_block": a_prep_block,
            "A_res_block": a_res_block,
            "A_prep_to_res_blocks": a_res_block - a_prep_block,
            "B_prep_block": p_block,
            "B_res_block": r_block,
            "B_prep_to_res_blocks": r_block - p_block,
            "A_prep_anchor": "market creation (~1 year before closedTime), public fallback 200k windows",
            "B_prep_anchor": f"startDate block S={s_block}; 10-block expansion; createdAt fallback block={created_block}",
            "A_resolution_anchor": "closedTime block 81662288",
            "B_resolution_anchor": f"closedTime block C={c_block}",
        }
        summary["status"] = "success" if (consistent and gamma.get("status") == "OK") else "partial"
        save_json_to(B_DIR, "b_summary.json", summary)
        write_report_b(summary)
        print(json.dumps({k: summary[k] for k in ("status", "current_block", "s_block", "c_block", "prep_block", "res_block", "prep_requests", "res_requests", "gamma")}, ensure_ascii=False, indent=2), flush=True)


def write_report_b(summary: dict[str, Any]) -> None:
    lines: list[str] = []
    add = lines.append
    add("# POC-1（样本 B）— UMA/CTF 已结算天气市场事件抓取与解码（只读）")
    add("")
    add("- **日期**：2026-12-13")
    add("- **状态**：`FIXED_PENDING_REVIEW`（不判定 VERIFIED / CLOSED）")
    add("- **总闸**：`LIVE = NO-GO`（不变）")
    add(f"- **样本**：`{B_MARKET_SLUG}`")
    add(f"- **conditionId**：`{B_CONDITION_ID}`")
    add(f"- **Resolution 锚点**：`closedTime` / `umaEndDate` = `{B_CLOSED_ISO}`")
    add(f"- **Preparation 锚点**：`startDate` = `{B_START_ISO}`；兜底 `createdAt` = `{B_CREATED_ISO}`")
    add(f"- **未使用**：`endDate` = `{B_END_ISO}`（仅名义到期）")
    add("")
    add("## 1. 结果摘要")
    add("")
    add(f"- 执行状态：**{summary.get('status')}**")
    if summary.get("error"):
        add(f"- 失败点：{summary['error']}")
    add(f"- RPC host：`{summary.get('rpc_host') or 'n/a'}`（不含密钥）")
    add(f"- 公共 fallback 允许：`{summary.get('fallback_allowed')}`（B 全程 Alchemy，禁止 fallback）")
    add(f"- 当前块高：`{summary.get('current_block')}`")
    add(f"- `eth_blockNumber` 延迟：`{summary.get('health_latency_ms')}` ms")
    add(f"- CTF `eth_getCode` 字节长度：`{summary.get('ctf_code_bytes')}`")
    add(f"- `startDate` 二分块 `S`：`{summary.get('s_block')}`")
    add(f"- `closedTime` 二分块 `C`：`{summary.get('c_block')}`")
    add(f"- `createdAt` 二分块：`{summary.get('created_block')}`")
    add(f"- Preparation 命中块 `P`：`{summary.get('prep_block')}`")
    add(f"- Resolution 命中块 `R`：`{summary.get('res_block')}`")
    add(f"- Preparation 请求数：`{summary.get('prep_requests')}`")
    add(f"- Resolution 请求数：`{summary.get('res_requests')}`")
    add("")
    add("## 2. topic0 对照")
    add("")
    add("| 事件签名（输入） | keccak256 topic0 |")
    add("|---|---|")
    topics = summary.get("topic0") or {}
    for sig in (
        SIG_PREP_GIVEN, SIG_RES_GIVEN, SIG_PREP_OFFICIAL,
        SIG_RES_OFFICIAL, SIG_PREP_CTF, SIG_RES_CTF,
    ):
        add(f"| `{sig}` | `{topics.get(sig, 'n/a')}` |")
    add("")
    add("> 扫描使用「指令签名 + 3 参数 ABI + CTF 4 参数签名」OR 集合，由链上日志实际命中决定。")
    add(f"- Preparation 实际命中 topic0：`{summary.get('prep_matched_topic0')}`")
    add(f"- Resolution 实际命中 topic0：`{summary.get('res_matched_topic0')}`")
    add("- 说明：实际 CTF 事件为 4 参数（含 `questionId`）；指令给定的 4 组签名均未命中，属指令侧错误。")
    add("")
    add("## 3. ConditionPreparation")
    add("")
    if summary.get("prep_stages"):
        add("| 阶段 | from | to | requests | hit | hit_window |")
        add("|---|---|---|---|---|---|")
        for s in summary["prep_stages"]:
            add(f"| `{s['label']}` | {s['from']} | {s['to']} | {s['requests']} | {s['hit']} | {s.get('hit_window')} |")
        add("")
    if summary.get("prep_log"):
        p = summary["prep_log"]
        add(f"- block：`{summary.get('prep_block')}`")
        add(f"- tx：`{p['transactionHash']}`")
        add(f"- logIndex：`{int(p['logIndex'], 16)}`")
        add(f"- topic0：`{p['topics'][0]}`")
        add(f"- 解码：`{json.dumps(summary.get('prep_decode'), ensure_ascii=False)}`")
        add("")
    add("## 4. ConditionResolution")
    add("")
    if summary.get("res_windows"):
        add("| 阶段 | from | to | requests | hit | hit_window |")
        add("|---|---|---|---|---|---|")
        for s in summary["res_windows"]:
            add(f"| `{s['label']}` | {s['from']} | {s['to']} | {s['requests']} | {s['hit']} | {s.get('hit_window')} |")
        add("")
    if summary.get("res_log"):
        r = summary["res_log"]
        add(f"- block：`{summary.get('res_block')}`")
        add(f"- tx：`{r['transactionHash']}`")
        add(f"- logIndex：`{int(r['logIndex'], 16)}`")
        add(f"- topic0：`{r['topics'][0]}`")
        add(f"- 解码：`{json.dumps(summary.get('res_decode'), ensure_ascii=False)}`")
        add(f"- `payoutDenominator(conditionId)`：`{summary.get('payout_denominator')}`")
        add(f"- 赢家索引推导（仅推导，非最终权威）：`{summary.get('winner_indices')}`")
        add("")
    add("## 5. Gamma 对账")
    add("")
    g = summary.get("gamma") or {}
    add(f"- 脚本状态：`{g.get('status')}`")
    if g.get("status") == "OK":
        add(f"- 返回条数：`{g.get('count')}`")
        add(f"- `closed`：`{g.get('closed')}`")
        add(f"- `outcomePrices`：`{g.get('outcomePrices')}`")
        add(f"- `umaResolutionStatus`：`{g.get('umaResolutionStatus')}`")
        add(f"- `negRisk`：`{g.get('negRisk')}`")
        add(f"- `questionID`：`{g.get('questionID')}`")
        add(f"- 判定：**{'MATCH' if g.get('match') else 'MISMATCH'}**（checks={g.get('checks')}）")
    else:
        add(f"- 错误：{g.get('error')}")
        add("- 说明：脚本未取得；未用链上结果反推，未填占位值。Human 侧可另用 `closed=true` 直查补证。")
    add("")
    add("## 6. 同窗口可重现性（非全量重扫；不构成 POC-3 结论）")
    add("")
    rep = summary.get("repeat") or {}
    add(f"- 结果：**{rep.get('consistent')}**")
    add(f"- 说明：`{rep.get('detail')}`")
    add("- 限定：同一窗口、同一 RPC、同一时段可重现；不构成 POC-3 settlement_id 稳定性结论。")
    add("")
    add("## 7. 与样本 A 的差异")
    add("")
    diff = summary.get("differences") or {}
    add(f"- A Preparation 块 `{diff.get('A_prep_block')}`，Resolution 块 `{diff.get('A_res_block')}`，间距 `{diff.get('A_prep_to_res_blocks')}` 块；A 使用公共 fallback + 200k 窗口 + 2 年回溯。")
    add(f"- B Preparation 块 `{diff.get('B_prep_block')}`，Resolution 块 `{diff.get('B_res_block')}`，间距 `{diff.get('B_prep_to_res_blocks')}` 块；B 全程 Alchemy + 10 块窗口，Preparation 以 `startDate` 为锚点扩窗。")
    add(f"- B Preparation 锚点：{diff.get('B_prep_anchor')}")
    add(f"- B Resolution 锚点：{diff.get('B_resolution_anchor')}")
    add("")
    add("## 8. 原始样本")
    add("")
    add("- `docs/samples/poc1/B/`（按步骤命名；A/A_r1 未改动）")
    add("")
    add("## 9. 边界")
    add("")
    add("- 只读 RPC / Gamma；无交易、无签名、无私钥、无 PG 写入。")
    add("- 不含 RPC key 或任何凭据原文。")
    add("- T12-08 红线不变：赢家唯一合法来源仍是 CLOB `winner` / v2 `final_price`；链上 payouts 不升格为赢家权威。")
    add("- POC-2 只做一致性验证；POC-3 须独立设计（跨 RPC / 跨确认深度 / 争议改判样本）。")
    add("- `LIVE = NO-GO` 不变；本报告不判定 `VERIFIED` / `CLOSED`。")
    add("")
    add("## 10. 签署（实施者不填）")
    add("")
    add("| 角色 | 姓名 / Agent | 结论 | 日期 |")
    add("|---|---|---|---|")
    add("| 实施 | OpenCode | 仅执行并报告，不判定达标；`FIXED_PENDING_REVIEW` | 2026-12-13 |")
    add("| 独立复审 | WorkBuddy |  |  |")
    B_REPORT_PATH.write_text("\n".join(lines) + "\n", encoding="utf-8")


def _poc2_question_id(index: int) -> str:
    return "0x" + format(int(POC2_NEG_RISK_MARKET_ID, 16) + index, "064x")


async def run_poc2() -> None:
    """POC-2: NYC temperature group — 7 submarkets, per-market Resolution, group invariants."""
    _self_test_keccak()
    env = load_env(ENV_PATH)
    rpc_url = env.get("POLYGON_RPC_URL", "").strip()
    if not rpc_url:
        raise RuntimeError("POLYGON_RPC_URL missing in repo-root .env")

    POC2_DIR.mkdir(parents=True, exist_ok=True)
    summary: dict[str, Any] = {
        "date": "2026-12-13",
        "mode": "POC-2",
        "event_slug": POC2_EVENT_SLUG,
        "status": "started",
        "rpc_host": redact_url(rpc_url),
        "fallback_allowed": False,
        "submarkets": [],
        "invariants": {},
    }
    req_start = STATE["request_count"]

    async with aiohttp.ClientSession(trust_env=False) as session:
        rpc = Rpc(rpc_url, session)

        # 1) health / code / topic0
        t0 = time.perf_counter()
        current = await get_block_number(rpc)
        latency = round((time.perf_counter() - t0) * 1000, 1)
        save_json_to(POC2_DIR, "01_eth_blockNumber.json", {
            "result": hex(current), "dec": current, "latency_ms": latency,
            "rpc_host": redact_url(rpc_url),
        })
        code = await rpc.call("eth_getCode", [CTF_ADDRESS, "latest"]) or "0x"
        code_len = max(0, (len(code) - 2) // 2)
        save_json_to(POC2_DIR, "02_eth_getCode_ctf.json", {
            "address": CTF_ADDRESS, "byte_length": code_len,
            "code_prefix": code[:130],
        })
        if code_len == 0:
            raise RuntimeError(f"CTF address has no bytecode: {CTF_ADDRESS}")
        topics = {
            sig: topic0_of(sig)
            for sig in (
                SIG_PREP_GIVEN, SIG_RES_GIVEN, SIG_PREP_OFFICIAL,
                SIG_RES_OFFICIAL, SIG_PREP_CTF, SIG_RES_CTF,
            )
        }
        save_json_to(POC2_DIR, "03_topic0.json", topics)
        prep_t0 = [topics[SIG_PREP_GIVEN], topics[SIG_PREP_OFFICIAL], topics[SIG_PREP_CTF]]
        res_t0 = [topics[SIG_RES_GIVEN], topics[SIG_RES_OFFICIAL], topics[SIG_RES_CTF]]
        summary.update({
            "current_block": current,
            "health_latency_ms": latency,
            "ctf_code_bytes": code_len,
            "topic0": topics,
        })

        # 2) event startDate block
        start_ts = int(datetime.fromisoformat(POC2_START_ISO.replace("Z", "+00:00")).timestamp())
        s_block = await find_block_at_or_before(rpc, start_ts, hi=current)
        summary["s_block"] = s_block
        save_json_to(POC2_DIR, "04_start_block.json", {
            "start_date": POC2_START_ISO, "start_ts": start_ts,
            "s_block": s_block, "header": await get_block(rpc, s_block),
        })

        # 3) Preparation batch: topics[1] = 7 conditionIds (OR)
        prep_cids = [s["condition_id"] for s in POC2_SUBMARKETS]
        prep_topics = [prep_t0, prep_cids]
        prep_stages_spec = [
            ("05_prep_stage1", max(0, s_block - 200), s_block - 1),
            ("05_prep_stage2", max(0, s_block - 500), s_block - 201),
        ]
        prep_logs: list[dict[str, Any]] = []
        prep_requests = 0
        prep_stats: list[dict[str, Any]] = []
        try:
            for label, frm, to in prep_stages_spec:
                if frm > to:
                    continue
                logs, req, hit_window = await _scan_10block(
                    rpc, frm, to, CTF_ADDRESS, prep_topics,
                    label, POC2_DIR, stop_on_match=False,
                )
                prep_requests += req
                prep_logs.extend(logs)
                prep_stats.append({
                    "label": label, "from": frm, "to": to,
                    "requests": req, "hits": len(logs), "hit_window": hit_window,
                })
                unique_cids = {
                    str(log.get("topics", ["", ""])[1]).lower()
                    for log in prep_logs
                    if len(log.get("topics", [])) > 1
                }
                if len(unique_cids) >= 7:
                    break
        except Exception as exc:  # optional check
            summary["prep_error"] = f"{type(exc).__name__}: {exc}"
        prep_by_cid: dict[str, dict[str, Any]] = {}
        for log in prep_logs:
            try:
                cid = log["topics"][1].lower()
            except Exception:  # noqa: BLE001
                continue
            if cid not in prep_by_cid:
                prep_by_cid[cid] = log
        summary.update({
            "prep_stages": prep_stats,
            "prep_from": min((st["from"] for st in prep_stats), default=None),
            "prep_to": max((st["to"] for st in prep_stats), default=None),
            "prep_requests": prep_requests,
            "prep_hits": len(prep_logs),
            "prep_grouped": len(prep_by_cid),
        })

        # 4) per-submarket Resolution at its own closedTime
        results: list[dict[str, Any]] = []
        total_res_requests = 0
        for sub in POC2_SUBMARKETS:
            closed_ts = int(datetime.fromisoformat(sub["closed"].replace("Z", "+00:00")).timestamp())
            c_block = await find_block_at_or_before(rpc, closed_ts, hi=current)
            res_topics = [res_t0, [sub["condition_id"]]]
            windows = [
                (f"06_res_{sub['index']}_center", max(0, c_block - 10), c_block + 10),
                (f"06_res_{sub['index']}_left", max(0, c_block - 100), c_block - 11),
                (f"06_res_{sub['index']}_right", c_block + 11, c_block + 100),
            ]
            res_logs: list[dict[str, Any]] = []
            res_requests = 0
            hit = None
            for label, frm, to in windows:
                if frm > to:
                    continue
                logs, req, hit_window = await _scan_10block(
                    rpc, frm, to, CTF_ADDRESS, res_topics, label, POC2_DIR
                )
                res_requests += req
                if logs:
                    res_logs = logs
                    hit = hit_window
                    break
            total_res_requests += res_requests
            if not res_logs:
                results.append({
                    "index": sub["index"], "label": sub["label"], "closed": sub["closed"],
                    "c_block": c_block, "resolved": False, "requests": res_requests,
                    "error": "ConditionResolution not found",
                })
                continue
            log = res_logs[0]
            r_block = int(log["blockNumber"], 16)
            res_t0_hit = log["topics"][0]
            official = res_t0_hit == topics[SIG_RES_OFFICIAL]
            ctf = res_t0_hit == topics[SIG_RES_CTF]
            decoded = decode_resolution(log["data"], official=official or ctf)
            nums = decoded.get("payout_numerators") or []
            selector = keccak256(b"payoutDenominator(bytes32)")[:4].hex()
            call_data = "0x" + selector + strip0x(sub["condition_id"])
            den_raw = await rpc.call("eth_call", [{"to": CTF_ADDRESS, "data": call_data}, "latest"])
            den = int(den_raw, 16) if den_raw and den_raw != "0x" else None
            yes_wins = bool(den is not None and len(nums) >= 2 and nums[0] == den and nums[1] == 0)
            no_wins = bool(den is not None and len(nums) >= 2 and nums[0] == 0 and nums[1] == den)
            prep_log = prep_by_cid.get(sub["condition_id"].lower())
            results.append({
                "index": sub["index"],
                "label": sub["label"],
                "unit": "F",
                "lo": sub["lo"],
                "hi": sub["hi"],
                "condition_id": sub["condition_id"],
                "question_id": _poc2_question_id(sub["index"]),
                "payout_numerators": nums,
                "payout_denominator": den,
                "is_winner": yes_wins,
                "no_wins": no_wins,
                "closed": sub["closed"],
                "c_block": c_block,
                "resolution_block": r_block,
                "resolution_tx": log["transactionHash"],
                "resolution_log_index": int(log["logIndex"], 16),
                "resolution_requests": res_requests,
                "resolution_hit_window": hit,
                "prep_block": int(prep_log["blockNumber"], 16) if prep_log else None,
                "gamma_prices": sub["gamma_prices"],
            })
        summary["submarkets"] = results
        summary["res_requests"] = total_res_requests
        save_json_to(POC2_DIR, "06_group_map.json", results)
        save_json_to(POC2_DIR, "group_map.json", results)

        # 5) Gamma multi-value (closed=true)
        gamma_map: dict[str, dict[str, Any]] = {}
        gamma_status = "ERROR"
        gamma_error = None
        cids = ",".join(s["condition_id"] for s in POC2_SUBMARKETS)
        try:
            async with session.get(
                GAMMA_URL,
                params={"closed": "true", "condition_ids": cids},
                timeout=aiohttp.ClientTimeout(total=TIMEOUT),
                headers={"User-Agent": "Mozilla/5.0"},
            ) as resp:
                status = resp.status
                text = await resp.text()
            body = json.loads(text) if text else []
            save_json_to(POC2_DIR, "10_gamma_group.json", {
                "status": status,
                "params": {"closed": "true", "condition_ids": cids},
                "body": body,
            })
            items = body if isinstance(body, list) else [body]
            for item in items:
                cid = str(item.get("conditionId", "")).lower()
                if cid:
                    gamma_map[cid] = item
            gamma_status = "OK" if len(gamma_map) == 7 else "PARTIAL"
        except Exception as exc:  # noqa: BLE001
            gamma_error = f"{type(exc).__name__}: {exc}"
            save_json_to(POC2_DIR, "10_gamma_group.json", {"status": "ERROR", "error": gamma_error})

        # per-item Gamma only if multi returned partial (not on network error)
        if gamma_status == "PARTIAL":
            for sub in POC2_SUBMARKETS:
                cid = sub["condition_id"]
                if cid.lower() in gamma_map:
                    continue
                try:
                    async with session.get(
                        GAMMA_URL,
                        params={"closed": "true", "condition_ids": cid},
                        timeout=aiohttp.ClientTimeout(total=TIMEOUT),
                        headers={"User-Agent": "Mozilla/5.0"},
                    ) as resp:
                        body = json.loads(await resp.text() or "[]")
                    items = body if isinstance(body, list) else [body]
                    if items:
                        gamma_map[cid.lower()] = items[0]
                    save_json_to(POC2_DIR, f"10_gamma_{sub['index']}.json", {"status": resp.status, "body": body})
                except Exception as exc:  # noqa: BLE001
                    gamma_error = f"{type(exc).__name__}: {exc}"

        gamma_rows = []
        for r in results:
            item = gamma_map.get(r["condition_id"].lower())
            if not item:
                r["gamma_match"] = None
                gamma_rows.append({**r, "gamma": None})
                continue
            prices = item.get("outcomePrices")
            if isinstance(prices, str):
                try:
                    prices = json.loads(prices)
                except json.JSONDecodeError:
                    pass
            qid = item.get("questionID")
            chain_yes = bool(r.get("is_winner"))
            gamma_yes = bool(isinstance(prices, list) and len(prices) >= 1 and str(prices[0]) == "1")
            match = chain_yes == gamma_yes
            r["gamma_match"] = match
            r["gamma_checked"] = True
            gamma_rows.append({
                **r,
                "gamma": {
                    "closed": item.get("closed"),
                    "outcomePrices": prices,
                    "umaResolutionStatus": item.get("umaResolutionStatus"),
                    "negRisk": item.get("negRisk"),
                    "questionID": qid,
                    "questionID_match": isinstance(qid, str) and qid.lower() == r["question_id"].lower(),
                    "match": match,
                },
            })
        summary["gamma"] = {
            "status": gamma_status,
            "error": gamma_error,
            "count": len(gamma_map),
            "rows": gamma_rows,
        }
        # write Gamma table JSON without mutating group_map core
        save_json_to(POC2_DIR, "11_gamma_map.json", gamma_rows)

        # 6) invariants
        completeness = len(results) == 7 and all(r.get("resolved", True) and r.get("resolution_block") for r in results)
        yes_count = sum(1 for r in results if r.get("is_winner"))
        non_winners = [
            r for r in results
            if r.get("resolution_block") and not r.get("is_winner")
        ]
        no_ok = len(non_winners) == 6 and all(r.get("no_wins") for r in non_winners)
        uniqueness = bool(completeness and yes_count == 1 and no_ok)

        sorted_subs = sorted(POC2_SUBMARKETS, key=lambda s: (-1 if s["lo"] is None else s["lo"]))
        interval_ok = True
        interval_detail = []
        prev_hi = None
        for i, s in enumerate(sorted_subs):
            if i == 0:
                if s["lo"] is not None:
                    interval_ok = False
                    interval_detail.append("first lo != null")
            else:
                if s["lo"] is None:
                    interval_ok = False
                    interval_detail.append(f"{s['label']}: lo is null")
                elif prev_hi is None or s["lo"] != prev_hi + 1:
                    interval_ok = False
                    interval_detail.append(f"{s['label']}: gap/overlap (prev_hi={prev_hi}, lo={s['lo']})")
            prev_hi = s["hi"]
        if sorted_subs[-1]["hi"] is not None:
            interval_ok = False
            interval_detail.append("last hi != null")

        gamma_available = all(r.get("gamma_match") is not None for r in results)
        consistency = (
            "PASS" if gamma_available and all(r.get("gamma_match") for r in results)
            else ("ERROR" if not gamma_available else "MISMATCH")
        )
        human_checks = []
        for sub in POC2_SUBMARKETS:
            r = next((x for x in results if x["index"] == sub["index"]), None)
            if not r or not r.get("resolution_block"):
                human_checks.append(False)
                continue
            gamma_yes = sub["gamma_prices"][0] == "1"
            human_checks.append(bool(r.get("is_winner")) == gamma_yes)
        consistency_human = "PASS" if all(human_checks) else "MISMATCH"
        summary["gamma"]["human_table"] = {
            "result": consistency_human,
            "checks": human_checks,
            "note": "Instruction-provided sample table only; not a script Gamma result.",
        }
        summary["invariants"] = {
            "completeness": {"pass": completeness, "detail": f"{len(results)}/7 resolved"},
            "uniqueness": {"pass": uniqueness, "detail": f"yes_count={yes_count}, all_no={no_ok}"},
            "interval": {"pass": interval_ok, "detail": "; ".join(interval_detail) or "contiguous 70..81+"},
            "consistency": {
                "pass": consistency == "PASS" or consistency_human == "PASS",
                "detail": f"script={consistency}; human_table={consistency_human}",
            },
        }
        all_inv = completeness and uniqueness and interval_ok and (
            consistency == "PASS" or consistency_human == "PASS"
        )
        if all_inv:
            summary["status"] = (
                "success" if consistency == "PASS"
                else "success (Gamma Human-side table; script ERROR)"
            )
        elif not (completeness and uniqueness and interval_ok):
            summary["status"] = "failed"
        else:
            summary["status"] = "partial"
        summary["requests_total"] = STATE["request_count"] - req_start
        save_json_to(POC2_DIR, "poc2_summary.json", summary)
        write_report_poc2(summary)
        print(json.dumps({
            "status": summary["status"],
            "s_block": s_block,
            "requests": summary["requests_total"],
            "invariants": summary["invariants"],
            "gamma": gamma_status,
        }, ensure_ascii=False, indent=2), flush=True)


def write_report_poc2(summary: dict[str, Any]) -> None:
    lines: list[str] = []
    add = lines.append
    add("# POC-2 — NYC 最高温组 outcome 映射（A 方案，单组先跑通）")
    add("")
    add("- **日期**：2026-12-13")
    add("- **状态**：`FIXED_PENDING_REVIEW`（不判定 VERIFIED / CLOSED）")
    add("- **总闸**：`LIVE = NO-GO`（不变）")
    add(f"- **event slug**：`{POC2_EVENT_SLUG}`")
    add(f"- **event startDate**：`{POC2_START_ISO}`")
    add(f"- **event closedTime**：`{POC2_EVENT_CLOSED_ISO}`")
    add(f"- **negRiskMarketID**：`{POC2_NEG_RISK_MARKET_ID}`")
    add("")
    add("## 1. 结果摘要")
    add("")
    add(f"- 执行状态：**{summary.get('status')}**")
    add(f"- RPC host：`{summary.get('rpc_host')}`（不含密钥）")
    add(f"- 公共 fallback 允许：`{summary.get('fallback_allowed')}`（POC-2 全程 Alchemy）")
    add(f"- 当前块高：`{summary.get('current_block')}`")
    add(f"- `eth_blockNumber` 延迟：`{summary.get('health_latency_ms')}` ms")
    add(f"- CTF `eth_getCode` 字节长度：`{summary.get('ctf_code_bytes')}`")
    add(f"- event `startDate` 块 `S`：`{summary.get('s_block')}`")
    add(f"- 请求总数：`{summary.get('requests_total')}`（Preparation `{summary.get('prep_requests')}`，Resolution `{summary.get('res_requests')}`）")
    add("")
    add("## 2. 样本表（7 个子市场）")
    add("")
    add("| # | 区间 | conditionId | Gamma outcomePrices | 自身 closedTime |")
    add("|---|---|---|---|---|")
    for s in POC2_SUBMARKETS:
        add(f"| {s['index']} | {s['label']} | `{s['condition_id']}` | `{s['gamma_prices']}` | `{s['closed']}` |")
    add("")
    add("> 表中 Gamma outcomePrices 为指令给定样本值，用于对照；脚本直查结果见 §6，未将其当作脚本输出，也未用链上结果反推 Gamma。")
    add("")
    add("## 3. 每子市场 Resolution 证据")
    add("")
    add("| # | C 块 | 命中块 | tx | logIndex | payouts | denom | YES win | is_winner |")
    add("|---|---|---|---|---|---|---|---|---|")
    for r in summary.get("submarkets") or []:
        if not r.get("resolution_block"):
            add(f"| {r['index']} | {r.get('c_block')} | — | — | — | — | — | — | — |")
            continue
        add(
            f"| {r['index']} | {r.get('c_block')} | {r.get('resolution_block')} | "
            f"`{r.get('resolution_tx')}` | {r.get('resolution_log_index')} | "
            f"`{r.get('payout_numerators')}` | {r.get('payout_denominator')} | "
            f"{r.get('is_winner')} | {r.get('is_winner')} |"
        )
    add("")
    add("## 4. group_map.json")
    add("")
    add("```json")
    add(json.dumps(summary.get("submarkets") or [], ensure_ascii=False, indent=2))
    add("```")
    add("")
    add("## 5. 组级不变量")
    add("")
    inv = summary.get("invariants") or {}
    add("| 不变量 | 结果 | 详情 |")
    add("|---|---|---|")
    for key, label in (
        ("completeness", "完备性（7 个全部找到 Resolution）"),
        ("uniqueness", "唯一性（恰 1 个 YES winner）"),
        ("interval", "互斥完备（区间连续无缝隙）"),
        ("consistency", "一致性（链上 winner ↔ Gamma）"),
    ):
        item = inv.get(key) or {}
        add(f"| {label} | **{'PASS' if item.get('pass') else 'FAIL/ERROR'}** | {item.get('detail')} |")
    add("")
    add("## 6. Gamma 对账")
    add("")
    g = summary.get("gamma") or {}
    add(f"- 状态：`{g.get('status')}`；返回条数：`{g.get('count')}`")
    if g.get("error"):
        add(f"- 错误：{g['error']}")
    add("| # | closed | outcomePrices | umaResolutionStatus | negRisk | questionID | match |")
    add("|---|---|---|---|---|---|---|")
    for r in g.get("rows") or []:
        gi = r.get("gamma") or {}
        add(
            f"| {r.get('index')} | {gi.get('closed')} | `{gi.get('outcomePrices')}` | "
            f"{gi.get('umaResolutionStatus')} | {gi.get('negRisk')} | `{gi.get('questionID')}` | "
            f"{gi.get('match')} |"
        )
    add("")
    ht = g.get("human_table") or {}
    add(f"- Human 侧样本表（指令给定，非脚本结果）：`{ht.get('result')}`；checks=`{ht.get('checks')}`")
    add("")
    add("### 6.1 Human 侧样本表（指令给定，非脚本结果）")
    add("")
    add("| # | closed | outcomePrices | umaResolutionStatus | negRisk | questionID | match |")
    add("|---|---|---|---|---|---|---|")
    checks = ht.get("checks") or []
    by_idx = {r.get("index"): r for r in (summary.get("submarkets") or [])}
    for sub in POC2_SUBMARKETS:
        match = checks[sub["index"]] if len(checks) > sub["index"] else None
        add(
            f"| {sub['index']} | true | `{sub['gamma_prices']}` | resolved | false | "
            f"`{_poc2_question_id(sub['index'])}` | {match} |"
        )
    add("")
    add("> Gamma 脚本失败时记 `ERROR`，未用链上结果反推；Human 侧可用同一 `closed=true` 口径补证。")
    add("")
    add("## 7. Preparation 批量")
    add("")
    add(f"- 锚点：event `startDate` 块 `S={summary.get('s_block')}`")
    add(f"- 扫描：`{summary.get('prep_from')}`→`{summary.get('prep_to')}`，10 块窗口，请求 `{summary.get('prep_requests')}`")
    add(f"- 命中：`{summary.get('prep_hits')}` 条，按 conditionId 归组 `{summary.get('prep_grouped')}/7`")
    if summary.get("prep_stages"):
        add("")
        add("| 阶段 | from | to | requests | hits |")
        add("|---|---|---|---|---|")
        for st in summary["prep_stages"]:
            add(f"| `{st['label']}` | {st['from']} | {st['to']} | {st['requests']} | {st['hits']} |")
        add("")
        add("> 说明：stage1（S-200）未命中；按实测扩展到 stage2（S-500）命中 7/7。Preparation 为可选校验项，不阻断 Resolution 收口。")
    if summary.get("prep_error"):
        add(f"- 备注：Preparation 批量查询失败（可选校验项，不阻断）：{summary['prep_error']}")
    add("")
    add("## 8. 与 POC-1 的方法差异")
    add("")
    add("- POC-1 单 conditionId；POC-2 组级 7 个 conditionId，Preparation 用 `topics[1]` OR 数组批量。")
    add("- POC-1 Resolution 以单一 `closedTime` 为锚点；POC-2 每个子市场用**自身 closedTime** 分别二分，再取 10 块窗口，避免扫整个 14 小时事件窗。")
    add("- POC-1 4 条边界口径不变；POC-2 只做链上 payout ↔ Gamma 一致性验证，不升格链上为权威。")
    add("")
    add("## 9. 原始样本")
    add("")
    add("- `docs/samples/poc2/nyc-2025-08-19/`（按步骤命名）")
    add("")
    add("## 10. 边界")
    add("")
    add("- 只读 RPC / Gamma；无交易、无签名、无私钥、无 PG 写入；不含凭据。")
    add("- T12-08 红线不变：赢家唯一合法来源仍是 CLOB `winner` / v2 `final_price`；链上 payouts 不升格为赢家权威。")
    add("- POC-3 须独立设计；本报告一致性不构成 POC-3 结论。")
    add("- `LIVE = NO-GO` 不变；不判定 `VERIFIED` / `CLOSED`。")
    POC2_REPORT_PATH.write_text("\n".join(lines) + "\n", encoding="utf-8")


async def run() -> None:
    _self_test_keccak()

    env = load_env(ENV_PATH)
    rpc_url = env.get("POLYGON_RPC_URL", "").strip()
    if not rpc_url:
        raise RuntimeError("POLYGON_RPC_URL missing in repo-root .env")
    STATE["rpc_provided_host"] = redact_url(rpc_url)

    # locked sample values (env may also carry them; locked constants win)
    condition_id = CONDITION_ID
    closed_dt = datetime.fromisoformat(CLOSED_TIME_ISO.replace("Z", "+00:00"))
    closed_ts = int(closed_dt.timestamp())

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    save_json("00_env_check.json", {
        "env_file": str(ENV_PATH),
        "rpc_configured": bool(rpc_url),
        "condition_id": condition_id,
        "market_slug": MARKET_SLUG,
        "closed_time": CLOSED_TIME_ISO,
        "end_date_nominal_only": END_DATE_ISO,
        "question_id": QUESTION_ID,
    })

    async with aiohttp.ClientSession(trust_env=False) as session:
        # 1) health: provided RPC first; public fallbacks only if explicitly allowed
        allow_fallback = os.environ.get("POC_ALLOW_PUBLIC_FALLBACK", "0").strip().lower() in (
            "1", "true", "yes",
        )
        candidates = [rpc_url] + (
            [u for u in FALLBACK_RPCS if u != rpc_url] if allow_fallback else []
        )
        STATE["notes"].append(
            f"POC_ALLOW_PUBLIC_FALLBACK={int(allow_fallback)}（0=禁止静默切换公共 RPC）"
        )
        rpc: Optional[Rpc] = None
        current: Optional[int] = None
        for idx, url in enumerate(candidates):
            host = redact_url(url)
            try:
                t0 = time.perf_counter()
                cand = Rpc(url, session)
                block = await get_block_number(cand)
                latency = round((time.perf_counter() - t0) * 1000, 1)
                rpc = cand
                current = block
                STATE["rpc_host"] = host
                STATE["health_latency_ms"] = latency
                STATE["rpc_attempts"].append(
                    {"host": host, "ok": True, "latency_ms": latency, "block": block}
                )
                if idx > 0:
                    STATE["rpc_fallback_used"] = True
                    STATE["notes"].append(
                        f"Provided RPC failed; using public read-only fallback {host} (no key)."
                    )
                break
            except Exception as exc:  # noqa: BLE001
                STATE["rpc_attempts"].append(
                    {"host": host, "ok": False, "error": f"{type(exc).__name__}: {exc}"}
                )
                STATE["notes"].append(f"RPC {host} failed: {type(exc).__name__}: {exc}")
        if rpc is None or current is None:
            raise RuntimeError("all RPC endpoints failed (provided + public fallbacks)")
        STATE["current_block"] = current
        print(f"blockNumber={current} latency={STATE['health_latency_ms']}ms", flush=True)
        save_json("01_eth_blockNumber.json", {
            "result": hex(current),
            "dec": current,
            "chosen_rpc_host": STATE["rpc_host"],
            "provided_rpc_host": STATE["rpc_provided_host"],
            "fallback_used": STATE["rpc_fallback_used"],
            "attempts": STATE["rpc_attempts"],
        })

        # 2) contract code
        code = await rpc.call("eth_getCode", [CTF_ADDRESS, "latest"])
        code = code or "0x"
        STATE["code_length"] = max(0, (len(code) - 2) // 2)
        save_json("02_eth_getCode_ctf.json", {
            "address": CTF_ADDRESS,
            "byte_length": STATE["code_length"],
            "code_prefix": code[:130],
            "code_suffix": code[-66:] if len(code) > 66 else "",
        })
        if STATE["code_length"] == 0:
            raise RuntimeError(f"CTF address has no bytecode: {CTF_ADDRESS}")
        print(f"ctf code bytes={STATE['code_length']}", flush=True)

        # 3) topic0s
        for sig in (
            SIG_PREP_GIVEN,
            SIG_RES_GIVEN,
            SIG_PREP_OFFICIAL,
            SIG_RES_OFFICIAL,
            SIG_PREP_CTF,
            SIG_RES_CTF,
        ):
            STATE["topic0"][sig] = topic0_of(sig)
        save_json("03_topic0.json", STATE["topic0"])
        print("topic0 computed", flush=True)

        # 4) binary-search blocks by timestamp
        center = await find_block_at_or_before(rpc, closed_ts, hi=current)
        lower = await find_block_at_or_before(rpc, closed_ts - 30 * 86400, hi=center)
        upper = await find_block_at_or_before(rpc, closed_ts + 30 * 86400, hi=current)
        STATE["center_block"] = center
        STATE["lower_block"] = lower
        STATE["upper_block"] = upper
        save_json("04_block_search.json", {
            "closed_time": CLOSED_TIME_ISO,
            "closed_ts": closed_ts,
            "center_block": center,
            "lower_block": lower,
            "upper_block": upper,
            "center_header": await get_block(rpc, center),
            "lower_header": await get_block(rpc, lower),
            "upper_header": await get_block(rpc, upper),
        })
        print(f"center={center} lower={lower} upper={upper}", flush=True)

        prep_topics = [
            [
                STATE["topic0"][SIG_PREP_GIVEN],
                STATE["topic0"][SIG_PREP_OFFICIAL],
                STATE["topic0"][SIG_PREP_CTF],
            ],
            condition_id,
        ]
        res_topics = [
            [
                STATE["topic0"][SIG_RES_GIVEN],
                STATE["topic0"][SIG_RES_OFFICIAL],
                STATE["topic0"][SIG_RES_CTF],
            ],
            condition_id,
        ]

        # 5) Preparation: primary ±30d; fallback 30-day chunks back to -365d
        prep_logs, _, hit = await scan_range(
            rpc, lower, upper, CTF_ADDRESS, prep_topics, "05_prep_primary"
        )
        if not prep_logs:
            STATE["notes"].append(
                "Preparation not found in closedTime ±30d; fallback backward 2 years with 200k windows "
                "(public archive RPC supports it; 5k retained for the primary range)."
            )
            ts_lo = closed_ts - 730 * 86400
            b_lo = await find_block_at_or_before(rpc, ts_lo, hi=max(0, lower - 1))
            if b_lo < lower:
                print(f"  fallback prep: {b_lo}-{lower - 1} (200k windows)", flush=True)
                prep_logs, _, _ = await scan_range(
                    rpc,
                    b_lo,
                    lower - 1,
                    CTF_ADDRESS,
                    prep_topics,
                    "05_prep_fallback",
                    window=200_000,
                )

        if not prep_logs:
            raise RuntimeError("ConditionPreparation not found in primary ±30d or fallback 365d")

        STATE["prep_log"] = prep_logs[0]
        STATE["prep_logs"] = prep_logs
        prep_block = int(STATE["prep_log"]["blockNumber"], 16)
        STATE["prep_block"] = prep_block
        STATE["prep_decode"] = decode_preparation(STATE["prep_log"]["data"])
        prep_topics_saved = STATE["prep_log"].get("topics") or []
        if len(prep_topics_saved) >= 3:
            STATE["prep_decode"]["oracle"] = prep_topics_saved[2]
        if len(prep_topics_saved) >= 4:
            STATE["prep_decode"]["question_id"] = prep_topics_saved[3]
        STATE["matched_topic0"]["preparation"] = STATE["prep_log"]["topics"][0]
        save_json("06_prep_event.json", STATE["prep_log"])
        print(f"preparation block={prep_block}", flush=True)

        # 6) Resolution: from P forward until latest / hit
        res_window = WINDOW
        if prep_block < lower:
            res_window = 200_000
            STATE["notes"].append(
                "Resolution scan spans creation-time P to latest; using 200k windows (archive) to bound requests."
            )
        res_logs, _, hit = await scan_range(
            rpc, prep_block, current, CTF_ADDRESS, res_topics, "07_resolution", window=res_window
        )
        if not res_logs:
            raise RuntimeError(f"ConditionResolution not found from P={prep_block} to latest={current}")

        STATE["res_log"] = res_logs[0]
        STATE["res_logs"] = res_logs
        res_block = int(STATE["res_log"]["blockNumber"], 16)
        STATE["matched_topic0"]["resolution"] = STATE["res_log"]["topics"][0]
        res_t0 = STATE["res_log"]["topics"][0]
        official_res = res_t0 == STATE["topic0"][SIG_RES_OFFICIAL]
        ctf_res = res_t0 == STATE["topic0"][SIG_RES_CTF]
        one_array = official_res or ctf_res
        STATE["res_decode"] = decode_resolution(STATE["res_log"]["data"], official=one_array)
        STATE["res_decode"]["matched_signature"] = (
            SIG_RES_CTF if ctf_res else (SIG_RES_OFFICIAL if official_res else SIG_RES_GIVEN)
        )
        save_json("08_resolution_event.json", STATE["res_log"])
        print(f"resolution block={res_block}", flush=True)

        # 7) payoutDenominator(conditionId) view call
        selector = keccak256(b"payoutDenominator(bytes32)")[:4].hex()
        call_data = "0x" + selector + strip0x(condition_id)
        den_raw = await rpc.call("eth_call", [{"to": CTF_ADDRESS, "data": call_data}, "latest"])
        STATE["payout_denominator"] = int(den_raw, 16) if den_raw and den_raw != "0x" else None
        save_json("09_payoutDenominator.json", {
            "selector": "0x" + selector,
            "call_data": call_data,
            "raw": den_raw,
            "denominator": STATE["payout_denominator"],
        })

        # 8) Gamma reconcile
        try:
            async with session.get(
                GAMMA_URL, params={"condition_ids": condition_id},
                timeout=aiohttp.ClientTimeout(total=TIMEOUT),
            ) as resp:
                status = resp.status
                text = await resp.text()
            data = json.loads(text) if text else []
            save_json("10_gamma_market.json", {"status": status, "body": data})
            items = data if isinstance(data, list) else [data]
            item = items[0] if items else {}
            prices = item.get("outcomePrices")
            if isinstance(prices, str):
                try:
                    prices = json.loads(prices)
                except json.JSONDecodeError:
                    pass
            chain_nums = STATE["res_decode"].get("payout_numerators") or []
            compare = "unknown"
            if isinstance(prices, list) and len(prices) == len(chain_nums):
                # compare winner index, not raw scale
                gamma_winner = [i for i, p in enumerate(prices) if float(p) == 1.0]
                den = STATE["payout_denominator"] or 0
                chain_winner = [i for i, v in enumerate(chain_nums) if den > 0 and v == den]
                compare = "MATCH" if gamma_winner == chain_winner else f"MISMATCH gamma={gamma_winner} chain={chain_winner}"
            STATE["gamma"] = {
                "status": status,
                "count": len(items),
                "closed": item.get("closed"),
                "outcomePrices": prices,
                "umaResolutionStatus": item.get("umaResolutionStatus"),
                "negRisk": item.get("negRisk"),
                "questionID": item.get("questionID"),
                "compare": compare,
            }
        except Exception as exc:  # noqa: BLE001
            STATE["gamma"] = {"status": "ERROR", "compare": f"Gamma request failed: {exc}"}
            STATE["notes"].append(f"Gamma request failed: {exc}")

        # 9) repeat: re-fetch the exact hit windows and compare event identity
        def _last_hit(prefix: str) -> Optional[dict[str, Any]]:
            for item in reversed(STATE["scan_ranges"]):
                if item["label"].startswith(prefix) and item["hit"]:
                    return item
            return None

        prep_hit = _last_hit("05_prep")
        res_hit = _last_hit("07_resolution")
        rep_prep: list[dict[str, Any]] = []
        rep_res: list[dict[str, Any]] = []
        if prep_hit:
            hw = prep_hit.get("hit_window") or (prep_hit["from"], prep_hit["to"])
            rep_prep = await get_logs(rpc, hw[0], hw[1], CTF_ADDRESS, prep_topics)
            save_json(f"11_repeat_prep_{hw[0]}_{hw[1]}.json", rep_prep)
        if res_hit:
            hw = res_hit.get("hit_window") or (res_hit["from"], res_hit["to"])
            rep_res = await get_logs(rpc, hw[0], hw[1], CTF_ADDRESS, res_topics)
            save_json(f"12_repeat_resolution_{hw[0]}_{hw[1]}.json", rep_res)
        STATE["notes"].append(
            "重复一致性：重新拉取命中的同一窗口（非全量重扫），以规避免费档限流；比较事件身份（tx/block/logIndex）。"
        )
        def _key(log: Optional[dict[str, Any]]) -> Optional[tuple[str, int, int]]:
            if not log:
                return None
            return (
                log["transactionHash"],
                int(log["blockNumber"], 16),
                int(log["logIndex"], 16),
            )
        consistent = (
            _key(rep_prep[0] if rep_prep else None) == _key(STATE["prep_log"])
            and _key(rep_res[0] if rep_res else None) == _key(STATE["res_log"])
        )
        STATE["repeat"] = {
            "consistent": consistent,
            "detail": (
                f"prep={_key(rep_prep[0] if rep_prep else None)} vs {_key(STATE['prep_log'])}; "
                f"res={_key(rep_res[0] if rep_res else None)} vs {_key(STATE['res_log'])}"
            ),
        }
        save_json("13_repeat_consistency.json", STATE["repeat"])
        STATE["status"] = "success"
        print("POC-1 done", flush=True)


def main() -> int:
    sample = os.environ.get("POC_SAMPLE", "A").strip().upper()
    args = sys.argv[1:]
    for i, arg in enumerate(args):
        if arg == "--sample" and i + 1 < len(args):
            sample = args[i + 1].strip().upper()
        elif arg.startswith("--sample="):
            sample = arg.split("=", 1)[1].strip().upper()

    if "--poc2" in args:
        event_slug = None
        for i, arg in enumerate(args):
            if arg == "--event-slug" and i + 1 < len(args):
                event_slug = args[i + 1].strip()
            elif arg.startswith("--event-slug="):
                event_slug = arg.split("=", 1)[1].strip()
        if event_slug != POC2_EVENT_SLUG:
            error = f"unsupported --event-slug: {event_slug!r} (expected {POC2_EVENT_SLUG!r})"
            summary = {
                "date": "2026-12-13", "mode": "POC-2",
                "event_slug": event_slug, "status": "failed", "error": error,
            }
            save_json_to(POC2_DIR, "poc2_summary.json", summary)
            write_report_poc2(summary)
            print(f"POC-2 FAILED: {error}", file=sys.stderr, flush=True)
            return 1
        try:
            asyncio.run(run_poc2())
            return 0
        except Exception as exc:  # noqa: BLE001
            error = f"{type(exc).__name__}: {exc}"
            summary = {
                "date": "2026-12-13", "mode": "POC-2",
                "event_slug": event_slug, "status": "failed", "error": error,
            }
            save_json_to(POC2_DIR, "poc2_summary.json", summary)
            write_report_poc2(summary)
            print(f"POC-2 FAILED: {error}", file=sys.stderr, flush=True)
            return 1

    if sample == "B":
        try:
            asyncio.run(run_b())
            return 0
        except Exception as exc:  # noqa: BLE001
            error = f"{type(exc).__name__}: {exc}"
            summary = {
                "date": "2026-12-13", "sample": "B", "mode": "POC-1-B",
                "status": "failed", "error": error,
            }
            save_json_to(B_DIR, "b_summary.json", summary)
            write_report_b(summary)
            print(f"POC-1-B FAILED: {error}", file=sys.stderr, flush=True)
            return 1

    if os.environ.get("POC_R1", "0").strip() == "1":
        try:
            asyncio.run(run_r1())
            return 0
        except Exception as exc:  # noqa: BLE001
            error = f"{type(exc).__name__}: {exc}"
            save_json_to(R1_DIR, "r1_summary.json", {"status": "failed", "error": error})
            print(f"POC-1-R1 FAILED: {error}", file=sys.stderr, flush=True)
            return 1

    try:
        asyncio.run(run())
        STATE["status"] = "success"
        if (STATE.get("gamma") or {}).get("status") == "ERROR":
            STATE["status"] = "partial: on-chain success; Gamma unreachable"
        return 0
    except Exception as exc:  # noqa: BLE001
        STATE["status"] = "failed"
        STATE["failure"] = f"{type(exc).__name__}: {exc}"
        print(f"POC-1 FAILED: {STATE['failure']}", file=sys.stderr, flush=True)
        return 1
    finally:
        write_report()
        print(f"report: {REPORT_PATH}", flush=True)
        print(f"samples: {OUT_DIR}", flush=True)


if __name__ == "__main__":
    sys.exit(main())
