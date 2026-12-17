import pytest
from pydantic_ai import Agent, RunContext, Tool
from pydantic_ai.exceptions import ModelContextWindowExceededError
from pydantic_ai.messages import (
    CompactionPart,
    ModelRequest,
    ModelResponse,
    TextPart,
    ToolCallPart,
    ToolReturnPart,
    UserPromptPart,
)
from pydantic_ai.models import ModelRequestContext, ModelRequestParameters
from pydantic_ai.models.function import FunctionModel
from pydantic_ai.usage import RunUsage
from pydantic_ai_harness.compaction import estimate_token_count

from bud.gateway.errors import WorkingContextBudgetError, failure
from bud.gateway.ledger import Ledger
from bud.gateway.registry import ModelSpec
from bud.gateway.tracked import TrackedModel
from bud.harness.context import BackgroundCompaction


def history(count, size):
    messages = [ModelRequest(parts=[UserPromptPart("Summarize my inbox")])]
    for index in range(count):
        identity = f"call-{index}"
        messages.extend(
            [
                ModelResponse(parts=[ToolCallPart("search_email", {}, tool_call_id=identity)]),
                ModelRequest(
                    parts=[ToolReturnPart("search_email", "x " * size, tool_call_id=identity)]
                ),
            ]
        )
    messages.extend(
        [
            ModelResponse(parts=[ToolCallPart("ask_user", {}, tool_call_id="owner")]),
            ModelRequest(parts=[ToolReturnPart("ask_user", "Only Sam Lee", tool_call_id="owner")]),
        ]
    )
    return messages


async def compact(messages):
    calls = []

    async def respond(messages, info):
        calls.append(True)
        yield "The owner wants an inbox summary."

    model = FunctionModel(stream_function=respond)
    records = []
    compaction = BackgroundCompaction(record=records.append)
    ctx = RunContext(
        deps=None,
        model=model,
        usage=RunUsage(),
        messages=messages,
        run_id="run",
        conversation_id="session",
    )
    request = ModelRequestContext(
        model=model,
        messages=messages,
        model_settings=None,
        model_request_parameters=ModelRequestParameters(),
    )
    result = await compaction._summarize(ctx, request)
    return result, calls, records


async def test_old_tool_results_are_cleared_without_a_model_call():
    messages = history(16, 6000)
    before = estimate_token_count(messages)
    result, calls, records = await compact(messages)
    assert before > 41_600
    assert estimate_token_count(result) < 29_120
    assert not calls
    assert records[-1]["usage"]["requests"] == 0
    returns = [
        part for message in result for part in message.parts if isinstance(part, ToolReturnPart)
    ]
    assert any(part.tool_name == "ask_user" and part.content == "Only Sam Lee" for part in returns)
    assert estimate_token_count(messages) == before


@pytest.mark.parametrize("streamed", [True])
@pytest.mark.parametrize("outcome", ["success"])
async def test_provider_overflow_retries_only_with_smaller_history(tmp_path, streamed, outcome):
    calls = []
    request_sizes = []
    records = []
    secret = "private provider body"

    def search() -> str:
        pytest.fail("Overflow recovery must run before any tool call.")

    def respond(messages, info):
        if (info.model_settings or {}).get("max_tokens") == 4_096:
            calls.append("summary")
            assert not info.function_tools
            return "x " * 10_000 if outcome == "cannot_shrink" else "The inbox was reviewed."
        calls.append("request")
        assert [tool.name for tool in info.function_tools] == ["search"]
        request_sizes.append(estimate_token_count(messages))
        if len(request_sizes) == 1 or outcome == "retry_overflows":
            raise ModelContextWindowExceededError("deepseek-flash", secret, body=secret)
        assert any(isinstance(part, CompactionPart) for msg in messages for part in msg.parts)
        return "Updated inbox summary."

    async def stream(messages, info):
        yield respond(messages, info)

    model = TrackedModel(
        FunctionModel(
            lambda messages, info: ModelResponse(parts=[TextPart(respond(messages, info))]),
            stream_function=stream,
            model_name="deepseek-flash",
        ),
        ModelSpec(
            provider="deepseek", name="deepseek-flash", tier="fast", input=0, output=0, cached=0
        ),
        Ledger(tmp_path / "ledger.db"),
    )
    compaction = BackgroundCompaction(record=records.append, keep_tokens=100)
    agent = Agent(model, capabilities=[compaction], tools=[Tool(search)])

    async def drain_events(ctx, events):
        async for _ in events:
            pass

    run = agent.run(
        "Continue",
        message_history=[
            ModelRequest(parts=[UserPromptPart("Earlier inbox item " * 1_000)]),
            ModelResponse(parts=[TextPart("Reviewed.")]),
        ],
        conversation_id="session",
        run_id="run",
        event_stream_handler=drain_events if streamed else None,
    )

    if outcome == "success":
        result = await run
        assert result.output == "Updated inbox summary."
        messages = result.all_messages()
        assert any(isinstance(part, CompactionPart) for msg in messages for part in msg.parts)
        response = messages[-1]
        assert isinstance(response, ModelResponse) and response.failed_attempts
        error_detail = response.failed_attempts[0].error
        assert error_detail and secret not in error_detail
    else:
        with pytest.raises(WorkingContextBudgetError) as caught:
            await run
        error = failure(caught.value)
        assert error["kind"] == "context_full"
        assert secret not in str(error)

    if outcome == "cannot_shrink":
        assert calls == ["request", "summary"]
        assert [record["stage"] for record in records] == ["ready"]
    else:
        assert calls == ["request", "summary", "request"]
        assert request_sizes[1] < request_sizes[0]
        assert [record["stage"] for record in records] == ["ready", "compacted"]
        assert records[-1]["source"] == "overflow"
