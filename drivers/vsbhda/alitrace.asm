; SPDX-License-Identifier: GPL-2.0-only
; Read the optional /FALITRACE report through the emulated mixer at 220h.
; No physical ALi port, IRQ, codec, or DMA write. Run at the DOS prompt
; outside a game with VSBHDA resident, never while a game owns the mixer.
bits 16
org 100h

        cld
        push cs
        pop ds
        mov di, report
        mov dx, 224h
        mov bl, 0e0h
        mov cx, 18
.read:
        mov al, bl
        out dx, al
        inc dx
        in al, dx
        dec dx
        mov [di], al
        inc di
        inc bl
        loop .read
        mov al, 22h             ; select ordinary master volume again
        out dx, al              ; do not write the selected register
        cmp word [report], 4146h
        jne .missing
        cmp byte [report + 2], 1
        jne .missing
        mov dx, prefix
        mov ah, 09h
        int 21h
        mov si, report + 3
        mov cx, 15
.print:
        lodsb
        push ax
        shr al, 1
        shr al, 1
        shr al, 1
        shr al, 1
        call digit
        pop ax
        and al, 0fh
        call digit
        mov dl, ' '
        mov ah, 02h
        int 21h
        loop .print
        mov dx, newline
        mov ah, 09h
        int 21h
        mov ax, 4c00h
        int 21h
.missing:
        mov dx, missing
        mov ah, 09h
        int 21h
        mov ax, 4c01h
        int 21h
digit:
        add al, '0'
        cmp al, '9'
        jbe .char
        add al, 'A'-'9'-1
.char:
        mov dl, al
        mov ah, 02h
        int 21h
        ret

prefix  db 'ALITRACE v1: $'
newline db 13, 10, '$'
missing db 'ALITRACE: no report at 220h (use /FALITRACE with native VSBHDA)',13,10,'$'
report  times 18 db 0
