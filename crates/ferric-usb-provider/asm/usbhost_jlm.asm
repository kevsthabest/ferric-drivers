; Inventory-only USB preview. FD0B, no hooks, no DMA, no register mapping.
cpu 386
bits 32
extern usbstand_inventory
%macro VMMCall 1
 int 0x20
 dw %1,1
%endmacro
%define CLIENT_EAX 28
%define CLIENT_EBX 16
%define CLIENT_EDX 20
%define CLIENT_EFLAGS 48
%define CORE_DDB 0xfd01
%define USB_DDB 0xfd0b
%define INV_MARKER 0x5549

section .data align=4
global _ddb
_ddb:
 dd 0
 dw 0x0100,USB_DDB
 db 1,0
 dw 0
 db "USBHOST "
 dd 0x80000000,control,dispatch
 dd 0,0,0,0
 dd 0,0
 dd 0,0,80,0,0,0

section .text align=4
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
 cmp word [ebp+CLIENT_EAX],0
 je .version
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
.version:
 mov dword [ebp+CLIENT_EAX],1
 mov dword [ebp+CLIENT_EBX],USB_DDB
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
