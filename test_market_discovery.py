"""market_discovery 模块测试。

覆盖:
  1. MarketInfo 模型: 事件类型推断 / 位置提取 / 过期判断
  2. GammaClient mock: 数据生成 / 逐轮新增
  3. MarketRegistry: 增量去重 / first_seen / 持久化
  4. MarketScanner: 单次扫描发现新盘 / 二次扫描无新盘 / 常驻循环节流
  4b. N1-3 白名单: 内/外城市 / 空白名单 fail-safe / 默认取自注册表 / 注册城市提取
"""

from __future__ import annotations

import asyncio
import json
import os
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from market_discovery.gamma_client import GammaClient, GammaUnavailableError
from market_discovery.models import (
    MarketInfo,
    infer_event_type,
    extract_location,
    _parse_prices,
)
from market_discovery.registry import MarketRegistry
from market_discovery.scanner import MarketScanner

PASS = 0
FAIL = 0


def check(name: str, cond: bool, detail: str = ""):
    global PASS, FAIL
    if cond:
        PASS += 1
        print(f"  [PASS] {name}")
    else:
        FAIL += 1
        print(f"  [FAIL] {name} {detail}")


# ----------------------------------------------------------------
# 1. 模型
# ----------------------------------------------------------------

def test_models():
    print("\n== 1. MarketInfo 模型 ==")
    m = MarketInfo(
        condition_id="c1", yes_token_id="t1", no_token_id="t1-no",
        question="Will it rain in New York on 08-11?",
        end_date_utc=9999999999.0,
    )
    check("事件类型推断 rain", m.event_type == "rain", m.event_type)
    check("位置提取 New York", m.location == "New York", m.location)

    t = MarketInfo(
        condition_id="c2", yes_token_id="t2", no_token_id="t2-no",
        question="Will the high temperature in Chicago on 08-12 exceed 30°C?",
        end_date_utc=9999999999.0,
    )
    check("事件类型推断 temperature", t.event_type == "temperature", t.event_type)

    s = MarketInfo(
        condition_id="c3", yes_token_id="t3", no_token_id="t3-no",
        question="Will it snow in Denver on 08-13?",
        end_date_utc=9999999999.0,
    )
    check("事件类型推断 snow", s.event_type == "snow", s.event_type)

    # 过期判断
    import time
    past = MarketInfo(
        condition_id="c4", yes_token_id="t4", no_token_id="t4-no",
        question="Will it rain in Boston on 08-01?",
        end_date_utc=time.time() - 100,
    )
    check("已过期市场判定", past.is_expired)
    check("未过期市场判定", not m.is_expired)

    # 缺少截止时间应报错
    try:
        MarketInfo(condition_id="c5", yes_token_id="t5", no_token_id="t5-no",
                   question="Will it rain in Miami?", end_date_utc=None)
        check("缺截止时间报错", False, "未抛异常")
    except ValueError:
        check("缺截止时间报错", True)


def test_p0_yes_no_tokens():
    print("\n== P0-01: YES/NO token 拆分 ==")
    m = MarketInfo.from_gamma({
        "conditionId": "c1",
        "clobTokenIds": ["YES123", "NO456"],
        "outcomes": ["Yes", "No"],
        "outcomePrices": ["0.55", "0.45"],
        "endDate": "2099-01-01T00:00:00Z",
    })
    check("yes_token_id 正确", m.yes_token_id == "YES123", m.yes_token_id)
    check("no_token_id 正确", m.no_token_id == "NO456", m.no_token_id)
    check("token_id property 返回 YES", m.token_id == "YES123", m.token_id)

    # 缺少 NO token 应报错
    try:
        MarketInfo.from_gamma({
            "conditionId": "c2",
            "clobTokenIds": ["ONLYONE"],
            "outcomes": ["Yes", "No"],
            "endDate": "2099-01-01T00:00:00Z",
        })
        check("缺 NO token 报错", False, "未抛异常")
    except ValueError:
        check("缺 NO token 报错", True)


# ----------------------------------------------------------------
# 2. Gamma 客户端 mock
# ----------------------------------------------------------------

