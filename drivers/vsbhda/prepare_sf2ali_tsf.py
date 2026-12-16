"""Add sample provenance to the host converter's copy of pinned TinySoundFont."""
from hashlib import sha256
from pathlib import Path
import sys

src, dst = map(Path, sys.argv[1:])
raw = src.read_bytes()
if sha256(raw).hexdigest() != "6470cb8cc83c42c854fef9dcdaf3939bc8d4cd2e891275650e00bb93c9a68b18":
    raise SystemExit("TSF.H is not the pinned preimage")
s = raw.decode("ascii").replace("\r\n", "\n")
def replace_once(old, new):
    global s
    if s.count(old) != 1:
        raise SystemExit("Unexpected TSF.H layout")
    s = s.replace(old, new)

replace_once("struct tsf_region\n{\n", """#define SF2ALI_SAMPLE_ORIGIN 1
struct tsf_region
{
\tunsigned int sf2ali_sample_id;
\tchar sf2ali_sample_name[20];
""")
anchor = "pshdr = &hydra->shdrs[pigen->genAmount.wordAmount];"
replace_once(anchor, anchor + """
                                zoneRegion.sf2ali_sample_id = pigen->genAmount.wordAmount;
                                TSF_MEMCPY(zoneRegion.sf2ali_sample_name, pshdr->sampleName, 20);
""".rstrip())
dst.write_text(s)
