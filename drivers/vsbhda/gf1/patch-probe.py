#!/usr/bin/env python3
"""Mutate only a disposable copy of the pinned VSBHDA probe sources."""
from pathlib import Path

def edit(file, replacements):
    p = Path("src", file)
    data = p.read_bytes()
    src = data.decode("ascii").replace("\r\n", "\n")
    for old, new in replacements:
        if src.count(old) != 1:
            raise SystemExit(f"{file}: unrecognized anchor {old!r}")
        src = src.replace(old, new)
    p.write_bytes(src.replace("\n", "\r\n").encode("ascii") if b"\r\n" in data else src.encode("ascii"))

blob = Path("gusprobe.bin").read_bytes()
assert 0 < len(blob) <= 256
Path("src/gf1/probe_blob.h").write_text(
    "static const uint8_t gus_blob[] = {" + ",".join(map(str,blob)) + "};\n")
edit("MAIN.C", [
    ('uint8_t bOMode;', '#include "gf1/probe.inc"\nuint8_t bOMode;'),
    ('    bOMode = IsDebuggerPresent() ? OM_DEBUGGER : OM_DOS;',
     '''    if (argc == 2 && (!strcmp(argv[1], "/FGUSPM") || !strcmp(argv[1], "/FGUSRM") || !strcmp(argv[1], "/FGUSDMA"))) {
        bOMode = OM_DOS;
        return ferric_gus_rehearse(!strcmp(argv[1], "/FGUSRM"), !strcmp(argv[1], "/FGUSDMA"));
    }
    puts("GUSPROBE: disposable test commands only");
    return 1;
    bOMode = IsDebuggerPresent() ? OM_DEBUGGER : OM_DOS;'''),
])
edit("PTRAP.C", [
    ('static void RM_TrapHandler( __dpmi_regs * regs)',
     'extern int ferric_gus_transport(unsigned, uint16_t, unsigned, uint32_t *);\n\n'
     'static void RM_TrapHandler( __dpmi_regs * regs)'),
    ('    uint16_t port = regs->x.dx;\n    int i;',
     '''    uint16_t port = regs->x.dx;
    int i;
    uint32_t value = regs->d.eax;
    if (ferric_gus_transport(1, port, regs->x.cx, &value)) {
        regs->d.eax = value;
        regs->x.flags &= ~CPU_CFLAG;
        return;
    }'''),
    ('''uint8_t PTRAP_PM_TrapHandler( uint16_t port, uint16_t flags, uint8_t value )
////////////////////////////////////////////////////////////////////////////
{
    int i;''',
     '''uint32_t PTRAP_PM_TrapHandler( uint16_t port, uint16_t flags, uint32_t payload )
////////////////////////////////////////////////////////////////////////////
{
    int i;
    uint8_t value = (uint8_t)payload;
    if (ferric_gus_transport(0, port, flags, &payload)) return payload;'''),
])
