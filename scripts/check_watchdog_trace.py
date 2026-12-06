"""Check recorded ACPI PM-timer progress against independent time brackets."""
import hashlib
import hmac
import json
import re

from .check_watchdog_fadt import inspect_fadt

_SCALE = 10**15  # nanoseconds per second times parts-per-million scale
_MAX_TRACE = 131072
_MAX_TIME = (1 << 63) - 1


def _fields(value, names, label):
    if type(value) is not dict or value.keys() != set(names.split()):
        raise ValueError(f"unexpected fields in {label}")


def _unique(pairs):
    obj = {}
    for k, v in pairs:
        if k in obj:
            raise ValueError("duplicate trace field")
        obj[k] = v
    return obj


def _pin(value, size, label):
    if (type(value) is not str or not re.fullmatch(r"[0-9a-f]{%d}" % size, value)
            or value == "0" * size):
        raise ValueError(f"invalid independent {label} pin")
    return value


def _integer(value, lo, hi, label):
    if type(value) is not int or not lo <= value <= hi:
        raise ValueError(f"invalid {label}")
    return value


def inspect_trace(raw, *, trace_sha256, table, fadt_sha256, boot, reference,
                  max_gap_ns, max_bracket_ns, error_ppm):
    """Validate a bounded export only. Never read a port or qualify delivery.

    Before/after bounds must come from one independently authenticated and
    calibrated clock which brackets the instant of each PM-timer read. The
    exact export and FADT need independent pins. This function cannot prove
    producer identity, clock independence, or watchdog callbacks while parked.
    """
    identity = _pin(boot, 32, "boot")
    source = _pin(reference, 64, "reference")
    digest = _pin(trace_sha256, 64, "trace")
    fadt_pin = _pin(fadt_sha256, 64, "FADT")
    if (type(raw) is not bytes or not 1 <= len(raw) <= _MAX_TRACE
            or not hmac.compare_digest(hashlib.sha256(raw).hexdigest(), digest)):
        raise ValueError("invalid trace extent or digest")
    clock = inspect_fadt(table, fadt_pin)
    bits, hz = clock["counter_bits"], clock["nominal_hz"]
    modulus = 1 << bits
    gap = _integer(max_gap_ns, 1, _MAX_TIME, "maximum gap")
    bracket = _integer(max_bracket_ns, 0, gap, "maximum bracket")
    ppm = _integer(error_ppm, 0, 10_000, "frequency tolerance")
    low_rate, high_rate = hz * (1_000_000 - ppm), hz * (1_000_000 + ppm)
    # Ceiling captures endpoint quantization; refuse even a possible full wrap.
    if (gap * high_rate + _SCALE - 1) // _SCALE >= modulus:
        raise ValueError("maximum gap does not bound a full counter wrap")
    try:
        data = json.loads(raw.decode("ascii"), object_pairs_hook=_unique)
    except (UnicodeError, RecursionError) as exc:
        raise ValueError("malformed trace") from exc
    _fields(data, "kind boot reference_sha256 fadt_sha256 samples", "trace")
    if (data["kind"] != "acpi_pm_sample_trace_v1" or data["boot"] != identity
            or data["reference_sha256"] != source or data["fadt_sha256"] != fadt_pin):
        raise ValueError("trace does not match the pinned boot, reference and FADT")
    samples = data["samples"]
    if type(samples) is not list or not 3 <= len(samples) <= 512:
        raise ValueError("invalid sample count")
    prior = None
    wraps = total = worst = 0
    for idx, sample in enumerate(samples):
        _fields(sample, "seq before_ns after_ns counter", "sample")
        if _integer(sample["seq"], 0, 511, "sequence") != idx:
            raise ValueError("missing or reordered sample")
        before = _integer(sample["before_ns"], 0, _MAX_TIME, "pre-read reference")
        after = _integer(sample["after_ns"], before, _MAX_TIME, "post-read reference")
        count = _integer(sample["counter"], 0, modulus - 1, "counter")
        if after - before > bracket:
            raise ValueError("reference bracket too wide")
        if prior is not None:
            old_before, old_after, old_count = prior
            shortest, longest = before - old_after, after - old_before
            if shortest <= 0 or longest > gap:
                raise ValueError("overlapping, regressed or late reference sample")
            lo = shortest * low_rate // _SCALE
            hi = (longest * high_rate + _SCALE - 1) // _SCALE
            delta = (count - old_count) % modulus
            if delta == 0 or not lo <= delta <= hi:
                raise ValueError("no plausible counter progress")
            wraps += count < old_count
            total += delta
            worst = max(worst, longest)
        prior = before, after, count
    return {"kind": "acpi_pm_trace_consistent_v1", "intervals": len(samples) - 1,
            "wrap_crossings": wraps, "total_ticks": total, "worst_gap_ns": worst,
            "trace_sha256": digest, "hardware_qualified": False,
            "watchdog_delivery_proven": False}
