; USB preview. FD0C, no DOS hooks. USB_EMU is only for disposable QEMU.
cpu 386
bits 32
extern usbstand_inventory
%ifdef USB_NEC_OBSERVE
%define USB_DETACH_GUARD 1
%define USB_READONLY_MAP 1
%ifdef USB_NEC_RELEASE
%define OBS_REPLY 0x4e52
%define OBS_VERB 0x2f
%define OBS_ENTRY usbstand_nec_release
%elifdef USB_NEC_FLAGS
%define OBS_REPLY 0x4e46
%else
%define OBS_REPLY 0x4e4f
%endif
%ifndef USB_NEC_RELEASE
%define OBS_VERB 0x2e
%define OBS_ENTRY usbstand_nec_observe
%endif
extern OBS_ENTRY,usbstand_can_unload
%endif
%ifdef USB_PREP
%define USB_DETACH_GUARD 1
extern usbstand_can_unload
%ifdef USB_EMU
extern usbstand_emulated_once,usbstand_emulated_block
%define usb_block_dispatch usbstand_emulated_block
%define PREP_VERB 3
%ifdef USB_BLOCK_RO
%define PREP_REPLY 0x4e42
extern usbstand_blk_version,usbstand_blk_info,usbstand_blk_read
%ifdef USB_EXFAT_DOS_FIXTURE
extern usbstand_exfat_commit
%endif
%elifdef USB_NEC_TAKEOVER
%define PREP_REPLY 0x4e54
%elifdef USB_NEC_MIX
%define PREP_REPLY 0x4e4d
%else
%define PREP_REPLY 0x5545
%endif
%elifdef USB_EHCI_RUN
%ifdef USB_EHCI_MOUNT
extern usbstand_ehci_mount_once,usbstand_ehci_block
%define usb_block_dispatch usbstand_ehci_block
%define PREP_VERB 9
%define PREP_REPLY 0x454A
%else
extern usbstand_ehci_run_once
%define PREP_VERB 8
%define PREP_REPLY 0x4549
%endif
%elifdef USB_EHCI_NEC
extern usbstand_nec_ehci_once
%ifdef USB_NEC_COLD
%define PREP_VERB 0x31
%define PREP_REPLY 0x4e43
%else
%define PREP_VERB 0x30
%endif
%ifdef USB_NEC_COLD
; distinct client marker above
%elifdef USB_EHCI_SYNTH
%define PREP_REPLY 0x4554
%else
%define PREP_REPLY 0x4e45
%endif
%elifdef USB_EHCI
extern usbstand_ehci_prepare_once
%define PREP_VERB 7
%define PREP_REPLY 0x4548
%else
extern usbstand_prepare_once
%define PREP_VERB 2
%define PREP_REPLY 0x5550
%endif
%endif
%macro VMMCall 1
 int 0x20
 dw %1,1
%endmacro
%define CLIENT_EAX 28
%define CLIENT_EDI 0
%define CLIENT_ESI 4
%define CLIENT_ES 60
%define CLIENT_EBX 16
%define CLIENT_EDX 20
%define CLIENT_ECX 24
%define CLIENT_EFLAGS 48
%define CORE_DDB 0xfd01
%ifdef USB_EHCI_COEXIST
%define USB_DDB 0xfd0e
%define USB_DDB_NAME "USBMIX  "
%else
%define USB_DDB 0xfd0c
%ifdef USB_EHCI_NEC
%ifdef USB_NEC_COLD
%define USB_DDB_NAME "NECCOLD "
%elifdef USB_EHCI_SYNTH
%define USB_DDB_NAME "NECETST "
%else
%define USB_DDB_NAME "NECEHCI "
%endif
%elifdef USB_NATIVE_EXFAT_WRITER
%define USB_DDB_NAME "NXW16K  "
%elifdef USB_EXFAT_DOS_FIXTURE
%define USB_DDB_NAME "XWR16K  "
%elifdef USB_BLOCK_RO
%define USB_DDB_NAME "NECBLK  "
%else
%define USB_DDB_NAME "USBHOST "
%endif
%endif
%define INV_MARKER 0x5549
%define FRES_DDB 0xfd0b

section .data align=4
global _ddb
_ddb:
 dd 0
 dw 0x0100,USB_DDB
 db 1,0
 dw 0
 db USB_DDB_NAME
 dd 0x80000000,control,dispatch
 dd 0,0,0,0
%ifdef USB_BLOCK_RO
%ifdef USB_EXFAT_DOS_FIXTURE
 dd usb_block_services,4
%else
 dd usb_block_services,3
%endif
%else
 dd 0,0
