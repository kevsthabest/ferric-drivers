"""Offline binary protocol for the one-shot DOS memory rehearsal.

This is not a hardware adapter. The caller authenticates artifacts, the boot
owner's receipt, and DOS downloads; this module has no I/O or dispatch.
"""
import hashlib
import hmac
import re
import struct

try:
    from .check_jemm_fixture_binding import read_boot_owner, validate_boot_binding
except ImportError:
    from check_jemm_fixture_binding import read_boot_owner, validate_boot_binding

_REQUEST = struct.Struct("<4sI16s")
_RESULT = struct.Struct("<4s16s6I")


def make_request(*, expected_boot, owner_bytes, trusted_owner_sha256):
    """Bind the request to the separately verified same-boot owner receipt."""
    owner = read_boot_owner(expected_boot=expected_boot, owner_bytes=owner_bytes,
                            trusted_owner_sha256=trusted_owner_sha256)
    return _REQUEST.pack(b"MRQ1", owner["base"], bytes.fromhex(expected_boot))


def validate_result(*, expected_boot, owner_bytes, trusted_owner_sha256,
                    result_bytes, trusted_result_sha256):
    """Validate authenticated bytes; success is not cleanup or DMA evidence."""
    read_boot_owner(expected_boot=expected_boot, owner_bytes=owner_bytes,
                    trusted_owner_sha256=trusted_owner_sha256)
    if type(result_bytes) is not bytes or len(result_bytes) != _RESULT.size:
        raise ValueError("invalid rehearsal result length")
    if type(trusted_result_sha256) is not str or not re.fullmatch("[0-9a-f]{64}", trusted_result_sha256):
        raise ValueError("missing trusted result digest")
    if not hmac.compare_digest(hashlib.sha256(result_bytes).hexdigest(), trusted_result_sha256):
        raise ValueError("rehearsal result digest differs")
    magic, boot, *observations = _RESULT.unpack(result_bytes)
    if magic != b"MRE1" or boot.hex() != expected_boot:
        raise ValueError("rehearsal result belongs to another boot or format")
    before, after = (
        dict(boot_id=expected_boot, linear=linear, pte=pte, translated=physical)
        for linear, pte, physical in (observations[:3], observations[3:])
    )
    validate_boot_binding(expected_boot=expected_boot, owner_bytes=owner_bytes,
                          trusted_owner_sha256=trusted_owner_sha256, before=before, after=after)
    return before, after
