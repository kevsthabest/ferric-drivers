; SPDX-License-Identifier: GPL-2.0-only
; Inventory-only ALi provider. FD0D provisional, not FD01 or USB's FD0C.
cpu 386
bits 32
extern aud_preview_probe
%ifdef AUDIO_SETUP
 %ifdef AUDIO_EVIDENCE
  %error setup and evidence builds are mutually exclusive
 %endif
 %define AUDIO_ROUTE 1
 extern aud_setup_once, aud_setup_grade, aud_setup_can_unload, aud_setup_route, aud_setup_cold_check, aud_setup_preflight
%elifdef AUDIO_EVIDENCE
 %define AUDIO_ROUTE 1
%endif
%ifdef AUDIO_ROUTE
 extern aud_setup_evidence
%endif
%define CLIENT_EDI 0
%define CLIENT_ESI 4
%define CLIENT_EAX 28
%define CLIENT_EBX 16
%define CLIENT_EDX 20
%define CLIENT_ECX 24
%define CLIENT_EFLAGS 48
%define AUDIO_DDB 0xfd0d
%define AUDIO_MARKER 0x414c

%macro VMMCall 1
 int 0x20
 dw %1,1
%endmacro

section .data align=4
global _ddb
_ddb:
 dd 0
 dw 0x0100,AUDIO_DDB
 db 1,0
 dw 0
%ifdef AUDIO_SETUP
 db "ALIASET "
%elifdef AUDIO_EVIDENCE
 db "ALIEVID "
%else
 db "ALIAUD  "
%endif
 dd 0x80000000,control,dispatch
 dd 0,0,0,0
 dd 0,0
 dd 0,0,80,0,0,0

section .text align=4
control:
 clc
 ret

core_present:
 push edi
 xor edi,edi
 mov eax,0xfd01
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
%ifdef AUDIO_SETUP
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
%ifdef AUDIO_SETUP
.detach:
 pushfd
 cli
 cld
 call aud_setup_can_unload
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
 mov dword [ebp+CLIENT_EDX],AUDIO_MARKER
 mov dword [ebp+CLIENT_EBX],AUDIO_DDB
 cmp word [ebp+CLIENT_EAX],0
 je .version
 cmp word [ebp+CLIENT_EAX],2
 je .grade
%ifdef AUDIO_SETUP
 cmp word [ebp+CLIENT_EAX],3
 je .setup
 cmp word [ebp+CLIENT_EAX],4
 je .playback
 cmp word [ebp+CLIENT_EAX],5
 je .route
 cmp word [ebp+CLIENT_EAX],6
 je .cold_check
 cmp word [ebp+CLIENT_EAX],8
 je .preflight
%endif
%ifdef AUDIO_ROUTE
 cmp word [ebp+CLIENT_EAX],7
 je .evidence
%endif
 cmp word [ebp+CLIENT_EAX],1
 jne .unsupported
 call core_present
 test eax,eax
 jnz .occupied
 call aud_preview_probe
 jmp .reply
.occupied:
 mov eax,3
 jmp .reply
.version:
%ifdef AUDIO_SETUP
 mov dword [ebp+CLIENT_ECX],0x484c ; playback is explicitly held
 mov eax,0x0101 ; adds read-only scalar route status
%elifdef AUDIO_EVIDENCE
 mov dword [ebp+CLIENT_ECX],0x4556 ; evidence-only, no setup or playback
 mov eax,0x0102
%else
 mov eax,0x0100 ; inventory ABI
%endif
 jmp .reply
%ifdef AUDIO_SETUP
.setup:
 cmp word [ebp+CLIENT_ECX],0x5345
 jne .unsupported
 call core_present
 test eax,eax
 jnz .occupied
 push edi
 mov edi,esp
 mov esp,aliaset_stack_end
 call aud_setup_once
 mov esp,edi
 pop edi
 jmp .reply
.route:
 ; Route report is available only on the explicitly held codec setup build.
 mov dword [ebp+CLIENT_EBX],0
 cmp word [ebp+CLIENT_ECX],0x524f
 jne .route_bad
 mov dword [ebp+CLIENT_ECX],0
 call core_present
 test eax,eax
 jnz .occupied
 push edi
 mov edi,esp
 mov esp,aliaset_stack_end
 call aud_setup_route
 mov esp,edi
 pop edi
 test eax,eax
 jz .route_unavailable
 mov [ebp+CLIENT_EBX],eax
 mov dword [ebp+CLIENT_ECX],0x0b01 ; IRQ 11, M5451 revision 1
 xor eax,eax
 jmp .reply
.route_bad:
 mov dword [ebp+CLIENT_ECX],0
 jmp .unsupported
.route_unavailable:
 mov eax,2
 jmp .reply
.preflight:
 cmp word [ebp+CLIENT_ECX],0x5052
 jne .unsupported
 mov dword [ebp+CLIENT_EBX],0
 call core_present
 test eax,eax
 jnz .occupied
 push edi
 mov edi,esp
 mov esp,aliaset_stack_end
 movzx eax,word [ebp+CLIENT_EDI] ; generation
 push eax
 movzx eax,word [ebp+CLIENT_ESI] ; operation
 push eax
