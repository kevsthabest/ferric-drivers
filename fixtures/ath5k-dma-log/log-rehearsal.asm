; FDCLOG.COM: file-fed scratch writer for the isolated FreeDOS/QEMU rehearsal.
; No hardware, resident driver, or general path/command inputs.
bits 16
cpu 386
org 0x100
    push cs
    pop ds
    cmp byte [0x80], 0
    jne .bad_input
    mov ax, 0x3d00
    mov dx, input_path
    int 0x21
    jc .bad_input
    mov [input], ax
    ; Never truncate, overwrite, seek, or delete a previous receipt.
    mov ah, 0x5b
    xor cx, cx
    mov dx, output_path
    int 0x21
    jc .create_error
    mov [output], ax
.next:
    mov bx, [input]
    mov cx, 76
    mov dx, record
    mov ah, 0x3f
    int 0x21
    jc .bad_input
    cmp ax, 76
    jne .bad_input
    cmp dword [record], 'FDC1'
    jne .bad_input
    mov al, [seq]
    cmp [record+4], al
    jne .bad_input
    cmp [record+5], al
    jne .bad_input
    cmp word [record+6], 0
    jne .bad_input
    ; Require EOF before writing the last record. Oversized input cannot
    ; leave behind a complete, apparently valid log.
    cmp byte [seq], 10
    jne .write
    mov bx, [input]
    mov cx, 1
    mov dx, extra
    mov ah, 0x3f
    int 0x21
    jc .bad_input
    test ax, ax
    jnz .bad_input
.write:
    mov bx, [output]
    mov cx, 76
    mov dx, record
    mov ah, 0x40
    int 0x21
    jc .write_error
    cmp ax, 76
    jne .write_error
%ifdef TEST_COMMIT_FAILURE
    ; Negative rehearsal only: simulate a backend refusal before commit.
    cmp byte [seq], 4
    je .commit_error
%endif
    mov bx, [output]
    mov ah, 0x68
    int 0x21
    jc .commit_error
    inc byte [seq]
    cmp byte [seq], 11
    jb .next
    xor al, al
    jmp .close
.bad_input:
    mov al, 20
    jmp .close
.create_error:
    mov al, 21
    jmp .close
.write_error:
    mov al, 22
    jmp .close
.commit_error:
    mov al, 23
.close:
    mov [status], al
    mov bx, [output]
    call close_handle
    mov bx, [input]
    call close_handle
    mov al, [status]
    mov ah, 0x4c
    int 0x21

close_handle:
    cmp bx, 0xffff
    je .done
    mov ah, 0x3e
    int 0x21
    jnc .done
    cmp byte [status], 0
    jne .done
    mov byte [status], 24
.done:
    ret

input_path db 'FDCIN.BIN',0
output_path db 'FDCLOG.BIN',0
input dw 0xffff
output dw 0xffff
seq db 1
status db 0
extra db 0
record times 76 db 0
