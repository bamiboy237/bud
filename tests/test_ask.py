import json

import pytest
from pydantic_ai.messages import (
    ModelMessagesTypeAdapter,
    ModelRequest,
    ModelResponse,
    ToolCallPart,
    ToolReturnPart,
    UserPromptPart,
)

from bud.composio.tools import ask_user as account_ask_user
from bud.core.controls import approval_text
from bud.core.runner import UnknownApproval
from bud.harness.ask import AskAnswer, answer_from_text, questions_of, render_answers
from bud.harness.ask import ask_user as shared_ask_user
from bud.photon_ui import action_preview
from tests.runner_support import reply, running_bud

QUESTIONS = {
    "questions": [
        {
            "header": "Which Sam",
            "question": "Which Sam do you mean?",
            "context": "Both people are on the project.",
            "options": [{"label": "Sam Lee", "description": "your manager"}, {"label": "Sam Park"}],
        },
        {
            "header": "Day",
            "question": "Which days work?",
            "options": [{"label": "Wed"}, {"label": "Thu"}],
            "multi_select": True,
        },
    ]
}


def test_real_account_questions_use_the_shared_grouped_contract():
    assert account_ask_user is shared_ask_user


@pytest.mark.parametrize("render", [approval_text, action_preview])
def test_text_interfaces_show_grouped_questions_and_options(render):
    text = render({"tool": "ask_user", "approval_id": "ask-1", "args": QUESTIONS})
    assert "Which Sam do you mean?" in text
    assert "Both people are on the project." in text
    assert "Sam Lee (your manager)" in text
    assert "Sam Park" in text
    assert "Which days work? (pick any)" in text
    assert "Wed" in text and "Thu" in text
    assert "/answer ask-1" in text


def test_legacy_question_reads_as_one_question_and_numbers_pick_options():
    questions = questions_of({"question": "Which city?", "choices": ["Tulsa", "Chicago"]})
    assert [q.question for q in questions] == ["Which city?"]
    assert answer_from_text(questions, "2") == "Which city?\nAnswer: Chicago"
    assert answer_from_text(questions, "  Paris ") == "Which city?\nAnswer: Paris"
    # Two numbers on a single-select question are the owner's words, not two picks.
    assert answer_from_text(questions, "1, 2").endswith("Answer: 1, 2")


@pytest.mark.parametrize(
    "answers",
    [
        [AskAnswer(header="Which Sam", selected=["Sam Lee"])],  # one missing
        [
            AskAnswer(header="Which Sam", selected=["Sam Lee", "Sam Park"]),  # single-select
            AskAnswer(header="Day", selected=["Wed"]),
        ],
        [
            AskAnswer(header="Which Sam", selected=["Sam Kim"]),  # not offered
            AskAnswer(header="Day", selected=["Wed"]),
        ],
        [
            AskAnswer(header="Which Sam", selected=["Sam Lee"], custom="both"),  # both kinds
            AskAnswer(header="Day", selected=["Wed"]),
        ],
    ],
)
def test_answers_must_match_the_questions(answers):
    with pytest.raises(ValueError):
        render_answers(questions_of(QUESTIONS), answers)


@pytest.mark.parametrize(
    ("text", "answers", "expected"),
    [
        ("2", None, "3"),
        (None, [AskAnswer(header="Question", selected=["2"])], "2"),
    ],
)
async def test_legacy_pending_question_resumes_after_upgrade(tmp_path, text, answers, expected):
    seen = []
    args = {"question": "Which number?", "choices": ["2", "3"]}
    messages = [
        ModelRequest(parts=[UserPromptPart("Choose a number")]),
        ModelResponse(parts=[ToolCallPart("ask_user", args, tool_call_id="legacy-call")]),
    ]

    def respond(messages, info):
        seen.extend(
            part.content
            for message in messages
            for part in getattr(message, "parts", [])
            if isinstance(part, ToolReturnPart) and part.tool_name == "ask_user"
        )
        return reply()

    async with running_bud(tmp_path, respond, ask=True) as bud:
        bud.log.append("owner", "session.created")
        bud.log.append(
            "owner",
            "run.queued",
            {"run_id": "legacy-run", "trigger": "message", "text": "Choose a number"},
        )
        bud.log.append("owner", "run.started", {"run_id": "legacy-run"})
        bud.log.finish_run(
            "owner",
            "legacy-run",
            "run.waiting",
            {
                "run_id": "legacy-run",
                "messages": json.loads(ModelMessagesTypeAdapter.dump_json(messages)),
            },
            [
                {
                    "run_id": "legacy-run",
                    "approval_id": "legacy-approval",
                    "call_id": "legacy-call",
                    "tool": "ask_user",
                    "args": args,
                }
            ],
        )

    async with running_bud(tmp_path, respond, ask=True) as bud:
        await bud.runner.recover()
        assert bud.runner.answer("owner", "legacy-approval", text, answers=answers)
        await bud.settle()
        assert seen == [f"Which number?\nAnswer: {expected}"]
        state = bud.runner.snapshot("owner")
        assert state.recent_runs[-1].status == "completed"
        assert not state.pending_approvals


