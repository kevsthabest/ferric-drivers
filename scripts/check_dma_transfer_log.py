"""Offline validation of FDC1 checkpoint bytes.

No live access, proof of durability, peer validation or authorization.
A controller must authenticate expected pins and the evidence digest separately.
"""
import hashlib
import hmac
import re
import struct

RECORD = struct.Struct("<4sBBHI16s16s32s")
COUNT = 10
DEADLINE = 180  # fixture session.rs MAX_ELAPSED_TICKS


def _identity(value, width):
    if (type(value) is not str or len(value) != width * 2
            or re.fullmatch("[0-9a-f]+", value) is None
            or value == "0" * (width * 2)):
        raise ValueError("invalid evidence identity")
    return bytes.fromhex(value)


def validate_transfer_log(blob, *, digest, boot, run, map_digest, terminal_exit_code):
    """Return ticks only on complete evidence and an independently collected exit 0."""
    if type(terminal_exit_code) is not int or terminal_exit_code != 0:
        raise ValueError("transfer writer did not exit successfully")
    expected = (_identity(boot, 16), _identity(run, 16), _identity(map_digest, 32))
    authenticated_digest = _identity(digest, 32)
    if type(blob) is not bytes or len(blob) != COUNT * RECORD.size:
        raise ValueError("incomplete or oversized transfer log")
    if not hmac.compare_digest(hashlib.sha256(blob).digest(), authenticated_digest):
        raise ValueError("transfer log hash mismatch")
    ticks = []
    for index, record in enumerate(RECORD.iter_unpack(blob), 1):
        magic, sequence, stage, reserved, elapsed, *identity = record
        if (magic != b"FDC1" or sequence != index or stage != index or reserved
                or tuple(identity) != expected):
            raise ValueError(f"bad transfer checkpoint {index}")
        if elapsed >= DEADLINE or (ticks and elapsed < ticks[-1]):
            raise ValueError(f"bad transfer clock at checkpoint {index}")
        ticks.append(elapsed)
    return tuple(ticks)
