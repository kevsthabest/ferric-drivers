"""CRASHLOG QEMU smoke set: five boots over one shared hard-disk image.

The recorder is validated end to end without the DynaBook:

  Boot A (record + stock display): arm, stamp a tag, fault in V86
    mode with no other chain member. The JemmEx display must proceed
    (screen text captured from VGA memory via the QEMU monitor), and
    the record that lands in C:\\CRASHLOG.BIN must match FLTGEN's
    known register state field-for-field.
  Boot B (chain + reader): CLTEST.JLM sits downstream of the
    recorder. The fault must be recorded AND reach CLTEST (stamp in
    the inter-application area, generator resumed), and CRASHLOG.EXE
    must dump both records newest-first.
  Boot E (DPMI negative coverage): a DPMI client faults under the
    armed recorder. The documented gap must behave as documented:
    DOS continues, and the ring gains NO record.
  Boot C (file removed after arming): the fault must behave exactly
    as stock (display proceeds, machine halts there) even though
    the recorder's writes now land in orphaned sectors.
  Boot D (recovery): CRASHSET recreates the ring and arms again;
    the reader runs. No record count is asserted here: recreating
    the file can reallocate the very sectors the orphaned boot-C
    write used, resurrecting that record - correct behaviour for a
    preallocated-sector design, where the area is the contract,
    not the directory entry.

The disk is a 32 MiB image with one FAT16 partition at LBA 63.
The filesystem is laid down by this script (fixed geometry, BPB
hidden-sectors = 63) rather than by an external formatter, so the
smoke has no dosfstools dependency; on real media the partitioning
tool writes the same fields and CRASHSET trusts them.

Runs against the artifacts in crates/crashlog/out (run build.sh
first) and the shared base floppy out/ferric-dos-pxe.img, profile 2
(the connected profile: JemmEx + resident HDPMI32i + the Ferric
core, the environment the recorder must coexist with).
"""
import importlib.util
import re
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path

CRATE = Path(__file__).resolve().parent
ROOT = CRATE.parents[1]
OUT = CRATE / "out"
BASE_IMG = ROOT / "out" / "ferric-dos-pxe.img"
PART_LBA = 63
PART_OFF = PART_LBA * 512
HDD_BYTES = 32 * 1024 * 1024

spec = importlib.util.spec_from_file_location(
    "crashlog_parse", CRATE / "tools" / "crashlog_parse.py"
)
cparse = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cparse)

ARTIFACTS = (
    "CRASHLOG.JLM", "CLTEST.JLM", "CRASHSET.COM", "CLTAG.COM",
    "CLDPROBE.COM", "FLTGEN.COM", "DPMFLT.COM", "CLTCHK.COM",
    "CRASHLOG.EXE",
)

RESULTS = []


def check(name: str, ok: bool) -> None:
    RESULTS.append((name, ok))
    print(f"[crashlog] {'PASS' if ok else 'FAIL'}: {name}")


