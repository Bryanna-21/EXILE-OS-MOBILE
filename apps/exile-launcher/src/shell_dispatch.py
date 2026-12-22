"""Shell-level dispatch helpers connecting EXILE Launcher, Bridgeline, and Arc AI."""
from __future__ import annotations

import sys
from pathlib import Path
from typing import Any


def _load_arc_module() -> Any:
    arc_src = Path(__file__).resolve().parents[2] / "arc-ai" / "src"
    if str(arc_src) not in sys.path:
        sys.path.insert(0, str(arc_src))
    import assistant as arc_assistant  # type: ignore
    return arc_assistant


def dispatch_intent(intent: dict[str, Any], memory_mb: int | None = None) -> dict[str, Any]:
    app_id = intent.get("app_id")
    if app_id == "org.exile.arc-ai":
        arc = _load_arc_module()
        cfg = arc.ArcConfig()
        prompt = str(intent.get("prompt", ""))
        action = str(intent.get("action_name", "status"))
        request = arc.build_request(
            action=action if action in arc.SUPPORTED_ACTIONS else "status",
            prompt=prompt,
            cfg=cfg,
            source_app=str(intent.get("source_app", "exile-launcher")),
            memory_mb=memory_mb,
        )
        return {"route": "arc-ai", "payload": request}

    return {"route": "compositor", "payload": intent}