%endif
 dd 0,0,80,0,0,0
%ifdef USB_BLOCK_RO
usb_block_services:
 dd block_version,block_info,block_read
%ifdef USB_EXFAT_DOS_FIXTURE
 dd exfat_commit
%endif
%endif

section .text align=4
%ifdef USB_BLOCK_RO
; Native DDB calls, not exported by the DOS V86 dispatch. Callers own
; their kernel-linear destinations; use the controller's private stack.
%macro blk_header 0
 pushfd
 cli
 cld
 push edi
 mov edi,esp
 mov esp,usbemu_stack_end
%endmacro
%macro blk_footer 0
 mov esp,edi
 pop edi
 popfd
 ret
%endmacro
block_version:
 blk_header
 call usbstand_blk_version
 blk_footer
block_info:
 blk_header
 sub esp,12
 push dword [edi+12]
 call usbstand_blk_info
 blk_footer
block_read:
 blk_header
 sub esp,8
 push dword [edi+16]
 push dword [edi+12]
 call usbstand_blk_read
 blk_footer
%ifdef USB_EXFAT_DOS_FIXTURE
exfat_commit:
 blk_header
 sub esp,4
 push dword [edi+20]
 push dword [edi+16]
 push dword [edi+12]
 call usbstand_exfat_commit
 blk_footer
%endif
global usbstand_core_absent
usbstand_core_absent:
 call core_present
 xor eax,1
 ret
%endif
control:
 clc
 ret

; VMM_Get_DDB: ECX reports a descriptor, not an allocation or a claim.
core_present:
 push edi
 xor edi,edi
 mov eax,CORE_DDB
 VMMCall 48
 pop edi
 xor eax,eax
 test ecx,ecx
 jz .done
 inc eax
.done:
 ret

global DllMain
DllMain:
%ifdef USB_DETACH_GUARD
 cmp dword [esp+8],0
 je .detach
%endif
 cmp dword [esp+8],1
 jne .ok
 pushfd
 cli
 cld
 call core_present
 popfd
 xor eax,1
 ret 12
%ifdef USB_DETACH_GUARD
.detach:
 pushfd
 cli
 cld
 call usbstand_can_unload
 popfd
 ret 12
%endif
.ok:
 mov eax,1
 ret 12

dispatch:
 pushfd
 cli
 cld
 VMMCall 13
 and dword [ebp+CLIENT_EFLAGS],~1
 cmp word [ebp+CLIENT_EAX],0
 je .version
%ifdef USB_NEC_OBSERVE
 cmp word [ebp+CLIENT_EAX],OBS_VERB
 je .nec_observe
%endif
%ifdef USB_PREP
 cmp word [ebp+CLIENT_EAX],PREP_VERB
 je .prepare
%ifdef USB_EMU
 cmp word [ebp+CLIENT_EAX],4
 je .prepare
 cmp word [ebp+CLIENT_EAX],5
 je .prepare
 cmp word [ebp+CLIENT_EAX],6
 je .prepare
 cmp word [ebp+CLIENT_EAX],7
 je .prepare
%ifdef USB_BLOCK_RO
 cmp word [ebp+CLIENT_EAX],8
 je .prepare
%endif
%endif
%ifdef usb_block_dispatch
%ifdef USB_FAT_UNITS
 cmp word [ebp+CLIENT_EAX],0x60
 jb .not_fat_unit
%ifdef USB_WRITE_FIXTURE
 cmp word [ebp+CLIENT_EAX],0x71
%else
 cmp word [ebp+CLIENT_EAX],0x6a
%endif
 jbe .emu_block
.not_fat_unit:
%endif
 cmp word [ebp+CLIENT_EAX],0x15
 je .emu_block
 cmp word [ebp+CLIENT_EAX],0x16
 je .emu_block
 cmp word [ebp+CLIENT_EAX],0x1a
 je .emu_block
%ifdef USB_EMU
 cmp word [ebp+CLIENT_EAX],0x1c
 je .emu_block
 cmp word [ebp+CLIENT_EAX],0x1d
 je .emu_block
%ifdef USB_DOS_MOUSE_V2
 cmp word [ebp+CLIENT_EAX],0x1e
 je .emu_block
 cmp word [ebp+CLIENT_EAX],0x1f
 je .emu_block
%endif
%elifdef USB_EHCI_SHARED
 cmp word [ebp+CLIENT_EAX],0x1b
 je .emu_block
 cmp word [ebp+CLIENT_EAX],0x1c
 je .emu_block
 cmp word [ebp+CLIENT_EAX],0x1d
 je .emu_block