def make_hdd(path: Path) -> None:
    """32 MiB disk, one FAT16 partition at LBA 63, formatted here.

    Fixed geometry: 512 B/sector, 4 sectors/cluster, 1 reserved
    sector, 2 FATs of 64 sectors, 512 root entries (32 sectors).
    Data area = 65473 - 1 - 128 - 32 = 65312 sectors = 16328
    clusters, a valid FAT16 count, and the FAT is large enough to
    hold them (64 * 512 / 2 = 16384 entries).
    """
    total_sectors = HDD_BYTES // 512 - PART_LBA
    spc, reserved, nfats, spf, rootent = 4, 1, 2, 64, 512
    root_secs = rootent * 32 // 512
    data = bytearray(HDD_BYTES)

    bs = PART_OFF
    data[bs:bs + 3] = b"\xEB\x3C\x90"
    data[bs + 3:bs + 11] = b"CRASHLOG"
    struct.pack_into("<H", data, bs + 11, 512)          # bytes/sector
    data[bs + 13] = spc
    struct.pack_into("<H", data, bs + 14, reserved)
    data[bs + 16] = nfats
    struct.pack_into("<H", data, bs + 17, rootent)
    struct.pack_into("<H", data, bs + 19, total_sectors if total_sectors < 65536 else 0)
    data[bs + 21] = 0xF8                                # media
    struct.pack_into("<H", data, bs + 22, spf)
    struct.pack_into("<H", data, bs + 24, 63)           # sectors/track
    struct.pack_into("<H", data, bs + 26, 255)          # heads
    struct.pack_into("<I", data, bs + 28, PART_LBA)     # hidden sectors
    struct.pack_into("<I", data, bs + 32, total_sectors if total_sectors >= 65536 else 0)
    data[bs + 36] = 0x80                                # BIOS drive
    data[bs + 38] = 0x29                                # extended boot sig
    struct.pack_into("<I", data, bs + 39, 0x0000C1A5)   # volume serial
    data[bs + 43:bs + 54] = b"CRASHLOG   "
    data[bs + 54:bs + 62] = b"FAT16   "
    data[bs + 510] = 0x55
    data[bs + 511] = 0xAA

    # Both FATs: entry 0 = media|0xFF00.., entry 1 = 0xFFFF, rest 0.
    for fat_idx in range(nfats):
        fat = bs + (reserved + fat_idx * spf) * 512
        struct.pack_into("<H", data, fat, 0xFF00 | 0xF8)
        struct.pack_into("<H", data, fat + 2, 0xFFFF)

    # Filler root entries: 40 inert files push the runtime-created
    # CRASHLOG.BIN entry into root sector 2, so CRASHSET's root scan
    # must walk past sector 0. On silicon the file sits in sector 6
    # and an unpreserved sector pointer in the scan hid it there;
    # with an empty root the file always landed in sector 0 and the
    # smoke could not see that failure.
    root = bs + (reserved + nfats * spf) * 512
    for i in range(40):
        ent = root + i * 32
        data[ent:ent + 11] = ("FILL%02d  TXT" % i).encode()
        data[ent + 11] = 0x20                     # archive attribute

    # MBR: one bootable FAT16-LBA partition covering the rest.
    e = 0x1BE
    data[e + 0] = 0x80
    data[e + 1] = 1                     # head (LBA 63 at 63 spt = C0 H1 S1)
    data[e + 2] = 1
    data[e + 3] = 0
    data[e + 4] = 0x0E                   # FAT16, LBA
    data[e + 5] = 254
    data[e + 6] = 0xFF
    data[e + 7] = 0xFF
    struct.pack_into("<I", data, e + 8, PART_LBA)
    struct.pack_into("<I", data, e + 12, total_sectors)
    data[510] = 0x55
    data[511] = 0xAA
    path.write_bytes(bytes(data))


def build_floppy(td: Path, block: list[str]) -> Path:
    img = td / "floppy.img"
    shutil.copy2(BASE_IMG, img)
    for artifact in ARTIFACTS:
        subprocess.run(
            ["mcopy", "-o", "-i", str(img), str(OUT / artifact), "::/" + artifact],
            check=True,
        )
    auto = td / "AUTOEXEC.BAT"
    subprocess.run(["mcopy", "-o", "-i", str(img), "::/AUTOEXEC.BAT", str(auto)], check=True)
    cfg = td / "CONFIG.SYS"
    subprocess.run(["mcopy", "-o", "-i", str(img), "::/CONFIG.SYS", str(cfg)], check=True)
    data = cfg.read_bytes()
    assert data.count(b"MENUDEFAULT=0,3") == 1
    cfg.write_bytes(data.replace(b"MENUDEFAULT=0,3", b"MENUDEFAULT=2,1"))
    subprocess.run(["mcopy", "-o", "-i", str(img), str(cfg), "::/CONFIG.SYS"], check=True)

    data = auto.read_bytes()
    anchor = b"MTEST.COM STATUS\r\n"
    assert data.count(anchor) == 1
    insert = "".join(line + "\r\n" for line in block).encode()
    auto.write_bytes(data.replace(anchor, anchor + insert))
    subprocess.run(["mcopy", "-o", "-i", str(img), str(auto), "::/AUTOEXEC.BAT"], check=True)
    return img


