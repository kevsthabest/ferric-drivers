#!/usr/bin/env python3
"""USBHOST inventory, refusal, and unstarted resource ownership in FreeDOS."""
import hashlib
import json
import os
import re
import shutil
import select
import subprocess
import sys
import tempfile
import time
from pathlib import Path

DONE = "USBHOST-DONE"
OK = "USBHOST-CHECKS-OK"

def qmp_mouse(proc: subprocess.Popen):
    pending = bytearray()
    def message():
        deadline = time.monotonic() + 4
        while b"\n" not in pending:
            remain = max(0, deadline - time.monotonic())
            if not select.select([proc.stdout], [], [], remain)[0]:
                raise TimeoutError("QEMU monitor reply")
            data = os.read(proc.stdout.fileno(), 4096)
            if not data:
                raise EOFError("QEMU monitor closed")
            pending.extend(data)
            if len(pending) > 65536:
                raise RuntimeError("oversized QEMU monitor reply")
        line, _, tail = pending.partition(b"\n")
        pending[:] = tail
        return json.loads(line)
    def command(cmd, args=None):
        request = {"execute": cmd}
        if args is not None:
            request["arguments"] = args
        proc.stdin.write(json.dumps(request).encode("ascii") + b"\n")
        proc.stdin.flush()
        while True:
            reply = message()
            if "return" in reply:
                return reply["return"]
            if "error" in reply:
                raise RuntimeError(reply)
    if "QMP" not in message():
        raise RuntimeError("expected QMP greeting")
    command("qmp_capabilities")
    mice = command("human-monitor-command", {"command-line": "info mice"})
    usb = re.findall(r"(?:^|\n)\s*\*?\s*Mouse #(\d+): *QEMU (?:USB|HID) Mouse", mice, re.I)
    if len(usb) != 1:
        raise RuntimeError(f"expected one emulated USB mouse: {mice!r}")
    command("human-monitor-command", {"command-line": f"mouse_set {usb[0]}"})
    command("input-send-event", {"events": [
        {"type": "rel", "data": {"axis": "x", "value": 13}},
        {"type": "rel", "data": {"axis": "y", "value": -7}},
        {"type": "btn", "data": {"button": "left", "down": True}},
    ]})
    def release():
        command("input-send-event", {"events": [
            {"type": "btn", "data": {"button": "left", "down": False}},
        ]})
    return release

