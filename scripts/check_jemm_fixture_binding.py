"""Offline evidence check for one Jemm v5.87 _PageCommitPhys mapping.

The caller must authenticate a distinct, same-boot reservation record and
prove that the page is exclusively owned for the boot before calling this.
This checker does not collect or establish that reservation or authorize DMA.
"""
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
