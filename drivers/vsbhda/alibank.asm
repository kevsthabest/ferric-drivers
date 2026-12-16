; SPDX-License-Identifier: GPL-2.0-only
; ALIBANK [1|2] -- request a preloaded bank between games; default: status.
bits 16
org 100h
        cld
        mov si,81h
.next:  lodsb
        cmp al,' '
        je .next
        cmp al,13
        je .detect
        cmp al,'1'
        jb usage
        cmp al,'2'
        ja usage
        mov bl,al
.tail:  lodsb
        cmp al,' '
        je .tail
        cmp al,13
        jne usage
        mov [choice],bl
.detect:
        mov al,0c8h
        call regread
        cmp al,'F'
        jne missing
        mov al,0c9h
        call regread
        cmp al,'B'
        jne missing
        mov al,0cah
        call regread
        cmp al,1
        jne missing
        mov al,0cbh
        call regread
        cmp al,0ffh
        je fault
        cmp al,80h
        je pending
        mov bl,[choice]
        test bl,bl
        jz show
        sub bl,'0'
        cmp al,bl
        je show
        mov bh,bl
        mov dx,224h
        mov al,0cch
        out dx,al
        inc dx
        mov al,46h
        out dx,al
        dec dx
        mov al,0cdh
        out dx,al
        inc dx
        mov al,42h
        out dx,al
        dec dx
        mov al,0ceh
        out dx,al
        inc dx
        mov al,bh
        add al,10h
        out dx,al
        mov cx,0
.wait:  mov al,0cbh
        call regread
        cmp al,bh
        je show
        cmp al,0ffh
        je fault
        loop .wait
pending:mov dx,msg_pending
        jmp fail
missing:mov dx,msg_missing
        jmp fail
fault:  mov dx,msg_fault
        jmp fail
usage:  mov dx,msg_usage
        jmp fail_print
show:   cmp al,1
        jb fault
        cmp al,2
        ja fault
        add al,'0'
        mov [slot],al
        call restore
        mov dx,msg_slot
        mov ah,9
        int 21h
        mov ax,4c00h
        int 21h
fail:   push dx
        call restore
        pop dx
fail_print: mov ah,9
        int 21h
        mov ax,4c01h
        int 21h
restore:mov dx,224h
        mov al,22h
        out dx,al
        ret
regread:mov dx,224h
        out dx,al
        inc dx
        in al,dx
        ret
choice  db 0
msg_slot db 'ALIBANK: active slot '
slot    db '0',13,10,'$'
msg_missing db 'ALIBANK: no paired bank at 220h',13,10,'$'
msg_pending db 'ALIBANK: switch not confirmed; check status before starting a game',13,10,'$'
msg_fault db 'ALIBANK: MIDI bank switch refused; keep both banks resident',13,10,'$'
msg_usage db 'Usage: ALIBANK [1|2] (between games)',13,10,'$'
