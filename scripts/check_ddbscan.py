"""Identify visible DDB endpoints from one independently pinned DOS report."""
from hashlib import sha256
from hmac import compare_digest
import re

_IDS = ("FD01", "FD07", "FD09", "FD0A", "FD0B")
_LINE = re.compile(rb"DDB1 FD01=([01]) FD07=([01]) FD09=([01]) FD0A=([01]) FD0B=([01])\r\n")


def inspect_ddbscan(data, *, expected_sha256, exit_code):
    if (type(data) is not bytes or len(data) != len(b"DDB1 FD01=0 FD07=0 FD09=0 FD0A=0 FD0B=0\r\n")
            or type(expected_sha256) is not str or not re.fullmatch(r"[a-f0-9]{64}", expected_sha256)
            or not compare_digest(sha256(data).hexdigest(), expected_sha256)):
        raise ValueError("missing exact DDB lookup output and independent digest")
    row = _LINE.fullmatch(data)
    if row is None:
        raise ValueError("malformed DDB lookup output")
    visible = tuple(ident for ident, value in zip(_IDS, row.groups(), strict=True) if value == b"1")
    if type(exit_code) is not int or exit_code != int(bool(visible)):
        raise ValueError("DOS exit does not agree with DDB visibility")
    return {"kind": "ddb_lookup_observation_v1", "visible": visible, "cold_recovery_verified": False}
