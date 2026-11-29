; MCBCHECK.COM: conventional memory chain diagnostic, no MCB writes.
; DOS 3+ list of lists (INT 21h AH=52h), first MCB at ES:[BX-2].
; Run from a clean text-mode DOS prompt. UMB transitions are inconclusive.
cpu 386
bits 16
org 100h

start:
    push cs
    pop ds
    mov ah, 52h
    int 21h
    mov ax, [es:bx-2]
    mov [first], ax
    int 12h
    shl ax, 6
    cmp ax, 0A000h
    jbe .limit_ok
    mov ax, 0A000h
.limit_ok:
    mov [limit], ax
    mov ax, [first]
    mov cx, 0A000h
.scan:
    mov [current], ax
    cmp ax, 0050h
    jb corrupt
    cmp ax, [limit]
    jae inconclusive
    mov es, ax
    mov dl, [es:0]
    cmp dl, 'M'
    je .type_ok
    cmp dl, 'Z'
    jne corrupt
.type_ok:
    mov bx, [es:3]
    add ax, bx
    jc corrupt
    inc ax
    jz corrupt
    cmp ax, [limit]
    ja inconclusive
    cmp dl, 'Z'
    je good
    cmp ax, [limit]
    jae inconclusive
    loop .scan
    jmp corrupt
good:
    mov si, msg_good
    xor bl, bl
    jmp report
corrupt:
    mov si, msg_bad
    mov bl, 1
    jmp report
inconclusive:
    mov si, msg_unknown
    mov bl, 2
report:
    mov [exit_code], bl
    call puts
    mov ax, [current]
    call hexword
    mov si, newline
    call puts
    mov al, [exit_code]
    mov ah, 4Ch
    int 21h

; BIOS output avoids DOS printing while investigating a damaged arena.
puts:
    lodsb
    test al, al
    jz .done
    call emit
    jmp puts
.done:
    ret
emit:
    pusha
    mov ah, 0Eh
    xor bh, bh
    mov bl, 7
    int 10h
    popa
    ret
hexword:
    mov cx, 4
.next:
    rol ax, 4
    push ax
    and al, 0Fh
    add al, '0'
    cmp al, '9'
    jbe .digit
    add al, 7
.digit:
    call emit
    pop ax
    loop .next
    ret

first dw 0
current dw 0
limit dw 0
exit_code db 0
msg_good db 'MCBCHECK: conventional chain OK; last MCB=',0
msg_bad db 'MCBCHECK: invalid chain; MCB=',0
msg_unknown db 'MCBCHECK: outside conventional memory; inconclusive at MCB=',0
newline db 13,10,0
