"""EXILE Launcher model and catalog-driven launch descriptor generator."""
from __future__ import annotations

import json
import sys
from pathlib import Path
from typing import Any

DEFAULT_DOCK = ("org.exile.bridgeline", "org.exile.novagram")


def _load_store_catalog_module() -> Any:
    store_src = Path(__file__).resolve().parents[2] / "exile-store" / "src"
    if str(store_src) not in sys.path:
        sys.path.insert(0, str(store_src))
    import catalog as store_catalog  # type: ignore
    return store_catalog


def build_home_layout(
    catalog_path: str | Path,
    arch: str,
    android_ready: bool = False,
    windows_layer: str = "unavailable",
    dock_ids: tuple[str, ...] = DEFAULT_DOCK,
    hidden_ids: tuple[str, ...] = (),
) -> dict[str, Any]:
    store_catalog = _load_store_catalog_module()
    cat = store_catalog.load_catalog(catalog_path)
    available = store_catalog.filter_for_device(
        cat,
        arch=arch,
        android_ready=android_ready,
        windows_layer=windows_layer,
    )

    by_id = {app["id"]: app for app in available if app["id"] not in hidden_ids}
    dock = [by_id[app_id] for app_id in dock_ids if app_id in by_id]
    dock_set = {app["id"] for app in dock}
    grid = [app for app in by_id.values() if app["id"] not in dock_set]

    return {
        "app": "exile-launcher",
        "arch": arch,
        "dock": dock,
        "grid": grid,
    }


def make_launch_intent(app_entry: dict[str, Any]) -> dict[str, Any]:
    return {
        "action": "launch",
        "app_id": app_entry["id"],
        "name": app_entry["name"],
        "runtime": app_entry["runtime"],
        "source": app_entry["source"],
    }


def dump_layout_json(layout: dict[str, Any]) -> str:
    return json.dumps(layout, indent=2)
