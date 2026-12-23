"""Explicit, durable checkpoints for full-prefix live snapshots."""
import asyncio
import json
import sqlite3
import subprocess
from contextlib import aclosing, closing

from anp_session import subscribe


class Checkpoints:
    def __init__(self, path, validator):
        self.path = path
        self.validator = validator
        with closing(sqlite3.connect(path)) as db:
            db.execute("""CREATE TABLE IF NOT EXISTS live_cursor(
                principal TEXT, run TEXT, record BLOB NOT NULL,
                PRIMARY KEY(principal, run))""")

    def _validate(self, record):
        if not isinstance(record, bytes) or not 0 < len(record) <= 65536:
            raise ValueError("invalid snapshot size")
        result = subprocess.run([self.validator, "inspect-run"], input=record,
                                capture_output=True, timeout=5)
        if result.returncode:
            raise ValueError("invalid snapshot")
        return json.loads(record)

    def _compare(self, principal, record, commit):
        if not principal:
            raise ValueError("authenticated source required")
        current = self._validate(record)
        key = (principal, current["run"])
        with closing(sqlite3.connect(self.path)) as db, db:
            db.execute("BEGIN IMMEDIATE" if commit else "BEGIN")
            row = db.execute("SELECT record FROM live_cursor WHERE principal=? AND run=?", key).fetchone()
            start = 0
            if row:
                old = self._validate(row[0])
                before, after = old["events"], current["events"]
                shared = min(len(before), len(after))
                if (old["run"] != current["run"] or old["agents"] != current["agents"]
                        or before[:shared] != after[:shared]):
                    raise ValueError("divergent snapshot history")
                start = len(before)
            pending = current["events"][start:]
            if commit and pending:
                db.execute("INSERT OR REPLACE INTO live_cursor VALUES(?,?,?)", (*key, record))
            return pending

    def pending(self, principal, record):
        return self._compare(principal, record, False)

    def acknowledge(self, principal, record):
        return len(self._compare(principal, record, True))

    async def consume(self, endpoint, context, channel, principal, handler, **options):
        """One active consumer per source. Handler errors leave progress unchanged."""
        async with aclosing(subscribe(endpoint, context, 2, channel, **options)) as stream:
            async for record in stream:
                events = await asyncio.to_thread(self.pending, principal, record)
                if events:
                    await handler(json.loads(record), events)
                    await asyncio.to_thread(self.acknowledge, principal, record)


if __name__ == "__main__":
    import argparse
    import sys

    parser = argparse.ArgumentParser(description="Check or commit one complete live snapshot from stdin")
    parser.add_argument("mode", choices=["pending", "ack"])
    parser.add_argument("database")
    parser.add_argument("validator")
    parser.add_argument("principal")
    args = parser.parse_args()
    checkpoints = Checkpoints(args.database, args.validator)
    record = sys.stdin.buffer.read(65537)
    if args.mode == "pending":
        print(len(checkpoints.pending(args.principal, record)))
    else:
        print(checkpoints.acknowledge(args.principal, record))
