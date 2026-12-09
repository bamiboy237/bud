"""Atomic filesystem write helpers with explicit permissions."""

from __future__ import annotations

import json
import os
import tempfile
from pathlib import Path
from typing import Any


def write_bytes_atomic(path: Path, data: bytes, *, mode: int = 0o600) -> None:
    """Write bytes atomically via a same-directory temporary file with fsync."""
    path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
    fd, temp_name = tempfile.mkstemp(dir=path.parent, prefix=f".{path.name}-", suffix=".tmp")
    temp_path = Path(temp_name)
    try:
        os.fchmod(fd, mode)
        with os.fdopen(fd, "wb") as stream:
            stream.write(data)
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(temp_path, path)
    finally:
        temp_path.unlink(missing_ok=True)


def write_text_atomic(path: Path, text: str, *, mode: int = 0o600) -> None:
    """Write UTF-8 text atomically via a same-directory temporary file with fsync."""
    write_bytes_atomic(path, text.encode("utf-8"), mode=mode)


def write_json_atomic(
    path: Path,
    data: Any,
    *,
    mode: int = 0o600,
    indent: int | None = 2,
    ensure_ascii: bool = True,
) -> None:
    """Serialize JSON and replace `path` atomically."""
    payload = json.dumps(data, indent=indent, ensure_ascii=ensure_ascii)
    write_text_atomic(path, payload, mode=mode)
