from __future__ import annotations

import contextlib
import csv
import dataclasses
import pathlib
import sqlite3

from . import _weigh


@dataclasses.dataclass(frozen=True, order=True)
class Part:
    name: str
    grams: float
    count: int = 1


class Store:
    def __init__(self, path: pathlib.Path | str) -> None:
        self.db = sqlite3.connect(path)
        with self.db:
            self.db.execute("CREATE TABLE IF NOT EXISTS parts (name TEXT PRIMARY KEY, grams REAL NOT NULL, count INTEGER NOT NULL)")

    def close(self) -> None:
        self.db.close()

    def add(self, *parts: Part) -> None:
        with self.db:
            self.db.executemany("INSERT INTO parts VALUES (?, ?, ?) ON CONFLICT (name) DO UPDATE SET count = count + excluded.count", [dataclasses.astuple(p) for p in parts])

    def load(self, path: pathlib.Path) -> int:
        with path.open(newline="", encoding="utf-8") as f:
            parts = [Part(r["name"], float(r["grams"]), int(r["count"])) for r in csv.DictReader(f)]
        self.add(*parts)
        return len(parts)

    def __iter__(self):
        return (Part(*row) for row in self.db.execute("SELECT name, grams, count FROM parts ORDER BY name"))

    def weight(self) -> float:
        return _weigh.total(p.grams * p.count for p in self)


@contextlib.contextmanager
def opened(path):
    store = Store(path)
    try:
        yield store
    finally:
        store.close()
