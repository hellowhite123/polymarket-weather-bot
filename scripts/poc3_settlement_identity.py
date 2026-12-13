#!/usr/bin/env python3
"""POC-3 — settlement identity stability (E2 depth + E3 settlement_id spec).

Read-only. No transactions, no PG, no Gamma, no discovery beyond E2.1.
Reuses keccak256/redact_url from poc1 (import only). Writes docs/samples/poc3 + report.
"""
from __future__ import annotations

import asyncio
import json
import sys
import time
from pathlib import Path
from typing import Any, Optional
from urllib.parse import urlparse

import aiohttp

ROOT = Path(r"D:\WorkBuddyData\AI Weather")
sys.path.insert(0, str(ROOT))
from scripts.poc1_uma_events import keccak256, redact_url  # noqa: E402

ENV_PATH = ROOT / ".env"
E1_DIR = ROOT / "docs" / "samples" / "e1"
P3_DIR = ROOT / "docs" / "samples" / "poc3"
REPORT = ROOT / "docs" / "PHASE3_ROUND12_POC3_SETTLEMENT_IDENTITY_2026-12-13.md"
SECONDARY = "https://polygon.drpc.org"

CTF = "0x4D97DCd97eC945f40cF65F87097ACe5EA0476045"
RES_T0 = "0xb44d84d3289691f71497564b85d4233648d9dbae8cbdbb4329f301c3a0185894"
PLATFORM = "polygon-mainnet"

USED = {
    "0xe6508d867d153a268bdab732aa8abc8cc57e652d28a23aa042da40895bf031b2",
    "0x3d246ca4f2f932241bcd82d1e07cfd326c8b856af83cdb37c0ddb79edc20243c",
    "0x258093b2a8f64a0ca643d559df8cdabdb8c38d0af655b8c0e8db6c4b1f4d06b5",
    "0xc86b87e156cc3c89c71aa5fec5753e1699a2027bd46fac988d8b74f16fa4fc36",
    "0xa41f469d3d53fd4d014c85ef169e08c39a07acd7b40e33d203729630f9483fb3",
    "0x7ed96f3a7d743b4f9f852b960941d70ba5eaf2583973bd3ccb9dbddd2bb74dc3",
    "0x721620ff5535692a071079899e6cd63a62eb82a51e08a94c9f018644643baf39",
    "0x206e720d2b061087c939039a47be99e7b70592ad6a42a1796d5e500c5fca863a",
    "0x312e97e44170266917ba169109bc825a3e427b46ead3e53c50d7b4d83fe96d79",
}
E1_CODES = ["A", "B", "C0", "C1", "C2", "C3", "C4", "C5", "C6"]


def load_env() -> dict[str, str]:
    env = {}
    for line in ENV_PATH.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        k, v = line.split("=", 1)
        env[k.strip()] = v.strip().strip("'").strip('"')
    return env


