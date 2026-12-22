"""Arc AI capability-aware assistant contract for EXILE-OS-MOBILE."""
from __future__ import annotations

from dataclasses import dataclass
from typing import Any

SUPPORTED_ACTIONS = ("summarize", "explain", "draft", "search_assist", "status")
SUPPORTED_BACKENDS = ("local-ollama", "remote-api", "offline-fallback")


@dataclass
class ArcConfig:
    backend: str = "offline-fallback"
    model: str = "qwen2.5-abliterate:3b"
    max_context_chars: int = 8000
    allow_network: bool = False


def select_backend(cfg: ArcConfig, memory_mb: int | None = None) -> str:
    if cfg.backend == "remote-api" and cfg.allow_network:
        return "remote-api"
    if cfg.backend == "local-ollama" and (memory_mb is None or memory_mb >= 4096):
        return "local-ollama"
    return "offline-fallback"


def build_request(
    action: str,
    prompt: str,
    cfg: ArcConfig,
    source_app: str = "bridgeline",
    memory_mb: int | None = None,
) -> dict[str, Any]:
    if action not in SUPPORTED_ACTIONS:
        raise ValueError(f"unsupported Arc AI action: {action}")
    bounded_prompt = prompt[: cfg.max_context_chars]
    return {
        "app": "arc-ai",
        "action": action,
        "source_app": source_app,
        "backend": select_backend(cfg, memory_mb=memory_mb),
        "model": cfg.model,
        "prompt": bounded_prompt,
        "truncated": len(prompt) > cfg.max_context_chars,
    }
