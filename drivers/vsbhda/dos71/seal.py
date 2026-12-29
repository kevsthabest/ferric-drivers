from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED
from hashlib import sha256
src=Path(__file__).parent
with ZipFile('out/ali-native-release/ALI-NATIVE-GAME.zip') as z:
    parts={n:z.read(n) for n in z.namelist() if n!='SHA256SUMS'}
parts['SOURCE.TXT']=parts.pop('PROVENANCE.TXT')
parts['ENGINE.TXT']=parts.pop('README.TXT')
for n in ('JLOAD.EXE','JEMMEX.EXE','Artistic.txt','D71CHECK.COM'):
    parts[n.upper()]=Path(n).read_bytes()
for source,name in [('start.bat','D71AUDIO.BAT'),('DOS71.TXT','DOS71.TXT')]:
    parts[name]=(src/source).read_text().replace('\n','\r\n').encode('ascii')
parts['HDPMI.TXT']=b'5289ec1bab63d82b1ded2ce84be53534c6eca9f1c7d1f3d45f40e7e4d39b1058  HDPMI32I.EXE\r\n'
assert max(map(len,parts['D71AUDIO.BAT'].splitlines()))<126
parts['FILES.SHA']=''.join(f'{sha256(v).hexdigest()}  {k}\n' for k,v in sorted(parts.items())).encode()
print(parts['FILES.SHA'].decode())
import re
assert all(re.fullmatch(r'[A-Z0-9]{1,8}\.[A-Z0-9]{1,3}', n) for n in parts)
with ZipFile('D71AUD.zip','w',ZIP_DEFLATED) as z:
    for n,data in sorted(parts.items()): z.writestr(n,data)