def test_gamma_mock():
    print("\n== 2. GammaClient mock ==")
    client = GammaClient(force_mock=True, mock_seed=42)
    round1 = client.fetch_mock_markets()
    round2 = client.fetch_mock_markets()
    round3 = client.fetch_mock_markets()

    check("首轮生成基础盘", len(round1) >= 6, f"n={len(round1)}")
    check("每轮不缩水", len(round3) >= len(round2) >= len(round1),
          f"{len(round1)}->{len(round2)}->{len(round3)}")
    check("condition_id 唯一", len({m.condition_id for m in round3}) == len(round3))

    async def fetch_once():
        return await client.fetch_weather_markets()

    markets = asyncio.run(fetch_once())
    check("fetch_weather_markets 返回非空", len(markets) > 0)
    all_valid = all(m.end_date_utc is not None and m.token_id for m in markets)
    check("所有市场含 token/截止时间", all_valid)


# ----------------------------------------------------------------
# 2b. P0-GAMMA-001 修复
# ----------------------------------------------------------------

def _gamma_raw(
    condition_id: str = "gamma-1",
    outcome_prices='["0.55", "0.45"]',
    outcomes=("Yes", "No"),
    clob_token_ids=("YES-1", "NO-1"),
):
    """构造 Gamma 形状的 raw dict；字段可传 JSON 字符串或 list。"""
    raw = {
        "conditionId": condition_id,
        "clobTokenIds": clob_token_ids,
        "outcomes": outcomes,
        "endDate": "2099-01-01T00:00:00Z",
    }
    if outcome_prices is not None:
        raw["outcomePrices"] = outcome_prices
    return raw


def test_p0_gamma_001():
    print("\n== 2b. P0-GAMMA-001 修复 ==")

    # --- _parse_prices ---
    check("_parse_prices list", _parse_prices(["0.55", "0.45"]) == [0.55, 0.45])
    check("_parse_prices JSON 字符串",
          _parse_prices('["0.55", "0.45"]') == [0.55, 0.45])
    check("_parse_prices 百分比",
          _parse_prices('["55", "45"]') == [0.55, 0.45])
    check("_parse_prices None", _parse_prices(None) == [])
    check("_parse_prices 空 list", _parse_prices([]) == [])
    check("_parse_prices 空字符串", _parse_prices("") == [])

    for label, raw in (
        ("bad json", "bad json"),
        ("bad item", ["abc"]),
        ("non-finite", ["nan"]),
    ):
        try:
            _parse_prices(raw)
            check(f"_parse_prices {label} raise", False, "未抛异常")
        except ValueError:
            check(f"_parse_prices {label} raise", True)

    parsed = _parse_prices('["0.55", "0.45"]')
    check("JSON 字符串恰好 2 个值", len(parsed) == 2, f"n={len(parsed)}")

    # --- from_gamma 真实 Gamma 形状（字段本身是 JSON 字符串）---
    m = MarketInfo.from_gamma(_gamma_raw(
        clob_token_ids='["YES-1", "NO-1"]',
        outcomes='["Yes", "No"]',
    ))
    check("from_gamma JSON 字符串 tokens",
          m.yes_token_id == "YES-1" and m.no_token_id == "NO-1")
    check("from_gamma JSON 字符串 outcomes", m.outcomes == ["Yes", "No"],
          str(m.outcomes))
    check("from_gamma JSON 字符串 prices", m.outcome_prices == [0.55, 0.45],
          str(m.outcome_prices))
    check("from_gamma 真实盘 is_mock False", m.is_mock is False)

    # 缺 outcomePrices -> raise，消息含 condition_id
    try:
        MarketInfo.from_gamma(_gamma_raw(
            condition_id="missing-1", outcome_prices=None,
        ))
        check("from_gamma 缺 prices raise", False, "未抛异常")
    except ValueError as e:
        check("from_gamma 缺 prices raise", "missing-1" in str(e), str(e))

    # 16 个垃圾值 -> raise（长度校验）
    try:
        MarketInfo.from_gamma(_gamma_raw(outcome_prices=["0.5"] * 16))
        check("from_gamma 16 prices raise", False, "未抛异常")
    except ValueError:
        check("from_gamma 16 prices raise", True)

    # --- 客户端 fail-closed ---
    async def boom():
        raise RuntimeError("network down")

    async def empty():
        return []

    async def run_client(env_value, fetch_impl, **kwargs):
        old = os.environ.get("ALLOW_MOCK_FALLBACK")
        if env_value is None:
            os.environ.pop("ALLOW_MOCK_FALLBACK", None)
        else:
            os.environ["ALLOW_MOCK_FALLBACK"] = env_value
        try:
            client = GammaClient(**kwargs)
            client._fetch_from_gamma = fetch_impl
            try:
                return await client.fetch_weather_markets(), None
            except Exception as exc:
                return None, exc
        finally:
            if old is None:
                os.environ.pop("ALLOW_MOCK_FALLBACK", None)
            else:
                os.environ["ALLOW_MOCK_FALLBACK"] = old

    markets, err = asyncio.run(run_client(None, boom))
    check("默认无 env + API 异常 -> GammaUnavailableError",
          isinstance(err, GammaUnavailableError), repr(err))
    markets, err = asyncio.run(run_client(None, empty))
    check("默认无 env + 空列表 -> GammaUnavailableError",
          isinstance(err, GammaUnavailableError), repr(err))

    markets, err = asyncio.run(run_client("1", boom))
    check("ALLOW_MOCK_FALLBACK=1 + 异常 -> mock",
          err is None and markets and all(x.is_mock for x in markets),
          repr(err))
    markets, err = asyncio.run(run_client("YES", empty))
    check("ALLOW_MOCK_FALLBACK=YES + 空列表 -> mock",
          err is None and markets and all(x.is_mock for x in markets),
          repr(err))

    # 降级日志必须明确写「mock 假数据」
    from unittest.mock import patch
    import market_discovery.gamma_client as gc
    old = os.environ.get("ALLOW_MOCK_FALLBACK")
    os.environ["ALLOW_MOCK_FALLBACK"] = "1"
    try:
        client = GammaClient(mock_seed=7)
        client._fetch_from_gamma = boom
        with patch.object(gc.logger, "error") as log_error:
            markets = asyncio.run(client.fetch_weather_markets())
        logged = " ".join(
            str(a) for call in log_error.call_args_list for a in call.args
        )
        check("降级日志含「mock 假数据」", "mock 假数据" in logged, logged)
    finally:
        if old is None:
            os.environ.pop("ALLOW_MOCK_FALLBACK", None)
        else:
            os.environ["ALLOW_MOCK_FALLBACK"] = old

    # force_mock=True 不得触网
    async def must_not_call():
        raise AssertionError("force_mock 不应触网")

    client = GammaClient(force_mock=True, mock_seed=7)
    client._fetch_from_gamma = must_not_call
    markets = asyncio.run(client.fetch_weather_markets())
    check("force_mock=True 直接 mock",
          bool(markets) and all(x.is_mock for x in markets))

    # --- is_mock 持久化 ---
    d = markets[0].to_dict()
    restored = MarketInfo.from_dict(d)
    check("is_mock to_dict/from_dict 往返", restored.is_mock is True)


