; CARDBUS.JLM experimental discovery provider (FD09).
cpu 386
bits 32
extern cb_version, cb_probe_count, cb_query, cb_acquire, cb_release, cb_shutdown, cb_audit, cb_dma_master, cb_start_audited, cb_start_trace, cb_reassert_stage5, cb_can_unload
%define VMM_PAGE_FREE 0x12
%define VMM_PAGE_RESERVE 0x27
%define VMM_PAGE_COMMIT_PHYS 0x2A
%define VMM_YIELD 0x2C
%define PR_SYSTEM 0x80080000
%define PC_MMIO_FLAGS 0x40120000
%macro VMMCall 1
 int 0x20
 dw %1,1
%endmacro
%macro FRESCall 1
 int 0x20
 dw %1,0xFD07
%endmacro
section .data align=4
; Nonzero during a long V86 operation, including nested IRQ delivery.
long_client: dd 0
services: dd cb_version,query,acquire,release,dma_master
global _ddb
_ddb:
 dd 0
 dw 0x0100,0xFD09
 db 1,0
 dw 0
 db "CARDBUS "
 dd 0x80000000,control,dispatch
 dd 0,0,0,0
 dd services,5
 dd 0,0,80,0,0,0
section .text align=4
global cb_map
cb_map:
    push ebx
    push esi
    mov ebx, [esp + 12]
    mov esi, [esp + 16]
    or esi, esi
    jz .map_fail
    push dword 0
    push esi
    push dword PR_SYSTEM
    VMMCall VMM_PAGE_RESERVE
    add esp, 12
    cmp eax, 0xFFFFFFFF
    je .map_fail
    or eax, eax
    jz .map_fail
    push eax
    mov ecx, eax
    shr ecx, 12
    mov edx, ebx
    shr edx, 12
    push dword PC_MMIO_FLAGS
    push edx
    push esi
    push ecx
    VMMCall VMM_PAGE_COMMIT_PHYS
    add esp, 16
    or eax, eax
    pop eax
    jz .commit_fail
    pop esi
    pop ebx
    ret
.commit_fail:
    ; Release the reserved linear pages when PageCommitPhys failed.
    push dword 0
    push eax
    VMMCall VMM_PAGE_FREE
    add esp, 8
.map_fail:
    xor eax, eax
    pop esi
    pop ebx
    ret

global cb_unmap
cb_unmap:
    ; cdecl: PageFree takes the original linear base, flags=0.
    push dword 0
    push dword [esp + 8]
    VMMCall VMM_PAGE_FREE
    add esp, 8
    ret


global cb_claim, cb_unclaim
cb_claim:
 push dword [esp+12]
 push dword [esp+12]
 push dword [esp+12]
 push dword 0xFD09
 FRESCall 3
 add esp,16
 ret
cb_unclaim:
 push dword [esp+12]
 push dword [esp+12]
 push dword [esp+12]
 push dword 0xFD09
 FRESCall 4
 add esp,16
 ret
control:
 clc
 ret
%macro WRAP2 3
%1:
 pushfd
 cli
 cmp dword [long_client],0
 jne %%busy
 cld
 push dword [esp+12]
 push dword [esp+12]
 call %2
 add esp,8
 popfd
 ret
%%busy:
 mov eax,%3
 popfd
 ret
%endmacro
WRAP2 query,cb_query,0
WRAP2 acquire,cb_acquire,2
WRAP2 release,cb_release,2
dma_master:
 pushfd
 cli
 cmp dword [long_client],0
 jne .busy
 cld
 times 3 push dword [esp+16]
 call cb_dma_master
 add esp,12
 popfd
 ret
.busy:
 mov eax,2
 popfd
 ret

; Jemm's Yield sets up the monitor's ring-0 IRQ frame before opening
; an interrupt window. A raw STI in a JLM callback is not equivalent.
global cb_yield
cb_yield:
 pushfd
 pushad
 mov ebp,[long_client]
 test ebp,ebp
 jz .done
 VMMCall VMM_YIELD
