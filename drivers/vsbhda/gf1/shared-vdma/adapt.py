#!/usr/bin/env python3
"""Build a test-only adapter around the exact pinned VSBHDA VDMA code."""
from pathlib import Path
import sys

source = Path(sys.argv[1]).read_text()
def edit(old, new):
    global source
    if source.count(old) != 1:
        raise SystemExit(f"unexpected upstream VDMA anchor: {old}")
    source = source.replace(old, new)

# Preserve the stock 8-/16-bit SB slots; add one separate optional GUS slot.
for slot in ["Base", "MaxPos", "CurPos", "PageRegs", "DelayUpdate"]:
    edit(f"{slot}[2];", f"{slot}[3];")
edit("PosCntRegs[4];", "PosCntRegs[6];")
edit("static struct VDMA_Status vdma;", """static struct VDMA_Status vdma;
static int gus_enabled;
static int slot(int channel) {
    return gus_enabled && channel==3 ? 2 : channel>>2;
}
static int controller(int index) {
    return index==2 ? 0 : index;
}""")
source = source.replace("vdma.PageRegs[channel>>2]", "vdma.PageRegs[slot(channel)]")
source = source.replace("vdma.Base[channel>>2]", "vdma.Base[slot(channel)]")
source = source.replace("int idx = channel >> 2;", "int idx = slot(channel);")
edit("int idx = slot(channel);\n    /* v1.8:", "int idx = slot(channel);\n    int shift = channel >> 2;\n    /* v1.8:")
edit("+ 1 ) << idx);", "+ 1 ) << shift);")
edit("return (vdma.CurPos[idx] << idx);", "return (vdma.CurPos[idx] << (channel >> 2));")
edit("\n        base = 0;", "\n        base = slot(channel);")
source = source.replace("vdma.FlipFlop[base]", "vdma.FlipFlop[controller(base)]")
old = "    index += base*2;"
if source.count(old) != 2:
    raise SystemExit("unexpected VDMA position access")
source = source.replace(old, """    if (gus_enabled && (port==6 || port==7)) base=slot(3);
    index += base*2;""")
edit("    UntrappedIO_OUT(port, byte);", """    /* Private DMA3 mode/mask commands have no physical side effect. */
    if (gus_enabled && channelbase==0 && (byte & 3)==3 &&
        (index==DMA_REG_SINGLEMASK || index==DMA_REG_MODE)) return;
    UntrappedIO_OUT(port, byte);""")
edit("        }\n#ifdef DMAREADLOG\n        dbgprintf((\"VDMA.Read080F(status", """        }\n        if (gus_enabled && port==DMA_REG_STATUS_CMD) {
            const uint8_t tc = 1<<3;
            result = (result & ~(0x11<<3)) | (vdma.Complete & tc);
            vdma.Complete &= ~tc;
        }
#ifdef DMAREADLOG
        dbgprintf(("VDMA.Read080F(status""")
edit("    PTRAP_AddRange( ldma << 1, portmap, LDMA_ph );", """    if (gus_enabled) {
        static const PORT_TRAP_HANDLER combined_low[] = {
            AccPosCnt, AccPosCnt, AccPosCnt, AccPosCnt,
            Acc080F, Acc080F, Acc080F, Acc080F, Acc080F, Acc080F, Acc080F, Acc080F
        };
        /* HDPMI reserves the entire interval even when the mask has holes. */
        portmap |= 3u << (6 - (ldma << 1));
        PTRAP_AddRange(ldma << 1, portmap, combined_low);
    } else
        PTRAP_AddRange(ldma << 1, portmap, LDMA_ph);""")
edit("static const PORT_TRAP_HANDLER DMAPG_ph[] = {", "static const PORT_TRAP_HANDLER DMAPG_ph[] = {\n        AccPage, /* optional DMA3 page */")
edit("    PTRAP_AddRange( 0x81, portmappg, DMAPG_ph );", """    if (gus_enabled) {
        VDMA_Virtualize(3, true);
        portmappg |= 1 << (0x82 - 0x81);
    }
    PTRAP_AddRange( 0x81, portmappg, DMAPG_ph );""")
source += """
/* Fixture calls this before VDMA_PortTrap, never after trap publication. */
void FerricGus_SharedDMA_Enable(void) { gus_enabled=1; }
int FerricGus_SharedDMA_Ready(unsigned length) {
    return gus_enabled && !VDMA_IsMasked(3) && vdma.Modes[3]==0x48 &&
           (vdma.Complete & (1<<3))==0 && VDMA_GetPos(3)==0 && VDMA_GetCount(3)==length;
}
"""
Path(sys.argv[2]).write_text(source)
