"""Offline tests: no device access and no real credentials."""
from hashlib import sha256
import importlib.util
from pathlib import Path
import tempfile
import unittest
from zipfile import ZipFile


def load(script):
    spec = importlib.util.spec_from_file_location(script, Path(__file__).with_name(script + ".py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


bundle = load("pack-ath5k-review")
seeds = load("make-ath5k-seed")
bench = load("pack-ath5k-local-bench")


class ReviewTools(unittest.TestCase):
    def test_exact_archive_is_deterministic_and_excludes_boot_and_seeds(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            for name in bundle.DRIVERS:
                (root / name).write_bytes(name.encode())
            for name in ("NONCE.BIN", "FERRIC.JLM", "AUTOEXEC.BAT"):
                (root / name).write_bytes(b"excluded")
            doc = root / "README.TXT"
            doc.write_bytes(b"Offline only")
            a, b = root / "a.zip", root / "b.zip"
            bundle.pack(root, doc, a)
            bundle.pack(root, doc, b)
            self.assertEqual(a.read_bytes(), b.read_bytes())
            with ZipFile(a) as archive:
                self.assertIsNone(archive.testzip())
                self.assertEqual(archive.namelist(), [
                    *bundle.DRIVERS, "README.TXT", "SHA256.TXT",
                ])
                for line in archive.read("SHA256.TXT").decode().splitlines():
                    digest, name = line.split("  ")
                    self.assertEqual(digest, sha256(archive.read(name)).hexdigest())
            (root / "ATHSTATE.COM").unlink()
            with self.assertRaises(FileNotFoundError):
                bundle.pack(root, doc, root / "refused.zip")
            self.assertFalse((root / "refused.zip").exists())

    def test_local_bench_archive_cannot_pick_up_boot_files_or_stock_core(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            for name in (*bench.NAMES, "AUTOEXEC.BAT", "CONFIG.SYS", "FERRIC.JLM", "NONCE.BIN"):
                (root / name).write_bytes(name.encode())
            readme = root / "readme.txt"
            readme.write_text("review only")
            output = root / "bench.zip"
            bench.pack(root, readme, output)
            with ZipFile(output) as z:
                self.assertEqual(set(z.namelist()), {*bench.NAMES, "BENCH.ID", "README.TXT", "SHA256.TXT"})
                rows = [line.split("  ", 1) for line in z.read("SHA256.TXT").decode().splitlines()]
                self.assertEqual({name for _,name in rows},set(z.namelist())-{"SHA256.TXT"})
                for digest,name in rows:
                    self.assertEqual(sha256(z.read(name)).hexdigest(),digest)

    def test_checkpoint_archive_has_distinct_allowlist_and_refuses_extra_files(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            stage = root / "stage"
            stage.mkdir()
            for name in bench.CHECKPOINT_NAMES:
                (stage / name).write_bytes(name.encode())
            readme = root / "readme.txt"
            readme.write_text("review only")
            output = root / "checkpoint.zip"
            bench.pack(stage, readme, output, checkpoints=True)
            with ZipFile(output) as z:
                self.assertEqual(set(z.namelist()), {
                    "FRES.JLM", "CARDBUS.JLM", "ATH5K.JLM", "FD01CHK.COM",
                    "CBSTART.COM", "ATHMEM.COM", "ATHPROBE.COM", "ATHCONN.COM",
                    "BENCH.ID", "README.TXT", "SHA256.TXT",
                })
                self.assertEqual(b"FERRIC SS2000M RETAINED CONNECT CHECKPOINTS v7\r\n", z.read("BENCH.ID"))
            (stage / "ATHINIT.COM").write_bytes(b"unexpected")
            with self.assertRaises(ValueError):
                bench.pack(stage, readme, root / "refused.zip", checkpoints=True)
            self.assertFalse((root / "refused.zip").exists())

    def test_packet_bench_has_only_explicitly_admitted_clients(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            stage = root / "stage"
            stage.mkdir()
            for name in ("FRES.JLM", "CARDBUS.JLM", "ATH5K.JLM", "FD01CHK.COM",
                         "CBSTART.COM", "ATHMEM.COM", "ATHPROBE.COM", "ATHCONN.COM",
                         "ATHSTATE.COM", "ATHINIT.COM", "ATHPKT.COM"):
                (stage / name).write_bytes(name.encode())
            readme = root / "readme.txt"
            readme.write_text("review only")
            a, b = root / "a.zip", root / "b.zip"
            bench.pack(stage, readme, a, packet=True)
            bench.pack(stage, readme, b, packet=True)
            self.assertEqual(a.read_bytes(), b.read_bytes())
            with ZipFile(a) as z:
                self.assertEqual(set(z.namelist()),
                                 {p.name for p in stage.iterdir()} | {"BENCH.ID", "README.TXT", "SHA256.TXT"})
                self.assertEqual(b"FERRIC SS2000M RETAINED PACKET BENCH v1\r\n", z.read("BENCH.ID"))
                for line in z.read("SHA256.TXT").decode().splitlines():
                    digest, name = line.split("  ",1)
                    self.assertEqual(digest, sha256(z.read(name)).hexdigest())
            for forbidden in ("ATHDISC.COM", "FERRIC.JLM", "NONCE.BIN", "AUTOEXEC.BAT"):
                extra = stage / forbidden
                extra.write_bytes(b"forbidden")
                with self.assertRaises(ValueError):
                    bench.pack(stage, readme, root / "refused.zip", packet=True)
                extra.unlink()
            self.assertFalse((root / "refused.zip").exists())

    def test_telemetry_filter_candidate_has_distinct_identity(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            stage = root / "stage"
            stage.mkdir()
            for name in (*bench.PACKET_NAMES, "ATHNET.COM"):
                (stage / name).write_bytes(name.encode())
            readme = Path(__file__).resolve().parents[1] / "docs" / "ath5k-packet-telemetry.txt"
            out = root / "filter.zip"
            bench.pack(stage, readme, out, telemetry=True)
            with ZipFile(out) as z:
                identity = b"FERRIC SS2000M RETAINED PACKET TELEMETRY v2 RXFILTER"
                self.assertEqual(identity + b"\r\n", z.read("BENCH.ID"))
                self.assertEqual(identity, z.read("README.TXT").splitlines()[0])
                self.assertEqual(set(z.namelist()), {
                    *bench.PACKET_NAMES, "ATHNET.COM", "BENCH.ID", "README.TXT", "SHA256.TXT"
                })

    def test_combined_auto_packet_has_expected_tools_and_identity(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            for name in (*bench.PACKET_NAMES, "ATHNET.COM"):
                (root / name).write_bytes(name.encode())
            readme = Path(__file__).resolve().parents[1] / "docs" / "ath5k-auto-packet.txt"
            with tempfile.TemporaryDirectory() as result:
                out = Path(result) / "auto.zip"
                bench.pack(root, readme, out, auto_packet=True)
                with ZipFile(out) as z:
                    identity = b"FERRIC SS2000M AUTO-BEACON PACKET v1 RXFILTER"
                    self.assertEqual(z.read("BENCH.ID"), identity + b"\r\n")
                    self.assertEqual(z.read("README.TXT").splitlines()[0], identity)
                    self.assertEqual(set(z.namelist()), {
                        *bench.PACKET_NAMES, "ATHNET.COM", "BENCH.ID", "README.TXT", "SHA256.TXT"
                    })

    def test_reconnect_package_requires_athdisc_and_has_distinct_identity(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            stage = root / "stage"
            stage.mkdir()
            for name in (*bench.PACKET_NAMES, "ATHNET.COM"):
                (stage / name).write_bytes(name.encode())
            readme = Path(__file__).resolve().parents[1] / "docs" / "ath5k-reconnect.txt"
            out = root / "resume.zip"
            with self.assertRaises(ValueError):
                bench.pack(stage, readme, out, reconnect=True)
            (stage / "ATHDISC.COM").write_bytes(b"disconnect tool")
            with self.assertRaises(ValueError):
                bench.pack(stage, readme, out, reconnect=True)
            (stage / "ATHJOIN.COM").write_bytes(b"rejoin tool")
            bench.pack(stage, readme, out, reconnect=True)
            with ZipFile(out) as z:
                identity = b"FERRIC SS2000M ISOLATED REJOIN v2 RXFILTER"
                self.assertEqual(z.read("BENCH.ID"), identity + b"\r\n")
                self.assertEqual(z.read("README.TXT").splitlines()[0], identity)
                self.assertEqual(set(z.namelist()), {
                    *bench.PACKET_NAMES, "ATHNET.COM", "ATHDISC.COM", "ATHJOIN.COM", "BENCH.ID", "README.TXT", "SHA256.TXT"
                })

    def test_seed_is_32_bytes_and_cannot_overwrite_an_existing_seed(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            seeds.create_seed(root)
            original = (root / "NONCE.BIN").read_bytes()
            self.assertEqual(len(original), 32)
            with self.assertRaises(FileExistsError):
                seeds.create_seed(root)
            self.assertEqual((root / "NONCE.BIN").read_bytes(), original)


if __name__ == "__main__":
    unittest.main()
