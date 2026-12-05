"""Offline evidence check for one Jemm v5.87 _PageCommitPhys mapping.

The caller must authenticate a distinct, same-boot reservation record and
prove that the page is exclusively owned for the boot before calling this.
This checker does not collect or establish that reservation or authorize DMA.
"""
import hashlib
import hmac
import json
import re

PAGE = 4096
LIMIT = 1 << 32
# v5.87: _PageReserve sets the first-page marker; _PageCommitPhys preserves
# it, sets the mapped marker, and adds present + writable, not user.
REQUIRED = 0x603
# x86 hardware can set Accessed and Dirty between the two observations.
VARIABLE = 0x060


def _page(value, field):
    if type(value) is not int or not PAGE <= value <= LIMIT - PAGE or value % PAGE:
        raise ValueError(f"invalid {field}")
    return value


def _nonce(value):
    if type(value) is not str or re.fullmatch("[0-9a-f]{32}", value) is None:
        raise ValueError("invalid boot identity")
    return value


def validate_binding(*, expected_boot, order_base, reservation, before, after):
    """Check already authenticated records; return no start token or verdict.

    reservation is from the boot owner, never the fixture. before and after
    each contain the allocated linear address, raw PTE and VDMAD translation.
    Expected mode: one supervisor writable non-PAE 4 KiB mapping, no cache
    override flags requested. Effective cache type is not validated here.
    """
    boot = _nonce(expected_boot)
    base = _page(order_base, "order address")
    if type(reservation) is not dict or reservation.keys() != {"boot_id", "base", "size"}:
        raise ValueError("missing independent reservation record")
    if (
        _nonce(reservation["boot_id"]) != boot
        or _page(reservation["base"], "reservation address") != base
        or type(reservation["size"]) is not int
        or reservation["size"] != PAGE
    ):
        raise ValueError("reservation does not match order and boot")

    def observation(raw):
        if type(raw) is not dict or raw.keys() != {"boot_id", "linear", "pte", "translated"}:
            raise ValueError("malformed mapping observation")
        if _nonce(raw["boot_id"]) != boot:
            raise ValueError("stale mapping observation")
        linear = _page(raw["linear"], "linear address")
        if _page(raw["translated"], "VDMAD translation") != base:
            raise ValueError("translation differs from reserved page")
        pte = raw["pte"]
        if type(pte) is not int or not 0 <= pte < LIMIT:
            raise ValueError("invalid PTE")
        if (pte & ~VARIABLE) != (base | REQUIRED):
            raise ValueError("PTE not exact supervisor-writable mapped page")
        return linear

    if observation(before) != observation(after):
        raise ValueError("linear mapping changed between observations")

def read_boot_owner(*, expected_boot, owner_bytes, trusted_owner_sha256):
    """Return the checked boot-owner record before the fixture runs.

    The caller must verify the exact owner module and obtain the trusted digest
    from its independent evidence channel BEFORE allowing the fixture to run.
    A hash supplied by the fixture, or calculated from unchecked bytes, is
    not that proof. No input here can supply or override the expected frame
    from a fixture observation. This validates only received evidence.
    """
    boot = _nonce(expected_boot)
    if boot == "0" * 32:
        raise ValueError("invalid boot identity")
    if type(trusted_owner_sha256) is not str or not re.fullmatch("[0-9a-f]{64}", trusted_owner_sha256):
        raise ValueError("invalid trusted owner digest")
    if type(owner_bytes) is not bytes or not 1 <= len(owner_bytes) <= 128:
        raise ValueError("invalid owner record length")
    if not hmac.compare_digest(hashlib.sha256(owner_bytes).hexdigest(), trusted_owner_sha256):
        raise ValueError("owner record digest differs")

    def unique(pairs):
        fields = dict(pairs)
        if len(fields) != len(pairs):
            raise ValueError("duplicate owner record field")
        return fields

    try:
        reservation = json.loads(owner_bytes.decode("ascii"), object_pairs_hook=unique)
    except (UnicodeDecodeError, json.JSONDecodeError) as exc:
        raise ValueError("malformed owner record") from exc
    if type(reservation) is not dict or reservation.keys() != {"boot_id", "base", "size"}:
        raise ValueError("malformed owner record")
    if _nonce(reservation["boot_id"]) != boot:
        raise ValueError("stale owner boot identity")
    _page(reservation["base"], "reservation address")
    if type(reservation["size"]) is not int or reservation["size"] != PAGE:
        raise ValueError("owner record must reserve one page")
    return reservation


def validate_boot_binding(*, expected_boot, owner_bytes, trusted_owner_sha256, before, after):
    """Compare both observations with the same preflight owner evidence."""
    reservation = read_boot_owner(expected_boot=expected_boot, owner_bytes=owner_bytes,
                                  trusted_owner_sha256=trusted_owner_sha256)
    validate_binding(expected_boot=expected_boot, order_base=reservation["base"],
                     reservation=reservation, before=before, after=after)