# ----------------------------------------------------------------
# 3. 注册表
# ----------------------------------------------------------------

def test_registry():
    print("\n== 3. MarketRegistry 增量去重 ==")
    with tempfile.TemporaryDirectory() as tmp:
        path = os.path.join(tmp, "registry.json")
        reg = MarketRegistry(path)
        check("空注册表计数 0", reg.count() == 0)

        # 首轮: 3 个新盘
        ms = [
            MarketInfo(condition_id=f"a{i}", yes_token_id=f"t{i}", no_token_id=f"t{i}-no",
                       question=f"Will it rain in City{i} on 08-1{i}?",
                       end_date_utc=9999999999.0)
            for i in range(3)
        ]
        new1 = reg.diff(ms)
        check("首轮发现 3 个新盘", len(new1) == 3, f"n={len(new1)}")
        check("注册表计数 3", reg.count() == 3)

        # 二轮: 2 个重复 + 1 个新
        ms2 = ms[:2] + [
            MarketInfo(condition_id="new1", yes_token_id="tn", no_token_id="tn-no",
                       question="Will it snow in Denver on 08-20?",
                       end_date_utc=9999999999.0)
        ]
        new2 = reg.diff(ms2)
        check("二轮只发现 1 个新盘", len(new2) == 1 and new2[0].condition_id == "new1",
              f"n={len(new2)}")
        check("注册表计数 4", reg.count() == 4)

        # 持久化: 重新加载
        reg2 = MarketRegistry(path)
        check("重载后计数一致", reg2.count() == 4)
        check("重载后 last_scan 存在", reg2.last_scan_utc is not None)

        # 已见市场刷新 last_seen
        first_seen = reg._markets["a0"]["first_seen_utc"]
        reg.diff([ms[0]])
        check("first_seen 不变", reg._markets["a0"]["first_seen_utc"] == first_seen)
        check("last_seen 更新", reg._markets["a0"]["last_seen_utc"] >= first_seen)

        # 摘要
        s = reg.summary()
        check("摘要 total=4", s["total"] == 4, str(s))


