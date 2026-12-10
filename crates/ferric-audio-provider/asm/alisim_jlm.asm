; SPDX-License-Identifier: GPL-2.0-only
; Offline rehearsal only. This image contains no PCI, port or DMA transport.
cpu 386
bits 32
extern aud_cold_rehearse
%define CLIENT_EAX 28
%define CLIENT_EBX 16
%define CLIENT_EDX 20
%define CLIENT_ECX 24
%define CLIENT_EFLAGS 48
%define AUDIO_DDB 0xfd0d
%define MODEL_MARKER 0x4d54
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
 db "ALISIM  "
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
 cmp dword [esp+8],1
 jne .ok
 pushfd
 cli
 cld
 call core_present
 popfd
 xor eax,1
 ret 12
.ok:
 mov eax,1
 ret 12

dispatch:
 pushfd
 cli
 cld
 VMMCall 13
 mov ax,[ebp+CLIENT_EAX]
 mov dword [ebp+CLIENT_EBX],AUDIO_DDB
 mov dword [ebp+CLIENT_EDX],MODEL_MARKER
 mov dword [ebp+CLIENT_ECX],0 ; never a real lease
 or dword [ebp+CLIENT_EFLAGS],1
 cmp ax,0x4d00
 je .version
 cmp ax,0x4d01
 jne .refuse
 ; Check FD01 again in case it arrived after initial load.
 push ebp
 call core_present
 pop ebp
 test eax,eax
 jnz .refuse
 push edi
 mov edi,esp
 mov esp,sim_stack_end
 call aud_cold_rehearse
 mov esp,edi
 pop edi
 jmp .good
.version:
 mov dword [ebp+CLIENT_ECX],1 ; rehearsal-only capability
 mov eax,0x0100
.good:
 and dword [ebp+CLIENT_EFLAGS],~1
 jmp .reply
.refuse:
 mov eax,4
.reply:
 mov [ebp+CLIENT_EAX],eax
 popfd
 ret

section .bss align=16
sim_stack: resb 8192
sim_stack_end:
