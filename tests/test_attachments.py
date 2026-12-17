"""Process-level coverage for durable chat uploads."""

import base64

from tests.test_server import completed_turn, running

PNG = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJ"
    "AAAADUlEQVQIHWP4z8DwHwAFgAI/ScLttAAAAABJRU5ErkJggg=="
)


def test_durable_model_receives_uploaded_image_after_restart(tmp_path):
    file = {"id": "c" * 32, "name": "test.png"}
    with running(tmp_path) as server:
        session = server.request("POST", "/sessions", status=201)["session_id"]
        path = f"/sessions/{session}/attachments/{file['id']}"
        assert (
            server.client.put(path, params={"name": file["name"]}, content=PNG).status_code == 204
        )
        server.request(
            "POST",
            f"/sessions/{session}/messages",
            status=202,
            json={"text": "Inspect the attached PNG.", "message_id": "png", "attachments": [file]},
        )
        first = server.wait(
            lambda: next(iter(server.events("run.completed")), None),
            "vision request completed",
        )
        assert "Visible PNG images: 1" in str(first["messages"])
        assert base64.urlsafe_b64encode(PNG).decode() not in str(first["messages"])

    with running(tmp_path) as server:
        result = completed_turn(server, session, "Look at the same image again.", "follow-up", 2)
        assert "Visible PNG images: 1" in str(result.data["messages"])
