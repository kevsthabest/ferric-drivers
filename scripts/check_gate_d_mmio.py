"""Check *saved evidence* for the Dynabook ATH5K SREV page. No device access."""
import argparse
import json
import re
from pathlib import Path

PAGE = 0xF7D04000  # qualified slot-zero BAR (F7D00000) + SREV (4020h)
PA_BITS = 36
ADDRESS_MASK = ((1 << PA_BITS) - 1) & ~0xFFF
MTRR_TYPES = {0: "UC", 1: "WC", 4: "WT", 5: "WP", 6: "WB"}
PAT_TYPES = MTRR_TYPES | {7: "UC-"}
MAX_RECORD_BYTES = 32768


class Refusal(ValueError):
    """Missing, unsupported or unsafe cache evidence."""


def fields(record, *names):
    if not isinstance(record, dict) or set(record) != set(names):
        raise Refusal("record must contain exactly: " + ", ".join(names))


def word(value, bits, name):
    if not isinstance(value, str) or not re.fullmatch(
        rf"0x[0-9a-fA-F]{{{bits // 4}}}", value
    ):
        raise Refusal(f"{name}: expected {bits // 4} hexadecimal digits with 0x prefix")
    return int(value, 16)


def mtrr_type(record):
    cap = word(record["mtrrcap"], 64, "MTRRCAP")
    default = word(record["mtrr_def_type"], 64, "MTRR_DEF_TYPE")
    # Accept only the capabilities used in this Pentium III evidence format.
    if cap & ~0x5FF or default & ~0xCFF or not default & (1 << 11):
        raise Refusal("unsupported or disabled MTRR configuration")
    if default & (1 << 10) and not cap & (1 << 8):
        raise Refusal("fixed MTRRs enabled without support")
    types = MTRR_TYPES if cap & (1 << 10) else {k: v for k, v in MTRR_TYPES.items() if k != 1}
    default_type = default & 0xFF
    if default_type not in types:
        raise Refusal("invalid MTRR default type")

    ranges = record["variable_mtrrs"]
    if not isinstance(ranges, list) or len(ranges) != cap & 0xFF:
        raise Refusal("incomplete variable MTRR evidence")

    matches = set()
    for i, pair in enumerate(ranges):
        fields(pair, "base", "mask")
        base = word(pair["base"], 64, f"MTRR base {i}")
        raw_mask = word(pair["mask"], 64, f"MTRR mask {i}")
        if not raw_mask & (1 << 11):
            continue  # Invalid range: the other bits are immaterial.
        mask = raw_mask & ADDRESS_MASK
        start = base & ADDRESS_MASK
        kind = base & 0xFF
        if (raw_mask & ~(ADDRESS_MASK | 0x800)) or (base & ~(ADDRESS_MASK | 0xFF)) or kind not in types:
            raise Refusal(f"invalid variable MTRR {i}")
        size = (ADDRESS_MASK ^ mask) + 0x1000
        if size & (size - 1) or start & (size - 1):
            raise Refusal(f"noncontiguous mask or unaligned variable MTRR {i}")
        if PAGE & mask == start:
            matches.add(kind)

    if not matches:
        return default_type  # Fixed MTRRs cannot cover the high PCI aperture.
    if 0 in matches:
        return 0
    if len(matches) == 1:
        return matches.pop()
    if matches == {4, 6}:
        return 4
    raise Refusal("undefined MTRR overlap at the SREV page")


def audit(record):
    fields(record, "schema", "cpu_vendor", "cpu_signature", "cpuid_edx", "vmm_version", "cr0",
           "cr4", "pat", "mtrrcap", "mtrr_def_type", "variable_mtrrs", "mappings")
    if type(record["schema"]) is not int or record["schema"] != 1:
        raise Refusal("unsupported evidence schema")
    signature = word(record["cpu_signature"], 32, "CPUID signature")
    features = word(record["cpuid_edx"], 32, "CPUID features")
    # Family 6 model 0Bh (Tualatin), baseline high PCI aperture, non-PAE Jemm.
    if (record["cpu_vendor"] != "GenuineIntel" or signature != 0x000006B1
            or features & 0x00031020 != 0x00031020):
        raise Refusal("requires the pinned Pentium III model and MSR/MTRR/PAT/PSE36 features")
    if word(record["vmm_version"], 32, "VMM version") != 0x00570005:
        raise Refusal("requires the pinned Jemm VMM version")
    cr0 = word(record["cr0"], 32, "CR0")
    cr4 = word(record["cr4"], 32, "CR4")
    if cr0 & 0xE0000001 != 0x80000001 or cr4 & (1 << 5):
        raise Refusal("requires normal cache mode and non-PAE paging")
    pat = word(record["pat"], 64, "PAT")
    entries = [(pat >> (8 * i)) & 0xFF for i in range(8)]
    if any(v not in PAT_TYPES for v in entries):
        raise Refusal("invalid or unsupported PAT entry")

    resolved = mtrr_type(record)
    maps = record["mappings"]
    fields(maps, "resident", "single_page")
    result = {}
    for name, sample in maps.items():
        fields(sample, "pde", "pte")
        pde = word(sample["pde"], 32, f"{name} PDE")
        pte = word(sample["pte"], 32, f"{name} PTE")
        if pde & 0x81 != 1 or pte & 1 != 1 or pte & 0xFFFFF000 != PAGE:
            raise Refusal(f"{name}: not a present 4-KiB mapping of the pinned SREV frame")
        # Scope to known MAPLOCAL mappings; never assume upper PAT entries
        # work on this old CPU or are interchangeable with the low four.
        if pte & 0x80:
            raise Refusal(f"{name}: upper PAT entries are out of scope")
        idx = (pte >> 3) & 3  # PAT=0; PCD : PWT
        entry = entries[idx]
        # Deliberately support only these conservative cells of Intel SDM
        # Table 10-7, not a general x86 memory-type decoder.
        if resolved not in (0, 6) or entry not in (0, 7):
            raise Refusal(f"{name}: unqualified combination MTRR={MTRR_TYPES[resolved]}, PAT={PAT_TYPES[entry]}")
        result[name] = {"pat_index": idx, "pat_type": PAT_TYPES[entry], "effective_type": "UC"}
    return {"scope": "saved CPU cache evidence only; not PCI ordering or DMA qualification",
            "physical_page": f"0x{PAGE:08x}", "mtrr_type": MTRR_TYPES[resolved], "mappings": result}


def no_duplicate_fields(pairs):
    obj = {}
    for key, value in pairs:
        if key in obj:
            raise Refusal(f"duplicate field: {key}")
        obj[key] = value
    return obj


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("record", type=Path, help="saved JSON evidence, not a live hardware source")
    args = parser.parse_args()
    try:
        with args.record.open("rb") as stream:
            payload = stream.read(MAX_RECORD_BYTES + 1)
        if len(payload) > MAX_RECORD_BYTES:
            raise Refusal("evidence record too large")
        result = audit(json.loads(payload.decode("utf-8"), object_pairs_hook=no_duplicate_fields))
    except (OSError, ValueError, RecursionError) as exc:
        print(json.dumps({"verdict": "refused", "reason": str(exc)}))
        return 1
    print(json.dumps({"verdict": "cache-evidence-only", **result}, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