def monitor_cmd(sock_path: Path, cmd: str) -> None:
    for _ in range(50):
        try:
            s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            s.connect(str(sock_path))
            break
        except OSError:
            time.sleep(0.2)
    else:
        raise RuntimeError("monitor socket never appeared")
    s.sendall(cmd.encode() + b"\n")
    time.sleep(0.4)
    s.close()


def screen_text(td: Path, sock_path: Path) -> str:
    vga = td / "vga.bin"
    monitor_cmd(sock_path, f'memsave 0xb8000 4000 "{vga}"')
    raw = vga.read_bytes()
    chars = raw[0::2]
    lines = [
        chars[i * 80:(i + 1) * 80].decode("ascii", errors="replace").rstrip()
        for i in range(25)
    ]
    return "\n".join(lines)


def run_boot(td: Path, hdd: Path, block: list[str], mode: str,
             end_marker: str | None) -> tuple[str, str]:
    """Boot once. mode 'end': wait for end_marker in serial.
    mode 'fault': wait for FLTGEN's announcement, let the display
    settle, capture the screen, quit. Returns (serial, screen)."""
    img = build_floppy(td, block)
    log = td / "serial.log"
    sock_path = td / "mon.sock"
    proc = subprocess.Popen(
        [
            "qemu-system-i386", "-cpu", "pentium3", "-machine", "pc",
            "-vga", "std", "-m", "64", "-accel", "tcg", "-display", "none",
            "-boot", "a", "-serial", f"file:{log}",
            "-monitor", f"unix:{sock_path},server,nowait",
            "-drive", f"file={img},format=raw,if=floppy",
            "-drive", f"file={hdd},format=raw,if=ide,index=0",
        ],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
    )
    screen = ""
    try:
        if mode == "end":
            deadline = time.time() + 240
            while time.time() < deadline:
                if log.exists() and end_marker in log.read_text(errors="replace"):
                    break
                time.sleep(0.25)
            time.sleep(0.5)
        else:
            deadline = time.time() + 180
            last_size, stable_since = -1, None
            while time.time() < deadline:
                size = log.stat().st_size if log.exists() else 0
                text = log.read_text(errors="replace") if log.exists() else ""
                if "FLTGEN_CS=" in text:
                    if size == last_size:
                        if stable_since is None:
                            stable_since = time.time()
                        elif time.time() - stable_since > 4:
                            break
                    else:
                        stable_since = None
                        last_size = size
                time.sleep(0.5)
            screen = screen_text(td, sock_path)
            monitor_cmd(sock_path, "quit")
    finally:
        try:
            proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
    return (log.read_text(errors="replace") if log.exists() else ""), screen


def extract_from(img: Path, name: str, dest: Path, offset: int | None = None) -> bytes | None:
    src = f"{img}@@{offset}" if offset is not None else str(img)
    r = subprocess.run(["mcopy", "-o", "-i", src, f"::/{name}", str(dest)],
                       capture_output=True)
    if r.returncode != 0 or not dest.exists():
        return None
    return dest.read_bytes()


def fltgen_state(serial: str) -> dict | None:
    m = re.search(r"FLTGEN_CS=([0-9A-Fa-f]{4}) EIP=([0-9A-Fa-f]{4}) ESP=([0-9A-Fa-f]{4})", serial)
    if not m:
        return None
    return {"cs": int(m.group(1), 16), "eip": int(m.group(2), 16),
            "esp": int(m.group(3), 16)}