def run(base: Path, output: Path, name: str, commands: list[str], devices: bool, want: list[str], *, bios: Path | None = None,
        counts: dict[str, int] | None = None,
        hub_hid: bool = False, mass_storage: bool = False, seed_sector: bool = False,
        fat_storage: bool = False, fat16_copy: bool = False, mouse_event: bool = False,
        want_patterns: tuple[str, ...] = (), ntfs_disk: Path | None = None,
        copied_files: dict[str, bytes] | None = None, disk_label: str = "NTFS",
        writable_fat: tuple[int, int, bytes] | None = None, writable_exfat: tuple[bytes, ...] = (), scratch_unchanged: bool = False):
    with tempfile.TemporaryDirectory(prefix="usbhost-qemu-") as work:
        work = Path(work)
        image, log = work / "qemu.img", output / f"{name}.log"
        if log.exists():
            log.unlink()
        shutil.copyfile(base, image)
        if fat_storage or fat16_copy:
            config = work / "CONFIG.SYS"
            subprocess.run(["mcopy", "-i", str(image), "::/CONFIG.SYS", str(config)], check=True)
            config.write_bytes(config.read_bytes() + b"DEVICE=USBRO.SYS\r\n")
            subprocess.run(["mcopy", "-o", "-i", str(image), str(config), "::/CONFIG.SYS"], check=True)
        script = ["@ECHO OFF", *commands, f"ECHO {OK} > COM1", "GOTO END",
                  ":BAD", "ECHO USBHOST-CHECKS-BAD > COM1", ":END", f"ECHO {DONE} > COM1", ""]
        bat = work / "AUTOEXEC.BAT"
        bat.write_bytes("\r\n".join(script).encode("ascii"))
        subprocess.run(["mcopy", "-o", "-i", str(image), str(bat), "::/AUTOEXEC.BAT"], check=True)
        args = ["qemu-system-i386", "-machine", "pc", "-cpu", "pentium3",
                "-accel", "tcg", "-m", "64", "-display", "none", "-no-reboot",
                "-serial", f"file:{log}", "-monitor", "none", "-nic", "none",
                "-drive", f"file={image},format=raw,if=floppy", "-boot", "a"]
        if devices:
            args += ["-device", "pci-ohci,id=ohci", "-device", "usb-ehci"]
        if hub_hid:
            args += ["-device", "usb-hub,bus=ohci.0,port=1",
                     "-device", "usb-mouse,bus=ohci.0,port=1.1",
                     "-device", "usb-kbd,bus=ohci.0,port=1.2"]
        if mass_storage:
            stick = work / "empty-usb.img"
            with stick.open("wb") as drive:
                drive.truncate((16 if fat16_copy else 4) * 1024 * 1024)
                if seed_sector:
                    drive.seek(7 * 512)
                    drive.write(bytes(((i * 17 + 3) ^ (i >> 3)) & 255 for i in range(512)))
            if fat_storage:
                subprocess.run(["mkfs.fat", "-F", "12", "-n", "USBREADONLY", str(stick)], check=True)
                payload = work / "HELLO.TXT"
                payload.write_bytes(b"FERRIC-STANDALONE-USB-FAT-READ\r\n")
                subprocess.run(["mcopy", "-i", str(stick), str(payload), "::/HELLO.TXT"], check=True)
            if fat16_copy:
                subprocess.run(["mkfs.fat", "-F", "16", "-s", "2", "-n", "USBFAT16", str(stick)], check=True)
                payload = work / "PAYLOAD.BIN"
                payload.write_bytes(bytes(((i * 17 + 37) ^ (i >> 5)) & 255 for i in range(16387)))
                subprocess.run(["mcopy", "-i", str(stick), str(payload), "::/PAYLOAD.BIN"], check=True)
                initial_digest = hashlib.sha256(stick.read_bytes()).hexdigest()
            args += ["-drive", f"file={stick},format=raw,if=none,readonly=on,id=stick",
                     "-device", "usb-storage,bus=ohci.0,port=1.3,drive=stick"]
        if ntfs_disk is not None:
            if mass_storage or not devices or not hub_hid:
                raise ValueError(f"{disk_label} fixture requires the standalone OHCI hub, without a second disk")
            ntfs_digest = hashlib.sha256(ntfs_disk.read_bytes()).hexdigest()
            stick_image, access = ntfs_disk, "on"
            if writable_fat is not None or writable_exfat or scratch_unchanged:
                # QEMU can modify only this private copy of the generated fixture.
                stick_image, access = work / "disposable-rw.img", "off"
                shutil.copyfile(ntfs_disk, stick_image)
            args += ["-drive", f"file={stick_image},format=raw,if=none,readonly={access},id=stick",
                     "-device", "usb-storage,bus=ohci.0,port=1.3,drive=stick"]
        if bios is not None:
            args += ["-bios", str(bios)]
        release_mouse = None
        released = False
        if mouse_event:
            args += ["-qmp", "stdio"]
        serial = ""
        with (output / f"{name}-stderr.txt").open("wb") as stderr:
            io = subprocess.PIPE if mouse_event else subprocess.DEVNULL
            proc = subprocess.Popen(args, stdin=io, stdout=io, stderr=stderr)
            try:
                stop = time.monotonic() + 70
                while time.monotonic() < stop:
                    if log.exists():
                        serial = log.read_text(errors="replace")
                    if mouse_event and release_mouse is None and (
                        "USBMSE: awaiting" in serial or "M33TEST: awaiting" in serial
                    ):
                        release_mouse = qmp_mouse(proc)
                    if release_mouse is not None and not released and "M33TEST: release awaiting" in serial:
                        release_mouse()
                        released = True
                    if DONE in serial or proc.poll() is not None:
                        break
                    time.sleep(0.2)
            finally:
                if proc.poll() is None:
                    proc.terminate()
                    try:
                        proc.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        proc.kill()
                        proc.wait()
        print(f"--- {name} serial ---\n{serial}", flush=True)
        missing = [line for line in [*want, OK, DONE] if line not in serial]
        missing.extend(pattern for pattern in want_patterns if not re.search(pattern, serial))
        if missing or "USBHOST-CHECKS-BAD" in serial:
            raise SystemExit(f"{name}: FAIL; missing {missing}")
        for line, count in (counts or {}).items():
            if serial.count(line) != count:
                raise SystemExit(f"{name}: FAIL; expected {count} occurrences of {line!r}")
        if fat16_copy:
            copied = work / "OHCI.BIN"
            subprocess.run(["mcopy", "-i", str(image), "::/OHCI.BIN", str(copied)], check=True)
            actual = copied.read_bytes()
            if actual != payload.read_bytes():
                raise SystemExit(f"{name}: 16-bit FAT file copy mismatch ({len(actual)} bytes)")
            if hashlib.sha256(stick.read_bytes()).hexdigest() != initial_digest:
                raise SystemExit(f"{name}: read-only USB backing changed")
            verified = f"FAT16 copy: {len(actual)} bytes SHA256 {hashlib.sha256(actual).hexdigest()}"
            with log.open("a") as evidence:
                evidence.write(verified + "\n")
            print(verified, flush=True)
        for name_on_floppy, expected in (copied_files or {}).items():
            copied = work / name_on_floppy
            subprocess.run(["mcopy", "-i", str(image), "::/" + name_on_floppy, str(copied)], check=True)
            actual = copied.read_bytes()
            if actual != expected:
                raise SystemExit(f"{name}: {name_on_floppy} copy disagrees with fixture")
            with log.open("a") as evidence:
                evidence.write(f"{name_on_floppy} copy: {len(actual)} bytes SHA256 {hashlib.sha256(actual).hexdigest()}\n")
        if ntfs_disk is not None:
            if hashlib.sha256(ntfs_disk.read_bytes()).hexdigest() != ntfs_digest:
                raise SystemExit(f"{name}: read-only {disk_label} backing changed")
            with log.open("a") as evidence:
                evidence.write(f"{disk_label} image unchanged: SHA256 {ntfs_digest}\n")
            if scratch_unchanged and hashlib.sha256(stick_image.read_bytes()).hexdigest() != ntfs_digest:
                raise SystemExit(f"{name}: write-refusal scratch image changed")
            if writable_fat is not None:
                start, size, payload = writable_fat
                original = ntfs_disk.read_bytes()
                after = stick_image.read_bytes()
                # Mixed mode explicitly allows the two independently pinned filesystems.
                tail_start = 139264 * 512
                tail_end = (139264 + 96) * 512
                masked = (after[:tail_start] + original[tail_start:tail_end] + after[tail_end:]
                          if writable_exfat else after)
                if len(original) != len(after) or original[:start] != masked[:start] or original[start+size:] != masked[start+size:]:
                    raise SystemExit(f"{name}: a write escaped the pinned partition(s)")
                if original[start:start+size] == after[start:start+size]:
                    raise SystemExit(f"{name}: the FAT partition did not change")
                written = work / "written.txt"
                subprocess.run(["mcopy", "-i", f"{stick_image}@@{start}", "::/NEW.TXT", str(written)], check=True)
                if written.read_bytes() != payload:
                    raise SystemExit(f"{name}: persisted FAT output differs from requested bytes")
                with log.open("a") as evidence:
                    evidence.write("FAT write persisted; all sectors outside selected partition(s) unchanged\n")
            if writable_exfat:
                start, end = 139264 * 512, (139264 + 96) * 512
                before, after = ntfs_disk.read_bytes(), stick_image.read_bytes()
                if writable_fat:
                    fat_start, fat_size, _ = writable_fat
                    fat_end = fat_start + fat_size
                    before = before[:fat_start] + after[fat_start:fat_end] + before[fat_end:]
                if len(before) != len(after) or before[:start] != after[:start] or before[end:] != after[end:]:
                    raise SystemExit(f"{name}: write escaped the pinned partition(s)")
                # This fixed fixture starts with a clean main and backup VBR.
                # After all flushes, neither boot sector may differ.
                for offset in (0, 12 * 512):
                    at = start + offset
                    if before[at:at+512] != after[at:at+512]:
                        raise SystemExit(f"{name}: exFAT boot sector did not return to clean state")
                # The fixture uses a contiguous three-cluster file. Check the
                # persisted payload independently from DOS and the writer.
                for payload in writable_exfat:
                    if after[start:end].count(payload) != 1 or payload in before[start:end]:
                        raise SystemExit(f"{name}: persisted exFAT payload missing or ambiguous")
                with log.open("a") as evidence:
                    evidence.write("exFAT data persisted, both VBRs clean, sectors outside selected partition(s) unchanged\n")
        print(f"{name}: PASS", flush=True)

