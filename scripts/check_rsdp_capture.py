"""Validate a saved, independently hashed DOS firmware-pointer capture."""
import hashlib
import hmac
import re
import struct


def inspect_rsdp(blob, expected_sha256):
    if type(blob) is not bytes or len(blob) not in (28, 44) or blob[:4] != b"RSD1":
        raise ValueError("invalid RSDP capture framing")
    if (not isinstance(expected_sha256, str) or
            re.fullmatch(r"[0-9a-fA-F]{64}", expected_sha256) is None or
            not hmac.compare_digest(hashlib.sha256(blob).hexdigest(), expected_sha256.lower())):
        raise ValueError("RSDP capture does not match the independent digest")
    address, = struct.unpack_from("<I", blob, 4)
    rsdp = blob[8:]
    end = address + len(rsdp)
    # The collector alone checks the EBDA start and BDA agreement. The
    # envelope refuses any outside the conventional EBDA/BIOS regions.
    if address % 16 or not (0x80000 <= address < end <= 0xA0000
                            or 0xE0000 <= address < end <= 0x100000):
        raise ValueError("RSDP address outside allowed firmware ranges")
    if rsdp[:8] != b"RSD PTR " or sum(rsdp[:20]) & 0xff:
        raise ValueError("invalid RSDP signature or base checksum")
    revision = rsdp[15]
    rsdt, = struct.unpack_from("<I", rsdp, 16)
    xsdt = 0
    if revision == 0:
        if len(rsdp) != 20:
            raise ValueError("unexpected legacy RSDP length")
    elif revision >= 2 and len(rsdp) == 36:
        length, xsdt = struct.unpack_from("<IQ", rsdp, 20)
        if length != len(rsdp) or sum(rsdp) & 0xff:
            raise ValueError("invalid extended RSDP length or checksum")
    else:
        raise ValueError("unsupported RSDP revision or size")
    if not (rsdt or xsdt):
        raise ValueError("RSDP lacks a root table pointer")
    # Addresses are reported for review, never followed here.
    return {"revision": revision, "rsdt": rsdt, "xsdt": xsdt, "rsdp_physical": address}
