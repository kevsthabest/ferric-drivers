"""Offline Gate D observation model. No hardware, networking or runtime hooks."""
from dataclasses import dataclass
from enum import Enum
from itertools import permutations
import unittest


class Result(Enum):
    OBSERVED = "observed-at-checkpoint-model-only"
    INCOMPLETE = "not-host-visible-at-checkpoint"
    INVALID = "invalid-observation"


@dataclass(frozen=True)
class Snapshot:
    srev: int
    token: tuple[int, int]
    sequence: int


def observe(expected: tuple[int, int], before: Snapshot, at: Snapshot,
            after: Snapshot) -> Result:
    """Pure classification of an observation, never a DMA qualification."""
    # A fresh token per trial prevents stale payload from masquerading as progress.
    # The model has two words to exercise torn visibility, not simulate caching.
    if (not before.sequence < at.sequence < after.sequence
            or at.srev != 0x78 or before.token == expected):
        return Result.INVALID
    if at.token != expected:
        return Result.INCOMPLETE
    if after.token != expected:
        return Result.INVALID
    return Result.OBSERVED


def fixture(events: tuple[str, ...], *, srev: int = 0x78,
            previous: tuple[int, int] = (0, 0)) -> Result:
    """Synthetic writes each become visible independently; read need not order them."""
    if sorted(events) != ["first", "read", "second"]:
        raise ValueError("schedule must contain exactly two writes and one read")
    token = (0x13579BDF, 0xECA86420)
    words = list(previous)
    before = Snapshot(srev, previous, 0)
    for sequence, event in enumerate(events, start=1):
        if event == "read":
            at = Snapshot(srev, tuple(words), sequence)
        else:
            i = 0 if event == "first" else 1
            words[i] = token[i]
    after = Snapshot(srev, tuple(words), len(events) + 1)
    return observe(token, before, at, after)


class TestModel(unittest.TestCase):
    def test_all_six_visibility_schedules(self):
        for schedule in permutations(("first", "second", "read")):
            with self.subTest(schedule=schedule):
                expected = Result.OBSERVED if schedule[-1] == "read" else Result.INCOMPLETE
                self.assertIs(fixture(schedule), expected)

    def test_eventual_arrival_cannot_rescue_late_write(self):
        self.assertIs(fixture(("first", "read", "second")), Result.INCOMPLETE)

    def test_all_ones_and_wrong_endpoint_are_invalid(self):
        for srev in (0xFF, 0xFFFFFFFF, 0x00, 0x79):
            with self.subTest(srev=srev):
                self.assertIs(fixture(("first", "second", "read"), srev=srev), Result.INVALID)

    def test_stale_matching_token_is_invalid(self):
        self.assertIs(fixture(("first", "second", "read"),
                              previous=(0x13579BDF, 0xECA86420)), Result.INVALID)

    def test_cannot_use_delayed_sample_as_checkpoint(self):
        self.assertIs(observe((1, 2), Snapshot(0x78, (0, 0), 0),
                              Snapshot(0x78, (1, 2), 3),
                              Snapshot(0x78, (1, 2), 2)), Result.INVALID)

    def test_later_change_invalidates_positive_observation(self):
        self.assertIs(observe((1, 2), Snapshot(0x78, (0, 0), 0),
                              Snapshot(0x78, (1, 2), 1),
                              Snapshot(0x78, (1, 3), 2)), Result.INVALID)


if __name__ == "__main__":
    unittest.main()
