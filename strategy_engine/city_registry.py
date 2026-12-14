"""城市白名单与数据源地域路由注册表（N1-1）。

单一权威源：``config/cities.json``。

职责边界：
- 只负责城市白名单、时区、数据源路由与启用状态；
- **不负责结算站点**。Polymarket 的 settle station（KLGA/ZSPD 等）
  必须在市场层按 ``resolutionSource`` 解析，不能用城市默认坐标代替。

本模块刻意不 import ``market_discovery``，避免未来 scanner 反向依赖时
形成循环导入；``_normalize_name`` 与
``market_discovery.models.normalize_location`` 保持同一算法。
"""
from __future__ import annotations

import json
import logging
from dataclasses import dataclass
from pathlib import Path
from typing import Iterable, List, Optional, Sequence, Set, Union
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

logger = logging.getLogger(__name__)

_REPO_ROOT = Path(__file__).resolve().parents[1]
DEFAULT_CITIES_PATH = _REPO_ROOT / "config" / "cities.json"

ALLOWED_SOURCES = frozenset({"noaa", "caiyun", "ecmwf", "jma", "open_meteo"})
SUPPORTED_TIERS = frozenset({1, 2})


@dataclass(frozen=True)
class CityConfig:
    """一个城市的采集/路由配置。"""

    name: str
    lat: float
    lon: float
    timezone: str
    sources: tuple[str, ...]
    tier: int
    enabled: bool

    def to_dict(self) -> dict:
        return {
            "name": self.name,
            "lat": self.lat,
            "lon": self.lon,
            "timezone": self.timezone,
            "sources": list(self.sources),
            "tier": self.tier,
            "enabled": self.enabled,
        }


def _normalize_name(name: str) -> str:
    """与 market_discovery.models.normalize_location 相同的归一化。"""
    return "".join(ch for ch in name.lower() if ch.isalnum())


def _require_number(value: object, field: str, index: int) -> float:
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise ValueError(f"cities[{index}].{field} 必须是数字")
    return float(value)


def _parse_city(raw: object, index: int) -> CityConfig:
    if not isinstance(raw, dict):
        raise ValueError(f"cities[{index}] 必须是对象")

    name = raw.get("name")
    if not isinstance(name, str) or not name.strip():
        raise ValueError(f"cities[{index}].name 必须是非空字符串")
    name = name.strip()

    lat = _require_number(raw.get("lat"), "lat", index)
    lon = _require_number(raw.get("lon"), "lon", index)
    if not -90.0 <= lat <= 90.0:
        raise ValueError(f"cities[{index}].lat 超出 [-90, 90]")
    if not -180.0 <= lon <= 180.0:
        raise ValueError(f"cities[{index}].lon 超出 [-180, 180]")

    timezone = raw.get("timezone")
    if not isinstance(timezone, str) or not timezone.strip():
        raise ValueError(f"cities[{index}].timezone 必须是非空字符串")
    timezone = timezone.strip()
    try:
        ZoneInfo(timezone)
    except (ZoneInfoNotFoundError, ValueError) as exc:
        raise ValueError(f"cities[{index}].timezone 无效: {timezone!r}") from exc

    sources_raw = raw.get("sources")
    if not isinstance(sources_raw, list) or not sources_raw:
        raise ValueError(f"cities[{index}].sources 必须是非空数组")
    sources: List[str] = []
    for source in sources_raw:
        if not isinstance(source, str) or not source.strip():
            raise ValueError(f"cities[{index}].sources 含非字符串项")
        source = source.strip().lower()
        if source not in ALLOWED_SOURCES:
            raise ValueError(f"cities[{index}].sources 含未知源: {source!r}")
        if source not in sources:
            sources.append(source)

    tier = raw.get("tier")
    if isinstance(tier, bool) or not isinstance(tier, int) or tier not in SUPPORTED_TIERS:
        raise ValueError(f"cities[{index}].tier 必须是 1 或 2")

    enabled = raw.get("enabled")
    if not isinstance(enabled, bool):
        raise ValueError(f"cities[{index}].enabled 必须是布尔值")

    return CityConfig(
        name=name,
        lat=lat,
        lon=lon,
        timezone=timezone,
        sources=tuple(sources),
        tier=tier,
        enabled=enabled,
    )