%ifdef GUS_TEST_BUSY
 ; Only for the quarantined QEMU JLM built by pio-pair-dos.py. Preserve the
 ; genuine FD0D DDB/trampoline and ABI discovery but never enter real op 5.
 mov eax,1
 cmp word [ebp+CLIENT_ESI],5
 jne .test_busy_not_ready
 mov eax,7
 jmp .test_busy_done
.test_busy_not_ready:
 cmp word [ebp+CLIENT_ESI],0
 jne .test_busy_done
 mov eax,0x40000
.test_busy_done:
%else
 call aud_setup_preflight
%endif
 mov esp,edi
 pop edi
 mov ecx,eax
 shr ecx,16
 mov [ebp+CLIENT_EBX],ecx
 mov dword [ebp+CLIENT_ECX],0x5052
 and eax,0xffff
 jmp .reply
.cold_check:
 cmp word [ebp+CLIENT_ECX],0x434c
 jne .unsupported
 mov dword [ebp+CLIENT_ECX],0
 call core_present
 test eax,eax
 jnz .occupied
 push edi
 mov edi,esp
 mov esp,aliaset_stack_end
 call aud_setup_cold_check
 mov esp,edi
 pop edi
 jmp .reply
%endif
%ifdef AUDIO_ROUTE
.evidence:
 cmp word [ebp+CLIENT_ECX],0x4556
 jne .unsupported
 call core_present
 test eax,eax
 jnz .occupied
 push edi
 mov edi,esp
 mov esp,aliaset_stack_end
 sub esp,16
 push esp
 call aud_setup_evidence
 add esp,4
 test ax,ax
 jnz .evidence_done
 mov ecx,[esp]
 mov [ebp+CLIENT_EBX],ecx
 mov ecx,[esp+4]
 mov [ebp+CLIENT_ECX],ecx
 mov ecx,[esp+8]
 mov [ebp+CLIENT_ESI],ecx
 mov ecx,[esp+12]
 mov [ebp+CLIENT_EDI],ecx
.evidence_done:
 mov esp,edi
 pop edi
 jmp .reply
%endif
%ifdef AUDIO_SETUP
.playback:
 ; Quarantine old callers too: no hardware access, owner claim or grant.
 mov dword [ebp+CLIENT_EBX],0
 mov dword [ebp+CLIENT_ECX],0
 jmp .unsupported
%endif
.grade:
 ; ABI grade is not inventory, codec preparation, IRQ or DMA admission.
 mov dword [ebp+CLIENT_EBX],0 ; no setup/playback/lease capabilities
 mov dword [ebp+CLIENT_ECX],0 ; never publishes a lease ticket
%ifdef AUDIO_SETUP
 ; Grade 2 revalidates the held PCI/codec state through Rust too.
 push edi
 mov edi,esp
 mov esp,aliaset_stack_end
 call aud_setup_grade
 mov esp,edi
 pop edi
%else
 mov eax,1                   ; inventory-only
%endif
 jmp .reply
.unsupported:
 or dword [ebp+CLIENT_EFLAGS],1
 mov eax,4
.reply:
 mov [ebp+CLIENT_EAX],eax
 popfd
 ret

; The only OUT instructions address CF8 (selector, then restore); the
; PCI configuration-data port CFC is strictly read-only.
global aud_preview_cfg_read
aud_preview_cfg_read:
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


%ifdef AUDIO_ROUTE
section .bss align=16
alignb 16
aliaset_stack: resb 8192
aliaset_stack_end:
section .text align=4
%endif
%ifdef AUDIO_SETUP

; Check the unified FD0B broker's name, version and function count.
; Refuse a duplicate "FRES    " at FD07 while allowing CRASHLOG at FD07.
global aud_setup_fres_ready
aud_setup_fres_ready:
 push edi
 xor edi,edi
 mov eax,0xfd07
 VMMCall 48
 pop edi
 test ecx,ecx
 jz .find_pinned
 cmp dword [ecx+12],0x53455246
 jne .find_pinned
 cmp dword [ecx+16],0x20202020
 je .missing
.find_pinned:
 push edi
 xor edi,edi
 mov eax,0xfd0b
 VMMCall 48
 pop edi
 test ecx,ecx
 jz .missing
 cmp dword [ecx+12],0x53455246
 jne .missing
 cmp dword [ecx+16],0x20202020
 jne .missing
 cmp dword [ecx+48],0
 je .missing
 cmp dword [ecx+52],5
 jb .missing
 int 0x20
 dw 0,0xfd0b
 ret
.missing:
 xor eax,eax
 ret

%macro FRES_OP 3
 global aud_setup_fres_%1
 aud_setup_fres_%1:
%rep %3
  push dword [esp+4*%3]
%endrep
  int 0x20
  dw %2,0xfd0b
  add esp,4*%3
  ret
%endmacro
FRES_OP register,1,1
FRES_OP unregister,2,1
FRES_OP claim,3,4
FRES_OP release,4,4

; Only called by the codec reset-mask gate in the opt-in Rust adapter.
; Preserve the saved PCI selector and the caller's interrupt state.
global aud_setup_cfg_write
aud_setup_cfg_write:
 pushfd
 cli
 mov ecx,[esp+8]
 mov dx,0xcf8
 in eax,dx
 push eax
 mov eax,ecx
 out dx,eax
 mov dx,0xcfc
 mov eax,[esp+16]
 out dx,eax
 mov dx,0xcf8
 pop eax
 out dx,eax
 popfd
 ret
%endif
