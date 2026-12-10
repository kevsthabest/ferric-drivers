#!/usr/bin/env python3
"""Run standalone EHCI admission against a fresh, CPU-stopped QEMU snapshot.

The harness alone sets BAR0 and PCI memory decode in this disposable VM,
with bus mastering off. The Rust admission code performs only read callbacks
on that observed layout; the broker/pin operations are host fixtures.
"""

from pathlib import Path
import os
import select
import subprocess


BAR = 0xFEBF0000
CFC = 0xCFC
CF8 = 0xCF8
BDF = 0x80002000  # PCI bus 0, device 4, function 0


def snapshot() -> list[int]:
    command = [
        "qemu-system-i386", "-machine", "pc", "-nodefaults", "-nic", "none",
        "-display", "none", "-monitor", "none", "-serial", "none", "-S",
        "-device", "usb-ehci,addr=4", "-qtest", "stdio", "-qtest-log", "/dev/null",
    ]
    proc = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, bufsize=0)
    try:
        def qtest(line: str) -> int:
            proc.stdin.write((line + "\n").encode("ascii"))
            if not select.select([proc.stdout], [], [], 3)[0]:
                raise TimeoutError(f"qtest did not answer: {line}")
            reply = proc.stdout.readline().decode("ascii").strip().split()
            if len(reply) not in (1, 2) or reply[0] != "OK":
                raise RuntimeError(f"qtest command {line!r}: {reply!r}")
            return int(reply[1], 16) if len(reply) == 2 else 0

        def select_config(offset: int):
            qtest(f"outl {CF8:#x} {BDF | offset:#x}")

        def read_config(offset: int) -> int:
            select_config(offset)
            return qtest(f"inl {CFC:#x}")

        pci_id, class_rev = read_config(0), read_config(8)
        if pci_id != 0x24CD8086 or class_rev >> 8 != 0x0C0320:
            raise RuntimeError(f"unexpected QEMU EHCI identity {pci_id:#x}/{class_rev:#x}")
        if read_config(4) & 4:
            raise RuntimeError("fresh EHCI unexpectedly has master enable set")
        select_config(0x10)
        qtest(f"outl {CFC:#x} {BAR:#x}")
        select_config(4)
        qtest(f"outw {CFC:#x} 2")  # Fixture writes PCI COMMAND, not W1C status.
        bar, command_word = read_config(0x10), read_config(4) & 0xFFFF
        if bar != BAR or command_word != 2:
            raise RuntimeError("fixture PCI BAR and master-off command did not stick")
        cap0 = qtest(f"readl {BAR:#x}")
        op = cap0 & 0xFF
        return [pci_id, class_rev, bar, command_word, cap0, *(
            qtest(f"readl {bar + off:#x}") for off in (4, 8, op, op + 4, op + 8, op + 0x40)
        )]
    finally:
        proc.terminate()
        try:
            proc.communicate(timeout=4)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.communicate()


if __name__ == "__main__":
    values = " ".join(f"{n:08x}" for n in snapshot())
    print(f"EHCI master-off QEMU snapshot: {values}", flush=True)
    root = Path(__file__).resolve().parent
    subprocess.run(
        ["sh", str(root / "run-host-tests.sh"), "ehci_admission::tests::cold_qemu"],
        env={**os.environ, "FERRIC_EHCI_QTEST_SAMPLE": values},
        check=True,
    )
