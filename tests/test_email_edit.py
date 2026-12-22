import pytest
from pydantic import ValidationError
from pydantic_ai import ConversationTypeAdapter
from pydantic_ai.messages import ModelResponse, ToolCallPart

from bud.core.email_edit import EmailEdit, InvalidEmailEdit, edited_mail_args
from tests.runner_support import reply, running_bud

ORIGINAL = {"to": ["first@example.org"], "subject": "Old subject", "body": "Old draft"}


def test_edit_preserves_unmodified_args_and_actual_schema():
    args = {
        "recipient_email": "first@example.org",
        "subject": "Subject",
        "body": "Old draft",
        "cc": ["copy@example.org"],
        "thread_id": "thread-1",
        "user_id": "me",
        "is_html": False,
    }
    edit = EmailEdit(original_args=args, to="new@example.org", body="New draft")
    assert edited_mail_args({"tool": "GMAIL_SEND_EMAIL", "args": args}, edit) == {
        **args,
        "recipient_email": "new@example.org",
        "body": "New draft",
    }
    assert args["body"] == "Old draft"
    assert edited_mail_args(
        {"tool": "send_email", "args": ORIGINAL},
        EmailEdit(original_args=ORIGINAL, to="a@example.org, b@example.org"),
    )["to"] == ["a@example.org", "b@example.org"]


@pytest.mark.parametrize(
    ("tool", "args", "patch"),
    [
        ("workspace_update", ORIGINAL, {"body": "New"}),
        ("send_email", ORIGINAL, {"to": "not an address"}),
        ("send_email", ORIGINAL, {"to": "a@#"}),
        ("send_email", ORIGINAL, {"to": "a..b@example.org"}),
        ("send_email", ORIGINAL, {"to": "a@example.org\r\nBcc: b@example.org"}),
        ("send_email", ORIGINAL, {"subject": "A\r\nBcc: b@example.org"}),
        ("send_email", ORIGINAL, {"body": None}),
        ("send_email", {**ORIGINAL, "content": "A second body"}, {"body": "New"}),
        (
            "GMAIL_SEND_EMAIL",
            {"recipient_email": "a@example.org"},
            {"to": "a@example.org,b@example.org"},
        ),
        ("GMAIL_SEND_EMAIL", {**ORIGINAL, "is_html": True}, {"body": "New"}),
        ("draft_reply", {"thread_id": "t", "body": "Old"}, {"to": "a@example.org"}),
        ("GMAIL_REPLY_TO_THREAD", ORIGINAL, {"subject": "New"}),
    ],
)
def test_invalid_edit_is_refused(tool, args, patch):
    with pytest.raises(InvalidEmailEdit):
        edited_mail_args({"tool": tool, "args": args}, EmailEdit(original_args=args, **patch))


def test_unknown_edit_field_and_stale_args_rejected():
    with pytest.raises(ValidationError):
        EmailEdit.model_validate({"original_args": ORIGINAL, "bcc": ["hidden@example.org"]})
    with pytest.raises(InvalidEmailEdit):
        edited_mail_args(
            {"tool": "send_email", "args": ORIGINAL},
            EmailEdit(original_args={**ORIGINAL, "body": "Stale"}, body="New"),
        )


@pytest.mark.parametrize("parked", [False, True])
async def test_edited_approval_executes_exact_args_once_without_model_reproposal(tmp_path, parked):
    calls = []
    invocations = []
    seen_calls = []

    def send_email(to: list[str], subject: str, body: str) -> str:
        calls.append({"to": to, "subject": subject, "body": body})
        return "Sent"

    def respond(messages, info):
        invocations.append(True)
        seen_calls.append(
            [
                part.args_as_dict()
                for message in messages
                for part in message.parts
                if isinstance(part, ToolCallPart) and part.tool_name == "send_email"
            ]
        )
        if len(invocations) == 1:
            return ModelResponse(parts=[ToolCallPart("send_email", ORIGINAL, tool_call_id="mail")])
        return reply()

    async with running_bud(
        tmp_path, respond, extra_tools=[send_email], extra_policy={"send_email": "ask"}
    ) as bud:
        bud.log.append("owner", "session.created")
        bud.runner.start("owner", "Draft a test email", "message-1")
        await bud.settle()
        request = bud.runner.snapshot("owner").pending_approvals[0]
        if parked:
            bud.runner.start("owner", "Unrelated follow-up", "message-2")
            await bud.settle()
            assert any(e.type == "approval.parked" for e in bud.log.read("owner"))
        assert calls == []
        with pytest.raises(InvalidEmailEdit):
            bud.runner.decide(
                "owner",
                request.approval_id,
                True,
                email_edit=EmailEdit(original_args={**ORIGINAL, "subject": "Stale"}, body="New"),
            )
        assert calls == []
        edit = EmailEdit(
            original_args=request.args, to="new@example.org", subject="New", body="Final"
        )
        assert bud.runner.decide("owner", request.approval_id, True, email_edit=edit)
        assert not bud.runner.decide("owner", request.approval_id, True, email_edit=edit)
        await bud.settle()
        assert calls == [{"to": ["new@example.org"], "subject": "New", "body": "Final"}]
        granted = [e for e in bud.log.read("owner") if e.type == "approval.granted"]
        assert len(granted) == 1
        assert granted[0].data["args_override"] == calls[0]
        assert seen_calls[-1][-1] == calls[0]
        events = bud.log.read("owner")
        completed = [e for e in events if e.type == "run.completed"][-1]
        saved = bud.log.conversation("owner", completed.data["run_id"])
        assert saved is not None
        persisted = ConversationTypeAdapter.validate_json(saved)
        saved_calls = [
            part.args_as_dict()
            for message in persisted.messages
            for part in message.parts
            if isinstance(part, ToolCallPart) and part.tool_name == "send_email"
        ]
        assert saved_calls[-1] == calls[0]
        assert [e.data["args"] for e in events if e.type == "approval.requested"] == [ORIGINAL]
        assert completed.data["approval_receipts"][0]["label"] == "Sent email"
        assert completed.data["approval_receipts"][0]["status"] == "confirmed"
        assert not any(
            e.type == "message.queued" and "Final" in e.data.get("text", "")
            for e in bud.log.read("owner")
        )
        assert not bud.runner.snapshot("owner").pending_approvals
