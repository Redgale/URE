import math
import sqlite3

import pytest

from inventory import _weigh
from inventory.store import Part, Store, opened


@pytest.fixture
def store(tmp_path):
    with opened(tmp_path / "parts.db") as s:
        yield s


@pytest.mark.parametrize("values", [[], [1], [0.1] * 10, (1e16, 1.0, 1.0)])
def test_total_is_exact(values):
    assert _weigh.total(values) == math.fsum(values)


def test_total_passes_errors_on():
    with pytest.raises(ValueError, match="a weight of -2 is impossible"):
        _weigh.total([1, -2])
    with pytest.raises(TypeError):
        _weigh.total(["heavy"])
    with pytest.raises(ZeroDivisionError):
        _weigh.total(1 / n for n in (1, 0))


def test_adding_twice_counts_up(store):
    store.add(Part("bolt", 2.5, 4), Part("nut", 1))
    store.add(Part("bolt", 2.5))
    assert list(store) == [Part("bolt", 2.5, 5), Part("nut", 1.0)]
    assert store.weight() == 13.5


def test_a_failed_change_leaves_nothing(store):
    with pytest.raises(sqlite3.IntegrityError):
        store.add(Part("ok", 1), Part("bad", None))
    assert list(store) == []


def test_it_is_still_there_next_time(tmp_path):
    for expected in (1, 2):
        s = Store(tmp_path / "parts.db")
        s.add(Part("bolt", 1))
        assert next(iter(s)).count == expected
        s.close()
