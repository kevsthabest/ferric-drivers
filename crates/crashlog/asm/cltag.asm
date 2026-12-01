; =============================================================================
; CLTAG.COM - stamp the CRASHLOG context tag (real-mode DOS)
; =============================================================================
; Usage: CLTAG <text>     (up to 16 characters; zero-padded)
; Test BATs stamp a run ID before each rung so a fault record names
; the run that produced it. The tag lives in the recorder JLM and is
; copied into every record at fault time.
; =============================================================================

cpu 386
bits 16
org 0x0100

JLM_DEVICE_ID   equ 0xFD07

start:
    cld
    ; Find the recorder's V86 API entry.
    mov ax, 0x1684
    mov bx, JLM_DEVICE_ID
    int 0x2F
    mov ax, es
    test ax, ax
    jz .nojlm
    mov [entry], di
    mov [entry + 2], es
    push cs
    pop es

    ; Copy the tag text: skip leading spaces, take up to 16 bytes,
    ; stop at the CR that ends the PSP command tail.
    mov si, 0x81
.skip:
    lodsb
    cmp al, ' '
    je .skip
    dec si
    mov di, tagbuf
    xor cx, cx
.copy:
    lodsb
    cmp al, 0x0D
    je .done
    cmp cx, 16
    jae .done
    stosb
    inc cx
    jmp .copy
.done:
    mov si, tagbuf
    mov ax, 4                       ; VERB_SETTAG
    call far [entry]
    test ax, ax
    jnz .refused
    mov dx, msg_ok
    mov ah, 0x09
    int 0x21
    mov ax, 0x4C00
    int 0x21
.refused:
    mov dx, msg_refused
    jmp .err
.nojlm:
    mov dx, msg_nojlm
.err:
    mov ah, 0x09
    int 0x21
    mov ax, 0x4C01
    int 0x21

entry:      dd 0
tagbuf:     times 16 db 0
msg_ok:     db "CLTAG: tag set", 13, 10, "$"
msg_refused: db "CLTAG: JLM refused SETTAG", 13, 10, "$"
msg_nojlm:  db "CLTAG: CRASHLOG.JLM not loaded", 13, 10, "$"
