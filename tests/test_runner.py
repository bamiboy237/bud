from collections import deque

import pytest
from pydantic_ai.exceptions import ModelServerError

from bud.core.runner import DecisionRejected, UnknownApproval
from bud.gateway.registry import Registry
from bud.gateway.router import Gateway
from tests.runner_support import create_note, reply, running_bud, scripted_model


def responses(*items):
    pending = deque(items)

    def respond(messages, info):
        assert pending, "Bud made an unexpected model request"
        response = pending.popleft()
        if isinstance(response, Exception):
            raise response
        return response

    return respond


def configure_model_choices(bud, *, alternate=True, primary_offline=False, pin_primary=False):
    old = bud.runner.gateway
    primary = old.registry.models[0]
    secondary = primary.model_copy(update={"name": "alternate"})

    def respond(messages, info):
        if primary_offline:
            raise ModelServerError(primary.name, "Unavailable")
        return reply("Primary model")

    models = {
        primary.id: scripted_model(respond),
        secondary.id: scripted_model(lambda *_: reply("Alternate model")) if alternate else None,
    }
    bud.runner.reload_gateway(
        Gateway(
            Registry(models=[primary, secondary]),
            old.ledger,
            lambda spec: models[spec.id],
            selected_model=primary.id if pin_primary else None,
        )
    )
    return primary.id, secondary.id


@pytest.mark.parametrize("approved", [True], ids=["approve"])
async def test_write_waits_for_exact_decision_and_duplicate_is_noop(tmp_path, approved):
    async with running_bud(tmp_path, responses(create_note(), reply())) as bud:
        bud.log.append("owner", "session.created")
        bud.log.append("other", "session.created")
        bud.runner.start("owner", "Create note.txt", "message-1")
        await bud.settle()
        request = bud.runner.snapshot("owner").pending_approvals[0]
        assert request.args == {"path": "note.txt", "content": "Cedar first draft"}
        assert not (bud.root / "note.txt").exists()
        assert not bud.claims.exists()

        with pytest.raises(UnknownApproval):
            bud.runner.decide("other", request.approval_id, True)
        with pytest.raises(UnknownApproval):
            bud.runner.decide("owner", "not-the-approval", True)
        with pytest.raises(DecisionRejected):
            bud.runner.answer("owner", request.approval_id, "yes")
        assert not (bud.root / "note.txt").exists()

        assert bud.runner.decide("owner", request.approval_id, approved)
        assert not bud.runner.decide("owner", request.approval_id, approved)
        await bud.settle()
        assert not bud.runner.snapshot("owner").pending_approvals
        assert bud.runner.snapshot("owner").recent_runs[-1].status == "completed"
        if approved:
            assert (bud.root / "note.txt").read_text() == "Cedar first draft"
            assert len(bud.claims.read_text().splitlines()) == 1
        else:
            assert not (bud.root / "note.txt").exists()
            assert not bud.claims.exists()


async def test_revision_retires_old_approval_and_executes_only_revised_content(tmp_path):
    model = responses(
        create_note(),
        reply("Old proposal withdrawn"),
        create_note("Cedar revised draft", call_id="revised-note"),
        reply(),
    )
    async with running_bud(tmp_path, model) as bud:
        bud.log.append("owner", "session.created")
        bud.runner.start("owner", "Create the first draft", "message-1")
        await bud.settle()
        old = bud.runner.snapshot("owner").pending_approvals[0].approval_id
        assert bud.runner.revise("owner", old, "Use the revised draft", "revision-1", {})
        await bud.settle()
        new = bud.runner.snapshot("owner").pending_approvals[0].approval_id
        assert old != new
        assert not bud.runner.decide("owner", old, True)
        assert not bud.runner.revise("owner", old, "Use the revised draft", "revision-1", {})
        assert not (bud.root / "note.txt").exists()
        assert bud.runner.decide("owner", new, True)
        await bud.settle()
        assert (bud.root / "note.txt").read_text() == "Cedar revised draft"
        assert len(bud.claims.read_text().splitlines()) == 1


async def test_stop_retires_pending_permission_and_does_not_write(tmp_path):
    async with running_bud(tmp_path, responses(create_note(), reply("Recovered"))) as bud:
        bud.log.append("owner", "session.created")
        bud.runner.start("owner", "Create note.txt", "message-1")
        await bud.settle()
        approval = bud.runner.snapshot("owner").pending_approvals[0].approval_id
        result = await bud.runner.stop_session("owner")
        assert result == {"stop_requested": True, "queue_paused": True}
        assert not bud.runner.decide("owner", approval, True)
        await bud.settle()
        assert bud.runner.snapshot("owner").recent_runs[-1].status == "cancelled"
        assert not bud.runner.snapshot("owner").pending_approvals
        bud.runner.start("owner", "Leave the file as it is", "message-2")
        await bud.settle()
        assert bud.runner.snapshot("owner").recent_runs[-1].status == "completed"
        assert not (bud.root / "note.txt").exists()
        assert not bud.claims.exists()


async def test_recovery_refuses_changed_configuration_before_tool_dispatch(tmp_path, monkeypatch):
    async with running_bud(tmp_path, responses()) as bud:
        bud.log.append("owner", "session.created")
        with monkeypatch.context() as patch:
            patch.setattr(bud.runner, "_launch", lambda run: None)
            bud.runner.start("owner", "Create note.txt", "message-1")
        assert len(bud.log.pending_runs()) == 1

    async with running_bud(tmp_path, responses(), jobs=True) as bud:
        await bud.runner.recover()
        await bud.settle()
        state = bud.runner.snapshot("owner")
        assert state.recent_runs[-1].status == "failed"
        assert state.recent_runs[-1].reason is not None
        assert "configuration changed" in state.recent_runs[-1].reason.lower()
        assert not (bud.root / "note.txt").exists()
        assert not bud.claims.exists()
