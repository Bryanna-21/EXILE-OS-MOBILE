"""EXILE Store catalog loader and hardware-aware filter."""
from __future__ import annotations

import json
from pathlib import Path
from typing import Any

REQUIRED_FIELDS = ("id", "name", "summary", "category", "version", "runtime", "arches", "source", "sha256")
VALID_RUNTIMES = {"native", "android", "windows", "linux"}


def load_catalog(path: str | Path) -> dict[str, Any]:
    data = json.loads(Path(path).read_text(encoding="utf-8"))
    if data.get("schema_version") != 1 or not isinstance(data.get("apps"), list):
        raise ValueError("invalid EXILE Store catalog schema")
    for app in data["apps"]:
        missing = [k for k in REQUIRED_FIELDS if k not in app]
        if missing:
            raise ValueError(f"{app.get('id', '<unknown>')} missing fields: {missing}")
        if app["runtime"] not in VALID_RUNTIMES:
            raise ValueError(f"{app['id']} has unsupported runtime: {app['runtime']}")
        if not isinstance(app["arches"], list) or not app["arches"]:
            raise ValueError(f"{app['id']} must declare at least one target arch")
    return data


def filter_for_device(
    catalog: dict[str, Any],
    arch: str,
    android_ready: bool = False,
    windows_layer: str = "unavailable",
) -> list[dict[str, Any]]:
    result = []
    for app in catalog["apps"]:
        if arch not in app["arches"]:
            continue
        if app["runtime"] == "android" and not android_ready:
            continue
        if app["runtime"] == "windows" and windows_layer in ("unavailable", "unsupported"):
            continue
        result.append(app)
    return result