# ----------------------------------------------------------------
# 4. 扫描器
# ----------------------------------------------------------------

async def _run_scanner_twice():
    with tempfile.TemporaryDirectory() as tmp:
        path = os.path.join(tmp, "registry.json")
        client = GammaClient(force_mock=True, mock_seed=7)
        scanner = MarketScanner(
            interval_seconds=600, registry_path=path, client=client,
            whitelist=set(),  # N1-3: 空集合 fail-safe 放行全部，保持本用例原有语义
        )
        new1 = await scanner.scan_once()
        new2 = await scanner.scan_once()
        return new1, new2, scanner


def test_scanner():
    print("\n== 4. MarketScanner ==")
    new1, new2, scanner = asyncio.run(_run_scanner_twice())
    check("首次扫描发现新盘", len(new1) >= 6, f"n={len(new1)}")
    check("累计扫描 2 次", scanner.scan_count == 2)
    check("注册表非空", scanner.registry.count() >= 6)
    # 第二次扫描也可能出现 mock 新增盘，但绝不减少
    check("二扫无缩水", scanner.registry.count() >= len(new1))

    # 常驻循环节流: 间隔 0.1s, 跑 2 次后停止
    async def loop_test():
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "r.json")
            client = GammaClient(force_mock=True, mock_seed=1)
            scanner = MarketScanner(
                interval_seconds=0.05, registry_path=path, client=client,
                whitelist=set(),  # N1-3: 空集合 fail-safe 放行全部，保持本用例原有语义
            )
            seen = []

            async def cb(new_mkts):
                seen.extend(new_mkts)

            task = asyncio.create_task(scanner.start(on_new_markets=cb))
            await asyncio.sleep(0.13)  # 约 2 次扫描
            scanner.stop()
            await asyncio.wait_for(task, timeout=2)
            return scanner, seen

    scanner2, seen = asyncio.run(loop_test())
    check("常驻循环运行多轮", scanner2.scan_count >= 2, f"scan={scanner2.scan_count}")
    check("回调触发新盘", len(seen) >= 6, f"seen={len(seen)}")
    check("stop 后循环退出", not scanner2.is_running)


# ----------------------------------------------------------------
# 4b. N1-3 城市白名单过滤
# ----------------------------------------------------------------

class _StaticClient:
    """固定返回给定天气盘的测试替身，避免依赖 mock 随机轮次。"""

    def __init__(self, markets):
        self._markets = list(markets)

    async def fetch_weather_markets(self):
        return list(self._markets)


def _mk_market(city: str, cid: str) -> MarketInfo:
    """显式指定 location，隔离 extract_location 与本用例要测的过滤逻辑。"""
    return MarketInfo(
        condition_id=cid, yes_token_id=f"{cid}-yes", no_token_id=f"{cid}-no",
        question=f"Will it rain in {city} on 08-11?",
        end_date_utc=9999999999.0, location=city,
    )


_WHITELIST_MARKETS = [
    _mk_market("Beijing", "in-cn"),
    _mk_market("New York", "in-us"),
    _mk_market("Berlin", "out-eu"),
    _mk_market("Houston", "out-us"),
]


def _scan_with(whitelist):
    with tempfile.TemporaryDirectory() as tmp:
        scanner = MarketScanner(
            registry_path=os.path.join(tmp, "registry.json"),
            client=_StaticClient(_WHITELIST_MARKETS),
            whitelist=whitelist,
        )
        new = asyncio.run(scanner.scan_once())
        return new, scanner.registry


def test_whitelist_keeps_only_allowed_cities():
    print("\n== 4b. 白名单内/外城市 ==")
    new, registry = _scan_with({"beijing", "newyork"})
    # scan_once 返回值即后续回调的输入：白名单外盘不得触发回调
    assert {m.condition_id for m in new} == {"in-cn", "in-us"}
    assert {m.location for m in new} == {"Beijing", "New York"}
    assert registry.count() == 2
    assert "out-eu" not in registry._markets
    assert "out-us" not in registry._markets
    check("白名单内 2 城放行、外 2 城过滤", registry.count() == 2)


