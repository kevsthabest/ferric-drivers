#!/usr/bin/env python3
"""Patch a second, laboratory-only copy after publishing GUSPROBE and GUSALI."""
from pathlib import Path

def edit(path, replacements):
    path = Path("src", path)
    start = path.read_bytes()
    src = start.decode("ascii").replace("\r\n", "\n")
    for old, new in replacements:
        if src.count(old) != 1:
            raise SystemExit(f"{path}: missing unique anchor {old!r}")
        src = src.replace(old, new)
    path.write_bytes(src.replace("\n", "\r\n").encode("ascii") if b"\r\n" in start else src.encode("ascii"))

tick = Path("gf1-xfer-tick.bin").read_bytes()
assert 8 <= len(tick) <= 128
Path("src/gf1/xfer-timer-blob.h").write_text(
    "static const uint8_t xfer_timer_blob[] = {" +
    ",".join(map(str,tick)) + "};\n")

edit("MAIN.C", [
    ("#define GUS_NATIVE_LAUNCHER 1", "#define GUS_NATIVE_LAUNCHER 0"),
    ("#else\n    if (argc == 2 && !strcmp(argv[1], \"/FGUSRES\")) {",
     """#else
    if (argc < 2 || (strcmp(argv[1], "/FGUSXFER") && strcmp(argv[1], "/FGUSAUTO") &&\n        strcmp(argv[1], "/FGUSNP") && strcmp(argv[1], "/FGUSIRQ7"))) {
        puts("GUSXFER: disposable FreeDOS transfer fixture only");
        return 1;
    }
    if (argc == 2 && !strcmp(argv[1], "/FGUSRES")) {"""),
    ('if (argc > 1 && (!strcmp(argv[1], "/FGUSSB") || !strcmp(argv[1], "/FGUSPIO"))) {\n        pio_review=!strcmp(argv[1], "/FGUSPIO");',
     '''if (argc > 1 && (!strcmp(argv[1], "/FGUSXFER") ||
        !strcmp(argv[1], "/FGUSAUTO") || !strcmp(argv[1], "/FGUSNP") ||\n        !strcmp(argv[1], "/FGUSIRQ7"))) {
        pio_review=1;
        xfer_review=!strcmp(argv[1], "/FGUSAUTO") ? XFER_AUTO :
                    !strcmp(argv[1], "/FGUSNP") ? XFER_NEGATIVE :\n                    !strcmp(argv[1], "/FGUSIRQ7") ? XFER_IRQ : XFER_MANUAL;'''),
    ("    if ( (gm.hAU = AU_init( &gvars ) ) == 0 ) {",
     """    if (ferric_native_requested || ferric_native_note_requested) {
        puts("GUSXFER: native audio backend refused");
        return 1;
    }
    if ( (gm.hAU = AU_init( &gvars ) ) == 0 ) {"""),
    ('printf("GUSSB: %s\\n","resident shared-DMA mixer armed");',
     '''if (!xfer_timer_start()) {
            puts("GUSXFER: resident BIOS callback refused");
            goto errexit;
        }
        printf("GUSXFER: %s\\n",xfer_review==XFER_AUTO ?
               "resident BIOS-clock transfer mixer armed" : xfer_review==XFER_NEGATIVE ?
               "negative control: no transfer service armed" : "resident polling-transfer mixer armed");'''),
])
edit("gf1/probe.inc", [
    ("int ferric_gus_virtual_pic_eoi(uint16_t port,uint8_t command)\\n{",
     "static int xfer_eoi(uint16_t, uint8_t);\\nint ferric_gus_virtual_pic_eoi(uint16_t port,uint8_t command)\\n{\\n    if (xfer_eoi(port,command)) return 1;"),
    ("static struct gf1_register_engine pio_voice1;",
     "static struct gf1_register_engine pio_extra[GF1_PIO_MAX_EXTRA];"),
    ("gf1_pio_pair_mix(&dma.gf1,&pio_voice1,pcm,frames)",
     "gf1_pio_mix(&dma.gf1,pio_extra,GF1_PIO_MAX_EXTRA,pcm,frames)"),
    ("gf1_pio_pair_access(&dma.gf1,&pio_voice1,port,width,write,&pair)",
     "gf1_pio_access(&dma.gf1,pio_extra,GF1_PIO_MAX_EXTRA,port,width,write,&pair)"),
    ("gf1_pio_voice1_init(&pio_voice1,&gus);",
     "gf1_pio_init(pio_extra,GF1_PIO_MAX_EXTRA,&gus);"),
    ("int ferric_gus_transport(unsigned rm, uint16_t port, unsigned flags, uint32_t *value)",
     '#include "gf1/dma-dos.inc"\n\nint ferric_gus_transport(unsigned rm, uint16_t port, unsigned flags, uint32_t *value)'),
    ("    if (resident_mode && rm && width==1 && port>=0x33a && port<=0x33d) {",
     """    if (xfer_review && xfer_transport(rm,port,width,flags&TRAPF_OUT,value)) return 1;
    if (resident_mode && rm && width==1 && port>=0x33a && port<=0x33d) {"""),
    ("            !PTRAP_AddRange(0x33e,1,ports)) return 0;\n        gf1_register_engine_init",
     """            !(xfer_review ? PTRAP_AddRange(0x33a,0x1f,ports) : PTRAP_AddRange(0x33e,1,ports)))
            return 0;
        if (xfer_review && !xfer_prepare()) return 0;
        gf1_register_engine_init"""),
    ("static void gus_coex_restore(void)\n{", "static void gus_coex_restore(void)\n{\n    if (xfer_review) xfer_cleanup();"),
])
with Path("src/VDMA.C").open("a", encoding="ascii") as f:
    f.write("""
unsigned FerricGus_XferFlip(void) { return vdma.FlipFlop[0]; }
unsigned FerricGus_XferMode(void) { return vdma.Modes[3]; }
unsigned FerricGus_XferTC(void) { return vdma.Complete & (1u<<3); }
""")
