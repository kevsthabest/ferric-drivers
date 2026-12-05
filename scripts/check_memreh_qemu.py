"""Emulator-only owner-first test; no fixture can propose its own address."""
import argparse
import hashlib
import os
import selectors
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from check_jemm_fixture_binding import read_boot_owner, validate_boot_binding
from memreh_evidence import make_request, validate_result


def get_file(image, name):
    with tempfile.TemporaryDirectory() as tmp:
        target = Path(tmp) / name
        subprocess.run(["mcopy", "-i", image, f"::{name}", target], check=True)
        return target.read_bytes()


def main(qemu, image, boot, expect_stock_refusal=False, target_package=False):
    with subprocess.Popen(
        [qemu, "-machine", "pc,accel=tcg", "-m", "32", "-boot", "a",
         "-drive", f"file={image},format=raw,if=floppy", "-nic", "none",
         "-vga", "none", "-display", "none", "-serial", "stdio", "-monitor", "none",
         "-no-reboot", "-device", "isa-debug-exit,iobase=0xf4,iosize=0x04"],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE,
    ) as vm:
        try:
            with selectors.DefaultSelector() as ready:
                ready.register(vm.stdout, selectors.EVENT_READ)
                data = b""
                deadline = time.monotonic() + 15
                while b"\n" not in data and len(data) < 128:
                    remaining = deadline - time.monotonic()
                    if remaining <= 0 or not ready.select(timeout=remaining):
                        raise RuntimeError("VM did not send the owner receipt")
                    block = os.read(vm.stdout.fileno(), 128 - len(data))
                    if not block:
                        raise RuntimeError("VM exited before owner receipt")
                    data += block
            if not data.endswith(b"\n"):
                raise RuntimeError("incomplete owner receipt")
            # The dedicated VM serial channel captures the owner file before
            # the resident is invoked. This is not physical authentication.
            digest = hashlib.sha256(data).hexdigest()
            reservation = read_boot_owner(expected_boot=boot, owner_bytes=data,
                                          trusted_owner_sha256=digest)
            if target_package:
                request = make_request(expected_boot=boot, owner_bytes=data, trusted_owner_sha256=digest)
            else:
                request = struct.pack("<I", reservation["base"])
            vm.stdin.write(request)
            vm.stdin.flush()
            status = vm.wait(timeout=15)
            if status != 33:
                raise RuntimeError(f"unexpected QEMU exit {status}")
        except Exception:
            vm.kill()
            vm.wait()
            try:
                print(get_file(image, "LOAD.LOG").decode("ascii", "replace"), file=sys.stderr)
            except subprocess.CalledProcessError:
                pass
            raise
    result = get_file(image, "RESULT.TXT")
    if result.strip() == b"BINDFAIL":
        raw_pte, = struct.unpack("<I", get_file(image, "BINDERR.BIN"))
        if get_file(image, "VCPI.RSV") != data:
            raise RuntimeError("owner receipt changed")
        print(f"QEMU MEMREH: refused PTE {raw_pte:#010x}; expected {reservation['base'] | 0x603:#010x}.",
              file=sys.stderr)
        if expect_stock_refusal and raw_pte & ~0x60 == (reservation["base"] | 0x607):
            print("Stock Jemm regression: expected refusal with the inherited user bit.")
            return
        raise RuntimeError("supervisor-only mapping was not established")
    if result.strip() != b"PASS":
        raise RuntimeError(f"DOS rehearsal failed: {result!r}; loader: {get_file(image, 'LOAD.LOG')!r}; client: {get_file(image, 'RUN.LOG')!r}")
    if get_file(image, "VCPI.RSV") != data:
        raise RuntimeError("owner receipt changed")
    if expect_stock_refusal:
        raise RuntimeError("unexpected pass in stock-Jemm refusal regression")
    if b"failed to unload" not in get_file(image, "UNLOAD.LOG").lower():
        raise RuntimeError("JLOAD did not confirm detach refusal")
    raw = get_file(image, "MEMOBS.BIN")
    if target_package:
        if get_file(image, "MEMREQ.BIN") != request:
            raise RuntimeError("DOS request differs from host bytes")
        before, after = validate_result(expected_boot=boot, owner_bytes=data,
                                         trusted_owner_sha256=digest, result_bytes=raw,
                                         trusted_result_sha256=hashlib.sha256(raw).hexdigest())
        print(f"QEMU target package: full-page readback PASS; before {before}; after {after}; replay and detach refused.")
        return
    before, after = (
        dict(boot_id=boot, linear=lin, pte=pte, translated=frame)
        for lin, pte, frame in struct.iter_unpack("<III", raw)
    )
    validate_boot_binding(expected_boot=boot, owner_bytes=data, trusted_owner_sha256=digest,
                          before=before, after=after)
    print(f"QEMU MEMREH: full-page readback PASS; before {before}; after {after}; replay and detach refused.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("qemu")
    parser.add_argument("image")
    parser.add_argument("boot")
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--expect-stock-refusal", action="store_true")
    modes.add_argument("--target-package", action="store_true")
    main(**vars(parser.parse_args()))
