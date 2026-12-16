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
     '''    if (argc == 2 && (!strcmp(argv[1], "/FGUSPM") || !strcmp(argv[1], "/FGUSRM") || !strcmp(argv[1], "/FGUSDMA") || !strcmp(argv[1], "/FGUSWAV"))) {
        bOMode = OM_DOS;
        return ferric_gus_rehearse(!strcmp(argv[1], "/FGUSRM"), !strcmp(argv[1], "/FGUSWAV") ? 2 : !strcmp(argv[1], "/FGUSDMA"));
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

edit("SNDISR.C", [
    ("static int SNDISR_Interrupt( void )", '''/* Disposable GUS fixture. No change to the shipping VSBHDA. */
typedef void (*gus_pcm_writer)(void *, int16_t *, unsigned);
extern unsigned ferric_gus_render(int16_t *, unsigned);

void FerricGUS_OutputMix(int16_t *pcm, unsigned frames, gus_pcm_writer write, void *ctx)
{
    unsigned offset=0, mixed;
    while (offset<frames &&
           (mixed=ferric_gus_render(pcm+offset*2,frames-offset))!=0)
        offset+=mixed;
    write(ctx,pcm,frames*2);
}

static void gus_au_write(void *ctx, int16_t *pcm, unsigned samples)
{
    AU_writedata(ctx,pcm,samples);
}

static int SNDISR_Interrupt( void )'''),
    ("    AU_writedata( isr.hAU, isr.pPCM, nSamples * 2 );",
     "    FerricGUS_OutputMix(isr.pPCM,nSamples,gus_au_write,isr.hAU);"),
])

p = Path("srcdrv/SC_ICH.C")
raw = p.read_bytes()
s = raw.decode("ascii").replace("\r\n","\n")
start = s.index("static int ICH_adetect(")
stop = s.index("\n}",start)
section = s[start:stop]
tag = "goto err_adetect;"
assert section.count(tag) > 4
import re
serial = iter(range(1,1+section.count(tag)))
section = re.sub(re.escape(tag),
    lambda _: '{ ferric_gus_card_probe("ICH", %d); goto err_adetect; }' % next(serial),
    section)
s = s[:start] + 'extern void ferric_gus_card_probe(const char *, unsigned);\n' + section + s[stop:]
p.write_bytes(s.replace("\n","\r\n").encode("ascii") if b"\r\n" in raw else s.encode("ascii"))
edit("AU_CARDS.C", [
    ('int i, err = 0;', 'extern void ferric_gus_card_probe(const char *, unsigned);\n\tint i, err = 0;'),
    ('if ( (err = aui->card_handler->card_detect(aui)) > 0) {',
     '''err = aui->card_handler->card_detect(aui);
            ferric_gus_card_probe(aui->card_handler->shortname,(unsigned)err);
            if (err > 0) {'''),
])
