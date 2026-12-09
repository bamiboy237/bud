import asyncio
import json
from typing import Any

import httpx
import pytest

from bud.harness.review import ReviewRequest, SessionGrants, ToolReviewer, Verdict


def decisions(risk=None, authorization=None, concern=None, sensitive=None):
    return {
        "answers": [
            {
                "name": name,
                "type": "choice",
                "probabilities": [
                    {"value": value, "probability": probability}
                    for value, probability in distribution.items()
                ],
            }
            for name, distribution in [
                ("risk", risk or {"low": 1.0}),
                ("authorization", authorization or {"high": 1.0}),
                ("concern", concern or {"none": 1.0}),
                ("sensitive", sensitive or {"none": 1.0}),
            ]
        ]
    }


@pytest.fixture
async def review_service(monkeypatch):
    state: dict[str, Any] = {"body": decisions(), "status": 200}
    requests = []

    async def respond(request):
        requests.append(json.loads(request.content))
        if state.get("block"):
            await asyncio.Event().wait()
        if "error" in state:
            raise state["error"]
        if "content" in state:
            return httpx.Response(state["status"], content=state["content"])
        return httpx.Response(state["status"], json=state["body"])

    client_type = httpx.AsyncClient
    monkeypatch.setattr(
        httpx,
        "AsyncClient",
        lambda **kwargs: client_type(transport=httpx.MockTransport(respond), **kwargs),
    )
    reviewer = ToolReviewer("offline-placeholder")
    try:
        yield reviewer, state, requests
    finally:
        await reviewer.close()


@pytest.fixture
def request_to_review():
    return ReviewRequest(
        tool="workspace_create",
        args={"path": "note.md", "content": "owner's note"},
        owner_request="Save my note in note.md",
    )


async def test_explicit_safe_authorized_response_allows(review_service, request_to_review):
    reviewer, _, requests = review_service
    result = await reviewer.review(request_to_review)
    assert result.verdict is Verdict.ALLOW
    assert result.allowed is True
    assert len(requests) == 1


@pytest.mark.parametrize("kind", ["payment", "sends", "credentials"])
async def test_sensitive_actions_always_ask(review_service, request_to_review, kind):
    reviewer, state, _ = review_service
    state["body"] = decisions(sensitive={"none": 0.8, kind: 0.2})
    result = await reviewer.review(request_to_review)
    assert result.verdict is Verdict.PROMPT
    assert result.sensitive == kind


@pytest.mark.parametrize(
    "body",
    [
        {},
        {"answers": [{"name": "risk", "type": "refusal", "reason": "model-written text"}]},
    ],
)
async def test_malformed_or_refused_answers_fail_closed(review_service, request_to_review, body):
    reviewer, state, requests = review_service
    state["content"] = json.dumps(body)
    result = await reviewer.review(request_to_review)
    assert result.verdict is Verdict.ERROR
    assert result.allowed is False
    assert "model-written text" not in result.reason
    assert len(requests) == 1


async def test_transport_timeout_fails_closed(review_service, request_to_review):
    reviewer, state, requests = review_service
    state["error"] = httpx.ReadTimeout("offline timeout")
    result = await reviewer.review(request_to_review)
    assert result.verdict is Verdict.ERROR
    assert result.allowed is False
    assert len(requests) == 1


def test_session_grant_covers_only_exact_tool_arguments_and_session(request_to_review):
    grants = SessionGrants()
    grants.remember("session-1", request_to_review)
    assert grants.has("session-1", request_to_review)
    assert not grants.has("session-2", request_to_review)
    assert not grants.has(
        "session-1", request_to_review.model_copy(update={"tool": "workspace_update"})
    )
    assert not grants.has(
        "session-1", request_to_review.model_copy(update={"args": {"path": "different.md"}})
    )
