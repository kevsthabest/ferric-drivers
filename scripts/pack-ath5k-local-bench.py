#!/usr/bin/env python3
"""Fixed build artifact, never a boot-menu installer."""
from hashlib import sha256
from pathlib import Path
import sys
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

NAMES = (
    "FRES.JLM", "CARDBUS.JLM", "ATH5K.JLM", "FD01CHK.COM", "CBPROBE.COM",
    "CBSTART.COM", "ATHMEM.COM", "ATHSTATE.COM", "ATHDIAG.COM", "ATHPROBE.COM", "ATHCONN.COM",
    "ATHINIT.COM", "ATHDISC.COM",
)


CHECKPOINT_NAMES = ("FRES.JLM", "CARDBUS.JLM", "ATH5K.JLM", "FD01CHK.COM",
                    "CBSTART.COM", "ATHMEM.COM", "ATHPROBE.COM", "ATHCONN.COM")


PACKET_NAMES = CHECKPOINT_NAMES + ("ATHSTATE.COM", "ATHINIT.COM", "ATHPKT.COM")


def pack(stage: Path, readme: Path, output: Path, *, checkpoints: bool = False, packet: bool = False, telemetry: bool = False, auto_packet: bool = False, reconnect: bool = False) -> None:
    auto_packet = auto_packet or reconnect
    telemetry = telemetry or auto_packet
    packet = packet or telemetry
    if checkpoints and packet:
        raise ValueError("incompatible package modes")
    names = PACKET_NAMES if packet else CHECKPOINT_NAMES if checkpoints else NAMES
    if telemetry:
        names += ("ATHNET.COM",)
    if reconnect:
        names += ("ATHDISC.COM", "ATHJOIN.COM")
    if (checkpoints or packet) and {p.name for p in stage.iterdir()} != set(names):
        raise ValueError("isolated package staging differs from allowlist")
    files = {name: (stage / name).read_bytes() for name in names}
    if any(not data for data in files.values()):
        raise ValueError("empty candidate payload")
    files["BENCH.ID"] = (b"FERRIC SS2000M ISOLATED REJOIN v2 RXFILTER\r\n" if reconnect
                         else b"FERRIC SS2000M AUTO-BEACON PACKET v1 RXFILTER\r\n" if auto_packet
                         else b"FERRIC SS2000M RETAINED PACKET TELEMETRY v2 RXFILTER\r\n" if telemetry
                         else b"FERRIC SS2000M RETAINED PACKET BENCH v1\r\n" if packet
                         else b"FERRIC SS2000M RETAINED CONNECT CHECKPOINTS v7\r\n" if checkpoints
                         else b"FERRIC SS2000M RETAINED LOCAL BENCH v1\r\n")
    files["README.TXT"] = readme.read_text().replace("\n", "\r\n").encode("ascii")
    files["SHA256.TXT"] = "".join(
        f"{sha256(data).hexdigest()}  {name}\r\n" for name, data in files.items()
    ).encode("ascii")
    with ZipFile(output, "w") as z:
        for name, data in files.items():
            z.writestr(ZipInfo(name, (1980, 1, 1, 0, 0, 0)), data,
                       compress_type=ZIP_DEFLATED, compresslevel=9)


if __name__ == "__main__":
    if len(sys.argv) not in (3, 4) or (len(sys.argv) == 4 and sys.argv[3] not in {"checkpoints", "packet", "packet-telemetry", "auto-packet", "reconnect"}):
        raise SystemExit("expected STAGE OUTPUT [checkpoints|packet|packet-telemetry|auto-packet|reconnect]")
    checkpoints = sys.argv[3:] == ["checkpoints"]
    packet = sys.argv[3:] == ["packet"]
    telemetry = sys.argv[3:] == ["packet-telemetry"]
    auto_packet = sys.argv[3:] == ["auto-packet"]
    reconnect = sys.argv[3:] == ["reconnect"]
    readme = ("ath5k-reconnect.txt" if reconnect else "ath5k-auto-packet.txt" if auto_packet else "ath5k-packet-telemetry.txt" if telemetry else "ath5k-packet-bench.txt" if packet
              else "ath5k-connect-checkpoints.txt" if checkpoints else "ath5k-local-bench.txt")
    pack(Path(sys.argv[1]), Path(__file__).resolve().parents[1] / "docs" / readme,
         Path(sys.argv[2]), checkpoints=checkpoints, packet=packet, telemetry=telemetry, auto_packet=auto_packet, reconnect=reconnect)
