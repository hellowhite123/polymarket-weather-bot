"""天气接入管线城市路由（N1-2）测试。

覆盖:
  1. PipelineConfig / default_enabled_locations() 默认 10 个 enabled 城市，不含 Tier-2
  2. 美国城市只路由 noaa（open_meteo 为声明性兜底，不产任务）
  3. 中国城市（Beijing / Shanghai）只路由 caiyun
  4. 未知城市（Paris / Atlantis）路由为空、不产任务
  5. 城市注册表不可用（文件缺失 / IO / 格式错误）时降级为全启用源
  6. open_meteo 声明性兜底不产任务；default_enabled_locations() 缺表兜底 NYC/Beijing

纯离线 mock：不创建真实 HTTP 会话、不联网、不落盘、不创建真实 session。
"""
from __future__ import annotations

import asyncio
import os
import sys

import pytest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from strategy_engine import city_registry as cr
from weather_data_ingestion.config import (
    Location,
    PipelineConfig,
    default_enabled_locations,
)
from weather_data_ingestion.pipeline import (
    IngestionPipeline,
    _DECLARATIVE_FALLBACK_SOURCES,
)
from weather_data_ingestion.sources import (
    CaiyunDataSource,
    ECMWFDataSource,
    JMADataSource,
    NOAADataSource,
)

TIER2_CITIES = ("Seoul", "Tokyo", "Singapore", "London", "Hong Kong")
SOURCE_CLASSES = (NOAADataSource, CaiyunDataSource, ECMWFDataSource, JMADataSource)


def _make_pipeline():
    """最小轻量实例：只注入未初始化的数据源替身（保留真实 SOURCE_NAME）。"""
    pipeline = IngestionPipeline.__new__(IngestionPipeline)
    pipeline._sources = [object.__new__(cls) for cls in SOURCE_CLASSES]
    return pipeline


def _loc(name: str) -> Location:
    return Location(name=name, lat=0.0, lon=0.0, timezone="UTC")


# ----------------------------------------------------------------
# 1. 默认城市来自注册表 enabled（10 城，不含 Tier-2）
# ----------------------------------------------------------------

def test_default_config_uses_registry_enabled_cities_only():
    cfg = PipelineConfig()
    names = [loc.name for loc in cfg.locations]
    assert len(names) == 10
    assert len(set(names)) == 10

    enabled = cr.enabled_cities()
    assert len(enabled) == 10
    assert set(names) == {c.name for c in enabled}
    assert all(not loc_name in TIER2_CITIES for loc_name in names)
    assert "New York" in names and "Beijing" in names and "Shanghai" in names

    # 默认配置与函数同源，坐标/时区原样透传
    func_locs = default_enabled_locations()
    assert [loc.name for loc in func_locs] == names
    by_name = {c.name: c for c in enabled}
    for loc in func_locs:
        city = by_name[loc.name]
        assert (loc.lat, loc.lon, loc.timezone) == (city.lat, city.lon, city.timezone)


# ----------------------------------------------------------------
# 2. 美国城市 -> 只路由 noaa
# ----------------------------------------------------------------

def test_us_city_routes_to_noaa_only():
    pipeline = _make_pipeline()
    selected = pipeline._sources_for_city(
        Location("New York", 40.7128, -74.006, "America/New_York")
    )
    names = [source.SOURCE_NAME for source in selected]
    assert names == ["noaa"]
    assert "open_meteo" not in names


# ----------------------------------------------------------------
# 3. 中国城市 -> 只路由 caiyun
# ----------------------------------------------------------------

@pytest.mark.parametrize(
    "loc",
    [
        Location("Beijing", 39.9042, 116.4074, "Asia/Shanghai"),
        Location("Shanghai", 31.2304, 121.4737, "Asia/Shanghai"),
    ],
)
def test_cn_city_routes_to_caiyun_only(loc):
    pipeline = _make_pipeline()
    names = [source.SOURCE_NAME for source in pipeline._sources_for_city(loc)]
    assert names == ["caiyun"]
    assert "noaa" not in names
    assert "open_meteo" not in names


# ----------------------------------------------------------------
# 4. 未知城市 -> 空路由、不产任务
# ----------------------------------------------------------------