def test_whitelist_empty_failsafe_allows_all():
    print("\n== 4b. 空白名单 fail-safe ==")
    new, registry = _scan_with(set())
    assert {m.condition_id for m in new} == {"in-cn", "in-us", "out-eu", "out-us"}
    assert registry.count() == 4
    check("空白名单放行全部 4 个盘", len(new) == 4)


def test_whitelist_default_from_city_registry():
    print("\n== 4b. 默认白名单来自注册表 ==")
    new, registry = _scan_with(None)
    ids = {m.condition_id for m in new}
    assert "in-cn" in ids and "in-us" in ids  # Beijing / New York = enabled
    assert "out-eu" not in ids                 # Berlin 未注册
    assert "out-us" not in ids                 # Houston 未注册 enabled
    assert registry.count() == 2
    check("默认白名单按 enabled 城市过滤", registry.count() == 2)


def test_extract_location_registry_cities():
    print("\n== 4b. extract_location 覆盖注册城市 ==")
    for city in ("Shanghai", "Beijing", "Shenzhen", "Seoul", "Tokyo",
                 "Singapore", "London", "Hong Kong", "San Francisco"):
        got = extract_location(f"Will it rain in {city} on 08-11?")
        assert got == city, f"{city} -> {got}"
    check("注册表中国/亚太/长名城市可被提取", True)


# ----------------------------------------------------------------
# 5. CLI 冒烟
# ----------------------------------------------------------------

def test_cli():
    print("\n== 5. CLI ==")
    import subprocess
    with tempfile.TemporaryDirectory() as tmp:
        path = os.path.join(tmp, "registry.json")
        r1 = subprocess.run(
            [sys.executable, "-m", "market_discovery", "--run-once", "--mock",
             "--registry-path", path],
            capture_output=True, text=True,
        )
        check("CLI --run-once 退出码 0", r1.returncode == 0,
              f"code={r1.returncode} stderr={(r1.stderr or '')[:200]}")
        check("CLI 生成注册表文件", os.path.exists(path))

        r2 = subprocess.run(
            [sys.executable, "-m", "market_discovery", "--status",
             "--registry-path", path],
            capture_output=True, text=True,
        )
        check("CLI --status 退出码 0", r2.returncode == 0,
              f"code={r2.returncode} stderr={(r2.stderr or '')[:200]}")


# ----------------------------------------------------------------
# 6. MarketInfo → MarketSnapshot (第二步: 策略引擎接入)
# ----------------------------------------------------------------

def test_market_snapshot():
    print("\n== 6. MarketInfo → MarketSnapshot ==")
    m = MarketInfo(
        condition_id="c1", yes_token_id="t1", no_token_id="t1-no",
        question="Will it rain in New York on 08-11?",
        outcome_prices=[0.55],
        end_date_utc=9999999999.0,
    )
    check("yes_price 从 outcome_prices 解析", abs(m.yes_price - 0.55) < 1e-9,
          str(m.yes_price))
    snap = m.to_market_snapshot()
    check("快照含 token_id", snap["token_id"] == "t1")
    check("快照 yes/no 互补", abs((snap["yes_price"] + snap["no_price"]) - 1.0) < 1e-9,
          str(snap))
    check("快照含成交量", snap["market_volume"] == m.volume)

    # 无价格时默认 0.5
    m2 = MarketInfo(condition_id="c2", yes_token_id="t2", no_token_id="t2-no",
                    question="Will it snow in Denver on 08-13?",
                    end_date_utc=9999999999.0)
    check("无价格默认 0.5", abs(m2.yes_price - 0.5) < 1e-9, str(m2.yes_price))

    # from_dict 往返（registry 持久化兼容）
    d = m.to_dict()
    m3 = MarketInfo.from_dict(d)
    check("from_dict 往返 condition_id", m3.condition_id == "c1")
    check("from_dict 往返 event_type", m3.event_type == "rain")
    check("from_dict 往返 prices", m3.outcome_prices == [0.55])


# ----------------------------------------------------------------
# 7. pipeline market_mode='registry' (第二步: 真实市场模式)
# ----------------------------------------------------------------

