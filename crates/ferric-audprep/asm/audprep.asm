; AUDPREP.JLM: one-shot ALi setup, not a playback or DMA provider.
cpu 386
bits 32
%define DEV_AUDPREP 0xfd0b
%define DEV_FERRIC 0xfd01
%define CLIENT_EDI 0
%define CLIENT_EBX 16
%define CLIENT_EAX 28
%define CLIENT_EFLAGS 48
%define CLIENT_ES 60

%macro VMMCall 1
    int 20h
    dw %1,1
%endmacro
extern audprep_start, audprep_status, audprep_can_unload
section .data align=16
align 16
    times 8192 db 0
stack_top:
global _ddb
_ddb:
    dd 0
    dw 0100h, DEV_AUDPREP
    db 1, 0
    dw 0
    db "AUDPREP "
    dd 80000000h, control, dispatch
    dd 0,0,0,0,0,0
    dd 0,0,80,0,0,0
section .text align=4
control:
    clc
    ret
dispatch:
    pushfd
    cli
    cld
    VMMCall 13
    and dword [ebp+CLIENT_EFLAGS],~1
    movzx eax,word [ebp+CLIENT_EAX]
    test eax,eax
    jz .ping
    cmp eax,002Bh
    je .start
    cmp eax,0022h
    jne .bad
    movzx ecx,word [ebp+CLIENT_EDI]
    cmp ecx,10000h-40
    ja .bad
    movzx eax,word [ebp+CLIENT_ES]
    shl eax,4
    add eax,ecx
    cmp eax,500h
    jb .bad
    cmp eax,0a0000h-40
    ja .bad
    mov edx,esp
    mov esp,stack_top
    push edx
    push eax
    call audprep_status
    add esp,4
    pop esp
    jmp .done
.start:
    mov edx,esp
    mov esp,stack_top
    push edx
    call audprep_start
    pop esp
    jmp .done
.ping:
    mov word [ebp+CLIENT_EBX],DEV_AUDPREP
    mov eax,1
    jmp .done
.bad:
    or dword [ebp+CLIENT_EFLAGS],1
    mov eax,8
.done:
    mov [ebp+CLIENT_EAX],eax
    popfd
    ret

global DllMain
DllMain:
    mov eax,[esp+8]
    test eax,eax
    jz .detach
    cmp eax,1
    jne .success
    push edi
    xor edi,edi
    mov eax,DEV_FERRIC
    VMMCall 48               ; Get_DDB
    pop edi
    test ecx,ecx
    jnz .fail
.success:
    mov eax,1
    ret 12
.detach:
    pushfd
    cli
    call audprep_can_unload
    popfd
    ret 12
.fail:
    xor eax,eax
    ret 12