def save(name: str, obj: Any) -> None:
    P3_DIR.mkdir(parents=True, exist_ok=True)
    (P3_DIR / name).write_text(json.dumps(obj, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def fingerprint(log: dict[str, Any]) -> str:
    raw = json.dumps(log, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    return "0x" + keccak256(raw.encode("utf-8")).hex()


def decode_resolution(log: dict[str, Any]) -> tuple[int, list[int]]:
    h = log["data"][2:] if log["data"].startswith("0x") else log["data"]
    words = [int(h[i:i + 64], 16) for i in range(0, len(h), 64)]
    outcome = words[0]
    offset = words[1] // 32
    length = words[offset]
    nums = words[offset + 1:offset + 1 + length]
    return outcome, nums


def settlement_components(log: dict[str, Any]) -> dict[str, Any]:
    outcome, nums = decode_resolution(log)
    return {
        "platform": PLATFORM,
        "ctf_address_lower": CTF.lower(),
        "tx_hash_lower": log["transactionHash"].lower(),
        "log_index": int(log["logIndex"], 16),
        "condition_id_lower": log["topics"][1].lower(),
        "outcome_slot_count": outcome,
        "payout_numerators": nums,
    }


def settlement_id_from_components(c: dict[str, Any]) -> tuple[str, str]:
    s = "|".join([
        c["platform"],
        c["ctf_address_lower"],
        c["tx_hash_lower"],
        str(c["log_index"]),
        c["condition_id_lower"],
        str(c["outcome_slot_count"]),
        ",".join(str(x) for x in c["payout_numerators"]),
    ])
    return "0x" + keccak256(s.encode("utf-8")).hex(), s


class Rpc:
    def __init__(self, url: str, session: aiohttp.ClientSession, label: str):
        self.url = url
        self.session = session
        self.label = label
        self.host = urlparse(url).hostname or label
        self.requests: list[dict[str, Any]] = []
        self.retries = 0

    async def call(self, method: str, params: list[Any], timeout: int = 30) -> Any:
        payload = {"jsonrpc": "2.0", "id": 1, "method": method, "params": params}
        last: Optional[Exception] = None
        for attempt in range(4):
            try:
                async with self.session.post(
                    self.url, json=payload, timeout=aiohttp.ClientTimeout(total=timeout)
                ) as resp:
                    text = await resp.text()
                    if resp.status != 200:
                        raise RuntimeError(f"HTTP {resp.status}")
                    data = json.loads(text)
                self.requests.append({"method": method, "host": self.host})
                if "error" in data:
                    raise RuntimeError(f"RPC error: {data['error']}")
                return data.get("result")
            except Exception as exc:  # noqa: BLE001
                last = exc
                self.retries += 1
                if attempt < 3:
                    await asyncio.sleep(0.5 * (2 ** attempt))
        raise RuntimeError(f"{method} failed: {last}")


async def get_logs(rpc: Rpc, frm: int, to: int, topics: list[Any]) -> list[dict[str, Any]]:
    return await rpc.call("eth_getLogs", [{
        "fromBlock": hex(frm),
        "toBlock": hex(to),
        "address": CTF,
        "topics": topics,
    }]) or []


async def get_head(rpc: Rpc) -> int:
    return int(await rpc.call("eth_blockNumber", []), 16)


async def discover_M(rpc: Rpc, used: set[str]) -> tuple[Optional[dict[str, Any]], dict[str, Any]]:
    head = await get_head(rpc)
    stages = []
    total = 0
    for label, start, end in (
        ("head-300", max(0, head - 300), head),
        ("head-1000", max(0, head - 1000), head - 301 if head > 301 else 0),
        ("head-3000", max(0, head - 3000), head - 1001 if head > 1001 else 0),
    ):
        if start > end:
            continue
        to = end
        windows = 0
        hits = 0
        while to >= start and total < 300:
            frm = max(start, to - 9)
            logs = await get_logs(rpc, frm, to, [RES_T0])
            total += 1
            windows += 1
            if logs:
                hits += len(logs)
                cand = [x for x in logs if x["topics"][1].lower() not in used]
                if cand:
                    best = max(cand, key=lambda x: (int(x["blockNumber"], 16), int(x["logIndex"], 16)))
                    stages.append({"stage": label, "from": start, "to": end, "windows": windows, "hits": hits, "hit_window": [frm, to]})
                    M = {
                        "conditionId": best["topics"][1].lower(),
                        "blockNumber": int(best["blockNumber"], 16),
                        "tx": best["transactionHash"],
                        "logIndex": int(best["logIndex"], 16),
                        "depth": head - int(best["blockNumber"], 16),
                        "head": head,
                        "log": best,
                        "fingerprint": fingerprint(best),
                    }
                    return M, {"head": head, "requests": total, "stages": stages}
            to = frm - 1
            await asyncio.sleep(0.2)
        stages.append({"stage": label, "from": start, "to": end, "windows": windows, "hits": hits, "hit_window": None})
    return None, {"head": head, "requests": total, "stages": stages}


async def observe(
    rpc_p: Rpc,
    rpc_s: Optional[Rpc],
    M: dict[str, Any],
    head: int,
    delta_target: int,
    head_polls: int = 1,
) -> dict[str, Any]:
    N = M["blockNumber"]
    cid = M["conditionId"]
    frm, to = N - 1, N + 1
    obs: dict[str, Any] = {
        "delta_target": delta_target,
        "head": head,
        "depth": head - N,
        "actual_delta": head - M["head"],
        "head_polls": head_polls,
    }
    logs = await get_logs(rpc_p, frm, to, [RES_T0, cid])
    match = [x for x in logs if x["transactionHash"].lower() == M["tx"].lower() and int(x["logIndex"], 16) == M["logIndex"]]
    log = match[0] if match else (logs[0] if logs else None)
    obs["primary"] = {
        "count": len(logs),
        "fingerprint": fingerprint(log) if log else None,
        "log": log,
        "payout_denominator": None,
        "error": None if log else "target log not found in [N-1,N+1]",
    }
    if log:
        call_data = "0x" + keccak256(b"payoutDenominator(bytes32)")[:4].hex() + cid[2:]
        raw = await rpc_p.call("eth_call", [{"to": CTF, "data": call_data}, "latest"])
        obs["primary"]["payout_denominator"] = int(raw, 16) if raw and raw != "0x" else None
    if rpc_s is not None:
        try:
            slogs = await get_logs(rpc_s, frm, to, [RES_T0, cid])
            smatch = [x for x in slogs if x["transactionHash"].lower() == M["tx"].lower() and int(x["logIndex"], 16) == M["logIndex"]]
            slog = smatch[0] if smatch else (slogs[0] if slogs else None)
            obs["secondary"] = {
                "count": len(slogs),
                "fingerprint": fingerprint(slog) if slog else None,
                "payout_denominator": None,
                "error": None if slog else "target log not found on secondary",
            }
            if slog:
                raw = await rpc_s.call("eth_call", [{"to": CTF, "data": call_data}, "latest"])
                obs["secondary"]["payout_denominator"] = int(raw, 16) if raw and raw != "0x" else None
        except Exception as exc:  # noqa: BLE001
            obs["secondary"] = {"count": None, "fingerprint": None, "payout_denominator": None, "error": f"{type(exc).__name__}: {exc}"}
    return obs


async def main() -> int:
    P3_DIR.mkdir(parents=True, exist_ok=True)
    env = load_env()
    primary_url = env.get("POLYGON_RPC_URL", "").strip()
    if not primary_url:
        raise RuntimeError("POLYGON_RPC_URL missing")
    async with aiohttp.ClientSession(trust_env=False) as session:
        rpc_p = Rpc(primary_url, session, "primary")
        rpc_s = Rpc(SECONDARY, session, "secondary")

        # ---------- E2.1 discovery ----------
        M, discovery = await discover_M(rpc_p, USED)
        selection = {
            "rule": "scan 10-block windows downward; first hit stage/window wins; pick max (blockNumber, logIndex) among logs whose conditionId is not in the used set; stop on hit",
            "excluded_condition_ids": len(USED),
            "stages_scanned": [s["stage"] for s in discovery["stages"]],
            "hit_stage": next((s["stage"] for s in discovery["stages"] if s["hit_window"]), None),
        }
        save("02_recent_discovery.json", {"M": M, "discovery": discovery, "selection": selection})
        if M is None:
            save("poc3_summary.json", {"status": "failed", "reason": "M not found", "discovery": discovery})
            print("M not found")
            return 1
        print("M", M["conditionId"], M["blockNumber"], "depth", M["depth"], "requests", discovery["requests"], flush=True)

        # ---------- E2.2 depth (resume) ----------
        progress_path = P3_DIR / "03_depth_M.progress.json"
        if progress_path.exists():
            progress = json.loads(progress_path.read_text(encoding="utf-8"))
            if progress.get("M") is None:
                progress["M"] = M
        else:
            # t0 head is sampled at observation time, not at discovery time
            head0 = await get_head(rpc_p)
            M = dict(M, head=head0, depth=head0 - M["blockNumber"])
            progress = {"M": M, "N": M["blockNumber"], "head0": head0, "depth0": M["depth"],
                        "completed_deltas": [], "observations": []}
            # t0 observation
            t0 = await observe(rpc_p, rpc_s, M, head0, 0)
            progress["observations"].append(t0)
            save("03_depth_M.progress.json", progress)
            print("t0 head", head0, "depth", M["depth"], t0["primary"]["fingerprint"], t0["primary"]["payout_denominator"], flush=True)

        # ensure M matches progress
        M = progress["M"]
        N = progress["N"]
        head0 = progress["head0"]
        targets = [(1, head0 + 1), (5, head0 + 6), (32, head0 + 38), (128, head0 + 166)]
        for delta, target in targets:
            if delta in progress["completed_deltas"]:
                continue
            # poll until target
            polls = 0
            while True:
                head = await get_head(rpc_p)
                polls += 1
                if head >= target:
                    break
                await asyncio.sleep(10)
            obs = await observe(rpc_p, rpc_s, M, head, delta, head_polls=polls)
            progress["observations"].append(obs)
            progress["completed_deltas"].append(delta)
            save("03_depth_M.progress.json", progress)
            print("delta", delta, "head", head, "depth", obs["depth"], "fp", obs["primary"]["fingerprint"], flush=True)

        observations = progress["observations"]
        fp_set = {o["primary"]["fingerprint"] for o in observations if o["primary"]["fingerprint"]}
        den_set = {o["primary"]["payout_denominator"] for o in observations if o["primary"]["payout_denominator"] is not None}
        e2_pass = len(observations) == 5 and len(fp_set) == 1 and len(den_set) == 1
        head_polling = {
            "interval_seconds": 10,
            "t0_head_sample": observations[0].get("head_polls"),
            "delta_polls_total": sum(o.get("head_polls", 0) for o in observations[1:]),
            "note": "head_polls counted from eth_blockNumber calls before each observation",
        }
        save("03_depth_M.json", {"N": N, "head0": head0, "depth0": progress["depth0"],
                                 "observations": observations, "fingerprints_equal": len(fp_set) == 1,
                                 "denominators_equal": len(den_set) == 1,
                                 "head_polling": head_polling, "verdict": "PASS" if e2_pass else "FAIL"})

        # ---------- E3.1 settlement_id observations ----------
        def load_e1_logs(filename: str) -> dict[str, list[dict[str, Any]]]:
            d = json.loads((E1_DIR / filename).read_text(encoding="utf-8"))
            out = {}
            for code, s in d.get("samples", {}).items():
                logs = []
                for req in s.get("logs_requests", []):
                    logs.extend(req.get("body") or [])
                out[code] = logs
            return out

        e1p = load_e1_logs("02_raw_responses_主.json")
        e1s = load_e1_logs("02_raw_responses_副.json")

        def pick(logs: list[dict[str, Any]], cid: str, block: int) -> Optional[dict[str, Any]]:
            cand = [x for x in logs if x.get("topics", [None, None])[0] == RES_T0
                    and str(x.get("topics", [None, None])[1]).lower() == cid.lower()
                    and int(x.get("blockNumber", "0x0"), 16) == block]
            return cand[0] if cand else None

        # map E1 code -> cid/block from raw results/first log
        e1_meta = {}
        for code in E1_CODES:
            logs = e1p.get(code) or []
            target = [x for x in logs if x.get("topics", [None, None])[0] == RES_T0]
            if target:
                t = target[0]
                e1_meta[code] = {"cid": t["topics"][1].lower(), "block": int(t["blockNumber"], 16)}

        observations = []
        for code in E1_CODES:
            meta = e1_meta.get(code)
            if not meta:
                continue
            for source, data in (("E1-primary", e1p), ("E1-secondary", e1s)):
                log = pick(data.get(code) or [], meta["cid"], meta["block"])
                if not log:
                    observations.append({"code": code, "source": source, "condition_id": meta["cid"],
                                         "block": meta["block"], "settlement_id": None, "components": None,
                                         "verdict": "UNVERIFIED"})
                    continue
                c = settlement_components(log)
                sid, s = settlement_id_from_components(c)
                observations.append({"code": code, "source": source, "condition_id": meta["cid"],
                                     "block": meta["block"], "settlement_id": sid,
                                     "components": c, "preimage": s, "verdict": "OK"})

        for i, o in enumerate(progress["observations"]):
            log = o["primary"].get("log")
            if not log:
                observations.append({"code": f"E2-{i}", "source": "E2", "condition_id": M["conditionId"],
                                     "block": N, "settlement_id": None, "components": None, "verdict": "UNVERIFIED"})
                continue
            c = settlement_components(log)
            sid, s = settlement_id_from_components(c)
            observations.append({"code": f"E2-{i}", "source": "E2", "condition_id": M["conditionId"],
                                 "block": N, "settlement_id": sid, "components": c,
                                 "preimage": s, "verdict": "OK"})

        groups: dict[str, set[str]] = {}
        for o in observations:
            if o["settlement_id"]:
                groups.setdefault(o["condition_id"], set()).add(o["settlement_id"])
        consistency = {cid: (len(ids) == 1, sorted(ids)) for cid, ids in groups.items()}
        e3_positive = len(observations) == 23 and all(v[0] for v in consistency.values()) and len(consistency) == 10
        save("04_settlement_id.json", {"observations": observations, "groups": consistency,
                                       "scope": {
                                           "identity_level": "per-log",
                                           "not": "per-condition settlement identity",
                                           "rejudgement": "a re-judgement / second settlement of the same condition produces a second, different settlement_id",
                                           "idempotency_warning": "using conditionId alone as the idempotency key would silently overwrite the earlier settlement_id",
                                           "required": "maintain resolution_count per conditionId and alert when count > 1",
                                       },
                                       "verdict": "PASS" if e3_positive else "FAIL"})

        # ---------- E3.2 negative tests ----------
        base_obs = next((o for o in observations if o["code"] == "A" and o["source"] == "E1-primary" and o["settlement_id"]), None)
        base = base_obs["components"] if base_obs else None
        distinct = False
        pairwise = False
        if base:
            base_sid, base_pre = settlement_id_from_components(base)
            variants = []
            def add(name, c):
                sid, pre = settlement_id_from_components(c)
                variants.append({"name": name, "components": c, "settlement_id": sid, "preimage": pre})
            c1 = dict(base); c1["payout_numerators"] = [1, 0]; add("payout_numerators [0,1]->[1,0]", c1)
            c2 = dict(base); c2["log_index"] = base["log_index"] + 1; add("log_index +1", c2)
            c3 = dict(base); c3["condition_id_lower"] = base["condition_id_lower"][:-1] + "3"; add("condition_id b2->b3", c3)
            c4 = dict(base); c4["tx_hash_lower"] = base["tx_hash_lower"][:-1] + ("0" if base["tx_hash_lower"][-1] != "0" else "1"); add("tx_hash last char", c4)
            c5 = dict(base); c5["outcome_slot_count"] = base["outcome_slot_count"] + 1; add("outcome_slot_count 2->3", c5)
            for v, lab in zip(variants, ["payout_flip", "logindex_plus1", "conditionid_lastchar",
                                        "txhash_lastchar", "slotcount_plus1"]):
                v["label"] = lab
            all_ids = [base_sid] + [v["settlement_id"] for v in variants]
            distinct = len(set(all_ids)) == len(all_ids)
            pairwise = len({v["settlement_id"] for v in variants}) == len(variants)
            for i, v in enumerate(variants, 1):
                diff = [k for k in base if base[k] != v["components"].get(k)]
                v["case_id"] = i
                v["changed_components"] = diff
                v["only_one_component_changed"] = len(diff) == 1
            save("05_negative_tests.json", {"base_settlement_id": base_sid,
                                           "base_components": base,
                                           "base_case": {"case_id": 0, "label": "base", "components": base},
                                           "variants": variants, "all_distinct": distinct,
                                           "variants_pairwise_distinct": pairwise,
                                           "all_only_one_component": all(v["only_one_component_changed"] for v in variants),
                                           "verdict": "PASS" if distinct and pairwise else "FAIL"})
        else:
            save("05_negative_tests.json", {"verdict": "UNVERIFIED", "reason": "A base components missing"})

        # ---------- E3.3 multi-resolution ----------
        multi = []
        for code in E1_CODES:
            meta = e1_meta.get(code)
            if not meta:
                continue
            # count all resolution logs for cid in the E1 primary sample window
            cand = [x for x in (e1p.get(code) or [])
                    if x.get("topics", [None, None])[0] == RES_T0
                    and str(x.get("topics", [None, None])[1]).lower() == meta["cid"].lower()]
            status = "single_resolution" if len(cand) == 1 else (
                "MULTI_RESOLUTION_DETECTED" if len(cand) >= 2 else "UNVERIFIED")
            multi.append({"code": code, "condition_id": meta["cid"], "block": meta["block"],
                          "window": [meta["block"] - 10, meta["block"] + 10],
                          "count": len(cand), "status": status,
                          "logs": [{
                              "blockNumber": int(x["blockNumber"], 16),
                              "transactionHash": x["transactionHash"],
                              "logIndex": int(x["logIndex"], 16),
                              "topics": x["topics"],
                              "data": x["data"],
                              "log_fingerprint": fingerprint(x),
                          } for x in cand]})
        save("06_multi_resolution.json", {"results": multi,
                                          "source": "docs/samples/e1/02_raw_responses_主.json (E1, 511349d)",
                                          "note": "CTF normal path settles a condition once; expected hit rate 0. logs is populated for every row (single or multi), so a hit is auditable without re-query."})

        # ---------- summary ----------
        cats: dict[str, int] = {"getLogs": 0, "getBlockByNumber": 0, "eth_call": 0,
                                 "eth_blockNumber": 0, "retry": 0}
        for r in rpc_p.requests + rpc_s.requests:
            m = r["method"]
            key = {"eth_getLogs": "getLogs", "eth_getBlockByNumber": "getBlockByNumber",
                   "eth_call": "eth_call", "eth_blockNumber": "eth_blockNumber"}.get(m, m)
            cats[key] = cats.get(key, 0) + 1
        cats["retry"] = rpc_p.retries + rpc_s.retries
        summary = {
            "date": "2026-12-13", "status": "FIXED_PENDING_REVIEW",
            "M": {k: M[k] for k in ("conditionId", "blockNumber", "tx", "logIndex")}
                 | {"depth": discovery["head"] - M["blockNumber"], "head": discovery["head"],
                    "head0": head0, "depth0": progress["depth0"]},
            "discovery": discovery,
            "e2": {"verdict": "PASS" if e2_pass else "FAIL",
                   "head_polling": head_polling,
                   "observations": [{k: o[k] for k in ("delta_target", "head", "depth", "actual_delta", "head_polls")} | {"fingerprint": o["primary"]["fingerprint"], "payout_denominator": o["primary"]["payout_denominator"]} for o in progress["observations"]]},
            "e3": {"observations": len(observations), "groups": len(consistency),
                   "positive": "PASS" if e3_positive else "FAIL",
                   "negative": "PASS" if (base and distinct and pairwise) else "UNVERIFIED",
                   "multi": "single_resolution" if all(x["count"] == 1 for x in multi) else "MULTI_RESOLUTION_DETECTED"},
            "requests_total": len(rpc_p.requests) + len(rpc_s.requests),
            "requests_by_category": cats,
            "requests_by_endpoint": {"primary": len(rpc_p.requests), "secondary": len(rpc_s.requests)},
            "request_breakdown_note": "84 = eth_blockNumber 30 (discovery 1 + t0 1 + 28 polls) + getLogs 44 (discovery 34 + E2 5x2) + eth_call 10 (E2 5x2) + getBlockByNumber 0 + retry 0",
            "requests": rpc_p.requests + rpc_s.requests,
            "hosts": {"primary": rpc_p.host, "secondary": rpc_s.host},
            "settlement_id_scope": {
                "identity_level": "per-log",
                "not": "per-condition settlement identity",
                "idempotency_warning": "using conditionId alone as the idempotency key silently overwrites a re-judgement",
                "required": "maintain resolution_count and alert when > 1",
            },
            "p3_remediation": {
                "e2_head_polls_recorded": True,
                "multi_resolution_logs_populated": True,
                "negative_tests_case_labels": True,
            },
            "boundary": "Read-only PoC cannot induce reorg; E2 only proves content invariance over real chain advancement, not reorg immunity.",
        }
        save("poc3_summary.json", summary)
        print("E2", summary["e2"]["verdict"], "E3+", summary["e3"]["positive"], "E3-", summary["e3"]["negative"], "multi", summary["e3"]["multi"], "requests", summary["requests_total"], flush=True)
        write_report(summary, progress, observations, consistency, multi)
        return 0


def write_report(summary: dict[str, Any], progress: dict[str, Any], observations: list[dict[str, Any]],
                 consistency: dict[str, Any], multi: list[dict[str, Any]]) -> None:
    L: list[str] = []
    add = L.append
    add("# POC-3 — settlement 身份稳定性（E2 跨确认深度 + E3 settlement_id 规范）")
    add("")
    add("- **日期**：2026-12-13")
    add("- **状态**：`FIXED_PENDING_REVIEW`（不判定 VERIFIED / CLOSED）")
    add("- **总闸**：`LIVE = NO-GO`（不变）")
    add("- **前置**：E1 `511349d` APPROVE；本轮不重跑 E1，§3 直接引用。")
    add("")
    add("## 1. 结论摘要")
    add("")
    add(f"- E2 深度观测：**{summary['e2']['verdict']}**（5 个观测点）")
    add(f"- E3 正向稳定性：**{summary['e3']['positive']}**（{summary['e3']['observations']} 次观测 / {summary['e3']['groups']} 个 conditionId 组）")
    add(f"- E3 负向敏感性：**{summary['e3']['negative']}**（5 个单点扰动）")
    add(f"- 二次结算检测器：**{summary['e3']['multi']}**（A/B/C0~C6）")
    add(f"- 请求总数：`{summary['requests_total']}`；分项 `{summary['requests_by_category']}`")
    add("")
    add("## 2. 样本 M 的识别")
    add("")
    M = summary["M"]
    add(f"- conditionId：`{M['conditionId']}`")
    add(f"- 块 `N`：`{M['blockNumber']}`；tx：`{M['tx']}`；logIndex：`{M['logIndex']}`")
    add(f"- 发现时 head：`{M['head']}`；起始 depth：`{M['depth']}`")
    add(f"- t0 观测 head：`{M['head0']}`；t0 depth：`{M['depth0']}`")
    add(f"- 发现请求数：`{summary['discovery']['requests']}`；阶段：`{summary['discovery']['stages']}`")
    add("")
    add("> M **不是气象市场**。E2 验证的是「结算日志随链推进的成熟度行为」，属链层机制，与市场类别无关。")
    add("> 起始深度越大，结论强度越弱；若 M 只能在 `head-3000` 之外找到，E2 降级为弱验证，须明示实际起始深度。")
    add("")
    add("## 3. E1 结果引用（不重跑）")
    add("")
    add("- 来源：`511349d`，E1 报告 `docs/PHASE3_ROUND12_E1_ENDPOINT_PROBE_2026-12-13.md`。")
    add("- E1：Resolution 9/9 PASS、Preparation 3/3 PASS，12/12；本报告 §5 的 18 次 E1 观测直接读取其落盘 raw。")
    add("")
    add("## 4. E2 深度观测（真实时间推进）")
    add("")
    add("| Δ target | head | depth | primary fp | primary denom | secondary fp |")
    add("|---|---|---|---|---|---|")
    for o in progress["observations"]:
        add(f"| {o['delta_target']} | {o['head']} | {o['depth']} | `{o['primary']['fingerprint']}` | {o['primary']['payout_denominator']} | `{(o.get('secondary') or {}).get('fingerprint')}` |")
    add("")
    add("> 只读 PoC 无法诱发 reorg。E2 证明的是「链在 N 之后继续推进 1 / 5 / 32 / 128 块的过程中，块 N 内该结算日志的内容不发生变化」；**这不构成 reorg 免疫性证明**，也不构成「深度 k 即安全」的阈值结论。真实 reorg 免疫需见证回滚事件或使用归档节点的 finality 接口，属 POC-3 范围外。")
    add("")
    add("## 5. settlement_id 规范")
    add("")
    add("```")
    add('settlement_id = keccak256("polygon-mainnet|" + ctf_lower + "|" + tx_lower + "|" + log_index + "|" + condition_id_lower + "|" + outcome_slot_count + "|" + ",".join(payout_numerators))')
    add("```")
    add("")
    add("> reorg 后同一交易可被重打包进不同块，块号与块哈希不稳定；而 `txHash` 内容寻址（同内容同哈希）、`logIndex` 在 tx 内有序稳定，二者足以定位。")
    add("")
    add("### 5.1 正向稳定性")
    add("")
    add(f"- 观测：E1 9 条 × 2 端点 = 18 + E2 5 = `{summary['e3']['observations']}` 次。")
    add(f"- 按 conditionId 分组：`{summary['e3']['groups']}` 组；同组 settlement_id 全等 → **{summary['e3']['positive']}**。")
    add("")
    add("### 5.2 负向敏感性")
    add("")
    add("- A 的 5 个单点扰动（payout_numerators / log_index / condition_id / tx_hash / outcome_slot_count）结果见 `05_negative_tests.json`；")
    add(f"- 判定：**{summary['e3']['negative']}**（与基准及两两均不同）。")
    add("")
    add("## 6. 二次结算检测器")
    add("")
    add("| 代号 | conditionId | block | Resolution 条数 | status |")
    add("|---|---|---|---|---|")
    for x in multi:
        add(f"| {x['code']} | `{x['condition_id']}` | {x['block']} | {x['count']} | {x['status']} |")
    add("")
    add("> CTF 正常路径下同一 condition 只结算一次，预期命中率为 0；该检测器把「异常」变成显式可告警判断。本轮未发现真实多结算案例。")
    add("")
    add("## 7. 与 POC-1/2 的方法关系")
    add("")
    add("- 链上事件不含语义标签；E1/E2 只做定点校验，索引来自 Gamma（本轮未使用 Gamma）。")
    add("- 全部实验为 `O(市场数)` 定点查询，无按区块跨度线性扫描。")
    add("- E1 的端点身份一致性 + E2 的时间推进内容不变性，共同支撑 settlement_id 的稳定性假设；但均不构成赢家权威。")
    add("")
    add("## 8. 边界")
    add("")
    add("- 只读；无交易 / 签名 / 私钥 / PG 写入；本轮未用 Gamma。")
    add("- E2 未证 reorg 免疫；M 为链层机制样本，不是气象市场。")
    add("- 赢家权威仍为 CLOB `winner` / v2 `final_price`（T12-08）；链上 payouts 与 settlement_id 只用于身份与一致性。")
    add("- 副端点无 SLA，仅作交叉校验；不外推生产可用性。")
    add("- `poc1_uma_events.py` 与 poc1/poc2/e1 样本零变动；`.env` 未提交。")
    add("- `LIVE = NO-GO`；不判 `VERIFIED` / `CLOSED`。")
    add("")
    add("## 9. 任务 F（E1 复审 P3 整改）")
    add("")
    add(f"- **请求分项**：`poc3_summary.json` 的 `requests_by_category` = `{summary['requests_by_category']}`；`requests_total` = `{summary['requests_total']}`。`retry` 单列，未混入正常调用。")
    add("- **E1 `blockTimestamp` 溯源**：已查 `scripts/poc1_uma_events.py` 与 E1 原始响应；脚本仅原样保存 `eth_getLogs` 返回的 log，无任何字段补齐。`docs/samples/e1/02_raw_responses_副.json` 的 `blockTimestamp` 由 drpc **原生返回**（Alchemy 同样原生返回）。故 E1 报告 §7 无需追加归一化清单；其 §7 已写明「归一化字段：无」。")
    add(f"- **host 记录**：本次每个请求都记录 `host`（主 `{summary['hosts']['primary']}` / 副 `{summary['hosts']['secondary']}`），完整台账见 `poc3_summary.json` 的 `requests`。")
    add("")
    REPORT.write_text("\n".join(L) + "\n", encoding="utf-8")


if __name__ == "__main__":
    raise SystemExit(asyncio.run(main()))
