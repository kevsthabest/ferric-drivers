; SPDX-License-Identifier: GPL-2.0-only
bits 16
org 100h

%ifdef PAIR_SLOT31
  %define RIGHT_SLOT 31
  %define VOICE_COUNT 32
  %define FREQ 09f2h
%else
  %define RIGHT_SLOT 1
  %define VOICE_COUNT 14
  %define FREQ 045ah
%endif

%macro reg 2
    mov dx,343h
    mov al,%1
    out dx,al
    inc dx
    mov ax,%2
    out dx,ax
%endmacro
%macro select 1
    mov dx,342h
    mov al,%1
    out dx,al
%endmacro
%macro begin_voice 4
    select %1
    reg 1,FREQ                ; ~1 source sample/frame at the programmed rate
    reg 2,0
    reg 3,((%2 << 9) & 0xffff)
    reg 2,(%2 >> 7)
    reg 4,((%3) >> 7)
    reg 5,(((%3) << 9) & 0xffff)
    reg 0ah,(%2 >> 7)
    reg 0bh,((%2 << 9) & 0xffff)
    reg 0ch,(%4 << 8)
    reg 09h,0fff0h
    reg 00h,0800h             ; loop within exact admitted sample extent
%endmacro

    reg 4ch,0000h
    reg 4ch,0100h
    reg 4ch,0300h
    reg 0eh,((VOICE_COUNT - 1) << 8)
    mov si,tone0
    xor bx,bx
    call upload
    mov si,tone1
    mov bx,256
    call upload
    begin_voice 0,0,192,0
    begin_voice RIGHT_SLOT,256,448,15
    mov dx,both_msg
    call print
    call wait_phase
    select RIGHT_SLOT
    reg 00h,0300h
    mov dx,left_msg
    call print
    call wait_phase
    select 0
    reg 00h,0300h
    mov dx,stop_msg
    call print
    call wait_phase
    mov ax,4c00h
    int 21h

upload:
    mov cx,192
.next:
    reg 43h,bx
    reg 44h,0
    mov dx,347h
    lodsb
    out dx,al
    inc bx
    loop .next
    ret

wait_phase:
    mov ah,0
    int 1ah
    mov bx,dx
.next:
    mov ah,0
    int 1ah
    sub dx,bx
    cmp dx,12
    jb .next
    ret

print:
    mov ah,9
    int 21h
    ret

both_msg db 'GF1PAIR: both voices',13,10,'$'
left_msg db 'GF1PAIR: left only',13,10,'$'
stop_msg db 'GF1PAIR: both stopped',13,10,'$'
tone0:
%rep 2
    times 48 db 32
    times 48 db -32
%endrep
tone1:
%rep 3
    times 32 db 32
    times 32 db -32
%endrep
