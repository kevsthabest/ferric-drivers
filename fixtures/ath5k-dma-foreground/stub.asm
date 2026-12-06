; Synthetic foreground bridge for isolated QEMU only.
bits 32
cpu 386
extern qfg_dispatch
%define ID 0xFD0C
section .data align=4
global _ddb
_ddb:
    dd 0
    dw 0x0100,ID
    db 1,0
    dw 0
    db 'FGREH   '
    dd 0x80000000,control,dispatch
    dd 0,0,0,0
    dd 0,0
    dd 0,0,80,0,0,0
section .text align=4
global DllMain
DllMain:
    mov eax,[esp+8]
    cmp eax,1
    jne .done
    mov eax,1
    ret 12
.done:
    ; Keep the one-shot VM state until reboot.
    xor eax,eax
    ret 12
control:
    clc
    ret
dispatch:
    pushfd
    cli
    cld
    int 0x20
    dw 13,1
    and dword [ebp+48],~1
    movzx ecx,word [ebp+28]
    cmp ecx,4
    je .diagnostic
    cmp ecx,1
    jb .abort
    cmp ecx,2
    ja .abort
    movzx eax,word [ebp+60]
    shl eax,4
    movzx edx,word [ebp]
    cmp edx,0xffb0
    ja .abort
    add eax,edx
    cmp eax,0x500
    jb .abort
    cmp eax,0x9ffb0
    ja .abort
    jmp short .call
.abort:
    mov ecx,3
.diagnostic:
    xor eax,eax
.call:
    push ebp
    push dword [0x46c]
    push eax
    push ecx
    call qfg_dispatch
    add esp,12
    pop ebp
    mov [ebp+28],eax
    popfd
    ret