%endif
%endif
%endif
 cmp word [ebp+CLIENT_EAX],1
 jne .bad
 ; Also reject a core loaded after this probe-only module.
 call core_present
 test eax,eax
 jnz .occupied
 call usbstand_inventory
 mov [ebp+CLIENT_EBX],eax
 mov dword [ebp+CLIENT_EDX],INV_MARKER
 mov dword [ebp+CLIENT_EAX],0
 jmp .done
%ifdef USB_PREP
.prepare:
 ; A structurally normal denial still returns the prepare reply marker.
 mov dword [ebp+CLIENT_EDX],PREP_REPLY
 call core_present
 test eax,eax
 jnz .prepare_occupied
 movzx eax,word [ebp+CLIENT_EBX]
 shl eax,4
%ifdef USB_EMU
 ; Enumerating hubs uses nested calls and buffers: don't borrow Jemm's stack.
 push edi
 mov edi,esp
 mov esp,usbemu_stack_end
 sub esp,8
 movzx ecx,word [ebp+CLIENT_EAX]
 sub ecx,3
 push ecx
 push eax
 call usbstand_emulated_once
 mov esp,edi
 pop edi
%elifdef USB_EHCI_RUN
 push edi
 mov edi,esp
 mov esp,usbemu_stack_end
 sub esp,12
 push eax
%ifdef USB_EHCI_MOUNT
 call usbstand_ehci_mount_once
%else
 call usbstand_ehci_run_once
%endif
 mov esp,edi
 pop edi
%elifdef USB_EHCI_NEC
%ifdef USB_NEC_COLD
 cmp word [ebp+CLIENT_ECX],0x434d
 jne .prepare_occupied
%endif
 push edi
 xor edi,edi
 mov eax,0xfd0e
 VMMCall 48
 pop edi
 test ecx,ecx
 jnz .prepare_occupied
 movzx eax,word [ebp+CLIENT_EBX]
 shl eax,4
 push edi
 mov edi,esp
 mov esp,nec_ehci_stack_end
 sub esp,12
 push eax
 call usbstand_nec_ehci_once
 mov esp,edi
 pop edi
%elifdef USB_EHCI
 push eax
 call usbstand_ehci_prepare_once
 add esp,4
%else
 push eax
 call usbstand_prepare_once
 add esp,4
%endif
 mov [ebp+CLIENT_EAX],eax
%ifdef USB_EMU
 shr eax,16
 mov [ebp+CLIENT_ECX],eax
%endif
 jmp .done
.prepare_occupied:
 mov dword [ebp+CLIENT_EAX],5
 jmp .done
%endif
%ifdef usb_block_dispatch
.emu_block:
 call core_present
 test eax,eax
 jnz .emu_block_unready
 movzx eax,word [ebp+CLIENT_EAX]
 movzx ecx,word [ebp+CLIENT_ES]
 shl ecx,4
 movzx edx,word [ebp+CLIENT_EDI]
 add ecx,edx
 movzx edx,word [ebp+CLIENT_EDX]
 shl edx,16
 push edi
 movzx edi,word [ebp+CLIENT_EBX]
 or edx,edi
 mov edi,esp
 mov esp,usbemu_stack_end
 sub esp,4
 push ecx
 push edx
 push eax
 call usb_block_dispatch
 mov esp,edi
 pop edi
%ifdef USB_EMU
 mov [ebp+CLIENT_EAX],eax
%else
%ifdef USB_EHCI_SHARED
 cmp word [ebp+CLIENT_EAX],0x1b
 jb .block_word
 mov [ebp+CLIENT_EAX],eax
 jmp .done
.block_word:
%endif
 mov [ebp+CLIENT_EAX],ax
%endif
 shr eax,16
 mov [ebp+CLIENT_EDX],ax
 jmp .done
.emu_block_unready:
 mov dword [ebp+CLIENT_EAX],0
 mov dword [ebp+CLIENT_EDX],0
 jmp .done
%endif
%ifdef USB_NEC_OBSERVE
.nec_observe:
 call core_present
 test eax,eax
 jnz .occupied
 push edi
 mov edi,esp
 mov esp,nec_observe_stack_end
 call OBS_ENTRY
 mov esp,edi
 pop edi
 mov [ebp+CLIENT_EAX],eax
 mov dword [ebp+CLIENT_EDX],OBS_REPLY
 jmp .done
%endif
.version:
%ifdef USB_DOS_MOUSE_V2
 mov dword [ebp+CLIENT_ESI],0x4d33
%endif
 mov dword [ebp+CLIENT_EAX],1
 mov dword [ebp+CLIENT_EBX],USB_DDB
