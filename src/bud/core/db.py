"""Single-owner thread-local SQLite WAL connection pool and backup helpers."""

from __future__ import annotations

import atexit
import os
import sqlite3
import tempfile
import threading
from collections.abc import Generator
from contextlib import closing, contextmanager, suppress
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Literal


@dataclass
class _PoolEntry:
    conn: sqlite3.Connection
    stat: tuple[int, int] | None
    epoch: int
    timeout_ms: int
    depth: int = 0


_IsolationLevel = Literal["DEFERRED", "EXCLUSIVE", "IMMEDIATE"] | None
_PoolKey = tuple[str, _IsolationLevel, bool]
_LOCAL = threading.local()
_LOCK = threading.Lock()
_GLOBAL_EPOCH = 0
_PATH_EPOCHS: dict[str, int] = {}
_OPEN_CONNS: set[sqlite3.Connection] = set()


def _resolve_path(path: Path) -> Path:
    return path.expanduser().resolve()


def _file_identity(path: Path) -> tuple[int, int] | None:
    try:
        info = os.stat(path)
    except FileNotFoundError:
        return None
    return (info.st_dev, info.st_ino)


def _pool() -> dict[_PoolKey, _PoolEntry]:
    pool: dict[_PoolKey, _PoolEntry] | None = getattr(_LOCAL, "connections", None)
    if pool is None:
        pool = {}
        _LOCAL.connections = pool
    return pool


def _close_connection(conn: sqlite3.Connection) -> None:
    with _LOCK:
        _OPEN_CONNS.discard(conn)
    with suppress(sqlite3.Error):
        conn.close()


def _configure_connection(conn: sqlite3.Connection, timeout_ms: int) -> None:
    conn.execute(f"PRAGMA busy_timeout = {timeout_ms}")
    conn.execute("PRAGMA foreign_keys = ON")
    mode_row = conn.execute("PRAGMA journal_mode").fetchone()
    if mode_row is None or str(mode_row[0]).lower() != "wal":
        conn.execute("PRAGMA journal_mode = WAL")
    conn.execute("PRAGMA synchronous = NORMAL")


def _open_pooled(
    resolved: Path,
    *,
    key: _PoolKey,
    timeout: float,
    isolation_level: _IsolationLevel,
    row_factory: Any,
) -> _PoolEntry:
    timeout_ms = max(5000, int(timeout * 1000))
    epoch = _GLOBAL_EPOCH + _PATH_EPOCHS.get(key[0], 0)
    conn = sqlite3.connect(
        resolved,
        timeout=timeout,
        isolation_level=isolation_level,
        check_same_thread=False,
    )
    if row_factory is not None:
        conn.row_factory = row_factory
    try:
        _configure_connection(conn, timeout_ms)
    except BaseException:
        with suppress(sqlite3.Error):
            conn.close()
        raise
    with _LOCK:
        _OPEN_CONNS.add(conn)
    return _PoolEntry(
        conn=conn,
        stat=_file_identity(resolved),
        epoch=epoch,
        timeout_ms=timeout_ms,
    )


def _checkout(
    path: Path,
    *,
    timeout: float,
    isolation_level: _IsolationLevel,
    row_factory: Any,
) -> tuple[_PoolKey, _PoolEntry]:
    resolved = _resolve_path(path)
    key: _PoolKey = (str(resolved), isolation_level, row_factory is not None)
    pool = _pool()
    entry = pool.get(key)
    current_epoch = _GLOBAL_EPOCH + _PATH_EPOCHS.get(key[0], 0)
    current_stat = _file_identity(resolved)
    stale = entry is not None and (
        entry.epoch != current_epoch
        or (entry.stat is not None and entry.stat != current_stat)
        or (entry.stat is None and current_stat is not None)
    )
    if stale and entry is not None and entry.depth == 0:
        pool.pop(key, None)
        _close_connection(entry.conn)
        entry = None
    if entry is None:
        entry = _open_pooled(
            resolved,
            key=key,
            timeout=timeout,
            isolation_level=isolation_level,
            row_factory=row_factory,
        )
        pool[key] = entry
    elif entry.depth == 0:
        entry.conn.row_factory = row_factory
        desired_ms = max(5000, int(timeout * 1000))
        if desired_ms > entry.timeout_ms:
            entry.conn.execute(f"PRAGMA busy_timeout = {desired_ms}")
            entry.timeout_ms = desired_ms
    return key, entry