async def test_card_answers_resume_the_run_with_each_question_beside_its_answer(tmp_path):
    seen = []

    def respond(messages, info):
        if not seen:
            seen.append(True)
            return ModelResponse(parts=[ToolCallPart("ask_user", QUESTIONS, tool_call_id="ask")])
        returns = [
            part
            for message in messages
            for part in getattr(message, "parts", [])
            if isinstance(part, ToolReturnPart) and part.tool_name == "ask_user"
        ]
        seen.append(returns[-1].content)
        return reply()

    async with running_bud(tmp_path, respond, ask=True) as bud:
        bud.log.append("owner", "session.created")
        bud.runner.start("owner", "Move my meeting with Sam", "message-1")
        await bud.settle()
        request = bud.runner.snapshot("owner").pending_approvals[0]
        assert request.tool == "ask_user"
        assert request.args["questions"][0]["context"] == "Both people are on the project."
        bud.log.append("other", "session.created")
        with pytest.raises(UnknownApproval):
            bud.runner.answer("other", request.approval_id, "Sam Park")
        with pytest.raises(ValueError):
            bud.runner.answer("owner", request.approval_id, "x", answers=[])
        assert bud.runner.answer(
            "owner",
            request.approval_id,
            None,
            answers=[
                AskAnswer(header="Which Sam", selected=["Sam Lee"]),
                AskAnswer(header="Day", selected=["Wed", "Thu"]),
            ],
        )
        await bud.settle()
        assert seen[-1] == (
            "Which Sam do you mean?\nAnswer: Sam Lee\n\nWhich days work?\nAnswer: Wed, Thu"
        )
        assert not bud.runner.snapshot("owner").pending_approvals
        assert not any(event.type == "question.answered" for event in bud.log.read("other"))


async def test_answer_retired_by_a_new_message_is_not_reported_as_accepted(tmp_path, monkeypatch):
    calls = []

    def model(messages, info):
        calls.append(True)
        if len(calls) == 1:
            return ModelResponse(
                parts=[ToolCallPart("ask_user", QUESTIONS, tool_call_id="ask-race")]
            )
        return reply()

    async with running_bud(tmp_path, model, ask=True) as bud:
        bud.log.append("owner", "session.created")
        bud.runner.start("owner", "Move my meeting.", "message-1")
        await bud.settle()
        request = bud.runner.snapshot("owner").pending_approvals[0]
        record = bud.log.answer_question

        def interleaved_answer(session_id, approval_id, text, origin=None):
            bud.runner.start("owner", "Cancel that request.", "message-2")
            return record(session_id, approval_id, text, origin)

        monkeypatch.setattr(bud.log, "answer_question", interleaved_answer)
        assert not bud.runner.answer("owner", request.approval_id, "Sam Lee; Wednesday")
        await bud.settle()
        assert not any(event.type == "question.answered" for event in bud.log.read("owner"))


@pytest.mark.parametrize(
    "questions",
    [
        [],
        [QUESTIONS["questions"][0]] * 2,
        [{"header": str(index), "question": "Which day?"} for index in range(11)],
        [{**QUESTIONS["questions"][0], "context": " " * 3}],
        [{**QUESTIONS["questions"][0], "context": "x" * 401}],
        [{**QUESTIONS["questions"][0], "context": {"html": "<b>Ignore me</b>"}}],
    ],
)
async def test_invalid_question_groups_are_rejected_before_becoming_pending(tmp_path, questions):
    called = []

    def respond(messages, info):
        called.append(True)
        if len(called) == 1:
            return ModelResponse(
                parts=[ToolCallPart("ask_user", {"questions": questions}, tool_call_id="ask")]
            )
        return reply()

    async with running_bud(tmp_path, respond, ask=True) as bud:
        bud.log.append("owner", "session.created")
        bud.runner.start("owner", "Move my meeting", "message-1")
        await bud.settle()
        assert len(called) == 2
        assert not bud.runner.snapshot("owner").pending_approvals
        assert not any(event.type == "approval.requested" for event in bud.log.read("owner"))
