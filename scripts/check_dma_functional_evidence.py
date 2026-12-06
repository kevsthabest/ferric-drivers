"""Join a DOS checkpoint log and an independently captured wireless receipt.

No collection, network calls, test authorization, hardware stop, or release.
The caller must authenticate the order, DOS receipt and peer receipt
independently. A matching receipt cannot establish by itself that it was
produced by a radio rather than a mock.
"""
from dataclasses import dataclass

from scripts.ath5k_dma_peer import Receipt, verify_dos_receipt
from scripts.check_dma_transfer_log import validate_transfer_log


@dataclass(frozen=True)
class OrderPins:
    boot: str
    run: str
    map_digest: str
    wireless: str
    wired_control: str


@dataclass(frozen=True)
class DosReceipt:
    log_sha256: str
    terminal_exit_code: int
    tx_sha256: str
    rx_sha256: str


def verify(log: bytes, *, order: OrderPins, dos: DosReceipt, peer: Receipt):
    """Validate both halves; any positive result still requires cold recovery."""
    if not all(type(name) is str and 0 < len(name) <= 15 for name in
               (order.wireless, order.wired_control)) or order.wireless == order.wired_control:
        raise ValueError("order does not pin a separate wireless interface")
    validate_transfer_log(
        log, digest=dos.log_sha256, boot=order.boot, run=order.run,
        map_digest=order.map_digest, terminal_exit_code=dos.terminal_exit_code,
    )
    verify_dos_receipt(
        peer, run_id=bytes.fromhex(order.run), wireless=order.wireless,
        dos_tx_sha256=dos.tx_sha256, dos_rx_sha256=dos.rx_sha256,
    )
    return "functional_evidence_matches_pending_recovery"
