import pytest
from pydantic_ai import models
from pydantic_ai.exceptions import (
    ModelHTTPError,
)
from pydantic_ai.messages import ModelRequest, ModelResponse, TextPart, UserPromptPart
from pydantic_ai.models import ModelRequestParameters
from pydantic_ai.models.function import FunctionModel
from pydantic_ai.usage import RequestUsage

from bud.gateway.ledger import Ledger
from bud.gateway.registry import ModelSpec, Registry
from bud.gateway.router import Gateway


def api_spec(name, **changes):
    return ModelSpec.model_validate(
        {
            "provider": "openai",
            "name": name,
            "tier": "fast",
            "input": 2,
            "output": 4,
            "cached": 1,
        }
        | changes
    )


def local_spec(name, endpoint="http://localhost:8000/v1"):
    return api_spec(
        name,
        provider="local",
        billing="local",
        base_url=endpoint,
        protocol="chat",
        supports_tools=True,
    )


def subscription_spec():
    return api_spec("plan", provider="openai-chatgpt", billing="subscription")


@pytest.fixture
def gateway_factory(tmp_path, monkeypatch):
    monkeypatch.setattr(models, "ALLOW_MODEL_REQUESTS", False)
    calls = []
    builds = []
    ledger = Ledger(tmp_path / "ledger.sqlite")

    def make(specs, failures=None, unavailable=(), tool_less=(), **options):
        failures = failures or {}

        def build(spec):
            builds.append(spec.id)
            if spec.id in unavailable:
                return None

            async def request(messages, info):
                calls.append(spec.id)
                if spec.id in failures:
                    raise failures[spec.id]
                return ModelResponse(
                    parts=[TextPart(f"response from {spec.id}")],
                    usage=RequestUsage(input_tokens=10, output_tokens=5),
                )

            async def stream_request(messages, info):
                response = await request(messages, info)
                yield response.parts[0].content

            return FunctionModel(
                request,
                stream_function=stream_request,
                profile={"supports_tools": spec.id not in tool_less},
            )

        gateway = Gateway(Registry(models=specs), ledger, build, **options)
        return gateway

    return make, calls, builds, ledger


async def ask(gateway, *, streaming=False, **selection):
    model = gateway.model("fast", session_id="session-1", **selection)
    messages = [ModelRequest(parts=[UserPromptPart("offline question")])]
    if streaming:
        async with model.request_stream(messages, None, ModelRequestParameters()) as stream:
            async for _ in stream:
                pass
            return stream.get().parts[0].content
    response = await model.request(
        messages,
        None,
        ModelRequestParameters(),
    )
    return response.parts[0].content


@pytest.mark.parametrize("error", [ModelHTTPError(429, "primary")])
async def test_api_availability_rate_and_quota_failures_fall_back(gateway_factory, error):
    make, calls, _, ledger = gateway_factory
    primary, backup = api_spec("primary"), api_spec("backup")
    gateway = make([primary, backup], {primary.id: error})
    assert await ask(gateway) == f"response from {backup.id}"
    assert calls == [primary.id, backup.id]
    assert ledger.session_models("session-1") == [
        {"model": backup.id, "billing": "api"},
        {"model": primary.id, "billing": "api"},
    ]
    assert ledger.session_totals("session-1") == (pytest.approx(0.00004), 15)
    assert sum(row.failed for row in ledger.costs_by_day_and_model()) == 1


@pytest.mark.parametrize("error", [ModelHTTPError(429, "plan")])
async def test_subscription_rate_quota_and_sharing_errors_do_not_fall_back(gateway_factory, error):
    make, calls, _, _ = gateway_factory
    primary, backup = subscription_spec(), api_spec("backup")
    gateway = make([primary, backup], {primary.id: error})
    with pytest.raises(type(error)):
        await ask(gateway)
    assert calls == [primary.id]


@pytest.mark.parametrize(
    "specs",
    [
        [local_spec("primary"), api_spec("backup")],
    ],
)
async def test_local_routes_never_cross_endpoint_boundary(gateway_factory, specs):
    make, calls, builds, _ = gateway_factory
    primary = specs[0]
    gateway = make(specs, {primary.id: ModelHTTPError(503, "primary")})
    with pytest.raises(ModelHTTPError):
        await ask(gateway)
    assert calls == [primary.id]
    assert builds == [primary.id]
