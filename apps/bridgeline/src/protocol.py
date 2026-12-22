"""Bridgeline IPC adapter over the Cheip Web Unix socket contract."""
from __future__ import annotations

import json
import os
from dataclasses import dataclass, field
from typing import Any

DEFAULT_SPACES = ("Personal", "Work", "Development", "Research", "Design", "Gaming")
DEFAULT_PROFILES = ("Personal", "Work", "Development", "Guest")
ENGINE_PRESETS = ("bridgeline-default", "brave-shield", "chrome-compat", "firefox-privacy", "safari-light", "edge-work")


@dataclass
class BridgelineState:
    active_space: str = "Personal"
    active_profile: str = "Personal"
    engine_preset: str = "bridgeline-default"
    lite: bool = True
    tabs: list[dict[str, Any]] = field(default_factory=list)
    active_tab: int = 0

    def to_wire(self) -> dict[str, Any]:
        return {
            "state": {
                "app": "bridgeline",
                "space": self.active_space,
                "profile": self.active_profile,
                "preset": self.engine_preset,
                "lite": self.lite,
                "active_tab": self.active_tab,
                "tabs": self.tabs,
            }
        }


def socket_path() -> str:
    runtime_dir = os.environ.get("XDG_RUNTIME_DIR") or "/tmp"
    return os.path.join(runtime_dir, "cheip-web.sock")


def decode_command(line: str) -> dict[str, Any]:
    payload = json.loads(line)
    if not isinstance(payload, dict):
        raise ValueError("command payload must be a JSON object")
    return payload


def apply_command(state: BridgelineState, cmd: dict[str, Any]) -> dict[str, Any]:
    if "space" in cmd and cmd["space"] in DEFAULT_SPACES:
        state.active_space = cmd["space"]
    if "profile" in cmd and cmd["profile"] in DEFAULT_PROFILES:
        state.active_profile = cmd["profile"]
    if "preset" in cmd and cmd["preset"] in ENGINE_PRESETS:
        state.engine_preset = cmd["preset"]
    if "lite" in cmd:
        state.lite = bool(cmd["lite"])
    if "new_tab" in cmd:
        state.tabs.append({"url": str(cmd["new_tab"]), "title": "New Tab"})
        state.active_tab = len(state.tabs) - 1
    if "select" in cmd:
        idx = int(cmd["select"])
        if 0 <= idx < len(state.tabs):
            state.active_tab = idx
    if "close" in cmd:
        idx = int(cmd["close"])
        if 0 <= idx < len(state.tabs):
            state.tabs.pop(idx)
            state.active_tab = max(0, min(state.active_tab, len(state.tabs) - 1))
    return state.to_wire()
