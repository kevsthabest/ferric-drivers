from dataclasses import replace
from hashlib import sha256
import unittest

from scripts.ath5k_dma_peer import Receipt, payload
from scripts.check_dma_functional_evidence import DosReceipt, OrderPins, verify
from scripts.check_dma_transfer_log import RECORD

BOOT, RUN, MAP = bytes([1]) * 16, bytes([2]) * 16, bytes([3]) * 32
ORDER = OrderPins(BOOT.hex(), RUN.hex(), MAP.hex(), "wlan0", "eth0")
LOG = b"".join(RECORD.pack(b"FDC1", i, i, 0, i, BOOT, RUN, MAP) for i in range(1, 11))
TX, RX = (sha256(payload(RUN, direction)).hexdigest() for direction in (1, 2))
DOS = DosReceipt(sha256(LOG).hexdigest(), 0, TX, RX)
PEER = Receipt(RUN, ORDER.wireless, TX, RX)


class JoinedEvidenceTests(unittest.TestCase):
    def test_both_halves_match_but_do_not_authorize_release(self):
        self.assertEqual(verify(LOG, order=ORDER, dos=DOS, peer=PEER),
                         "functional_evidence_matches_pending_recovery")

    def test_complete_log_with_failed_exit_and_good_peer_refuses(self):
        for exit_code in (20, False):
            with self.subTest(exit_code=exit_code), self.assertRaisesRegex(ValueError, "exit"):
                verify(LOG, order=ORDER, dos=replace(DOS, terminal_exit_code=exit_code), peer=PEER)

    def test_peer_does_not_substitute_for_same_boot_run_and_map(self):
        for order in (replace(ORDER, boot="04" * 16), replace(ORDER, run="04" * 16),
                      replace(ORDER, map_digest="04" * 32)):
            with self.subTest(order=order), self.assertRaisesRegex(ValueError, "checkpoint"):
                verify(LOG, order=order, dos=DOS, peer=PEER)

    def test_peer_must_prove_same_run_interface_and_direction(self):
        for peer in (None, replace(PEER, run_id=bytes([9]) * 16),
                     replace(PEER, interface="eth0"), replace(PEER, dos_tx_sha256=RX)):
            with self.subTest(peer=peer), self.assertRaisesRegex(ValueError, "receipts"):
                verify(LOG, order=ORDER, dos=DOS, peer=peer)
        with self.assertRaisesRegex(ValueError, "receipts"):
            verify(LOG, order=ORDER, dos=replace(DOS, rx_sha256=TX), peer=PEER)

    def test_wired_control_cannot_be_used_for_the_data_evidence(self):
        order = replace(ORDER, wireless=ORDER.wired_control)
        with self.assertRaisesRegex(ValueError, "separate wireless"):
            verify(LOG, order=order, dos=DOS, peer=replace(PEER, interface=order.wireless))

    def test_short_log_and_bad_digest_refuse_with_good_peer(self):
        with self.assertRaisesRegex(ValueError, "incomplete"):
            verify(LOG[:-1], order=ORDER, dos=DOS, peer=PEER)
        with self.assertRaisesRegex(ValueError, "hash mismatch"):
            verify(LOG, order=ORDER, dos=replace(DOS, log_sha256="aa" * 32), peer=PEER)
