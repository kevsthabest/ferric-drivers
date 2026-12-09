"""Decode only the synthetic RAMSNAP rehearsal format. Never qualifies DMA."""
import argparse
import json
from pathlib import Path
import struct

HEADER = struct.Struct("<4sBBH")
WIDTH = 64
SIZE = HEADER.size + 3 * WIDTH
OLD = bytes([0xA5]) * WIDTH
TAG = b"SNAP-TAG-1"
NEW = OLD[:8] + TAG + OLD[8 + len(TAG):]
PARTIAL = OLD[:8] + TAG[:1] + OLD[9:]
CASES = {
    0: (OLD, NEW, "synthetic_late_transition"),
    1: (NEW, NEW, "synthetic_visible_at_first_sample"),
    2: (OLD, OLD, "synthetic_no_transition"),
    3: (OLD, PARTIAL, "synthetic_partial_transition"),
}


def decode(raw):
    if len(raw) != SIZE:
        raise ValueError("wrong snapshot record length")
    magic, case, count, width = HEADER.unpack_from(raw)
    if magic != b"RSN1" or count != 3 or width != WIDTH or case not in CASES:
        raise ValueError("unexpected snapshot header")
    baseline, first, later = (
        raw[i:i + WIDTH] for i in range(HEADER.size, SIZE, WIDTH)
    )
    expected_first, expected_later, verdict = CASES[case]
    if (baseline, first, later) != (OLD, expected_first, expected_later):
        raise ValueError("snapshot bytes do not match the declared synthetic case")
    return {
        "case": case,
        "verdict": verdict,
        "dma_qualified": False,
        "changed_offsets": [i for i in range(WIDTH) if first[i] != later[i]],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("record", type=Path)
    args = parser.parse_args()
    try:
        with args.record.open("rb") as file:
            raw = file.read(SIZE + 1)
        print(json.dumps(decode(raw)))
    except (OSError, ValueError) as exc:
        parser.exit(2, f"snapshot refused: {exc}\n")


if __name__ == "__main__":
    main()