def test_pipeline_registry():
    print("\n== 7. pipeline market_mode='registry' ==")
    import tempfile as _tf

    forecast_file = "data/raw/noaa_NewYork_20260729T130543Z.json"
    if not os.path.exists(forecast_file):
        print("  [SKIP] 无气象预报文件，跳过")
        return

    with _tf.TemporaryDirectory() as tmp:
        reg_path = os.path.join(tmp, "registry.json")
        reg = MarketRegistry(reg_path)
        new = reg.diff([
            MarketInfo(condition_id="ny-rain-1", yes_token_id="real-token-ny", no_token_id="real-token-ny-no",
                       question="Will it rain in New York on 08-11?",
                       outcome_prices=[0.55],
                       end_date_utc=9999999999.0),
        ])
        check("注册表预置 1 个市场", len(new) == 1)

        import strategy_engine.models as se_models

        async def run_pipe2():
            from strategy_engine.config import StrategyConfig
            from strategy_engine.pipeline import StrategyPipeline
            config = StrategyConfig()
            config.tracker_storage_path = os.path.join(tmp, "tracker")
            config.signal_output_path = os.path.join(tmp, "signals")
            pipeline = StrategyPipeline(config)
            markets = pipeline._load_registry_markets(
                pipeline._load_forecasts([forecast_file]),
                [se_models.EventType("rain")],
                reg_path,
            )
            signals = await pipeline.run(
                forecast_files=[forecast_file],
                event_types=["rain"],
                market_mode="registry",
                registry_path=reg_path,
                output_signals=False,
            )
            return pipeline, markets, signals

        pipeline, markets, signals = asyncio.run(run_pipe2())
        check("registry 模式加载 1 个市场", len(markets) == 1, f"n={len(markets)}")
        if markets:
            check("匹配到真实 token_id", markets[0].token_id == "real-token-ny",
                  markets[0].token_id)
            check("市场价来自注册表", abs(markets[0].yes_price - 0.55) < 1e-9,
                  str(markets[0].yes_price))
        check("run 执行不抛错且返回 list", isinstance(signals, list))


# ----------------------------------------------------------------
# 8. MarketSignalBridge 闭环 (第二步: 新盘 → 策略信号)
# ----------------------------------------------------------------

def test_bridge():
    print("\n== 8. MarketSignalBridge 闭环 ==")
    forecast_file = "data/raw/noaa_NewYork_20260729T130543Z.json"
    if not os.path.exists(forecast_file):
        print("  [SKIP] 无气象预报文件，跳过")
        return

    import tempfile as _tf

    with _tf.TemporaryDirectory() as tmp:
        from market_discovery.bridge import MarketSignalBridge
        bridge = MarketSignalBridge(
            forecast_dir="data/raw",
            signal_dir=os.path.join(tmp, "signals"),
            registry_path=os.path.join(tmp, "registry.json"),
        )
        market = MarketInfo(
            condition_id="ny-rain-2", yes_token_id="real-token-ny2", no_token_id="real-token-ny2-no",
            question="Will it rain in New York on 08-12?",
            outcome_prices=[0.58],
            end_date_utc=9999999999.0,
        )

        # 预报匹配
        files = bridge.find_forecast_files(market)
        check("预报匹配 NewYork 文件", len(files) >= 1,
              f"matched={[os.path.basename(f) for f in files]}")

        # 评估
        signals = asyncio.run(bridge.evaluate_market(market))
        check("评估返回 list", isinstance(signals, list))
        s = bridge.summary()
        check("评估计数 1", s["evaluated_markets"] == 1, str(s))
        for sig in signals:
            check("信号带 condition_id", sig.metadata.get("condition_id") == "ny-rain-2")

        # 不匹配城市 → 无预报 → 跳过不崩
        miami = MarketInfo(
            condition_id="mia-rain-1", yes_token_id="t-mia", no_token_id="t-mia-no",
            question="Will it rain in Miami on 08-15?",
            outcome_prices=[0.5],
            end_date_utc=9999999999.0,
        )
        files2 = bridge.find_forecast_files(miami)
        check("无匹配城市预报为空", files2 == [], f"matched={files2}")


def main():
    print("market_discovery 测试开始")
    test_models()
    test_p0_yes_no_tokens()
    test_gamma_mock()
    test_p0_gamma_001()
    test_registry()
    test_scanner()
    test_whitelist_keeps_only_allowed_cities()
    test_whitelist_empty_failsafe_allows_all()
    test_whitelist_default_from_city_registry()
    test_extract_location_registry_cities()
    test_cli()
    test_market_snapshot()
    test_pipeline_registry()
    test_bridge()
    print(f"\n结果: {PASS} 通过, {FAIL} 失败")
    return 1 if FAIL else 0


if __name__ == "__main__":
    sys.exit(main())
