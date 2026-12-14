#!/usr/bin/env python3
"""Exercise the actual pinned and transformed MPU queue functions with host C."""
import importlib.util
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

base = Path(__file__).parent
spec = importlib.util.spec_from_file_location("patch", base / "patch_guarded_loader.py")
patch = importlib.util.module_from_spec(spec)
spec.loader.exec_module(patch)
with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    copy = root / "VMPU.C"
    shutil.copyfile(sys.argv[1], copy)
    original = copy.read_text()
    patch.patch_vmpu(copy)
    for name, source in [("original", original), ("patched", copy.read_text())]:
        begin = source.index("static void VMPU_Write(")
        end = source.index("/* SB-MIDI", begin)
        struct = source[source.index("struct VMPU_s {"):source.index("static const unsigned char gm_reset")]
        harness = r'''
#include <stdint.h>
#include <assert.h>
#define BUFSIZE 4096U
#define SOUNDFONT 1
static struct { int mpu; } gvars = {0x330};
'''
        main = r'''
int main(void) {
    assert((VMPU_Read(0x331) & 0x40) == 0);
    VMPU_Write(0x331, 0x3f);
    assert((VMPU_Read(0x331) & 0x80) == 0);
    assert(VMPU_Read(0x330) == 0xfe);
    for (unsigned start = 0; start < BUFSIZE; ++start) {
        vmpu.ridx = vmpu.widx = start;
        for (unsigned i = 0; i < BUFSIZE - 1; ++i)
            VMPU_Write(0x330, (uint8_t)i);
        unsigned full = vmpu.widx;
        assert(VMPU_Read(0x331) & 0x40);
        VMPU_Write(0x330, 0xaa); /* writer ignores busy */
        assert(vmpu.widx == full && vmpu.widx != vmpu.ridx);
        for (unsigned i = 0; i < BUFSIZE - 1; ++i) {
            assert(vmpu.buffer[vmpu.ridx] == (uint8_t)i);
            vmpu.ridx = (vmpu.ridx + 1) & (BUFSIZE - 1);
        }
        assert(vmpu.ridx == vmpu.widx);
        assert(!(VMPU_Read(0x331) & 0x40));
    }
}
'''
        c = root / "test.c"
        c.write_text(harness + struct + source[begin:end] + main)
        exe = root / "test"
        subprocess.run(["cc", "-std=c99", "-O2", "-Wall", "-Wextra", "-Werror",
                        "-Wno-sign-compare", "-fsanitize=undefined", str(c), "-o", str(exe)],
                       check=True)
        result = subprocess.run(["sh", "-c", 'ulimit -c 0; exec "$1"', "test", str(exe)],
                                capture_output=True)
        if name == "original":
            assert result.returncode != 0 and b"VMPU_Read" in result.stderr, result
        else:
            result.check_returncode()
    print("Pinned original fails; corrected MPU queue passes all 4096 start positions.")
