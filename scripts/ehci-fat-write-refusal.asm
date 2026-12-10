; QEMU only. Verify USBRO rejects even an absolute write to the disposable C:.
; Use an exact readback as the input (do not attempt to change any bytes).
cpu 386
bits 16
org 0x100

    push cs
    pop ds
    mov ax,0x2524
    mov dx,critical
    int 0x21
    mov ax,2                   ; C:
    mov cx,1
    xor dx,dx                  ; sector zero
    mov bx,sector
    int 0x25
    pop dx                     ; INT 25/26 leave original FLAGS on stack
    jc .bad
    mov ax,2
    mov cx,1
    xor dx,dx
    mov bx,sector
    int 0x26
    pop dx
    jnc .bad
    test al,al                 ; DOS absolute-write code 00: write protected
    jnz .bad
    mov dx,ok
    mov ah,9
    int 0x21
    mov ax,0x4c00
    int 0x21
.bad:
    mov ax,0x4c01
    int 0x21

critical:
    mov al,3                   ; fail; no operator prompt
    iret
ok: db 'DOS-C-WRITE-PROTECTED',13,10,'$'
sector: times 512 db 0
