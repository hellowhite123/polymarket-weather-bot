"""城市注册表（N1-1 / N1-2 / N1-3）测试。

覆盖:
  1. 注册表加载与字段校验
  2. enabled 过滤（Tier-1 10 城 / Tier-2 5 城）
  3. 归一化名与 market_discovery.models.normalize_location 一致
  4. sources_for 地域路由（美国 noaa / 中国 caiyun / Tier-2 / 未知城市）
  5. 归一化查询变体与错误注册表 fail-loud
"""
from __future__ import annotations

import json
import os
import sys

import pytest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from market_discovery.models import normalize_location
from strategy_engine import city_registry as cr

US_CITIES = (
    "New York", "Chicago", "Miami", "Los Angeles",
    "San Francisco", "Seattle", "Atlanta",
)
CN_CITIES = ("Shanghai", "Beijing", "Shenzhen")
TIER2_CITIES = ("Seoul", "Tokyo", "Singapore", "London", "Hong Kong")


def test_load_cities_shape():
    cities = cr.load_cities()
    assert len(cities) == 15
    assert all(isinstance(c, cr.CityConfig) for c in cities)
    assert len({cr._normalize_name(c.name) for c in cities}) == 15
    assert all(-90.0 <= c.lat <= 90.0 and -180.0 <= c.lon <= 180.0 for c in cities)
    assert all(c.sources and set(c.sources) <= cr.ALLOWED_SOURCES for c in cities)
    assert all(c.tier in cr.SUPPORTED_TIERS for c in cities)


def test_enabled_cities_tier1_only():
    enabled = cr.enabled_cities()
    assert len(enabled) == 10
    assert all(c.enabled and c.tier == 1 for c in enabled)
    names = {c.name for c in enabled}
    assert set(US_CITIES) <= names
    assert set(CN_CITIES) <= names
    assert not (set(TIER2_CITIES) & names)
    assert all(not cr.is_enabled(name) for name in TIER2_CITIES)
    assert all(cr.is_enabled(name) for name in US_CITIES + CN_CITIES)


def test_enabled_names_normalized_matches_market_discovery():
    whitelist = cr.enabled_location_names_normalized()
    assert len(whitelist) == 10
    assert "newyork" in whitelist and "shanghai" in whitelist
    assert "sanfrancisco" in whitelist and "hongkong" not in whitelist
    assert all(normalize_location(c.name) in whitelist for c in cr.enabled_cities())
    assert all(
        name not in whitelist
        for name in ("seoul", "tokyo", "singapore", "london", "hongkong", "berlin")
    )


def test_sources_for_us_cities():
    for name in US_CITIES:
        sources = cr.sources_for(name)
        assert "noaa" in sources, name
        assert "caiyun" not in sources, name
        assert "open_meteo" in sources, name  # 声明性兜底标识，不新造源类


def test_sources_for_china_cities():
    for name in CN_CITIES:
        sources = cr.sources_for(name)
        assert "caiyun" in sources, name
        assert "noaa" not in sources, name
        assert "open_meteo" in sources, name


def test_sources_for_tier2_and_unknown():
    # Tier-2 已注册但 enabled=false：仍返回配置源，不过不进 enabled 采集集
    assert "jma" in cr.sources_for("Tokyo")
    assert cr.sources_for("Singapore") == ["open_meteo"]
    assert all(name in cr.all_city_names() for name in TIER2_CITIES)
    # 未知城市返回空，不静默套用默认源
    assert cr.sources_for("Berlin") == []
    assert cr.sources_for("") == []


def test_normalized_lookup_variants():
    assert cr.get_city("new york").name == "New York"
    assert cr.get_city("NEW-YORK").name == "New York"
    assert cr.sources_for("NEW YORK") == cr.sources_for("New York")
    assert cr.is_enabled("bei jing")
    assert cr.get_city("Hong Kong").tier == 2
    assert cr.get_city("Hong Kong").enabled is False


def test_invalid_registry_fails_loudly(tmp_path):
    missing = tmp_path / "nope.json"
    with pytest.raises(FileNotFoundError):
        cr.load_cities(missing)

    bad_json = tmp_path / "bad.json"
    bad_json.write_text("{not json", encoding="utf-8")
    with pytest.raises(ValueError):
        cr.load_cities(bad_json)

    unknown_source = tmp_path / "unknown_source.json"
    unknown_source.write_text(json.dumps({
        "version": 1,
        "cities": [{
            "name": "Test City", "lat": 0.0, "lon": 0.0,
            "timezone": "UTC", "sources": ["mystery"],
            "tier": 1, "enabled": True,
        }],
    }), encoding="utf-8")
    with pytest.raises(ValueError, match="未知源"):
        cr.load_cities(unknown_source)

    duplicate = tmp_path / "duplicate.json"
    duplicate.write_text(json.dumps([
        {"name": "New York", "lat": 0.0, "lon": 0.0, "timezone": "UTC",
         "sources": ["noaa"], "tier": 1, "enabled": True},
        {"name": "NewYork", "lat": 0.0, "lon": 0.0, "timezone": "UTC",
         "sources": ["noaa"], "tier": 1, "enabled": True},
    ]), encoding="utf-8")
    with pytest.raises(ValueError, match="重复"):
        cr.load_cities(duplicate)