%ifdef USB_FAT_UNITS
 mov dword [ebp+CLIENT_ECX],0x4641
%endif
%ifdef USB_EHCI_NEC
 mov dword [ebp+CLIENT_EDX],PREP_REPLY
%elifdef USB_NEC_MIX
 mov dword [ebp+CLIENT_EDX],PREP_REPLY
%elifdef USB_NEC_OBSERVE
 mov dword [ebp+CLIENT_EDX],OBS_REPLY
%endif
 jmp .done
.occupied:
 mov dword [ebp+CLIENT_EAX],5
 mov dword [ebp+CLIENT_EBX],0
 mov dword [ebp+CLIENT_EDX],0
 jmp .done
.bad:
 or dword [ebp+CLIENT_EFLAGS],1
 mov dword [ebp+CLIENT_EAX],1
.done:
 popfd
 ret

; Bus-0 selector/read only. Restore selector and interrupt flags around
; each read. There is no OUT to the PCI configuration-data port.
global usbstand_pci_read
usbstand_pci_read:
 pushfd
 cli
 mov ecx,[esp+8]
 mov dx,0xcf8
 in eax,dx
 push eax
 mov eax,ecx
 out dx,eax
 mov dx,0xcfc
 in eax,dx
 mov ecx,eax
 mov dx,0xcf8
 pop eax
 out dx,eax
 mov eax,ecx
 popfd
 ret


%ifdef USB_PREP
%define USB_FRES_OPS 1
%endif
%ifdef USB_NEC_TAKEOVER
%define USB_READONLY_MAP 1
%endif
%ifdef USB_NEC_RELEASE
%define USB_NEC_BACKEND 1
%elifdef USB_NEC_TAKEOVER
%define USB_NEC_BACKEND 1
%endif
%ifdef USB_NEC_BACKEND
%ifndef USB_FRES_OPS
%define USB_FRES_OPS 1
%endif
global usbstand_nec_no_competitor
usbstand_nec_no_competitor:
 call core_present
 test eax,eax
 jnz .busy
 push edi
 xor edi,edi
 mov eax,0xfd0e
 VMMCall 48
 pop edi
 xor eax,eax
 test ecx,ecx
 jnz .busy
 inc eax
 ret
.busy:
 xor eax,eax
 ret
%endif
%ifdef USB_FRES_OPS
; Accept only the unified FD0B FRES DDB identity and service table.
; Refuse a duplicate FRES at FD07 while allowing CRASHLOG at FD07.
global usbstand_fres_ready
usbstand_fres_ready:
 ; Do not split ownership across two brokers. Allow non-FRES DDBs (e.g.
 ; CRASHLOG) at FD07, but fail closed if a duplicate "FRES    " sits there.
 push edi
 xor edi,edi
 mov eax,0xfd07
 VMMCall 48
 pop edi
 test ecx,ecx
 jz .check_pinned
 cmp dword [ecx+12],0x53455246 ; FRES
 jne .check_pinned
 cmp dword [ecx+16],0x20202020
 je .missing
.check_pinned:
 push edi
 xor edi,edi
 mov eax,FRES_DDB
 VMMCall 48
 pop edi
 test ecx,ecx
 jz .missing
 cmp dword [ecx+12],0x53455246 ; FRES
 jne .missing
 cmp dword [ecx+16],0x20202020
 jne .missing
 cmp dword [ecx+48],0
 je .missing
 cmp dword [ecx+52],5
 jb .missing
 int 0x20
 dw 0,FRES_DDB
 ret
.missing:
 xor eax,eax
 ret

%macro FRES_OP 3
 global usbstand_fres_%1
 usbstand_fres_%1:
%rep %3
  push dword [esp+4*%3]
%endrep
  int 0x20
  dw %2,FRES_DDB
  add esp,4*%3
  ret
%endmacro
FRES_OP register,1,1
FRES_OP unregister,2,1
FRES_OP claim,3,4
FRES_OP release,4,4
%endif


%ifdef USB_EMU
%define USB_QEMU_STACK 1
%elifdef USB_EHCI_RUN
%define USB_QEMU_STACK 1
%endif
%ifdef USB_QEMU_STACK
section .bss align=16
%ifdef USB_NATIVE_EXFAT_WRITER
usbemu_stack: resb 32768
%else
usbemu_stack: resb 16384
%endif
usbemu_stack_end:
section .text align=4
%endif