.done:
 popad
 popfd
 ret

begin_long:
 ; With guest IF cleared, Jemm's Yield cannot deliver IRQs.
 test dword [ebp+48],0x200
 jz .blocked
 mov [long_client],ebp
 clc
 ret
.blocked:
 stc
 ret

dispatch:
 pushfd
 cli
 cld
 VMMCall 13
 and dword [ebp+48],~1
 cmp dword [long_client],0
 jne .bad
 movzx eax,word [ebp+28]
 cmp eax,0
 je .ping
 cmp eax,8
 je .probe
 cmp eax,9
 je .query
 cmp eax,0x0a
 je .audit
 cmp eax,0x0b
 je .start
 cmp eax,0x0d
 je .stop
 cmp eax,0x0e
 je .start_trace
 cmp eax,0x0f
 je .reassert
 jmp .bad
.ping:
 mov word [ebp+28],1
 mov word [ebp+16],0xFD09
 jmp .done
.probe:
 call cb_probe_count
 mov [ebp+28],eax
 jmp .done
.audit:
 movzx eax,word [ebp+16]
 push eax
 call cb_audit
 add esp,4
 mov [ebp+28],eax
 jmp .done
.start:
 call begin_long
 jc .long_blocked
 movzx eax,word [ebp+16]
 push eax
 call cb_start_audited
 add esp,4
 jmp .finish_long
.stop:
 call begin_long
 jc .long_blocked
 call cb_shutdown
 jmp .finish_long
.reassert:
 call begin_long
 jc .long_blocked
 call cb_reassert_stage5
.finish_long:
 mov dword [long_client],0
 mov [ebp+28],eax
 jmp .done
.long_blocked:
 mov dword [ebp+28],2
 jmp .done
.start_trace:
 movzx eax,word [ebp+60]
 shl eax,4
 movzx edx,word [ebp]
 cmp edx,0xFFE8
 ja .bad
 add eax,edx
 cmp eax,0x500
 jb .bad
 cmp eax,0x9FFE8
 ja .bad
 push eax
 call cb_start_trace
 add esp,4
 mov [ebp+28],eax
 jmp .done
.query:
 movzx eax,word [ebp+60]
 shl eax,4
 movzx edx,word [ebp]
 cmp edx,0xFFD8
 ja .bad
 add eax,edx
 cmp eax,0x500
 jb .bad
 cmp eax,0x9FFD8
 ja .bad
 push eax
 movzx eax,word [ebp+16]
 push eax
 call cb_query
 add esp,8
 mov [ebp+28],eax
 jmp .done
.bad:
 or dword [ebp+48],1
 mov dword [ebp+28],0
.done:
 popfd
 ret
global DllMain
DllMain:
 mov eax,[esp+8]
 pushfd
 cli
 push edi
 cld
 cmp dword [long_client],0
 jne .fail
 cmp eax,1
 jne .detach
 xor edi,edi
 mov eax,0xFD01
 VMMCall 48
 test ecx,ecx
 jnz .fail
 xor edi,edi
 mov eax,0xFD07
 VMMCall 48
 test ecx,ecx
 jz .fail
 cmp dword [ecx+48],0
 je .fail
 cmp dword [ecx+52],5
 jb .fail
 FRESCall 0
 cmp eax,0x10000
 jne .fail
 push dword 0xFD09
 FRESCall 1
 add esp,4
 test eax,eax
 jnz .fail
 jmp .ok
.detach:
 cmp eax,0
 jne .ok
 ; Explicit CBSTOP owns the potentially long hardware transaction.
 ; JLOAD detach may only remove a provider with no retained session.
 call cb_can_unload
 test eax,eax
 jz .fail
 push dword 0xFD09
 FRESCall 2
 add esp,4
 test eax,eax
 jnz .fail
.ok:
 mov eax,1
 jmp .return
.fail:
 xor eax,eax
.return:
 pop edi
 popfd
 ret 12
