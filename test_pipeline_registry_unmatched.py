"""P1-PIPELINE-001 回归测试：registry 模式「未匹配城市 → 占位快照 0.5」分支。

背景
----
`strategy_engine/pipeline.py` 在 registry 模式下，当注册表中找不到与预报城市
匹配的市场时，会走「占位快照」分支（token_id = ``unmatched_<loc>``，
yes_price = no_price = 0.5），保证与策略 ``evaluate_batch`` 的 zip 对齐。

该分支原本必然抛 ``NameError``：模块级定义名为 ``__normalize_location_safe``
（双下划线），而 `:1085` / `:1109` 两处调用点以 ``_normalize_location_safe``
（单下划线）调用 → 模块全局查找失败。

本文件覆盖
----------
1. ``_load_registry_markets``（单源分支）未匹配城市 → 占位 0.5 快照；
2. ``_load_registry_markets_multi``（多源分支）未匹配城市 → 占位 0.5 快照；
3. 端到端 ``run(market_mode="registry")`` 对未匹配城市不抛异常；
4. 端到端 ``run_multi_source(market_mode="registry")`` 对未匹配城市不抛异常。

设计约束
--------
* 全部使用**临时目录**内自建的 forecast JSON 与注册表，
  **不依赖** ``data/raw/noaa_NewYork_20260729T130543Z.json``
  （该文件缺失时既有 ``test_market_discovery.test_pipeline_registry`` 会静默 SKIP）；
* 无网络、无凭据、无外部服务；
* 不改动生产代码语义，仅观测行为。
"""

import json
import os
from datetime import datetime, timedelta, timezone

import pytest

from market_discovery.models import MarketInfo
from market_discovery.registry import MarketRegistry
from strategy_engine.config import StrategyConfig
from strategy_engine.models import EventType
from strategy_engine.pipeline import StrategyPipeline


# 未匹配城市（注册表里只有 Berlin，永远匹配不上 Atlantis）
UNMATCHED_CITY = "Atlantis"
UNMATCHED_LOC = "atlantis"  # normalize_location 语义：小写 + 仅保留字母数字
EXPECTED_TOKEN_ID = f"unmatched_{UNMATCHED_LOC}"

# 注册表里已存在的**其它**城市（用于保证索引非空但仍不匹配）
REGISTRY_CITY = "Berlin"


# ----------------------------------------------------------------
# 辅助工具：自建临时 forecast JSON / 临时注册表
# ----------------------------------------------------------------

def _make_forecast_payload(location: str, source: str, precip_prob: float = 0.6) -> dict:
    """构造一份最小可用的 WeatherForecast JSON 载荷。

    预报周期落在 [now, now+24h] 窗口内，保证 ``extract_probability``
    能提取到降水概率（否则 T17-FC-001 fail-closed 会把记录过滤掉）。
    """
    now = datetime.now(timezone.utc)
    periods = []
    for offset_hours in (1, 2, 3):
        valid_time = (now + timedelta(hours=offset_hours)).isoformat().replace("+00:00", "Z")
        periods.append({
            "valid_time": valid_time,
            "valid_time_end": None,
            "temp_c": 20.0,
            "temp_high_c": 22.0,
            "temp_low_c": 18.0,
            "temp_apparent_c": 20.0,
            "precip_prob": precip_prob,
            "precip_amount_mm": 1.0,
            "precip_intensity_mmh": 0.5,
            "precip_type": "rain",
            "wind_speed_kph": 10.0,
            "wind_dir_deg": 180,
            "humidity": 0.6,
            "cloud_cover": 0.5,
            "pressure_hpa": 1013.0,
            "visibility_km": 10.0,
        })
    return {
        "location_name": location,
        "lat": 10.0,
        "lon": 20.0,
        "timezone": "UTC",
        "source": {
            "source": source,
            "issue_time": now.isoformat(),
            "fetch_time": now.isoformat(),
            "raw_endpoint": "offline-test",
        },
        "periods": periods,
        "minutely_intensity_mmh": [],
        "minutely_description": None,
    }


def _write_forecast(tmpdir: str, name: str, location: str, source: str) -> str:
    """把临时 forecast JSON 写到 ``tmpdir`` 并返回路径。"""
    path = os.path.join(tmpdir, name)
    with open(path, "w", encoding="utf-8") as f:
        json.dump(_make_forecast_payload(location, source), f, ensure_ascii=False)
    return path


