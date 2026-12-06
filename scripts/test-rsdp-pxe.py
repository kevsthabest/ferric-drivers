"""Boot the exact release image over emulated legacy PXE, with no attached disks."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from threading import Thread
import time


def command(mon, line):
    mon.write((line + "\n").encode("ascii"))
    mon.flush()


def read_guest(mon, output, address, size):
    output.unlink(missing_ok=True)
    command(mon, f'pmemsave {address:#x} {size} "{output}"')
    time.sleep(0.15)
    raw = output.read_bytes() if output.exists() else b""
    return raw if len(raw) == size else b""


def screen(mon, output):
    raw = read_guest(mon, output, 0xb8000, 4000)
    return raw[::2].decode("ascii", errors="replace")


def poll_screen(mon, output, needle, seconds):
    text = ''
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        text = screen(mon, output)
        if needle in text:
            return text
        time.sleep(0.35)
    raise RuntimeError(f"missing {needle!r} on guest console:\n{text!r}")


def runrsdp(mon):
    for key in (*"runrsdp", "ret"):
        command(mon, f"sendkey {key} 50")
        time.sleep(0.11)


def main(image):
    with tempfile.TemporaryDirectory(prefix="rsdppxe-") as temp:
        root = Path(temp)
        tftp = root / "tftp"
        tftp.mkdir()
        cfg = tftp / "pxelinux.cfg"
        cfg.mkdir()
        for name, locations in {
            "pxelinux.0": ("/usr/lib/PXELINUX/pxelinux.0",),
            "ldlinux.c32": ("/usr/lib/syslinux/modules/bios/ldlinux.c32",),
            "memdisk": ("/usr/lib/syslinux/memdisk", "/usr/share/syslinux/memdisk"),
        }.items():
            sysroot = Path(os.environ.get("PXE_SYSROOT", "/"))
            source = next((sysroot / p.lstrip("/") for p in locations
                           if (sysroot / p.lstrip("/")).is_file()), None)
            if source is None:
                raise RuntimeError(f"missing installed PXE component: {name}")
            shutil.copyfile(source, tftp / name)
        shutil.copyfile(image, tftp / "RSDPLIVE.IMG")
        (cfg / "default").write_text("DEFAULT ferric-rsdp-live\nPROMPT 0\n" +
                                     (image.parent / "PXELINUX-MENU.txt").read_text(), encoding="ascii")
        args = [os.environ.get("QEMU_SYSTEM_I386", "qemu-system-i386"), "-machine", "pc,accel=tcg",
                "-display", "none", "-serial", "none", "-m", "32", "-boot", "n", "-no-reboot",
                "-netdev", f"user,id=pxe,restrict=on,tftp={tftp},bootfile=pxelinux.0",
                "-device", "e1000,netdev=pxe", "-monitor", "stdio"]
        with subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as vm:
            def drain():
                while vm.stdout.read(8192):
                    pass
            thread = Thread(target=drain, daemon=True)
            thread.start()
            mon = vm.stdin
            try:
                frame = root / "console.raw"
                text = poll_screen(mon, frame, "RSDP LIVE READY - RAM FLOPPY ONLY", 55)
                if "RSDP CAPTURE SAVED IN RAM" in text:
                    raise RuntimeError("capture ran automatically")
                bda = read_guest(mon, root / "bda.raw", 0x40e, 7)
                if len(bda) != 7:
                    raise RuntimeError("could not observe BIOS data area")
                ebda = int.from_bytes(bda[:2], "little")
                base = int.from_bytes(bda[5:7], "little")
                print(f"Legacy PXE over emulated TFTP booted FreeDOS with no disk (EBDA={ebda:#x}; base={base} KiB).")
                runrsdp(mon)
                if ebda and (base << 6) != ebda:
                    poll_screen(mon, frame, "RSDP BIOS LAYOUT REFUSED - NO FILE", 8)
                    print("PXE memory layout disagrees with the firmware guard; capture correctly refused.")
                else:
                    poll_screen(mon, frame, "RSDP CAPTURE SAVED IN RAM", 8)
                    runrsdp(mon)
                    poll_screen(mon, frame, "EXISTING RSDP CAPTURE NOT REPLACED", 8)
                    print("Consistent layout: deliberate RAM capture and replay refusal passed.")
            finally:
                vm.terminate()
                try:
                    vm.wait(5)
                except subprocess.TimeoutExpired:
                    vm.kill()
                    vm.wait(5)
                thread.join(5)


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(strict=True))
