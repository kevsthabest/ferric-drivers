; SPDX-License-Identifier: GPL-2.0-only
; Inventory-only ALi provider. FD0D provisional, not FD01 or USB's FD0C.
cpu 386
bits 32
extern aud_preview_probe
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
 db "ALIAUD  "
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
 and dword [ebp+CLIENT_EFLAGS],~1
 mov dword [ebp+CLIENT_EDX],AUDIO_MARKER
 mov dword [ebp+CLIENT_EBX],AUDIO_DDB
 cmp word [ebp+CLIENT_EAX],0
 je .version
 cmp word [ebp+CLIENT_EAX],2
 je .grade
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
 mov eax,0x0100 ; preview ABI 1.0, never a prepare capability
 jmp .reply
.grade:
 ; ABI grade is not inventory, codec preparation, IRQ or DMA admission.
 mov dword [ebp+CLIENT_EBX],0 ; no setup/playback/lease capabilities
 mov dword [ebp+CLIENT_ECX],0 ; never publishes a lease ticket
 mov eax,1                   ; inventory-only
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
