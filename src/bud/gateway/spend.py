"""A persistent SQLite counter for pydantic-ai-harness's SpendLimits.

Each batch commits atomically. Response tokens prevent double counting when recovery
reaches the store without its durable journal. Unknown or expired keys read as zero.
"""

import asyncio
import sqlite3
import threading
from collections.abc import Callable, Generator, Mapping, Sequence
from contextlib import contextmanager, suppress
from datetime import UTC, datetime
from decimal import Decimal
from pathlib import Path
from uuid import uuid4

from pydantic_ai.messages import ModelResponse
from pydantic_ai_harness import SpendLimits
from pydantic_ai_harness.spend import Budget, SpendEntry, Spent

from bud.gateway.registry import ModelSpec, Registry

SCHEMA = """
CREATE TABLE IF NOT EXISTS spend (
    key TEXT PRIMARY KEY,
    usd TEXT NOT NULL,
    tokens INTEGER NOT NULL,
    requests INTEGER NOT NULL,
    unpriced INTEGER NOT NULL,
    expires REAL
);
CREATE TABLE IF NOT EXISTS spend_applied (
    key TEXT NOT NULL,
    token TEXT NOT NULL,
    expires REAL,
    PRIMARY KEY (key, token)
);
CREATE TABLE IF NOT EXISTS spend_holds (
    hold_id TEXT PRIMARY KEY,
    key TEXT NOT NULL,
    usd TEXT NOT NULL,
    expires REAL NOT NULL
);
CREATE INDEX IF NOT EXISTS spend_holds_by_key ON spend_holds(key, expires);
"""


class SqliteSpendStore:
    def __init__(self, path: Path, *, clock: Callable[[], datetime] = lambda: datetime.now(UTC)):
        path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
        self.path = path
        self.clock = clock
        self._local = threading.local()
        self._conns: list[sqlite3.Connection] = []
        self._conns_lock = threading.Lock()
        with self._connect() as db:
            db.executescript(SCHEMA)

    def _open_connection(self) -> sqlite3.Connection:
        db = sqlite3.connect(self.path, timeout=5, isolation_level=None, check_same_thread=False)
        db.execute("PRAGMA journal_mode=WAL")
        db.execute("PRAGMA synchronous=NORMAL")
        db.execute("PRAGMA busy_timeout=5000")
        db.execute("PRAGMA temp_store=MEMORY")
        with self._conns_lock:
            self._conns.append(db)
        return db

    def close(self) -> None:
        with self._conns_lock:
            conns, self._conns = self._conns, []
        self._local = threading.local()
        for db in conns:
            with suppress(sqlite3.Error):
                db.close()

    def __del__(self) -> None:
        self.close()

    @contextmanager
    def _connect(self) -> Generator[sqlite3.Connection]:
        db: sqlite3.Connection | None = getattr(self._local, "db", None)
        if db is None:
            db = self._open_connection()
            self._local.db = db
        yield db

    @staticmethod
    def _read_committed(
        db: sqlite3.Connection, keys: Sequence[str], now: float
    ) -> dict[str, Spent]:
        if not keys:
            return {}
        totals = dict.fromkeys(keys, Spent())
        for key, usd, tokens, requests, unpriced in db.execute(
            f"SELECT key, usd, tokens, requests, unpriced FROM spend WHERE key IN "
            f"({','.join('?' * len(keys))}) AND (expires IS NULL OR expires > ?)",
            [*keys, now],
        ):
            totals[key] = Spent(
                usd=Decimal(usd), tokens=tokens, requests=requests, unpriced_requests=unpriced
            )
        return totals

    @staticmethod
    def _read_holds(db: sqlite3.Connection, keys: Sequence[str], now: float) -> dict[str, Decimal]:
        if not keys:
            return {}
        held: dict[str, Decimal] = dict.fromkeys(keys, Decimal(0))
        for key, usd in db.execute(
            f"SELECT key, usd FROM spend_holds WHERE key IN "
            f"({','.join('?' * len(keys))}) AND expires > ?",
            [*keys, now],
        ):
            held[key] += Decimal(usd)
        return held

    @classmethod
    def _read(cls, db: sqlite3.Connection, keys: Sequence[str], now: float) -> dict[str, Spent]:
        if not keys:
            return {}
        totals = cls._read_committed(db, keys, now)
        held = cls._read_holds(db, keys, now)
        for key, hold_usd in held.items():
            if hold_usd:
                cur = totals[key]
                totals[key] = Spent(
                    usd=cur.usd + hold_usd,
                    tokens=cur.tokens,
                    requests=cur.requests,
                    unpriced_requests=cur.unpriced_requests,
                )
        return totals

    async def get_many(self, keys: Sequence[str]) -> Mapping[str, Spent]:
        return await asyncio.to_thread(self._get_many, keys)

    def _get_many(self, keys: Sequence[str]) -> Mapping[str, Spent]:
        with self._connect() as db:
            return self._read(db, keys, self.clock().timestamp())

    async def reserve(
        self,
        key: str,
        usd: Decimal,
        *,
        cap: Decimal,
        ttl_seconds: float = 300.0,
        committed_floor: Decimal = Decimal(0),
        hold_id: str | None = None,
    ) -> str | None:
        return await asyncio.to_thread(
            self.reserve_sync,
            key,
            usd,
            cap=cap,
            ttl_seconds=ttl_seconds,
            committed_floor=committed_floor,
            hold_id=hold_id,
        )

    def reserve_sync(
        self,
        key: str,
        usd: Decimal,
        *,
        cap: Decimal,
        ttl_seconds: float = 300.0,
        committed_floor: Decimal = Decimal(0),
        hold_id: str | None = None,
    ) -> str | None:
        now = self.clock().timestamp()
        hid = hold_id or uuid4().hex
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            try:
                db.execute("DELETE FROM spend_holds WHERE expires <= ?", [now])
                committed = max(self._read_committed(db, [key], now)[key].usd, committed_floor)
                held = self._read_holds(db, [key], now)[key]
                if committed + held + usd > cap:
                    db.execute("ROLLBACK")
                    return None
                db.execute(
                    "INSERT INTO spend_holds (hold_id, key, usd, expires) VALUES (?, ?, ?, ?)",
                    [hid, key, str(usd), now + ttl_seconds],
                )
                db.execute("COMMIT")
            except BaseException:
                db.execute("ROLLBACK")
                raise
        return hid

    async def release(self, hold_id: str) -> None:
        await asyncio.to_thread(self.release_sync, hold_id)

    def release_sync(self, hold_id: str) -> None:
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            try:
                db.execute("DELETE FROM spend_holds WHERE hold_id = ?", [hold_id])
                db.execute("COMMIT")
            except BaseException:
                db.execute("ROLLBACK")
                raise

    async def add_many(self, entries: Sequence[SpendEntry]) -> Mapping[str, Spent]:
        return await asyncio.to_thread(self._add_many, entries)

    def _add_many(self, entries: Sequence[SpendEntry]) -> Mapping[str, Spent]:
        if not entries:
            return {}
        now = self.clock().timestamp()
        with self._connect() as db:
            db.execute("BEGIN IMMEDIATE")
            try:
                db.execute("DELETE FROM spend WHERE expires IS NOT NULL AND expires <= ?", [now])
                db.execute(
                    "DELETE FROM spend_applied WHERE expires IS NOT NULL AND expires <= ?", [now]
                )
                for entry in entries:
                    expires = now + entry.ttl.total_seconds() if entry.ttl is not None else None
                    if entry.token is not None:
                        claimed = db.execute(
                            "INSERT OR IGNORE INTO spend_applied VALUES (?, ?, ?)",
                            [entry.key, entry.token, expires],
                        ).rowcount
                        if not claimed:
                            continue  # This response already counted against this key.
                    current = self._read_committed(db, [entry.key], now)[entry.key]
                    db.execute(
                        "INSERT OR REPLACE INTO spend VALUES (?, ?, ?, ?, ?, ?)",
                        [
                            entry.key,
                            str(current.usd + entry.usd),
                            current.tokens + entry.tokens,
                            current.requests + entry.requests,
                            current.unpriced_requests + entry.unpriced,
                            expires,
                        ],
                    )
                totals = self._read_committed(db, [entry.key for entry in entries], now)
                db.execute("COMMIT")
            except BaseException:
                db.execute("ROLLBACK")
                raise
        return totals


def build_spend_limits(
    path: Path, registry: Registry | Callable[[], Registry], daily_usd: Decimal
) -> SpendLimits | None:
    """A daily USD cap over every model response, priced from bud's model registry.

    None when the cap is zero (off). A response from a model the registry has no price
    for counts its tokens and requests but no dollars.
    """
    if daily_usd <= 0:
        return None
    if isinstance(registry, Registry):
        static_specs: dict[str, ModelSpec] | None = {spec.id: spec for spec in registry.models}
        getter: Callable[[], Registry] | None = None
    else:
        static_specs = None
        getter = registry

    def price(response: ModelResponse) -> Decimal | None:
        # Gateway metadata identifies the route, including custom endpoints with the same name.
        route = (response.metadata or {}).get("bud_model_id")
        if not isinstance(route, str):
            return None
        if static_specs is not None:
            spec = static_specs.get(route)
        else:
            assert getter is not None
            spec = next((item for item in getter().models if item.id == route), None)
        cost = spec.cost(response.usage) if spec is not None else None
        return Decimal(str(cost)) if cost is not None else None

    return SpendLimits(
        budgets=[Budget(usd=daily_usd, window="day", warn_at=0.8, name="daily")],
        store=SqliteSpendStore(path),
        price=price,
    )