def load_cities(path: Optional[Union[str, Path]] = None) -> List[CityConfig]:
    """加载城市注册表。

    相对路径按仓库根目录解析；默认 ``config/cities.json``。
    """
    file_path = Path(path) if path is not None else DEFAULT_CITIES_PATH
    if not file_path.is_absolute():
        file_path = _REPO_ROOT / file_path
    if not file_path.exists():
        raise FileNotFoundError(f"城市注册表不存在: {file_path}")

    try:
        data = json.loads(file_path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        raise ValueError(f"城市注册表 JSON 解析失败: {file_path}: {exc}") from exc

    if isinstance(data, list):
        version = 1
        raw_cities = data
    elif isinstance(data, dict):
        version = data.get("version", 1)
        raw_cities = data.get("cities")
    else:
        raise ValueError(f"城市注册表顶层必须是对象或数组: {file_path}")

    if version != 1:
        raise ValueError(f"不支持的城市注册表版本: {version!r}")
    if not isinstance(raw_cities, list) or not raw_cities:
        raise ValueError("城市注册表 cities 必须是非空数组")

    cities = [_parse_city(raw, idx) for idx, raw in enumerate(raw_cities)]

    seen: dict[str, str] = {}
    for city in cities:
        key = _normalize_name(city.name)
        if not key:
            raise ValueError(f"城市名归一化后为空: {city.name!r}")
        if key in seen:
            raise ValueError(f"城市名归一化重复: {seen[key]!r} / {city.name!r}")
        seen[key] = city.name

    return cities


def enabled_cities(path: Optional[Union[str, Path]] = None) -> List[CityConfig]:
    """仅返回 enabled 的城市。"""
    return [city for city in load_cities(path) if city.enabled]


def enabled_location_names_normalized(
    path: Optional[Union[str, Path]] = None,
) -> Set[str]:
    """enabled 城市名归一化集合，供市场发现白名单过滤。"""
    return {_normalize_name(city.name) for city in enabled_cities(path)}


def sources_for(
    city_name: str, path: Optional[Union[str, Path]] = None
) -> List[str]:
    """返回城市的源路由；未知城市返回空列表（不静默套用默认源）。"""
    target = _normalize_name(city_name)
    for city in load_cities(path):
        if _normalize_name(city.name) == target:
            if not city.enabled:
                logger.warning("城市 %s 已注册但 enabled=false，仍返回配置源", city.name)
            return list(city.sources)
    logger.warning("未知城市: %r", city_name)
    return []


def get_city(city_name: str, path: Optional[Union[str, Path]] = None) -> CityConfig:
    """按名称取城市；未知城市抛 KeyError。"""
    target = _normalize_name(city_name)
    for city in load_cities(path):
        if _normalize_name(city.name) == target:
            return city
    raise KeyError(f"未知城市: {city_name!r}")


def is_enabled(city_name: str, path: Optional[Union[str, Path]] = None) -> bool:
    """城市是否已启用；未知城市返回 False。"""
    try:
        return get_city(city_name, path).enabled
    except KeyError:
        return False


def all_city_names(path: Optional[Union[str, Path]] = None) -> List[str]:
    """返回注册表全部城市名（含 Tier-2）。"""
    return [city.name for city in load_cities(path)]


__all__ = [
    "ALLOWED_SOURCES",
    "SUPPORTED_TIERS",
    "DEFAULT_CITIES_PATH",
    "CityConfig",
    "load_cities",
    "enabled_cities",
    "enabled_location_names_normalized",
    "sources_for",
    "get_city",
    "is_enabled",
    "all_city_names",
]
