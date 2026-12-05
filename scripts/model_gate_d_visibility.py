"""Offline Gate D observation model. No hardware, networking or runtime hooks."""
from dataclasses import dataclass
from enum import Enum
from itertools import permutations
import unittest


class Result(Enum):
    OBSERVED = "observed-at-completion-model-only"
    INDETERMINATE = "visible-by-cpu-sample-only"
    INCOMPLETE = "not-host-visible-by-cpu-sample"
    INVALID = "invalid-observation"


@dataclass(frozen=True)
class Snapshot:
    token: tuple[int, int]
    sequence: int


def observe(prior: tuple[int, int], expected: tuple[int, int], *,
            srev: int, read_sequence: int, before: Snapshot,
            sample: Snapshot, after: Snapshot,
            at_completion: Snapshot | None = None) -> Result:
    """An optional independent completion observation is never inferred from a sample."""
    if (srev != 0x78 or before.token != prior
            or not before.sequence < read_sequence <= sample.sequence < after.sequence
            or (at_completion is not None
                and at_completion.sequence != read_sequence)):
        return Result.INVALID
    # Both words must change so each can independently discriminate stale data.
    if len(prior) != 2 or len(expected) != 2 or any(
            x == y for x, y in zip(prior, expected)):
        return Result.INVALID
    observations = ([at_completion] if at_completion is not None else []) + [sample, after]
    last = prior
    for i, current in enumerate(observations):
        if len(current.token) != 2:
            return Result.INVALID
        for old, new, seen, prev in zip(prior, expected, current.token, last):
            if seen not in (old, new) or (prev == new and seen != new):
                return Result.INVALID
        if i and observations[i - 1].sequence == current.sequence and last != current.token:
            return Result.INVALID
        last = current.token
    if sample.token != expected:
        return Result.INCOMPLETE
    if at_completion is None or at_completion.token != expected:
        return Result.INDETERMINATE
    return Result.OBSERVED


PRIOR = (0, 0)
TOKEN = (0x13579BDF, 0xECA86420)


def fixture(events: tuple[str, ...], *, srev: int = 0x78,
            independent: bool = True) -> Result:
    """Synthetic visibility times; no ordering rule imposed on the two writes."""
    if sorted(events) != ["first", "read", "sample", "second"]:
        raise ValueError("schedule must contain two writes, one completion, and one sample")
    words = list(PRIOR)
    for sequence, event in enumerate(events, start=1):
        if event == "read":
            at = Snapshot(tuple(words), sequence)
        elif event == "sample":
            sample = Snapshot(tuple(words), sequence)
        else:
            i = 0 if event == "first" else 1
            words[i] = TOKEN[i]
    return observe(PRIOR, TOKEN, srev=srev, read_sequence=at.sequence,
                   before=Snapshot(PRIOR, 0), sample=sample,
                   after=Snapshot(tuple(words), len(events) + 1),
                   at_completion=at if independent else None)


class TestModel(unittest.TestCase):
    def check(self, *, before=Snapshot(PRIOR, 0), sample=Snapshot(TOKEN, 3),
              after=Snapshot(TOKEN, 4), at=Snapshot(TOKEN, 2), srev=0x78):
        return observe(PRIOR, TOKEN, srev=srev, read_sequence=2,
                       before=before, sample=sample, after=after, at_completion=at)

    def test_all_twelve_valid_schedules(self):
        counts = {result: 0 for result in Result}
        for schedule in permutations(("first", "second", "read", "sample")):
            if schedule.index("sample") < schedule.index("read"):
                continue
            with self.subTest(schedule=schedule):
                tail = max(schedule.index("first"), schedule.index("second"))
                if tail < schedule.index("read"):
                    expected = Result.OBSERVED
                elif tail < schedule.index("sample"):
                    expected = Result.INDETERMINATE
                else:
                    expected = Result.INCOMPLETE
                actual = fixture(schedule)
                self.assertIs(actual, expected)
                counts[actual] += 1
        self.assertEqual(list(counts.values()), [2, 4, 6, 0])

    def test_explicit_between_completion_and_sample(self):
        self.assertIs(fixture(("first", "read", "second", "sample")),
                      Result.INDETERMINATE)
        self.assertIs(fixture(("read", "first", "second", "sample")),
                      Result.INDETERMINATE)

    def test_no_independent_sample_cannot_prove_completion(self):
        self.assertIs(fixture(("first", "second", "read", "sample"),
                              independent=False), Result.INDETERMINATE)

    def test_eventual_arrival_cannot_repair_missing_sample(self):
        self.assertIs(fixture(("first", "read", "sample", "second")),
                      Result.INCOMPLETE)

    def test_all_ones_and_wrong_endpoint_are_invalid(self):
        for srev in (0xFF, 0xFFFFFFFF, 0x00, 0x79):
            with self.subTest(srev=srev):
                self.assertIs(self.check(srev=srev), Result.INVALID)

    def test_stale_or_unknown_prior_is_invalid(self):
        for seen in (TOKEN, (7, 9)):
            with self.subTest(seen=seen):
                self.assertIs(self.check(before=Snapshot(seen, 0)), Result.INVALID)

    def test_unknown_word_is_anomaly_not_delay(self):
        seen = (TOKEN[0], 7)
        self.assertIs(self.check(at=Snapshot(seen, 2)), Result.INVALID)
        self.assertIs(self.check(at=None, sample=Snapshot(seen, 3)), Result.INVALID)

    def test_misordered_or_contradictory_evidence_is_invalid(self):
        self.assertIs(self.check(sample=Snapshot(TOKEN, 1)), Result.INVALID)
        self.assertIs(self.check(at=Snapshot(TOKEN, 3)), Result.INVALID)
        self.assertIs(self.check(at=Snapshot(PRIOR, 2), sample=Snapshot(TOKEN, 2)),
                      Result.INVALID)

    def test_same_instant_needs_independent_evidence(self):
        self.assertIs(self.check(sample=Snapshot(TOKEN, 2)), Result.OBSERVED)
        self.assertIs(self.check(at=None, sample=Snapshot(TOKEN, 2)),
                      Result.INDETERMINATE)

    def test_later_change_invalidates_positive_observation(self):
        for later in (PRIOR, (TOKEN[0], 7)):
            with self.subTest(later=later):
                self.assertIs(self.check(after=Snapshot(later, 4)), Result.INVALID)


if __name__ == "__main__":
    unittest.main()