def main():
    base, output = map(Path, sys.argv[1:3])
    prepare = sys.argv[3:] == ["--prepare"]
    emulated = sys.argv[3:] == ["--emulated"]
    target = sys.argv[3:] == ["--ss2000m"]
    target_start = sys.argv[3:] == ["--ss2000m-start"]
    output = output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    if sys.argv[3:] == ["--ss2000m-block"]:
        run(base, output, "ss2000m-block-refusals", [
            "NTFSCHK PROBE.TXT > COM1", "IF ERRORLEVEL 3 GOTO BAD", "IF NOT ERRORLEVEL 2 GOTO BAD",
            "NECBLK > COM1", "IF ERRORLEVEL 10 GOTO BAD", "IF NOT ERRORLEVEL 9 GOTO BAD",
            "JLOAD NECMIX.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD NTFSUSB.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
            "JLOAD -u NECMIX.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD NECBLK.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD NTFSUSB.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
            "NECNEW > COM1", "IF ERRORLEVEL 6 GOTO BAD", "IF NOT ERRORLEVEL 5 GOTO BAD",
            "NECBLK > COM1", "IF ERRORLEVEL 5 GOTO BAD", "IF NOT ERRORLEVEL 4 GOTO BAD",
            "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "NECBLK > COM1", "IF ERRORLEVEL 4 GOTO BAD", "IF NOT ERRORLEVEL 3 GOTO BAD",
            "JLOAD -u NECBLK.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD -u FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        ], True, ["NTFSCHK: NTFSUSB.JLM is not loaded", "NECBLK: status=9", "NECNEW: status=5",
                  "NECBLK: status=4 reason=04", "NECBLK: status=3 reason=03",
                  "JLoad: 'NECBLK.JLM' unloaded successfully."])
        return
    if sys.argv[3:] == ["--mixed-exfat-copy"]:
        bios = Path(os.environ["FERRIC_USB_IDLE_BIOS"]).resolve(strict=True)
        disks = Path(os.environ["FERRIC_USB_MIXED_DIR"]).resolve(strict=True)
        first = bytes(((i * 29) ^ (i >> 2)) & 255 for i in range(11001))
        second = bytes(((i * 23 + 17) ^ (i >> 4)) & 255 for i in range(6357))
        scoped = os.environ.get("FERRIC_USB_PREP") == "18"
        provider, redir, install = ("USBXPN", "EXFATNX", "EXNWRDIR") if scoped else ("USBXRW", "EXFATWR", "EXWRDIR")
        attach = [
            f"JLOAD {provider}.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            f"{provider} > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            f"JLOAD {redir}.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            f"{install} D: 2 > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        ]
        if scoped and os.environ.get("FERRIC_USB_SCOPE_REFUSAL") == "1":
            run(base, output, "mixed-scoped-write-unbound-refusal", [
                "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD", *attach,
                "USBXWMNT C: 1 > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
                "XCLOSE > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            ], True, ["USBMOUNT: mount did not claim the requested drive",
                      "EXFAT DOS CLOSE: write fault reported; file not accessible"],
                bios=bios, hub_hid=True, ntfs_disk=(disks / "mbr.img").resolve(strict=True),
                disk_label="Unbound mixed USB", scratch_unchanged=True)
            return
        styles = [os.environ["FERRIC_USB_MIXED_STYLE"]] if scoped else ["mbr", "gpt"]
        for style in styles:
            run(base, output, f"mixed-exfat-copy-{'scoped-' if scoped else ''}{style}", [
                "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                *attach,
                *(["JLOAD NTFSNX.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                   "USBXWMNT E: 4 > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                   r"TYPE E:\PROBE.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD"] if scoped else []),
                "XOVER > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"COPY /B A:\INPUT.BIN D:\GAME_01.SAV > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"COPY /B A:\SECOND.SAV D:\CHAPTER2.DAT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "XDUP > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"COPY /B D:\GAME_01.SAV A:\RESULT.BIN > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"COPY /B D:\CHAPTER2.DAT A:\RESULT2.BIN > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"COPY /B D:\PROBE.TXT A:\SEED.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            ], True, ["EXWRDIR: exFAT create fixture mounted as D:",
                      "EXFAT oversized create refused; buffered prefix not published",
                      "EXFAT duplicate filename refused"],
                bios=bios, hub_hid=True, ntfs_disk=(disks / f"{style}.img").resolve(strict=True),
                disk_label="Mixed USB", writable_exfat=(first, second),
                copied_files={"RESULT.BIN": first, "RESULT2.BIN": second,
                              "SEED.TXT": b"Ferric standalone read-only exFAT\r\n"})
        if scoped:
            style = styles[0]
            run(base, output, f"mixed-scoped-write-{style}", [
                "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                *attach,
                "JLOAD NTFSNX.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBXWMNT E: 4 > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBXWMNT C: 1 > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"ECHO SCOPED FAT WRITE>C:\NEW.TXT",
                r"TYPE C:\NEW.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"COPY /B A:\INPUT.BIN D:\GAME_01.SAV > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"COPY /B D:\GAME_01.SAV A:\RESULT.BIN > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"TYPE E:\PROBE.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "NROCHK > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "M33TEST > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            ], True, ["SCOPED FAT WRITE", "NREDIR: read-only NTFS mounted as E:",
                      "NTFS partition four has a different file.", "NTFS-REDIRECTOR-ACCESS-DENIED", "M33TEST: OHCI press/release and DOS cursor PASS"], bios=bios, hub_hid=True, mouse_event=True,
                ntfs_disk=(disks / f"{style}.img").resolve(strict=True), disk_label="Mixed USB",
                writable_fat=(102400 * 512, 32768 * 512, b"SCOPED FAT WRITE\r\n"),
                writable_exfat=(first,), copied_files={"RESULT.BIN": first})
        if "mbr" not in styles: return
        run(base, output, "mixed-exfat-copy-scoped-readonly-refusal" if scoped else "mixed-exfat-copy-readonly-refusal", [
            "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            *attach,
            "XCLOSE > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        ], True, ["EXFAT DOS CLOSE: write fault reported; file not accessible"],
            bios=bios, hub_hid=True, ntfs_disk=(disks / "mbr.img").resolve(strict=True),
            disk_label="Read-only mixed USB")
        return
    if sys.argv[3:] == ["--mixed-exfat-write"]:
        bios = Path(os.environ["FERRIC_USB_IDLE_BIOS"]).resolve(strict=True)
        disks = Path(os.environ["FERRIC_USB_MIXED_DIR"]).resolve(strict=True)
        marker = "EXFAT FIXTURE: create flushed; wrong slot and replay refused"
        for style in ("mbr", "gpt"):
            run(base, output, f"mixed-exfat-write-{style}", [
                "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD USBFRW.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBFRW > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "EXFATWRT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD EXFATRO.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "EREDIR D: 2 > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"COPY D:\NEW.BIN A:\NEW.BIN > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"COPY D:\PROBE.TXT A:\SEED.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "DROCHK > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            ], True, [marker, "EXFAT-REDIRECTOR-ACCESS-DENIED"],
                bios=bios, hub_hid=True, ntfs_disk=(disks / f"{style}.img").resolve(strict=True),
                disk_label="Mixed USB", writable_exfat=(bytes(((i * 29) ^ (i >> 2)) & 255 for i in range(1301)),),
                copied_files={"NEW.BIN": bytes(((i * 29) ^ (i >> 2)) & 255 for i in range(1301)),
                              "SEED.TXT": b"Ferric standalone read-only exFAT\r\n"})
        return
    if sys.argv[3:] == ["--mixed-mount"]:
        bios = Path(os.environ["FERRIC_USB_IDLE_BIOS"]).resolve(strict=True)
        disks = Path(os.environ["FERRIC_USB_MIXED_DIR"]).resolve(strict=True)
        rw = os.environ.get("FERRIC_USB_PREP") == "14"
        bits = int(os.environ.get("FERRIC_USB_FAT_BITS", "16"))
        fat_sectors = {12: 4096, 16: 32768, 32: 98304}[bits]
        image = "USBFRW" if rw else "USBFATU"
        for style in ("mbr", "gpt"):
            run(base, output, f"mixed-{f'fat{bits}-write' if rw else 'mount'}-{style}", [
                "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                f"JLOAD {image}.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                f"{image} > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD NTFSRED.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD EXFATRO.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBMOUNT E: 3 > COM1", "IF ERRORLEVEL 6 GOTO BAD", "IF NOT ERRORLEVEL 5 GOTO BAD",
                *(
                    ["DEVLOAD /DC FATRW.SYS > COM1", "IF ERRORLEVEL 4 GOTO BAD", "IF NOT ERRORLEVEL 3 GOTO BAD"]
                    if rw else ["USBMOUNT C: 1 > COM1", "IF ERRORLEVEL 1 GOTO BAD"]
                ),
                "USBMOUNT C: 2 > COM1", "IF ERRORLEVEL 4 GOTO BAD", "IF NOT ERRORLEVEL 3 GOTO BAD",
                "USBMOUNT D: 2 > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBMOUNT E: 4 > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"TYPE C:\PROBE.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"TYPE D:\PROBE.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"TYPE E:\PROBE.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"COPY C:\PROBE.TXT A:\FAT.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"COPY D:\PROBE.TXT A:\EXFAT.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"COPY E:\PROBE.TXT A:\NTFS.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "DROCHK > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "EROCHK > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                *(
                    [r"ECHO DISPOSABLE FAT WRITE>C:\NEW.TXT",
                     r"TYPE C:\NEW.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD"]
                    if rw else ["WRPROBE > COM1", "IF ERRORLEVEL 1 GOTO BAD"]
                ),
            ], True, ["EREDIR: read-only exFAT mounted as D:", "NREDIR: read-only NTFS mounted as E:",
                      "USBMOUNT: partition is absent, unsupported, or not ready",
                      "USBMOUNT: requested drive is unavailable",
                      "EXFAT-REDIRECTOR-ACCESS-DENIED", "NTFS-REDIRECTOR-ACCESS-DENIED",
                      "DISPOSABLE FAT WRITE" if rw else "DOS-C-WRITE-PROTECTED"],
                bios=bios, hub_hid=True, ntfs_disk=(disks / f"{style}.img").resolve(strict=True),
                disk_label="Mixed USB", counts={"USBMOUNT: read-only drive mounted": 2 if rw else 3},
                writable_fat=(102400 * 512, fat_sectors * 512, b"DISPOSABLE FAT WRITE\r\n") if rw else None,
                copied_files={"FAT.TXT": f"FERRIC FAT{bits} mixed partition one\r\n".encode("ascii"),
                              "EXFAT.TXT": b"Ferric standalone read-only exFAT\r\n",
                              "NTFS.TXT": b"NTFS partition four has a different file.\r\n"})
        return
    if sys.argv[3:] == ["--exfat-redir"]:
        bios = Path(os.environ["FERRIC_USB_IDLE_BIOS"]).resolve(strict=True)
        disks = Path(os.environ["FERRIC_USB_EXFAT_DIR"]).resolve(strict=True)
        for style in ("mbr", "gpt"):
            run(base, output, f"exfat-drive-letter-{style}", [
                "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD USBBLK.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBBLK > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD EXFATRO.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "XREDIR C: > COM1", "IF ERRORLEVEL 3 GOTO BAD", "IF NOT ERRORLEVEL 2 GOTO BAD",
                "EREDIR C: 2 > COM1", "IF ERRORLEVEL 3 GOTO BAD", "IF NOT ERRORLEVEL 2 GOTO BAD",
                "EREDIR C: 4 > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "EREDIR C: 4 > COM1", "IF ERRORLEVEL 8 GOTO BAD", "IF NOT ERRORLEVEL 7 GOTO BAD",
                r"DIR C:\ > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"TYPE C:\PROBE.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"COPY C:\PROBE.TXT A:\GOT.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"COPY C:\BIG.BIN A:\BIGOUT.BIN > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "EROCHK > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD -u EXFATRO.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
            ], True, ["EREDIR: read-only exFAT mounted as C:", "Directory of C:",
                      "EXFAT-REDIRECTOR-ACCESS-DENIED", "EREDIR: Drive letter already in use",
                      "JLoad: 'EXFATRO.JLM' failed to unload."],
                bios=bios, hub_hid=True, ntfs_disk=(disks / f"{style}.img").resolve(strict=True),
                disk_label="exFAT", want_patterns=(r"PROBE\s+TXT",),
                counts={"Ferric standalone read-only exFAT": 1},
                copied_files={"GOT.TXT": b"Ferric standalone read-only exFAT\r\n",
                              "BIGOUT.BIN": bytes(((i * 19) ^ (i >> 4)) & 255 for i in range(4813))
                              + bytes(5137 - 4813)})
        return
    if sys.argv[3:] == ["--ntfs-redir"]:
        bios = Path(os.environ["FERRIC_USB_IDLE_BIOS"]).resolve(strict=True)
        disks = Path(os.environ["FERRIC_USB_NTFS_DIR"]).resolve(strict=True)
        for style in ("mbr", "gpt"):
            run(base, output, f"ntfs-drive-letter-{style}", [
                "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD USBBLK.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBBLK > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD NTFSRED.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "NREDIR A: 1 > COM1", "IF ERRORLEVEL 4 GOTO BAD", "IF NOT ERRORLEVEL 3 GOTO BAD",
                "NREDIR C: 2 > COM1", "IF ERRORLEVEL 3 GOTO BAD", "IF NOT ERRORLEVEL 2 GOTO BAD",
                "NREDIR C: 4 > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "NREDIR C: 1 > COM1", "IF ERRORLEVEL 8 GOTO BAD", "IF NOT ERRORLEVEL 7 GOTO BAD",
                r"DIR C:\ > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"TYPE C:\PROBE.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"COPY C:\PROBE.TXT A:\GOT.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"TYPE A:\GOT.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"COPY C:\BIG.BIN A:\BIGOUT.BIN > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "NROTEST > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD -u NTFSRED.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
            ], True, ["NREDIR: read-only NTFS mounted as C:", "Directory of C:",
                      "NTFS-REDIRECTOR-ACCESS-DENIED", "NREDIR: Drive letter already in use",
                      "JLoad: 'NTFSRED.JLM' failed to unload."],
                bios=bios, hub_hid=True, ntfs_disk=(disks / f"{style}.img").resolve(strict=True),
                want_patterns=(r"PROBE\s+TXT",),
                counts={"NTFS partition four has a different file.": 2, "$MFT": 0},
                copied_files={"GOT.TXT": b"NTFS partition four has a different file.\r\n",
                              "BIGOUT.BIN": bytes(((i * 13) ^ (i >> 3)) & 255 for i in range(5137))})
        return
    if sys.argv[3:] == ["--emulated-ntfs"]:
        bios = Path(os.environ["FERRIC_USB_IDLE_BIOS"]).resolve(strict=True)
        disks = Path(os.environ["FERRIC_USB_NTFS_DIR"]).resolve(strict=True)
        for style in ("mbr", "gpt"):
            run(base, output, f"emulated-ntfs-{style}", [
                "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD USBBLK.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBBLK > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD NTFSUSB.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "NTFSCHK ABSENT.TXT > COM1", "IF ERRORLEVEL 4 GOTO BAD", "IF NOT ERRORLEVEL 3 GOTO BAD",
                "NTFSCHK PROBE.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "NTFSCHK @4:PROBE.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "NTFSCHK @2:PROBE.TXT > COM1", "IF ERRORLEVEL 4 GOTO BAD", "IF NOT ERRORLEVEL 3 GOTO BAD",
                "M33TEST > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "NTFSCHK PROBE.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD -u USBBLK.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
            ], True, ["NECBLK: status=0", "NTFSCHK: no readable NTFS match for path",
                      "M33TEST: button=1 relative=13,-7 cleared=1 range=verified",
                      "M33TEST: release=verified", "JLoad: 'USBBLK.JLM' failed to unload."],
                bios=bios, hub_hid=True, ntfs_disk=(disks / f"{style}.img").resolve(strict=True),
                mouse_event=True, counts={"NTFSCHK: bytes=46 CRC32=7289CC31": 2,
                                          "NTFSCHK: bytes=43 CRC32=3A262D6D": 1})
        return
    if sys.argv[3:] == ["--fat-units"]:
        bios = Path(os.environ["FERRIC_USB_IDLE_BIOS"]).resolve(strict=True)
        disks = Path(os.environ["FERRIC_USB_FAT_UNITS_DIR"]).resolve(strict=True)
        for style in ("mbr", "gpt"):
            run(base, output, f"fat-letters-{style}", [
                "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD USBFATU.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBFATU > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "DEVLOAD /DC NECFAT.SYS > COM1",
                # Some DEVLOAD builds return the last unit's letter.
                # Assert actual C:/D: file contents below, not that convention.
                "IF ERRORLEVEL 27 GOTO BAD", "IF NOT ERRORLEVEL 1 GOTO BAD",
                r"TYPE C:\PROBE.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                r"TYPE D:\PROBE.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "WRPROBE > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            ], True, ["NECBLK: status=0", "FERRIC-FAT16-FIRST-SLOT",
                      "FERRIC-FAT32-FOURTH-SLOT", "DOS-C-WRITE-PROTECTED"],
                bios=bios, hub_hid=True, ntfs_disk=(disks / f"{style}.img").resolve(strict=True), disk_label="FAT")
        return
    if sys.argv[3:] == ["--ss2000m-takeover"]:
        run(base, output, "ss2000m-takeover-refusals", [
            "NECNEW > COM1", "IF ERRORLEVEL 10 GOTO BAD", "IF NOT ERRORLEVEL 9 GOTO BAD",
            "JLOAD NECNEW.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "NECMIX > COM1", "IF ERRORLEVEL 6 GOTO BAD", "IF NOT ERRORLEVEL 5 GOTO BAD",
            "NECNEW > COM1", "IF ERRORLEVEL 5 GOTO BAD", "IF NOT ERRORLEVEL 4 GOTO BAD",
            "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "NECNEW > COM1", "IF ERRORLEVEL 4 GOTO BAD", "IF NOT ERRORLEVEL 3 GOTO BAD",
            "JLOAD -u NECNEW.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD -u FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        ], True, ["NECNEW: status=9", "NECMIX: status=5", "NECNEW: status=4",
                  "NECNEW: status=3", "JLoad: 'NECNEW.JLM' unloaded successfully."])
        return
    if sys.argv[3:] == ["--ss2000m-release"]:
        run(base, output, "ss2000m-release-refusals", [
            "NECREL > COM1", "IF ERRORLEVEL 10 GOTO BAD", "IF NOT ERRORLEVEL 9 GOTO BAD",
            "JLOAD NECREL.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "NECFLAG > COM1", "IF ERRORLEVEL 9 GOTO BAD", "IF NOT ERRORLEVEL 8 GOTO BAD",
            "NECREL > COM1", "IF ERRORLEVEL 4 GOTO BAD", "IF NOT ERRORLEVEL 3 GOTO BAD",
            "JLOAD -u NECREL.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        ], True, ["NECREL: status=0009 cmd=FFFF", "NECFLAG: status=0008 cmd=FFFF",
                  "NECREL: status=0003 cmd=FFFF", "JLoad: 'NECREL.JLM' unloaded successfully."])
        return
    if sys.argv[3:] in (["--ss2000m-observe"], ["--ss2000m-flags"]):
        image = "NECFLAG" if sys.argv[3:] == ["--ss2000m-flags"] else "NECOBS"
        case = "ss2000m-flags-refusals" if image == "NECFLAG" else "ss2000m-observe-refusals"
        run(base, output, case, [
            f"{image} > COM1", "IF ERRORLEVEL 10 GOTO BAD", "IF NOT ERRORLEVEL 9 GOTO BAD",
            f"JLOAD {image}.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            f"{image} > COM1", "IF ERRORLEVEL 4 GOTO BAD", "IF NOT ERRORLEVEL 3 GOTO BAD",
            f"JLOAD -u {image}.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        ], True, [f"{image}: status=0009 cmd=FFFF", f"{image}: status=0003 cmd=FFFF",
                  f"JLoad: '{image}.JLM' unloaded successfully."])
        return
    if sys.argv[3:] == ["--ss2000m-mixed"]:
        load = ["JLOAD NECMIX.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD"]
        unload = ["JLOAD -u NECMIX.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD"]
        unloaded = "JLoad: 'NECMIX.JLM' unloaded successfully."
        run(base, output, "ss2000m-mixed-no-broker", [
            *load, "NECMIX > COM1", "IF ERRORLEVEL 5 GOTO BAD", "IF NOT ERRORLEVEL 4 GOTO BAD",
            *unload,
        ], True, ["NECMIX: status=4 reason=04", unloaded])
        run(base, output, "ss2000m-mixed-refuses-non-nec", [
            "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD", *load,
            "NECMIX > COM1", "IF ERRORLEVEL 4 GOTO BAD", "IF NOT ERRORLEVEL 3 GOTO BAD",
            *unload, "JLOAD -u FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        ], True, ["NECMIX: status=3 reason=03", unloaded])
        run(base, output, "ss2000m-mixed-keeps-old-mouse", [
            "NECMOLD > COM1", "IF ERRORLEVEL 1 GOTO BAD", *load,
            "NECMIX > COM1", "IF ERRORLEVEL 6 GOTO BAD", "IF NOT ERRORLEVEL 5 GOTO BAD",
            "NECMOLD CHECK > COM1", "IF ERRORLEVEL 1 GOTO BAD", *unload,
        ], True, ["NECMIX: status=5", "M33OLD: owner unchanged", unloaded])
        return
    if target_start:
        run(base, output, "ss2000m-start-refuses-non-nec", [
            "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD NECENUM.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "USBINFO > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "NECRUN > COM1", "IF ERRORLEVEL 4 GOTO BAD", "IF NOT ERRORLEVEL 3 GOTO BAD",
            "JLOAD -u NECENUM.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD -u FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        ], True, ["USBINFO: status=0 ohci=0001 ehci=0001", "NECRUN: status=3 reason=03",
                  "JLoad: 'NECENUM.JLM' unloaded successfully."])
        return
    if target:
        run(base, output, "ss2000m-refuses-non-nec", [
            "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD USBNEC.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "USBINFO > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "USBPREP > COM1", "IF ERRORLEVEL 4 GOTO BAD", "IF NOT ERRORLEVEL 3 GOTO BAD",
            "JLOAD -u USBNEC.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD -u FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        ], True, ["USBINFO: status=0 ohci=0001 ehci=0001", "USBPREP: status=3",
                  "JLoad: 'USBNEC.JLM' unloaded successfully."])
        return
    if emulated:
        bios = Path(os.environ["FERRIC_USB_IDLE_BIOS"]).resolve(strict=True)
        for name, attached, count, classes in (
            ("emulated-ohci-hub-hid-storage", True, "04", "07"),
            ("emulated-ohci-empty", False, "00", "00"),
        ):
            run(base, output, name, [
                "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD USBEMU.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBRUN > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD -u USBEMU.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
                "USBINFO > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBRUN > COM1", "IF ERRORLEVEL 8 GOTO BAD", "IF NOT ERRORLEVEL 7 GOTO BAD",
            ], True, [f"USBRUN: status=0 devices={count} classes={classes}",
                      "JLoad: 'USBEMU.JLM' failed to unload.", "USBINFO: status=0",
                      "USBRUN: status=7"],
                bios=bios, hub_hid=attached, mass_storage=attached)
        for seeded in (True, False):
            status = 0 if seeded else 8
            proof = "USBREAD: status=0 devices=04 classes=07 sector=7 bytes=512 verified"
            run(base, output, "emulated-ohci-read-" + ("seeded" if seeded else "blank"), [
                "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD USBEMU.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBREAD > COM1", f"IF ERRORLEVEL {status + 1} GOTO BAD",
                *(["IF NOT ERRORLEVEL 8 GOTO BAD"] if not seeded else []),
                "JLOAD -u USBEMU.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
            ], True, [proof if seeded else "USBREAD: status=8",
                      "JLoad: 'USBEMU.JLM' failed to unload."],
                bios=bios, hub_hid=True, mass_storage=True, seed_sector=seeded,
                counts={"verified": int(seeded)})
        run(base, output, "emulated-ohci-dos-fat", [
            "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD USBEMU.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "USBFAT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "DIR C:\\ > COM1", "TYPE C:\\HELLO.TXT > COM1",
            "JLOAD -u USBEMU.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
        ], True, ["USBFAT: status=0 devices=04 classes=07", "USBREADONLY",
                  "FERRIC-STANDALONE-USB-FAT-READ", "JLoad: 'USBEMU.JLM' failed to unload."],
            bios=bios, hub_hid=True, mass_storage=True, fat_storage=True)
        run(base, output, "emulated-ohci-dos-fat16-copy", [
            "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD USBEMU.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "USBFAT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "DIR C:\\ > COM1",
            "COPY C:\\PAYLOAD.BIN /B A:\\OHCI.BIN /B > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        ], True, ["USBFAT: status=0 devices=04 classes=07", "USBFAT16"],
            bios=bios, hub_hid=True, mass_storage=True, fat16_copy=True)
        run(base, output, "emulated-ohci-mouse", [
            "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD USBEMU.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "USBMSE > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        ], True, ["USBMSE: status=0 relative=13,-7 button=1 verified"],
            bios=bios, hub_hid=True, mouse_event=True)
        run(base, output, "emulated-ohci-mouse-idle", [
            "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD USBEMU.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "USBMSE > COM1", "IF ERRORLEVEL 9 GOTO BAD", "IF NOT ERRORLEVEL 8 GOTO BAD",
        ], True, ["USBMSE: awaiting", "USBMSE: status=8"],
            bios=bios, hub_hid=True, counts={"verified": 0})
        run(base, output, "emulated-ohci-int33", [
            "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD USBEMU.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "USBM33 > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "M33TEST > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        ], True, ["USBM33: status=0", "M33TEST: button=1 relative=13,-7 cleared=1 range=verified",
                     "M33TEST: release=verified"],
            bios=bios, hub_hid=True, mouse_event=True)
        run(base, output, "emulated-ohci-int33-existing-owner", [
            "M33OLD > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD USBEMU.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "USBM33 > COM1", "IF ERRORLEVEL 6 GOTO BAD", "IF NOT ERRORLEVEL 5 GOTO BAD",
            "M33OLD CHECK > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD -u USBEMU.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        ], True, ["USBM33: status=5", "M33OLD: owner unchanged",
                  "JLoad: 'USBEMU.JLM' unloaded successfully."], bios=bios, hub_hid=True)
        run(base, output, "emulated-ohci-usb-mixed", [
            "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD USBEMU.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "USBMIX > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "TYPE C:\\HELLO.TXT > COM1",
            "M33TEST > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "TYPE C:\\HELLO.TXT > COM1",
        ], True, ["USBMIX: status=0", "M33TEST: button=1 relative=13,-7 cleared=1 range=verified",
                     "M33TEST: release=verified"],
            bios=bios, hub_hid=True, mouse_event=True, mass_storage=True, fat_storage=True,
            counts={"FERRIC-STANDALONE-USB-FAT-READ": 2})
        run(base, output, "emulated-ohci-no-broker", [
            "JLOAD USBEMU.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "USBRUN > COM1", "IF ERRORLEVEL 5 GOTO BAD", "IF NOT ERRORLEVEL 4 GOTO BAD",
            "JLOAD -u USBEMU.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        ], True, ["USBRUN: status=4"], bios=bios, hub_hid=True)
        return
    run(base, output, "inventory", [
        "USBINFO > COM1", "IF ERRORLEVEL 10 GOTO BAD", "IF NOT ERRORLEVEL 9 GOTO BAD",
        "JLOAD USBHOST.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        "USBINFO > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        "JLOAD -u USBHOST.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        "USBINFO > COM1", "IF ERRORLEVEL 10 GOTO BAD", "IF NOT ERRORLEVEL 9 GOTO BAD",
    ], True, ["USBINFO: status=9", "USBINFO: status=0 ohci=0001 ehci=0001"])
    run(base, output, "no-controller", [
        "JLOAD USBHOST.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        "USBINFO > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    ], False, ["USBINFO: status=0 ohci=0000 ehci=0000"])
    run(base, output, "legacy-refusal", [
        "JLOAD FERRIC.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        "JLOAD USBHOST.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
        "USBINFO > COM1", "IF ERRORLEVEL 10 GOTO BAD", "IF NOT ERRORLEVEL 9 GOTO BAD",
    ], True, ["USBINFO: status=9"])
    run(base, output, "late-legacy-refusal", [
        "JLOAD USBHOST.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        "USBINFO > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        "JLOAD FERRIC.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        "USBINFO > COM1", "IF ERRORLEVEL 6 GOTO BAD", "IF NOT ERRORLEVEL 5 GOTO BAD",
    ], True, ["USBINFO: status=0 ohci=0001 ehci=0001", "USBINFO: status=5"])
    if prepare:
        if bios := os.environ.get("FERRIC_USB_IDLE_BIOS"):
            run(base, output, "shared-enumeration", [
                "JLOAD FERRIC.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBPROBE > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            ], True, [
                "USBPROBE: present=1 stage=5 id=106B:003F",
                "devs=3 hubs=1",
                "USBPROBE: active (mouse=1 kbd=1 msc=0)",
            ], bios=Path(bios).resolve(), hub_hid=True, want_patterns=(
                r"par=1:1 .*if=03/01/02 .*\[MOUSE\]",
                r"par=1:2 .*if=03/01/01 .*\[KBD\]",
            ))
            # This BIOS assigns PCI BARs normally, but does not activate USB.
            # No guest setup tool writes PCI command bits on behalf of this test.
            run(base, output, "prepare-idle-ohci", [
                "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD USBHOST.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBINFO > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBPREP > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBPREP > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD -u USBHOST.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD -u FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            ], True, [
                "USBINFO: status=0 ohci=0001 ehci=0001",
                "JLoad: 'USBHOST.JLM' unloaded successfully.",
                "JLoad: 'FRES.JLM' unloaded successfully.",
            ], bios=Path(bios).resolve(), counts={"USBPREP: status=0": 2})
        run(base, output, "prepare-no-controller", [
            "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD USBHOST.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "USBPREP > COM1", "IF ERRORLEVEL 4 GOTO BAD", "IF NOT ERRORLEVEL 3 GOTO BAD",
            "JLOAD -u USBHOST.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD -u FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        ], False, ["USBPREP: status=3"])
        run(base, output, "prepare-broker-absent", [
            "JLOAD USBHOST.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "USBPREP > COM1", "IF ERRORLEVEL 5 GOTO BAD", "IF NOT ERRORLEVEL 4 GOTO BAD",
            "JLOAD -u USBHOST.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        ], True, ["USBPREP: status=4"])
        run(base, output, "prepare-legacy-late-refusal", [
            "JLOAD USBHOST.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD FERRIC.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "USBPREP > COM1", "IF ERRORLEVEL 6 GOTO BAD", "IF NOT ERRORLEVEL 5 GOTO BAD",
        ], True, ["USBPREP: status=5"])

if __name__ == "__main__":
    main()
