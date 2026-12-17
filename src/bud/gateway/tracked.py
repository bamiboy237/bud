"""Record model request outcomes and available usage in the ledger.

Requests with zero reported tokens are incomplete; exceptions are failures.
Ledger writes can fail without failing the request.
"""

import asyncio
from collections.abc import AsyncGenerator, Callable
from contextlib import asynccontextmanager
from contextvars import ContextVar
from dataclasses import dataclass
from pathlib import Path
from time import perf_counter
from typing import Any

from pydantic_ai import RunContext
from pydantic_ai.exceptions import ModelContextWindowExceededError
from pydantic_ai.messages import ModelMessage, ModelResponse
from pydantic_ai.models import Model, ModelRequestParameters, StreamedResponse
from pydantic_ai.models.wrapper import WrapperModel
from pydantic_ai.settings import ModelSettings
from pydantic_ai.usage import RequestUsage

from bud.gateway.attachments import render_attachments
from bud.gateway.errors import error_summary
from bud.gateway.ledger import Ledger, LedgerEntry
from bud.gateway.ratelimit import KeyRateLimiter, is_rate_limit_error, retry_after_seconds
from bud.gateway.registry import ModelSpec


@dataclass(frozen=True)
class RequestAttribution:
    """Run and operating-profile metadata attached to each request ledger entry."""

    run_id: str | None = None
    profile_id: str | None = None
    profile_version: str | None = None
    profile_digest: str | None = None
    prompt_version: str | None = None


request_session: ContextVar[str | None] = ContextVar("request_session", default=None)
request_attribution: ContextVar[RequestAttribution | None] = ContextVar(
    "request_attribution", default=None
)
# None outside recovery, False before overflow, True while a retry is requested.
context_overflow_retry: ContextVar[bool | None] = ContextVar("context_overflow_retry", default=None)


@dataclass(init=False)
class TrackedModel(WrapperModel):
    spec: ModelSpec
    ledger: Ledger
    session_id: str | None

    def __init__(
        self,
        wrapped: Model,
        spec: ModelSpec,
        ledger: Ledger,
        session_id: str | None = None,
        steer_signal: Callable[[str, str | None], Any] | None = None,
        workspace: Path | None = None,
        rate_limiter: KeyRateLimiter | None = None,
        rate_limit_key: str | None = None,
    ) -> None:
        super().__init__(wrapped)
        self.spec = spec
        self.ledger = ledger
        self.session_id = session_id
        self.steer_signal = steer_signal
        self.workspace = workspace
        self.rate_limiter = rate_limiter
        self.rate_limit_key = rate_limit_key

    @asynccontextmanager
    async def _rate_limited(self) -> AsyncGenerator[None]:
        if self.rate_limiter is None or not self.rate_limit_key:
            yield
            return
        async with self.rate_limiter.acquire(self.rate_limit_key):
            try:
                yield
            except BaseException as exc:
                if is_rate_limit_error(exc):
                    self.rate_limiter.note_rate_limit(self.rate_limit_key, retry_after_seconds(exc))
                raise
            self.rate_limiter.note_success(self.rate_limit_key)

    async def _render_attachments(self, messages: list[ModelMessage]) -> list[ModelMessage]:
        if self.workspace is None:
            return messages
        return await asyncio.to_thread(
            render_attachments,
            messages,
            self.workspace,
            vision=self.profile.get("supports_image_input", True),
        )

    async def request(
        self,
        messages: list[ModelMessage],
        model_settings: ModelSettings | None,
        model_request_parameters: ModelRequestParameters,
    ) -> ModelResponse:
        started = perf_counter()
        async with self._track_failures(started):
            messages = await self._render_attachments(messages)
            async with self._rate_limited():
                response = await super().request(messages, model_settings, model_request_parameters)
        response.metadata = (response.metadata or {}) | {"bud_model_id": self.spec.id}
        await self._record_usage(response.usage, started)
        return response

    @asynccontextmanager
    async def request_stream(
        self,
        messages: list[ModelMessage],
        model_settings: ModelSettings | None,
        model_request_parameters: ModelRequestParameters,
        run_context: RunContext[Any] | None = None,
    ) -> AsyncGenerator[StreamedResponse]:
        started = perf_counter()
        messages = await self._render_attachments(messages)
        signal = None
        if self.steer_signal is not None:
            sid = self.session_id or request_session.get() or ""
            attr = request_attribution.get()
            rid = (run_context.run_id if run_context is not None else None) or (
                attr.run_id if attr else None
            )
            if sid:
                signal = self.steer_signal(sid, rid)
        if signal is not None:
            from bud.harness.steering import in_steerable_stream, wrap_steerable_stream

            if in_steerable_stream():
                signal = None
        if signal is not None:
            from bud.harness.steering import wrap_steerable_stream

            def open_inner():
                return super(TrackedModel, self).request_stream(
                    messages, model_settings, model_request_parameters, run_context
                )

            stream = wrap_steerable_stream(
                open_inner,
                model_request_parameters=model_request_parameters,
                signal=signal,
                fallback_model_name=self.model_name,
            )
            async with self._track_failures(started, streaming=True), self._rate_limited():
                stream.metadata = (stream.metadata or {}) | {"bud_model_id": self.spec.id}
                yield stream
            await self._record_usage(stream.usage, started)
            return
        async with (
            self._track_failures(started, streaming=True),
            self._rate_limited(),
            super().request_stream(
                messages, model_settings, model_request_parameters, run_context
            ) as stream,
        ):
            stream.metadata = (stream.metadata or {}) | {"bud_model_id": self.spec.id}
            yield stream
        await self._record_usage(stream.usage, started)

    async def _record_usage(self, usage: RequestUsage, started: float) -> None:
        if usage.total_tokens == 0:
            await self._write("incomplete", started)
            return
        await self._write(
            "ok",
            started,
            input_tokens=usage.input_tokens,
            output_tokens=usage.output_tokens,
            cached_tokens=usage.cache_read_tokens,
            reasoning_tokens=usage.details.get("reasoning_tokens"),
            cost_usd=self.spec.cost(usage),
        )

    @asynccontextmanager
    async def _track_failures(
        self, started: float, *, streaming: bool = False
    ) -> AsyncGenerator[None]:
        try:
            yield
        except BaseException as exc:
            summary = error_summary(exc)
            await self._write("failed", started, error=summary)
            if isinstance(exc, ModelContextWindowExceededError) and (
                streaming or context_overflow_retry.get() is not None
            ):
                # The agent records the failed attempt on the next response.
                raise ModelContextWindowExceededError(self.spec.name, summary) from None
            raise

    async def _write(self, status: str, started: float, **fields: Any) -> None:
        # The write is SQLite, so it runs off the event loop. The entry is built here, where
        # the request's session context is still readable.
        attr = request_attribution.get()
        await asyncio.to_thread(
            self.ledger.record,
            LedgerEntry(
                model=self.spec.id,
                billing=self.spec.billing,
                status=status,
                latency_ms=(perf_counter() - started) * 1000,
                session_id=self.session_id or request_session.get(),
                run_id=attr.run_id if attr else None,
                profile_id=attr.profile_id if attr else None,
                profile_version=attr.profile_version if attr else None,
                profile_digest=attr.profile_digest if attr else None,
                prompt_version=attr.prompt_version if attr else None,
                **fields,
            ),
        )
