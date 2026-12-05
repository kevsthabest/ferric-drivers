; Private opt-in no-mastering memory rehearsal. No I/O or transfer services.
bits 32
cpu 386
extern rehearsal_run
%define ID 0xFD0B
section .data align=4
global _ddb
_ddb:
    dd 0
    dw 0x0100,ID
    db 1,0
    dw 0
    db 'MEMREH  '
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
    ; JLOAD must not unload while a reservation may be retained. No detach
    ; success; the refusal behavior must be checked against pinned JLOAD.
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
    cmp word [ebp+28],1
    jne .bad
    movzx eax,word [ebp+60]
    shl eax,4
    movzx edx,word [ebp]
    cmp edx,0xffe8
    ja .bad
    add eax,edx
    cmp eax,0x500
    jb .bad
    cmp eax,0x9ffe8
    ja .bad
    mov edx,[ebp+16]
    cmp edx,4096
    jb .bad
    test edx,4095
    jnz .bad
    push ebp
    push eax
    push edx
    call rehearsal_run
    add esp,8
    pop ebp
    mov [ebp+28],eax
    jmp .done
.bad:
    mov dword [ebp+28],2
.done:
    popfd
    ret
