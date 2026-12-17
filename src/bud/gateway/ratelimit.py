"""Shared async rate limiter and adaptive 429 cooldown, keyed by provider/credential."""

from __future__ import annotations

import asyncio
from collections.abc import AsyncGenerator, Callable, Mapping
from contextlib import asynccontextmanager
from dataclasses import dataclass, field
from hashlib import sha256
from time import monotonic
from typing import Any

from pydantic_ai.exceptions import ModelHTTPError, ModelRateLimitError


def key_fingerprint(
    provider: str,
    secret: str | None = None,
    base_url: str | None = None,
    billing: str = "api",
) -> str:
    """Return a non-secret bucket key shared by all models using the same credential."""
    material = secret or base_url or "default"
    digest = sha256(material.encode("utf-8")).hexdigest()[:12]
    return f"{provider}:{billing}:{digest}"


def is_rate_limit_error(exc: BaseException) -> bool:
    """Return True when a provider error represents an HTTP 429 / rate-limit response."""
    if isinstance(exc, ModelRateLimitError):
        return True
    return isinstance(exc, ModelHTTPError) and exc.status_code == 429


def retry_after_seconds(exc: BaseException) -> float | None:
    """Extract numeric Retry-After seconds from an exception's response headers, bounded."""
    headers: Any = getattr(exc, "headers", None)
    if headers is None:
        response = getattr(exc, "response", None)
        headers = getattr(response, "headers", None) if response is not None else None
    if not isinstance(headers, Mapping):
        return None
    raw = next(
        (value for name, value in headers.items() if str(name).lower() == "retry-after"),
        None,
    )
    if raw is None:
        return None
    try:
        seconds = float(str(raw).strip())
    except ValueError:
        return None
    if seconds < 0:
        return 0.0
    return min(seconds, 60.0)


@dataclass
class _KeyState:
    tokens: float
    last_refill: float
    cooldown_until: float = 0.0
    consecutive_429: int = 0
    loops: dict[int, tuple[asyncio.Lock, asyncio.Semaphore | None]] = field(default_factory=dict)


class KeyRateLimiter:
    """Coordinate concurrency, optional RPM pacing, and shared 429 cooldown per API key."""

    def __init__(
        self,
        *,
        max_concurrent: int | None = None,
        requests_per_minute: float | None = None,
        base_backoff: float = 1.0,
        max_backoff: float = 30.0,
        clock: Callable[[], float] = monotonic,
    ) -> None:
        if max_concurrent is not None and max_concurrent < 1:
            raise ValueError("max_concurrent must be positive.")
        if requests_per_minute is not None and requests_per_minute <= 0:
            raise ValueError("requests_per_minute must be positive.")
        self.max_concurrent = max_concurrent
        self.requests_per_minute = requests_per_minute
        self.base_backoff = base_backoff
        self.max_backoff = max_backoff
        self.clock = clock
        self._states: dict[str, _KeyState] = {}

    def _state(self, key: str) -> _KeyState:
        state = self._states.get(key)
        if state is None:
            capacity = max(1.0, self.requests_per_minute / 6.0) if self.requests_per_minute else 1.0
            state = _KeyState(tokens=capacity, last_refill=self.clock())
            self._states[key] = state
        return state

    def _loop_sync(self, state: _KeyState) -> tuple[asyncio.Lock, asyncio.Semaphore | None]:
        loop = asyncio.get_running_loop()
        loop_id = id(loop)
        entry = state.loops.get(loop_id)
        if entry is None:
            sem = asyncio.Semaphore(self.max_concurrent) if self.max_concurrent else None
            entry = (asyncio.Lock(), sem)
            state.loops[loop_id] = entry
        return entry

    @asynccontextmanager
    async def acquire(self, key: str) -> AsyncGenerator[None]:
        state = self._state(key)
        # Fast path: zero allocations or locks when unthrottled and not in cooldown.
        if (
            self.max_concurrent is None
            and self.requests_per_minute is None
            and state.cooldown_until <= self.clock()
        ):
            yield
            return

        lock, semaphore = self._loop_sync(state)
        while True:
            async with lock:
                now = self.clock()
                wait_cooldown = state.cooldown_until - now
                wait_token = 0.0
                if self.requests_per_minute is not None and wait_cooldown <= 0:
                    rate_per_sec = self.requests_per_minute / 60.0
                    capacity = max(1.0, self.requests_per_minute / 6.0)
                    elapsed = max(0.0, now - state.last_refill)
                    state.tokens = min(capacity, state.tokens + elapsed * rate_per_sec)
                    state.last_refill = now
                    if state.tokens >= 1.0:
                        state.tokens -= 1.0
                    else:
                        wait_token = (1.0 - state.tokens) / rate_per_sec
                wait_for = max(wait_cooldown, wait_token)
            if wait_for <= 0:
                break
            await asyncio.sleep(wait_for)

        if semaphore is None:
            yield
            return
        async with semaphore:
            yield

    def note_success(self, key: str) -> None:
        state = self._states.get(key)
        if state is not None:
            state.consecutive_429 = 0

    def note_rate_limit(self, key: str, retry_after: float | None = None) -> float:
        state = self._state(key)
        state.consecutive_429 += 1
        if retry_after is not None:
            delay = min(self.max_backoff, max(0.0, retry_after))
        else:
            delay = min(self.max_backoff, self.base_backoff * (2 ** (state.consecutive_429 - 1)))
        state.cooldown_until = max(state.cooldown_until, self.clock() + delay)
        return delay
