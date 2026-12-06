"""Test-only standalone ATH5K fixture peer. No CLI, no dispatch or retries.

Only the future reviewed coordinator may call the Linux binding. The transport
is injectable for host tests. A peer receipt is not evidence of a safe drain.
"""
from dataclasses import dataclass
from hashlib import sha256
from pathlib import Path
import re
import socket
import time

ETHERTYPE = b"\x88\xb5"  # IEEE local experimental EtherType.
PAYLOAD_LEN = 64
FRAME_LEN = 14 + PAYLOAD_LEN
MAX_READS = 64
TIMEOUT = 5.0
HOST_PACKET = 0


def payload(run_id, direction):
    if type(run_id) is not bytes or len(run_id) != 16 or not any(run_id):
        raise ValueError("invalid run identifier")
    if type(direction) is not int or direction not in (1, 2):
        raise ValueError("invalid fixture direction")
    return b"FDMA" + bytes((1, direction)) + run_id + bytes(
        run_id[(i - 22) % 16] ^ ((i * 29) & 255) ^ direction
        for i in range(22, PAYLOAD_LEN)
    )


def unicast(mac):
    if type(mac) is not bytes or len(mac) != 6 or not any(mac) or mac[0] & 1:
        raise ValueError("fixture requires an explicit unicast MAC")


@dataclass(frozen=True)
class Receipt:
    run_id: bytes
    interface: str
    dos_tx_sha256: str
    dos_rx_sha256: str


def exchange(sock, *, wireless, wired_control, peer_mac, station_mac, run_id,
             clock=time.monotonic):
    """Receive one matching test frame and send one fixed reply, or fail.

    Only use with the verified binding below in real runs. Fake sockets can
    prove validation logic but cannot establish wireless route evidence.
    """
    if not wireless or wireless == wired_control or not wired_control:
        raise ValueError("wireless fixture must not use the control interface")
    unicast(peer_mac)
    unicast(station_mac)
    if peer_mac == station_mac:
        raise ValueError("fixture endpoints must differ")
    expected = payload(run_id, 1)
    reply = payload(run_id, 2)
    if sock.getsockname()[0] != wireless:
        raise ValueError("socket is not bound to the approved fixture interface")
    deadline = clock() + TIMEOUT
    for _ in range(MAX_READS):
        left = deadline - clock()
        if left <= 0:
            raise TimeoutError("wireless fixture deadline expired")
        sock.settimeout(left)
        frame, source = sock.recvfrom(FRAME_LEN + 1)
        if clock() >= deadline:
            raise TimeoutError("wireless fixture deadline expired")
        if (source[0] != wireless or source[2] != HOST_PACKET
                or frame[:14] != peer_mac + station_mac + ETHERTYPE):
            continue
        if frame[14:] != expected:
            raise ValueError("invalid, stale or truncated fixture payload")
        left = deadline - clock()
        if left <= 0:
            raise TimeoutError("wireless fixture deadline expired")
        sock.settimeout(left)
        answer = station_mac + peer_mac + ETHERTYPE + reply
        if sock.send(answer) != len(answer):
            raise OSError("short wireless fixture send")
        if clock() >= deadline:
            raise TimeoutError("wireless fixture send completion was late")
        return Receipt(run_id, wireless, sha256(frame[14:]).hexdigest(),
                       sha256(answer[14:]).hexdigest())
    raise TimeoutError("fixture receive budget exhausted")


def exchange_linux(*, wireless, wired_control, peer_mac, station_mac, run_id):
    """Use only a pinned Linux wireless interface. Requires CAP_NET_RAW.

    Nothing in this function creates networks, changes interfaces or contacts
    the wired control path. AP forwarding of this EtherType is unqualified.
    """
    if (type(wireless) is not str or re.fullmatch(r"[A-Za-z0-9_][A-Za-z0-9_.-]{0,14}",
                                                 wireless) is None
            or not wired_control or wireless == wired_control):
        raise ValueError("invalid or shared wireless interface")
    nic = Path("/sys/class/net") / wireless
    if not any((nic / name).exists() for name in ("phy80211", "wireless")):
        raise ValueError("fixture interface is not identified as wireless")
    if bytes.fromhex((nic / "address").read_text().strip().replace(":", "")) != peer_mac:
        raise ValueError("local fixture MAC differs from pin")
    protocol = int.from_bytes(ETHERTYPE, "big")
    with socket.socket(socket.AF_PACKET, socket.SOCK_RAW, socket.htons(protocol)) as sock:
        sock.bind((wireless, protocol))
        return exchange(sock, wireless=wireless, wired_control=wired_control,
                        peer_mac=peer_mac, station_mac=station_mac, run_id=run_id)


def verify_dos_receipt(peer, *, run_id, wireless, dos_tx_sha256, dos_rx_sha256):
    """Compare the two endpoint receipts, not the DMA stop or recovery verdict."""
    expected_tx = sha256(payload(run_id, 1)).hexdigest()
    expected_rx = sha256(payload(run_id, 2)).hexdigest()
    if (peer != Receipt(run_id, wireless, expected_tx, expected_rx)
            or dos_tx_sha256 != expected_tx or dos_rx_sha256 != expected_rx):
        raise ValueError("wireless peer and DOS receipts do not agree with the fixture")