%ifdef USB_EMU
%ifndef USB_NEC_START
%define USB_QEMU_FWCFG 1
%endif
%elifdef USB_EHCI_SYNTH
%define USB_QEMU_FWCFG 1
%elifdef USB_EHCI
%define USB_QEMU_FWCFG 1
%endif
%ifdef USB_QEMU_FWCFG
; QEMU fw_cfg signature at selector zero. No writes to the data port.
global usbstand_fw_cfg
usbstand_fw_cfg:
 xor eax,eax
 mov dx,0x510
 out dx,ax
 inc dx
 in al,dx
 mov ah,al
 in al,dx
 xchg al,ah
 mov ecx,eax
 in al,dx
 mov ah,al
 in al,dx
 xchg al,ah
 shl eax,16
 or eax,ecx
 ret
%endif

%ifdef USB_EMU
; Single-page uncached system mapping, as in integrated jlm_map_mmio.
global usbstand_map
usbstand_map:
 push ebx
 mov ebx,[esp+8]
 push dword 0
 push dword 1
 push dword 0x80080000
 VMMCall 0x27
 add esp,12
 cmp eax,0xffffffff
 je .fail
 test eax,eax
 jz .fail
 push eax
 shr eax,12
 shr ebx,12
 push dword 0x40120000
 push ebx
 push dword 1
 push eax
 VMMCall 0x2a
 add esp,16
 test eax,eax
 pop eax
 jz .fail
 pop ebx
 ret
.fail:
 xor eax,eax
 pop ebx
 ret

%endif

%ifdef USB_QEMU_STACK
; PCI COMMAND only, 16-bit to avoid unrelated PCI STATUS W1C bits.
global usbstand_set_command
usbstand_set_command:
 mov ecx,[esp+4]
 mov dx,0xcf8
 in eax,dx
 push eax
 mov eax,ecx
 out dx,eax
 mov dx,0xcfc
 mov eax,[esp+12]
 out dx,ax
 mov dx,0xcf8
 pop eax
 out dx,eax
 ret
%endif

%ifdef USB_NEC_OBSERVE
section .bss align=16
 resb 4096
nec_observe_stack_end:
section .text align=4
%endif

%ifdef USB_EHCI_NEC
section .bss align=16
 resb 16384
nec_ehci_stack_end:
section .text align=4
%define USB_READONLY_MAP 1
%elifdef USB_EHCI
%define USB_READONLY_MAP 1
%endif
%ifdef USB_READONLY_MAP
; Split reserve / commit / free so the EHCI adapter can retain the broker
; on ambiguous cleanup. Same VMM services as VBE.JLM, but no PC_WRITEABLE.
global usbstand_ehci_reserve
usbstand_ehci_reserve:
 push dword 0
 push dword 1
 push dword 0x80080000
 VMMCall 0x27
 add esp,12
 ret

global usbstand_ehci_commit
usbstand_ehci_commit:
 mov eax,[esp+4]
 shr eax,12
 mov ecx,[esp+8]
 shr ecx,12
%ifdef USB_NEC_COLD
 cmp ecx,0xfe000
 jne .readonly
 push dword 0x00120000
 jmp .mapped_flags
.readonly:
 push dword 0x00100000
.mapped_flags:
%elifdef USB_EHCI_NEC
 push dword 0x00100000           ; NECEHCI / NECETST prepare is always read-only
%elifdef USB_NEC_BACKEND
 push dword 0x00120000           ; only the fixed, admitted NEC aperture
%elifdef USB_EHCI_RUN
 push dword 0x00120000           ; PC_CACHEDIS | PC_WRITEABLE, emulator run only
%else
 push dword 0x00100000           ; PC_CACHEDIS, no PC_WRITEABLE
%endif
 push ecx
 push dword 1
 push eax
 VMMCall 0x2a
 add esp,16
 ret

global usbstand_ehci_unmap
usbstand_ehci_unmap:
%ifdef USB_EHCI_TEST_RETAIN
 ; Emulator fault-injection binary only: model a refused page free.
 xor eax,eax
 ret
%else
 mov eax,[esp+4]
 push dword 0
 push eax
 VMMCall 0x12
 add esp,8
 ret
%endif
%endif

%ifdef USB_NEC_COLD
; Fixed PCI selectors supplied by the board adapter, never by the DOS client.
; 16-bit COMMAND and PMCSR accesses leave the status halfword alone.
%macro cold_write 2
global %1
%1:
 pushfd
 cli
 mov dx,0xcf8
 in eax,dx
 push eax
 mov eax,[esp+12]
 out dx,eax
 mov dx,0xcfc
 mov eax,[esp+16]
 out dx,%2
 mov dx,0xcf8
 pop eax
 out dx,eax
 popfd
 ret
%endmacro
cold_write nec_pci16, ax
cold_write nec_pci_bar, eax
%endif
