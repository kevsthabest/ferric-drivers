from dataclasses import replace
from hashlib import sha256
import unittest

from scripts import ath5k_dma_peer as peer

RUN = bytes(range(16))
PEER = bytes.fromhex("020000000001")
STATION = bytes.fromhex("020000000002")
WIRELESS, CONTROL = "testwifi", "control"
RX = PEER + STATION + peer.ETHERTYPE + peer.payload(RUN, 1)
TX = STATION + PEER + peer.ETHERTYPE + peer.payload(RUN, 2)


class FakeSocket:
    def __init__(self, records, bound=WIRELESS, short=False):
        self.records = iter(records)
        self.bound = bound
        self.short = short
        self.sent = []
        self.read_count = 0

    def getsockname(self):
        return (self.bound,)

    def settimeout(self, seconds):
        assert 0 < seconds <= peer.TIMEOUT

    def recvfrom(self, limit):
        self.read_count += 1
        frame, interface, kind = next(self.records)
        return frame[:limit], (interface, 0, kind)

    def send(self, frame):
        self.sent.append(frame)
        return len(frame) - self.short


def exchange(sock, clock=lambda: 0):
    return peer.exchange(sock, wireless=WIRELESS, wired_control=CONTROL, peer_mac=PEER,
                         station_mac=STATION, run_id=RUN, clock=clock)


class PeerTests(unittest.TestCase):
    def test_golden_vector_matches_dos(self):
        payload = peer.payload(RUN, 1)
        self.assertEqual(payload[:22], b"FDMA\x01\x01" + RUN)
        self.assertEqual(list(payload[22:38]),
                         [127,155,187,215,247,11,43,79,111,139,171,183,215,251,27,63])

    def test_single_request_response_and_two_hashes(self):
        sock = FakeSocket([(RX, CONTROL, 0), (RX, WIRELESS, 4), (RX, WIRELESS, 0),
                           (RX, WIRELESS, 0)])
        receipt = exchange(sock)
        self.assertEqual(sock.sent, [TX])
        self.assertEqual(sock.read_count, 3)
        kwargs = dict(run_id=RUN, wireless=WIRELESS, dos_tx_sha256=sha256(RX[14:]).hexdigest(),
                      dos_rx_sha256=sha256(TX[14:]).hexdigest())
        peer.verify_dos_receipt(receipt, **kwargs)
        for invalid in [replace(receipt, interface=CONTROL),
                        replace(receipt, run_id=b"a"*16), replace(receipt, dos_rx_sha256="")]:
            with self.assertRaises(ValueError):
                peer.verify_dos_receipt(invalid, **kwargs)
        with self.assertRaises(ValueError):
            peer.verify_dos_receipt(receipt, **dict(kwargs, dos_rx_sha256=receipt.dos_tx_sha256))

    def test_stale_payload_truncation_and_extra_bytes_never_send(self):
        stale = RX[:14] + peer.payload(b"x"*16, 1)
        for frame in [stale, RX[:-1], RX + b"\x00", TX[:14] + RX[14:]]:
            with self.subTest(frame=frame):
                sock = FakeSocket([(frame, WIRELESS, 0)] * peer.MAX_READS)
                with self.assertRaises((ValueError, TimeoutError)):
                    exchange(sock)
                self.assertEqual(sock.sent, [])

    def test_wrong_binding_never_reads(self):
        sock = FakeSocket([], bound=CONTROL)
        with self.assertRaises(ValueError):
            exchange(sock)
        self.assertEqual(sock.read_count, 0)

    def test_receive_budget_and_deadline(self):
        sock = FakeSocket([(RX, CONTROL, 0)] * (peer.MAX_READS + 1))
        with self.assertRaises(TimeoutError):
            exchange(sock)
        self.assertEqual(sock.read_count, peer.MAX_READS)
        sock = FakeSocket([(RX, WIRELESS, 0)])
        values = iter([0, 0, peer.TIMEOUT])
        with self.assertRaises(TimeoutError):
            exchange(sock, clock=lambda: next(values))
        self.assertEqual(sock.sent, [])

    def test_short_send_is_not_retried(self):
        sock = FakeSocket([(RX, WIRELESS, 0)], short=True)
        with self.assertRaises(OSError):
            exchange(sock)
        self.assertEqual(sock.sent, [TX])


if __name__ == "__main__":
    unittest.main()
