"""Validate direct, owner-authored edits to a held mail action."""

import json
import re
from typing import Any

from pydantic import BaseModel, ConfigDict, Field

MAIL_TOOLS = frozenset(
    {
        "send_email",
        "gmail_send_email",
        "GMAIL_SEND_EMAIL",
        "GMAIL_CREATE_EMAIL_DRAFT",
        "draft_reply",
        "GMAIL_REPLY_TO_THREAD",
    }
)
TO_ALIASES = ("to", "recipient", "recipient_email", "recipient_email_address")
BODY_ALIASES = ("body", "content", "reply")
# Require plain, unambiguous mailboxes in an edited recipient field. Original
# display-name syntax may be retained unchanged; never try to reinterpret it.
DOT_ATOM = r"[A-Za-z0-9!#$%&'*+/=?^_`{|}~-]+"
DNS_LABEL = r"[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?"
MAILBOX = re.compile(rf"{DOT_ATOM}(?:\.{DOT_ATOM})*@{DNS_LABEL}(?:\.{DNS_LABEL})*")


def _valid_mailbox(address: str) -> bool:
    return (
        len(address) <= 254
        and len(address.partition("@")[0]) <= 64
        and MAILBOX.fullmatch(address) is not None
    )


class EmailEdit(BaseModel):
    model_config = ConfigDict(extra="forbid", strict=True)
    original_args: dict[str, Any]
    to: str | None = Field(default=None, max_length=2048)
    subject: str | None = Field(default=None, max_length=998)
    body: str | None = Field(default=None, max_length=100_000)


class InvalidEmailEdit(ValueError):
    pass


def _field(args: dict[str, Any], aliases: tuple[str, ...]) -> str:
    present = [key for key in aliases if key in args]
    if len(present) != 1:
        raise InvalidEmailEdit("That field cannot be edited for this email action.")
    return present[0]


def edited_mail_args(request: dict[str, Any], edit: EmailEdit) -> dict[str, Any]:
    """Return complete effective args, preserving everything outside editable fields."""
    args = request.get("args")
    tool = request.get("tool")
    if tool not in MAIL_TOOLS or not isinstance(args, dict):
        raise InvalidEmailEdit("This action does not support direct email edits.")
    if json.dumps(args, sort_keys=True) != json.dumps(edit.original_args, sort_keys=True):
        raise InvalidEmailEdit("The email action changed. Review it again before approving.")
    if args.get("is_html") is not None and args.get("is_html") is not False:
        raise InvalidEmailEdit("HTML email cannot be edited directly.")
    updated = dict(args)
    fields = edit.model_fields_set - {"original_args"}
    if not fields:
        raise InvalidEmailEdit("No email edits were supplied.")
    for field in fields:
        value = getattr(edit, field)
        if value is None or "\x00" in value:
            raise InvalidEmailEdit("Invalid edited email field.")
        if tool in {"draft_reply", "GMAIL_REPLY_TO_THREAD"} and field != "body":
            raise InvalidEmailEdit("A reply's existing thread envelope cannot be edited.")
        if field == "to":
            key = _field(args, TO_ALIASES)
            original = args[key]
            mailboxes = [part.strip() for part in value.split(",")]
            if (
                "\r" in value
                or "\n" in value
                or not all(_valid_mailbox(address) for address in mailboxes)
                or len(mailboxes) != len(set(address.casefold() for address in mailboxes))
            ):
                raise InvalidEmailEdit("Enter valid, comma-separated email addresses.")
            if isinstance(original, str) and len(mailboxes) == 1:
                updated[key] = mailboxes[0]
            elif isinstance(original, list) and all(isinstance(part, str) for part in original):
                updated[key] = mailboxes
            else:
                raise InvalidEmailEdit("That recipient field cannot be edited.")
        elif field == "subject":
            key = _field(args, ("subject",))
            if not isinstance(args[key], str) or "\r" in value or "\n" in value:
                raise InvalidEmailEdit("Enter a single-line subject.")
            updated[key] = value
        elif field == "body":
            key = _field(args, BODY_ALIASES)
            if not isinstance(args[key], str):
                raise InvalidEmailEdit("That email body cannot be edited.")
            if not value.strip() or (
                tool in {"draft_reply", "GMAIL_CREATE_EMAIL_DRAFT"} and len(value) > 20_000
            ):
                raise InvalidEmailEdit("Enter a nonempty body within the draft size limit.")
            updated[key] = value
    return updated
