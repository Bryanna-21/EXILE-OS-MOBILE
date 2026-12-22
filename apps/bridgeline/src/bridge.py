"""Bridgeline dispatcher over the cheip-web Unix socket contract."""
from __future__ import annotations

import json
import socket
from typing import Any

from apps.bridgeline.src.protocol import BridgelineState, apply_command, socket_path

CORE_KEYS = ("go", "back", "forward", "reload", "stop", "new_tab", "select", "close", "lite")


def translate_for_engine(cmd: dict[str, Any]) -> dict[str, Any] | None:
    """Extract only core cheip-web commands so unknown metadata never breaks stock engines."""
    payload = {k: cmd[k] for k in CORE_KEYS if k in cmd}
    return payload or None


def dispatch_command(
    state: BridgelineState,
    cmd: dict[str, Any],
    sock_path: str | None = None,
    timeout: float = 1.0,
) -> dict[str, Any]:
    wire_state = apply_command(state, cmd)
    engine_cmd = translate_for_engine(cmd)
    if engine_cmd is None:
        return wire_state

    target = sock_path or socket_path()
    try:
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as client:
            client.settimeout(timeout)
            client.connect(target)
            client.sendall((json.dumps(engine_cmd) + "\n").encode("utf-8"))
    except OSError as exc:
        wire_state["engine_error"] = str(exc)
    return wire_state