@pytest.mark.parametrize("city", ["Paris", "Atlantis"])
def test_unknown_city_routes_empty(city):
    pipeline = _make_pipeline()
    assert pipeline._sources_for_city(_loc(city)) == []


def test_unknown_city_run_creates_no_tasks(monkeypatch):
    pipeline = _make_pipeline()
    calls = []

    async def _no_init():
        return None

    async def _record(source, location):
        calls.append((source.SOURCE_NAME, location.name))
        return None

    monkeypatch.setattr(pipeline, "_init", _no_init)
    monkeypatch.setattr(pipeline, "_fetch_and_clean", _record)

    forecasts = asyncio.run(
        pipeline.run(locations=[_loc("Atlantis")], save_to_disk=False)
    )
    assert forecasts == []
    assert calls == []


# ----------------------------------------------------------------
# 5. 注册表不可用 -> 降级为全启用源
# ----------------------------------------------------------------

@pytest.mark.parametrize(
    "exc",
    [FileNotFoundError("cities.json 缺失"), OSError("读取失败"), ValueError("格式错误")],
)
def test_registry_unavailable_falls_back_to_all_enabled_sources(monkeypatch, exc):
    pipeline = _make_pipeline()

    def _boom(city_name, *args, **kwargs):
        raise exc

    monkeypatch.setattr(cr, "sources_for", _boom)
    selected = pipeline._sources_for_city(
        Location("New York", 40.7128, -74.006, "America/New_York")
    )
    assert [source.SOURCE_NAME for source in selected] == [
        "noaa", "caiyun", "ecmwf", "jma",
    ]


# ----------------------------------------------------------------
# 6. open_meteo 声明性兜底不产任务；缺表兜底 NYC/Beijing
# ----------------------------------------------------------------

def test_open_meteo_declarative_fallback_creates_no_task():
    assert "open_meteo" in _DECLARATIVE_FALLBACK_SOURCES
    pipeline = _make_pipeline()

    # 仅路由 open_meteo（Tier-2 Singapore 配置）-> 无采集任务
    singapore = Location("Singapore", 1.3521, 103.8198, "Asia/Singapore")
    assert pipeline._sources_for_city(singapore) == []

    # 路由含 noaa + open_meteo -> open_meteo 不产任务，只保留 noaa
    new_york = Location("New York", 40.7128, -74.006, "America/New_York")
    assert [s.SOURCE_NAME for s in pipeline._sources_for_city(new_york)] == ["noaa"]


def test_run_builds_tasks_by_regional_routing(monkeypatch):
    pipeline = _make_pipeline()
    calls = []

    async def _no_init():
        return None

    async def _record(source, location):
        calls.append((source.SOURCE_NAME, location.name))
        return None

    monkeypatch.setattr(pipeline, "_init", _no_init)
    monkeypatch.setattr(pipeline, "_fetch_and_clean", _record)

    locations = [
        Location("New York", 40.7128, -74.006, "America/New_York"),
        Location("Beijing", 39.9042, 116.4074, "Asia/Shanghai"),
        Location("Shanghai", 31.2304, 121.4737, "Asia/Shanghai"),
        Location("Atlantis", 0.0, 0.0, "UTC"),
    ]
    result = asyncio.run(pipeline.run(locations=locations, save_to_disk=False))
    assert result == []
    # 每城仅路由源生成任务：无跨域任务、无 open_meteo 任务、未知城市零任务
    assert calls == [
        ("noaa", "New York"),
        ("caiyun", "Beijing"),
        ("caiyun", "Shanghai"),
    ]


def test_default_enabled_locations_falls_back_when_registry_missing(monkeypatch):
    def _boom(*args, **kwargs):
        raise FileNotFoundError("cities.json 缺失")

    monkeypatch.setattr(cr, "enabled_cities", _boom)
    locs = default_enabled_locations()
    assert [loc.name for loc in locs] == ["New York", "Beijing"]
    assert locs[0].timezone == "America/New_York"
    assert locs[1].timezone == "Asia/Shanghai"

    # PipelineConfig 默认路径走同一兜底
    cfg = PipelineConfig()
    assert [loc.name for loc in cfg.locations] == ["New York", "Beijing"]


if __name__ == "__main__":
    raise SystemExit(pytest.main([__file__, "-q"]))