def _make_registry(tmpdir: str) -> str:
    """建一个只含 Berlin 雨盘的临时注册表（Atlantis 必然匹配不上）。"""
    reg_path = os.path.join(tmpdir, "registry.json")
    reg = MarketRegistry(reg_path)
    reg.diff([
        MarketInfo(
            condition_id="berlin-rain-1",
            yes_token_id="real-token-berlin-yes",
            no_token_id="real-token-berlin-no",
            question="Will it rain in Berlin on 2026-08-11?",
            outcome_prices=[0.55],
            liquidity=100.0,
            end_date_utc=9999999999.0,
        ),
    ])
    return reg_path


def _make_pipeline(tmpdir: str) -> StrategyPipeline:
    """构造隔离的 pipeline（tracker / signals 全部落在临时目录）。"""
    config = StrategyConfig()
    config.tracker_storage_path = os.path.join(tmpdir, "tracker")
    config.signal_output_path = os.path.join(tmpdir, "signals")
    return StrategyPipeline(config)


# ----------------------------------------------------------------
# 1. 单源分支：_load_registry_markets
# ----------------------------------------------------------------

def test_load_registry_markets_unmatched_city_uses_placeholder(tmp_path):
    """单源分支：未匹配城市 → 占位快照（token_id/0.5/0.5），不抛异常。"""
    tmpdir = str(tmp_path)
    reg_path = _make_registry(tmpdir)
    forecast_file = _write_forecast(tmpdir, "noaa_Atlantis.json", UNMATCHED_CITY, "noaa")

    pipeline = _make_pipeline(tmpdir)
    forecasts = pipeline._load_forecasts([forecast_file])
    assert len(forecasts) == 1, "临时 forecast 应能被加载"

    markets = pipeline._load_registry_markets(
        forecasts, [EventType.RAIN], reg_path,
    )

    assert len(markets) == 1
    market = markets[0]
    assert market.token_id == EXPECTED_TOKEN_ID
    assert market.yes_price == 0.5
    assert market.no_price == 0.5


# ----------------------------------------------------------------
# 2. 多源分支：_load_registry_markets_multi
# ----------------------------------------------------------------

def test_load_registry_markets_multi_unmatched_city_uses_placeholder(tmp_path):
    """多源分支：未匹配城市 → 占位快照（token_id/0.5/0.5），不抛异常。"""
    tmpdir = str(tmp_path)
    reg_path = _make_registry(tmpdir)
    f_noaa = _write_forecast(tmpdir, "noaa_Atlantis.json", UNMATCHED_CITY, "noaa")
    f_caiyun = _write_forecast(tmpdir, "caiyun_Atlantis.json", UNMATCHED_CITY, "caiyun")

    pipeline = _make_pipeline(tmpdir)
    group = pipeline._load_forecasts([f_noaa, f_caiyun])
    assert len(group) == 2, "多源组应加载到 2 份预报"

    markets = pipeline._load_registry_markets_multi(
        [[group[0], group[1]]], [EventType.RAIN], reg_path,
    )

    assert len(markets) == 1
    market = markets[0]
    assert market.token_id == EXPECTED_TOKEN_ID
    assert market.yes_price == 0.5
    assert market.no_price == 0.5


# ----------------------------------------------------------------
# 3. 端到端：run(market_mode="registry")
# ----------------------------------------------------------------

async def test_run_registry_mode_unmatched_city_does_not_raise(tmp_path):
    """端到端：registry 模式跑未匹配城市不抛异常。"""
    tmpdir = str(tmp_path)
    reg_path = _make_registry(tmpdir)
    forecast_file = _write_forecast(tmpdir, "noaa_Atlantis.json", UNMATCHED_CITY, "noaa")

    pipeline = _make_pipeline(tmpdir)
    signals = await pipeline.run(
        forecast_files=[forecast_file],
        event_types=["rain"],
        market_mode="registry",
        registry_path=reg_path,
        output_signals=False,
    )

    assert isinstance(signals, list)


async def test_run_multi_source_registry_mode_unmatched_city_does_not_raise(tmp_path):
    """端到端：多源 registry 模式跑未匹配城市不抛异常。"""
    tmpdir = str(tmp_path)
    reg_path = _make_registry(tmpdir)
    f_noaa = _write_forecast(tmpdir, "noaa_Atlantis.json", UNMATCHED_CITY, "noaa")
    f_caiyun = _write_forecast(tmpdir, "caiyun_Atlantis.json", UNMATCHED_CITY, "caiyun")

    pipeline = _make_pipeline(tmpdir)
    signals = await pipeline.run_multi_source(
        multi_forecast_files=[[f_noaa, f_caiyun]],
        event_types=["rain"],
        market_mode="registry",
        registry_path=reg_path,
        output_signals=False,
    )

    assert isinstance(signals, list)
