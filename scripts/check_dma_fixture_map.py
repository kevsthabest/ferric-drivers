"""Offline validation of a synthetic standalone DMA fixture preparation report.

No device access, dispatch, token generation or claim of physical residency.
The caller must authenticate the fixed order and collect the report separately.
"""
import re

PAGE = 4096
LIMIT = 1 << 32
ROLES = {"descriptor", "payload", "guard"}


def fields(value, names, label):
    if type(value) is not dict or value.keys() != set(names.split()):
        raise ValueError(f"{label}: wrong fields")


def integer(value, low, high, label):
    if type(value) is not int or not low <= value <= high:
        raise ValueError(f"{label}: invalid integer")
    return value


def nonce(value):
    if (type(value) is not str or re.fullmatch("[0-9a-f]{32}", value) is None
            or value == "0" * 32):
        raise ValueError("invalid run/boot identifier")


def extent(start, size, low, high, label):
    integer(start, low, high - 1, label)
    integer(size, 1, high - start, label)
    return start, start + size


def validate_prepared_map(order, report, *, boot_id, run_id):
    """Return None for a matching report; raise ValueError on any discrepancy.

    boot_id and run_id are coordinator-supplied expected values, not read
    from the report. Numeric addresses are DMA bus addresses. A match only
    validates the reported shape against the order, not DOS/VMM behavior.
    """
    fields(order, "base size regions descriptors", "order")
    begin, end = extent(order["base"], order["size"], PAGE, LIMIT, "allocation")
    if (begin | end) % PAGE:
        raise ValueError("allocation is not page aligned")
    nonce(boot_id)
    nonce(run_id)
    fields(report, "version boot_id run_id phase mastering engine_started "
           "whole_boot_lock base size regions descriptors", "report")
    integer(report["version"], 1, 1, "version")
    if (report["boot_id"] != boot_id or report["run_id"] != run_id
            or report["phase"] != "prepared"
            or report["mastering"] is not False
            or report["engine_started"] is not False
            or report["whole_boot_lock"] is not True):
        raise ValueError("not the expected unstarted, locked preparation")
    if extent(report["base"], report["size"], PAGE, LIMIT, "reported allocation") != (begin, end):
        raise ValueError("allocation differs from order")

    def layout(regions):
        if type(regions) is not list or not 3 <= len(regions) <= 64:
            raise ValueError("invalid region list")
        result = []
        for region in regions:
            fields(region, "role start size", "region")
            role = region["role"]
            if type(role) is not str or role not in ROLES:
                raise ValueError("unknown region role")
            lo, hi = extent(region["start"], region["size"], begin, end, "region")
            result.append((lo, hi, role))
        result.sort()
        if {role for _, _, role in result} != ROLES:
            raise ValueError("missing required region role")
        if result[0][0] != begin or result[-1][1] != end:
            raise ValueError("allocation boundary is not accounted for")
        if any(a[1] != b[0] for a, b in zip(result, result[1:])):
            raise ValueError("overlapping or unaccounted regions")
        if result[0][2] != "guard" or result[-1][2] != "guard":
            raise ValueError("missing boundary guards")
        return result

    expected_layout = layout(order["regions"])
    if layout(report["regions"]) != expected_layout:
        raise ValueError("region layout differs from order")

    def descriptors(rows):
        slots = {lo for lo, _, role in expected_layout if role == "descriptor"}
        buffers = {lo: hi for lo, hi, role in expected_layout if role == "payload"}
        if type(rows) is not list or len(rows) != len(slots):
            raise ValueError("unexpected descriptor count")
        result = {}
        for row in rows:
            fields(row, "start next payload length", "descriptor")
            start = integer(row["start"], begin, end - 1, "descriptor start")
            link = integer(row["next"], 0, end - 1, "descriptor link")
            payload = integer(row["payload"], begin, end - 1, "payload start")
            if start not in slots or start in result or (link and link not in slots):
                raise ValueError("invalid descriptor slot/link")
            if payload not in buffers:
                raise ValueError("unknown payload region")
            integer(row["length"], 1, buffers[payload] - payload, "payload length")
            result[start] = (link, payload, row["length"])
        return result

    if descriptors(report["descriptors"]) != descriptors(order["descriptors"]):
        raise ValueError("descriptor targets differ from order")
