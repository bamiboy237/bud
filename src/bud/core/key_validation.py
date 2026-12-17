"""Validate onboarding secrets without issuing inference or paid Exa searches."""

import asyncio
from collections.abc import Callable, Mapping
from pathlib import Path

import httpx

from bud.core.onboarding import MANAGED_KEYS, OnboardingError, write_env_updates
from bud.release.backup import _atomic_write_bytes

# Fixed destinations keep credentials out of arbitrary URLs and redirects. A successful
# catalog call proves provider access, not a balance or permission to use every model.
_BEARER = "Authorization"
_PROBES: dict[str, tuple[str, str]] = {
    "OPENAI_API_KEY": ("https://api.openai.com/v1/models", _BEARER),
    "DEEPSEEK_API_KEY": ("https://api.deepseek.com/models", _BEARER),
    "MISTRAL_API_KEY": ("https://api.mistral.ai/v1/models", _BEARER),
    "MUSE_API_KEY": ("https://api.meta.ai/v1/models", _BEARER),
    "COMPOSIO_API_KEY": (
        "https://backend.composio.dev/api/v3.1/connected_accounts?limit=1",
        "x-api-key",
    ),
}
_LABELS = {spec.env_name: spec.label for spec in MANAGED_KEYS}


class KeyCheckUnavailable(OnboardingError):
    """The provider did not give Bud a definitive answer. Retrying may work."""


class ComposioKeyError(OnboardingError):
    """Project-key validation failed at an explicit provider boundary."""

    def __init__(self, code: str, message: str) -> None:
        self.code = code
        super().__init__(message)


async def validate_key_updates(updates: Mapping[str, str | None]) -> dict[str, str | None]:
    """Normalize every candidate before making any calls or changing local state."""
    cleaned: dict[str, str | None] = {}
    for key, value in updates.items():
        if key not in _LABELS:
            raise OnboardingError("Bud doesn’t support this API key type.")
        if value is None:
            cleaned[key] = None
            continue
        if any(char in value for char in "\r\n\0"):
            raise OnboardingError("Enter a single-line API key.")
        value = value.strip()
        if not value or len(value) > 1024 or any(not 33 <= ord(char) <= 126 for char in value):
            raise OnboardingError("Enter a valid API key.")
        if key == "COMPOSIO_API_KEY" and value.startswith("uak_"):
            raise ComposioKeyError("composio_project_key", "Use a Composio project API key.")
        cleaned[key] = value

    # Exa has no documented free, credential-only check. Save it without claiming verification.
    probes = [
        (key, value) for key, value in cleaned.items() if key in _PROBES and value is not None
    ]
    if probes:
        async with httpx.AsyncClient(
            timeout=httpx.Timeout(6, connect=3), trust_env=False, follow_redirects=False
        ) as client:
            results = await asyncio.gather(
                *(_check_key(client, key, value) for key, value in probes),
                return_exceptions=True,
            )
        for result in results:
            if isinstance(result, BaseException):
                raise result
    return cleaned


async def _check_key(client: httpx.AsyncClient, key: str, value: str) -> None:
    url, header = _PROBES[key]
    label = _LABELS[key]
    unavailable = f"Couldn’t reach {label} to check this API key. Try again."
    try:
        async with (
            asyncio.timeout(8),
            client.stream(
                "GET",
                url,
                headers={header: f"Bearer {value}" if header == _BEARER else value},
            ) as response,
        ):
            if key == "COMPOSIO_API_KEY":
                if response.status_code == 401:
                    raise ComposioKeyError(
                        "composio_project_key", "Use a Composio project API key."
                    )
                if response.status_code == 403:
                    raise ComposioKeyError(
                        "composio_accounts_read",
                        "Allow Connected Accounts read access in Composio.",
                    )
            if response.status_code in {401, 403}:
                raise OnboardingError(
                    f"{label} couldn’t verify this key. Check the key and its permissions."
                )
            if response.status_code != 200:
                raise KeyCheckUnavailable(unavailable)
    except (httpx.HTTPError, TimeoutError):
        raise KeyCheckUnavailable(unavailable) from None


def install_key_updates(
    path: Path, updates: Mapping[str, str | None], activate: Callable[[set[str]], None]
) -> None:
    """Restore the last saved configuration if the candidate cannot become active."""
    if path.is_symlink() or (path.exists() and not path.is_file()):
        raise OnboardingError("The configuration path isn’t a regular file.")
    previous = path.read_bytes() if path.is_file() else None
    cleared = write_env_updates(path, updates)
    try:
        activate(cleared)
    except Exception:
        if previous is None:
            path.unlink(missing_ok=True)
        else:
            _atomic_write_bytes(path, previous)
        raise
