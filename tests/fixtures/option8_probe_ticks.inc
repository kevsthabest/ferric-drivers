; Test-only timing hooks. No DOS/BIOS services until both samples exist.
%macro OPT8_SAMPLE 1
    push eax
    push es
    mov ax, 0x0040
    mov es, ax
    mov eax, [es:0x006c]
    mov [cs:%1], eax
    pop es
    pop eax
%endmacro

%macro OPT8_BEGIN 0
    OPT8_SAMPLE opt8_start
%endmacro

%macro OPT8_END 0
    OPT8_SAMPLE opt8_finish
    call opt8_emit
    jnc %%written
    mov ax, 0x4c01
    int 0x21
%%written:
%endmacro

%macro OPT8_STORAGE_AND_EMIT 0
opt8_emit:
    push cs
    pop ds
    mov eax, [opt8_start]
    mov di, opt8_line + 5
    call opt8_hex
    mov eax, [opt8_finish]
    mov di, opt8_line + 14
    call opt8_hex
    mov dx, opt8_line
    mov cx, 24
    mov bx, 1
    mov ah, 0x40
    int 0x21
    jc .failed
    cmp ax, 24
    jne .failed
    clc
    ret
.failed:
    stc
    ret
opt8_hex:
    mov cx, 8
.digit:
    rol eax, 4
    mov dl, al
    and dl, 15
    add dl, '0'
    cmp dl, '9'
    jbe .write
    add dl, 7
.write:
    mov [di], dl
    inc di
    loop .digit
    ret
opt8_start: dd 0
opt8_finish: dd 0
opt8_line: db 'TIM1 00000000 00000000', 13, 10
%endmacro
