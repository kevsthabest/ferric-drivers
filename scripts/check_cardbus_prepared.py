"""Check a saved PCIEVID inventory for stage-I slot-zero preparation only.

No hardware I/O and no authorization to start DMA. The coordinator still
owns the profile/firmware/PCI baseline checks, artifact pins and restoration.
"""
import re

BEGIN = "PCIEVID: BEGIN buses=00-04 readonly=1"
END = "PCIEVID: END"
BRIDGE = (0, 0x11, 0)
CHILD = (2, 0, 0)
SIBLING = (2, 0, 1)
HEADER = re.compile(r"PCI BDF=([0-9A-F]{2}):([0-9A-F]{2})\.([0-9A-F]{2})")
ROW = re.compile(r"([0-9A-F]{2}):((?: [0-9A-F]{8}){4})")


def inventory(capture):
    if type(capture) is not bytes or not capture.endswith(b"\n") or len(capture) > 1_048_576:
        raise ValueError("invalid or incomplete PCIEVID capture")
    lines = capture.decode("ascii").splitlines()
    if lines[0:1] != [BEGIN] or lines[-1:] != [END] or (len(lines) - 2) % 17:
        raise ValueError("incomplete PCIEVID framing")
    result = {}
    for i in range(1, len(lines) - 1, 17):
        header = HEADER.fullmatch(lines[i])
        if not header:
            raise ValueError("invalid PCIEVID address")
        key = tuple(int(x, 16) for x in header.groups())
        if key[0] > 4 or key[1] > 31 or key[2] > 7 or key in result:
            raise ValueError("duplicate or invalid PCI address")
        words = []
        for j in range(16):
            row = ROW.fullmatch(lines[i + 1 + j])
            if row is None or int(row[1], 16) != 16 * j:
                raise ValueError("missing, malformed or out-of-order PCI row")
            words.extend(int(x, 16) for x in row[2].split())
        if words[0] & 0xffff in (0, 0xffff):
            raise ValueError("invalid PCI vendor readback")
        result[key] = tuple(words)
    return result


def verify_memory_only(capture):
    """Accept the known slot-zero lane, not a proposed or alternate baseline."""
    pci = inventory(capture)
    bridge = pci.get(BRIDGE)
    child = pci.get(CHILD)
    if (not bridge or bridge[0] != 0x06171179 or bridge[2] != 0x06070032
            or (bridge[3] >> 16) & 0x7f != 2
            or (bridge[6] >> 8) & 0xff != CHILD[0]):
        raise ValueError("unexpected slot-zero bridge identity or routing")
    if (not child or child[0] != 0x001a168c or child[2] != 0x02000001
            or (child[3] >> 16) & 0x7f != 0 or child[11] != 0x3b081186):
        raise ValueError("expected AR2413 is not visible on its pinned path")
    if any(row[1] & 0xffff != 2 for row in (bridge, child)):
        raise ValueError("bridge and child must both report memory-only command 0002")
    if any(row[0] == 0x001a168c for bdf, row in pci.items() if bdf != CHILD):
        raise ValueError("ambiguous AR2413 identity")
    sibling = pci.get(SIBLING)
    if sibling is not None and (sibling[0] != 0xff96168c or sibling[1] & 7):
        raise ValueError("unexpected enabled or unidentified sibling")
    return "prepared-memory-only"
