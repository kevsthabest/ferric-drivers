from pathlib import Path
from unicorn import *
from unicorn.x86_const import *
import sys
def check(tail,mode='normal',status=0,reason=0,expected_output=None):
 file=sys.argv[1];device=0xfd0c
 b=Path(file).read_bytes()
 u=Uc(UC_ARCH_X86,UC_MODE_16);u.mem_map(0,0x100000);g=u.reg_read;s=u.reg_write
 ax,bx,cx,dx,es,di,si=UC_X86_REG_AX,UC_X86_REG_BX,UC_X86_REG_CX,UC_X86_REG_DX,UC_X86_REG_ES,UC_X86_REG_DI,UC_X86_REG_SI
 for r in [UC_X86_REG_CS,UC_X86_REG_DS,es,UC_X86_REG_SS]:s(r,0x1000)
 s(UC_X86_REG_SP,0xfffe);u.mem_write(0x10100,b);u.mem_write(0x30000,b'\xcb')
 u.mem_write(0x10080,bytes([len(tail)])+tail+b'\r')
 exits=[];calls=[];installed=[];printed=[]
 def carry(v):s(UC_X86_REG_EFLAGS,(g(UC_X86_REG_EFLAGS)&~1)|v)
 def provider(u,addr,size,_):
  calls.append(g(ax));carry(0)
  if device==0xfd0c:
   if g(ax)==0:s(ax,1);s(bx,device);s(dx,0x4e42);s(si,0x4d33)
   else:
    assert g(ax) in (6,8)
    s(dx,0 if mode=='bad' else 0x4e42);s(ax,status);s(cx,reason);carry(mode=='carry')
 def interrupt(u,n,_):
  a=g(ax);h=a>>8
  if n==0x2f:
   assert a==0x1684 and g(bx)==device
   s(es,0 if mode=='missing' else 0x3000);s(di,0)
  elif n==0x21 and a==0x3533:
   s(bx,0);s(es,0x4000 if mode=='busy' else 0)
  elif n==0x21 and a==0x2533:installed.append(g(dx))
  elif n==0x21 and h==9:
   start=g(UC_X86_REG_DS)*16+g(dx)
   printed.append(bytes(u.mem_read(start,80)).split(bytes([36]),1)[0])
  elif n==0x21 and h==2:printed.append(bytes([g(dx)&255]))
  elif n==0x21 and h in (0x31,0x4c):exits.append((h,a&255));u.emu_stop()
  else:raise ValueError(n,a)
 u.hook_add(UC_HOOK_INTR,interrupt)
 u.hook_add(UC_HOOK_CODE,provider,begin=0x30000,end=0x30000)
 u.emu_start(0x10100,0xfffff,count=40000)
 assert len(exits)==1
 if expected_output is not None:assert expected_output in b"".join(printed),printed
 return exits[0],calls,installed

for tail,verb in [(b'',8),(b'   ',8),(b' /M',6),(b'/m',6),(b'\t/M  ',6)]:
 for status in range(256):
  ex,calls,installed=check(tail,status=status)
  rc=status if status<=5 else 7
  assert calls==[0,verb],calls
  assert ex==(0x31 if rc in (0,7) else 0x4c,rc)
  assert bool(installed)==(rc==0)
for tail in [b' /',b' /W',b' /MM',b' /M 8',b' /m /m',b' M',b' '*127]:
 assert check(tail)==((0x4c,5),[0],[])
for mode in ('bad','carry'):
 assert check(b' /M',mode)==((0x31,7),[0,6],[])
assert check(b' /M','busy')==((0x4c,5),[0],[])
assert check(b' /M','missing')==((0x4c,9),[],[])
for reason in (0x43,0x44):
 expected=f'status=4 reason={reason:02X}'.encode()
 assert check(b' /M',status=4,reason=reason,expected_output=expected)==((0x4c,4),[0,6],[])
print('1293 NECXWR activation cases passed')