def main() -> int:
    for artifact in ARTIFACTS:
        if not (OUT / artifact).exists():
            print(f"missing {OUT / artifact} - run crates/crashlog/build.sh first")
            return 1
    with tempfile.TemporaryDirectory(prefix="crashlog-") as td_s:
        td = Path(td_s)
        hdd = td / "hdd.img"
        make_hdd(hdd)
        fltgen_com = (OUT / "FLTGEN.COM").read_bytes()

        # ---------------- Boot A: record + stock display ----------------
        serial_a, screen_a = run_boot(td, hdd, [
            "ECHO CL_SMOKE_A_START > COM1",
            "CLDPROBE.COM > COM1",
            "JLOAD.EXE CRASHLOG.JLM > COM1",
            "CRASHSET.COM > COM1",
            "CLTAG.COM SMOKE-A > COM1",
            "FLTGEN.COM > COM1",
            "ECHO CL_SMOKE_A_END > COM1",
        ], "fault", None)
        st = fltgen_state(serial_a)
        check("A: EDD present on the harness BIOS", "EDD_PRESENT=1" in serial_a)
        check("A: recorder armed (EDD mode)", "recorder armed, mode=EDD" in serial_a)
        check("A: generator announced its state", st is not None)
        check("A: stock display proceeded (screen shows the fault frame)",
              "11223344" in screen_a and "55667788" in screen_a)
        check("A: boot did not continue past the fault",
              "CL_SMOKE_A_END" not in serial_a)
        ring = extract_from(hdd, "CRASHLOG.BIN", td / "ring_a.bin", PART_OFF)
        check("A: ring file extractable from C:", ring is not None and len(ring) == 32768)
        records = cparse.parse_ring(ring) if ring else []
        check("A: exactly one record landed", len(records) == 1)
        if records and st:
            r = records[0]
            regs = r["regs"]
            check("A: record is the FLTGEN fault (exc 6, seq 0)",
                  r["exception"] == 6 and r["sequence"] == 0)
            check("A: GPRs match the generator state",
                  regs["EAX"] == 0x11223344 and regs["EBX"] == 0x55667788
                  and regs["ECX"] == 0x99AABBCC and regs["EDX"] == 0xDDEEFF00
                  and regs["ESI"] == 0x0FF0E0D0 and regs["EDI"] == 0x0C0B0A09
                  and regs["EBP"] == 0x12345678)
            check("A: CS/EIP/SS/ESP match the announcement",
                  (regs["CS"] & 0xFFFF) == st["cs"] and regs["EIP"] == st["eip"]
                  and (regs["SS"] & 0xFFFF) == st["cs"] and regs["ESP"] == st["esp"])
            off = st["eip"] - 0x100
            check("A: [CS:IP] bytes are the generator's own code",
                  r["csip_bytes"][:8] == fltgen_com[off:off + 8]
                  and r["csip_bytes"][:2] == b"\x0f\x0b")
            check("A: stack capture starts with the planted mark",
                  r["stack"][:8] == b"STKMARK!")
            check("A: tag + EDD flag recorded",
                  r["tag"].split(b"\0")[0].rstrip() == b"SMOKE-A" and (r["flags"] & 1) == 1)
            check("A: RTC fields are plausible BCD",
                  all((v >> 4) <= 9 and (v & 0xF) <= 9 for v in r["rtc"].values()))

        # ---------------- Boot B: chain + reader ----------------
        serial_b, _ = run_boot(td, hdd, [
            "ECHO CL_SMOKE_B_START > COM1",
            "JLOAD.EXE CLTEST.JLM > COM1",
            "JLOAD.EXE CRASHLOG.JLM > COM1",
            "CRASHSET.COM > COM1",
            "CLTAG.COM SMOKE-B > COM1",
            "FLTGEN.COM > COM1",
            "CLTCHK.COM > COM1",
            "CRASHLOG.EXE /RAW > COM1",
            "ECHO CL_SMOKE_B_END > COM1",
        ], "end", "CL_SMOKE_B_END")
        check("B: generator resumed after the handled fault",
              "FLTGEN_RESUMED" in serial_b)
        m = re.search(r"CLTEST_SEEN=31544C43 COUNT=([0-9A-Fa-f]{2})", serial_b)
        check("B: downstream handler received the fault (stamp + count)",
              m is not None and int(m.group(1), 16) >= 1)
        i1 = serial_b.find("record seq 1")
        i0 = serial_b.find("record seq 0")
        check("B: reader dumps newest-first (seq 1 before seq 0)",
              i1 != -1 and i0 != -1 and i1 < i0)
        check("B: reader marks instrumentation absent",
              "absent (zero) in this version" in serial_b)
        check("B: boot completed", "CL_SMOKE_B_END" in serial_b)
        ring_b = extract_from(hdd, "CRASHLOG.BIN", td / "ring_b.bin", PART_OFF)
        records_b = cparse.parse_ring(ring_b) if ring_b else []
        by_seq = {r["sequence"]: r for r in records_b}
        check("B: ring holds both records (seq 0 and 1)",
              sorted(by_seq) == [0, 1])
        if 1 in by_seq:
            check("B: the chained fault was still recorded (exc 6, tag)",
                  by_seq[1]["exception"] == 6
                  and by_seq[1]["tag"].split(b"\0")[0].rstrip() == b"SMOKE-B")

        # ---------------- Boot E: DPMI negative coverage ----------------
        serial_e, _ = run_boot(td, hdd, [
            "ECHO CL_SMOKE_E_START > COM1",
            "JLOAD.EXE CRASHLOG.JLM > COM1",
            "CRASHSET.COM > COM1",
            "DPMFLT.COM > COM1",
            "CRASHLOG.EXE /RAW > COM1",
            "ECHO CL_SMOKE_E_END > COM1",
        ], "end", "CL_SMOKE_E_END")
        check("E: DPMI client entered protected mode", "DPMFLT: entering" in serial_e)
        check("E: DOS continued after the DPMI fault (no hang)",
              "CL_SMOKE_E_END" in serial_e)
        ring_e = extract_from(hdd, "CRASHLOG.BIN", td / "ring_e.bin", PART_OFF)
        records_e = cparse.parse_ring(ring_e) if ring_e else []
        check("E: ring gained NO record from the DPMI fault",
              sorted(r["sequence"] for r in records_e) == [0, 1])

        # ---------------- Boot C: file removed after arming ----------------
        serial_c, screen_c = run_boot(td, hdd, [
            "ECHO CL_SMOKE_C_START > COM1",
            "JLOAD.EXE CRASHLOG.JLM > COM1",
            "CRASHSET.COM > COM1",
            "DEL C:\\CRASHLOG.BIN > COM1",
            "FLTGEN.COM > COM1",
            "ECHO CL_SMOKE_C_END > COM1",
        ], "fault", None)
        check("C: armed before the delete", "recorder armed" in serial_c)
        check("C: fault behaved as stock (display proceeded)",
              "11223344" in screen_c)
        check("C: boot did not continue past the fault",
              "CL_SMOKE_C_END" not in serial_c)

        # ---------------- Boot D: recovery ----------------
        serial_d, _ = run_boot(td, hdd, [
            "ECHO CL_SMOKE_D_START > COM1",
            "JLOAD.EXE CRASHLOG.JLM > COM1",
            "CRASHSET.COM > COM1",
            "CRASHLOG.EXE > COM1",
            "ECHO CL_SMOKE_D_END > COM1",
        ], "end", "CL_SMOKE_D_END")
        check("D: ring recreated and recorder re-armed",
              "recorder armed" in serial_d)
        check("D: reader runs on the recreated ring", "ring dump" in serial_d)
        check("D: boot completed", "CL_SMOKE_D_END" in serial_d)

    ok = all(p for _, p in RESULTS)
    print(f"[crashlog] {sum(1 for _, p in RESULTS if p)}/{len(RESULTS)} checks passed")
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