@contextmanager
def connect(
    path: Path,
    *,
    timeout: float = 5.0,
    isolation_level: _IsolationLevel = "DEFERRED",
    row_factory: Any = None,
) -> Generator[sqlite3.Connection]:
    """Borrow a thread-local WAL connection to `path`, managing commit/rollback at depth 0."""
    key, entry = _checkout(
        path,
        timeout=timeout,
        isolation_level=isolation_level,
        row_factory=row_factory,
    )
    entry.depth += 1
    try:
        yield entry.conn
    except BaseException:
        if entry.depth == 1:
            with suppress(sqlite3.Error):
                if entry.conn.in_transaction:
                    entry.conn.rollback()
        raise
    else:
        if entry.depth == 1 and isolation_level is not None and entry.conn.in_transaction:
            entry.conn.commit()
    finally:
        entry.depth -= 1
        if entry.depth == 0:
            entry.stat = _file_identity(Path(key[0]))


@contextmanager
def transaction(
    path: Path,
    *,
    timeout: float = 5.0,
    row_factory: Any = None,
    immediate: bool = False,
) -> Generator[sqlite3.Connection]:
    """Borrow a thread-local WAL connection inside an explicit or deferred transaction."""
    with connect(path, timeout=timeout, row_factory=row_factory) as db:
        if immediate and not db.in_transaction:
            db.execute("BEGIN IMMEDIATE")
        yield db


def memory_connection(*, check_same_thread: bool = False) -> sqlite3.Connection:
    """Open a private in-memory SQLite connection for transient stores."""
    return sqlite3.connect(":memory:", check_same_thread=check_same_thread)


@contextmanager
def read_only(path: Path, *, timeout: float = 2.0) -> Generator[sqlite3.Connection]:
    """Open an unpooled read-only connection without creating WAL sidecars."""
    resolved = _resolve_path(path)
    with closing(sqlite3.connect(f"file:{resolved}?mode=ro", uri=True, timeout=timeout)) as db:
        yield db


def backup_sqlite(src: Path, dst: Path, *, timeout: float = 5.0) -> None:
    """Copy a SQLite database online via the SQLite backup API and replace `dst` atomically."""
    dst.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
    fd, temp_name = tempfile.mkstemp(dir=dst.parent, prefix=f".{dst.name}-", suffix=".tmp")
    os.close(fd)
    temp_path = Path(temp_name)
    try:
        temp_path.chmod(0o600)
        with (
            read_only(src, timeout=timeout) as source_db,
            closing(sqlite3.connect(temp_path)) as dest_db,
        ):
            source_db.backup(dest_db)
        os.replace(temp_path, dst)
        close_path(dst)
    finally:
        temp_path.unlink(missing_ok=True)


def close_path(path: Path) -> None:
    """Invalidate pooled connections for `path` and close idle ones on the current thread."""
    resolved = str(_resolve_path(path))
    with _LOCK:
        _PATH_EPOCHS[resolved] = _PATH_EPOCHS.get(resolved, 0) + 1
    pool = _pool()
    for key in [k for k in pool if k[0] == resolved]:
        entry = pool[key]
        if entry.depth == 0:
            pool.pop(key, None)
            _close_connection(entry.conn)


def close_all() -> None:
    """Close every open pooled SQLite connection registered in this process."""
    global _GLOBAL_EPOCH
    pool = _pool()
    for key, entry in list(pool.items()):
        if entry.depth == 0:
            pool.pop(key, None)
            _close_connection(entry.conn)
    with _LOCK:
        _GLOBAL_EPOCH += 1
        remaining = list(_OPEN_CONNS)
        _OPEN_CONNS.clear()
    for conn in remaining:
        with suppress(sqlite3.Error):
            conn.close()


atexit.register(close_all)
