"""Inspect an independently pinned ACPI FADT file. Never touch hardware."""
import argparse
import hashlib
import hmac
import json
from pathlib import Path
import re
import struct

# ACPI fixed hardware timer registers are optional. This host verifier is
# intentionally narrower than ACPI: accept a single, unambiguous I/O range.
FIXED_HEADER_SIZE = 116
LEGACY_V2_SIZE = 132  # ACPICA ACPI_FADT_V2_SIZE; ends before extended GAS fields.
MAX_FADT_SIZE = 4096
FLAGS_OFFSET = 112
TIMER_EXTENDED = 1 << 8
HW_REDUCED = 1 << 20
X_TIMER_OFFSET = 208
TIMER_BYTES = 4
PM_TIMER_HZ = 3_579_545


def inspect_fadt(table, expected_sha256):
    """Return a candidate descriptor only, not permission to read a port."""
    if type(table) is not bytes or not FIXED_HEADER_SIZE <= len(table) <= MAX_FADT_SIZE:
        raise ValueError("invalid FADT extent")
    if not isinstance(expected_sha256, str) or not re.fullmatch(r"[0-9a-fA-F]{64}", expected_sha256):
        raise ValueError("independent FADT SHA-256 pin is required")
    digest = hashlib.sha256(table).hexdigest()
    if not hmac.compare_digest(digest, expected_sha256.lower()):
        raise ValueError("FADT digest does not match independent pin")
    length, = struct.unpack_from("<I", table, 4)
    revision = table[8]
    if table[:4] != b"FACP" or length != len(table) or sum(table) & 0xff:
        raise ValueError("invalid FADT signature, declared length, or ACPI checksum")
    if revision == 0 or (revision == 1 and length != FIXED_HEADER_SIZE):
        raise ValueError("unsupported FADT revision or size")
    # Some revision-2 firmware has the exact short V2 layout, with no X_PM_TMR_BLK.
    # Do not treat another short table or revision as evidence that GAS is absent.
    legacy_v2 = revision == 2 and length == LEGACY_V2_SIZE
    if FIXED_HEADER_SIZE < length < X_TIMER_OFFSET + 12 and not legacy_v2:
        raise ValueError("partial extended FADT")

    flags, = struct.unpack_from("<I", table, FLAGS_OFFSET)
    legacy, = struct.unpack_from("<I", table, 76)
    if flags & HW_REDUCED or table[91] != TIMER_BYTES:
        raise ValueError("no supported fixed PM timer block")
    port, location = legacy, "legacy"
    if length >= X_TIMER_OFFSET + 12:
        space, width, bit_offset, access, address = struct.unpack_from("<BBBBQ", table, X_TIMER_OFFSET)
        if any((space, width, bit_offset, access, address)):
            if (space, width, bit_offset) != (1, 32, 0) or access not in (0, 3) or address == 0:
                raise ValueError("unsupported extended PM timer address")
            if legacy != 0 and legacy != address:
                raise ValueError("legacy and extended PM timer locations disagree")
            port, location = address, "extended"
    if port == 0 or port % TIMER_BYTES or port > 0xffff - (TIMER_BYTES - 1):
        raise ValueError("invalid PM timer I/O range")

    return {
        "kind": "watchdog_fadt_candidate_v1",
        "fadt_sha256": digest,
        "fadt_revision": revision,
        "address_source": location,
        "system_io_base": port,
        "read_bytes": TIMER_BYTES,
        "counter_bits": 32 if flags & TIMER_EXTENDED else 24,
        "nominal_hz": PM_TIMER_HZ,
        "hardware_qualified": False,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("fadt", type=Path)
    parser.add_argument("--expected-sha256", required=True)
    args = parser.parse_args()
    try:
        with args.fadt.open("rb") as stream:
            table = stream.read(MAX_FADT_SIZE + 1)
        result = inspect_fadt(table, args.expected_sha256)
    except (OSError, ValueError) as error:
        parser.exit(2, f"refused: {error}\n")
    print(json.dumps(result, sort_keys=True))


if __name__ == "__main__":
    main()
