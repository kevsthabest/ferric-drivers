import unittest
from audit_audio_pcievid import AUDIO, ROUTER, START, END, inspect, parse_capture


def device(id, command=0, line=255, pin=1):
    w = [0] * 64
    w[0], w[1], w[15] = id, command, (pin << 8) | line
    return w


def make_rows():
    a = device(0x545110b9)
    a[2], a[4], a[11] = 0x04010001, 1, 0x00041179
    isa = device(0x153310b9, 0xf, pin=0)
    isa[18] = 0x99990090
    return {AUDIO: a, ROUTER: isa}


def frame(r):
    out = [START]
    for (bus, dev, fn), w in sorted(r.items()):
        out.append(f"PCI BDF={bus:02X}:{dev:02X}.{fn:02X}")
        for j in range(0, 64, 4):
            out.append(f"{j * 4:02X}:" + "".join(f" {x:08X}" for x in w[j:j+4]))
    return "\r\n".join(out + [END, ""])


class AudioCapture(unittest.TestCase):
    def test_historical_layout_sharers_are_reported_not_claimed_active(self):
        r = make_rows()
        r[(0, 10, 0)] = device(0x12298086, 7, 11)
        r[(0, 12, 0)] = device(0x00351033, 6, 11)
        r[(1, 0, 0)] = device(0x88201023, 3, 11)
        v = inspect(parse_capture(frame(r)), 0xe400)
        self.assertEqual(v["verdict"], "ownership_not_established")
        self.assertEqual(v["router"]["pir48"], "99990090")
        self.assertEqual([x["bdf"] for x in v["pci_candidates_to_explain"]],
                         ["00:0A.00", "00:0C.00", "01:00.00"])

    def test_negative_capture_still_cannot_grant_ownership(self):
        v = inspect(parse_capture(frame(make_rows())), 0xe400)
        self.assertEqual(v["pci_candidates_to_explain"], [])
        self.assertEqual(v["audio"]["bar0"], "00000001")
        self.assertEqual(v["verdict"], "ownership_not_established")

    def test_actual_io_bar_base_vs_64bit_memory_upper_half(self):
        r = make_rows()
        w = device(0x12298086, 1, 10)
        w[4:7] = [0x10000004, 0xe401, 0xe481]
        r[(0, 10, 0)] = w
        v = inspect(r, 0xe400)["pci_candidates_to_explain"]
        self.assertEqual(v[0]["findings"],
                         ["enabled_io_bar_base_inside_candidate:E480"])

    def test_pending_irq_and_disable_are_distinguished(self):
        r = make_rows()
        r[(0, 10, 0)] = device(0x12298086, (8 << 16) | 1, 10)
        r[(0, 12, 0)] = device(0x00351033, 0x400 | 6, 11)
        v = inspect(r, 0xe400)["pci_candidates_to_explain"]
        self.assertEqual([x["findings"] for x in v], [["pci_status_reports_interrupt_pending"]])

    def test_bad_input_fails_closed(self):
        r = make_rows()
        valid = frame(r)
        for s in [valid.replace("PCIEVID: END", ""), valid.replace("10:", "20:", 1),
                  valid.replace("00:07.00", "00:06.00"),
                  valid.replace("00:07.00", "05:07.00"),
                  valid.replace("545110B9", "XYZ00000")]:
            with self.subTest(s=s[:50]):
                with self.assertRaises(ValueError):
                    parse_capture(s)
        r[AUDIO][11] = 0
        with self.assertRaises(ValueError):
            inspect(r, 0xe400)
        with self.assertRaises(ValueError):
            inspect(make_rows(), 0xe401)
        r = make_rows()
        r[(0, 9, 0)] = list(r[ROUTER])
        with self.assertRaises(ValueError):
            inspect(r, 0xe400)


if __name__ == "__main__":
    unittest.main()
