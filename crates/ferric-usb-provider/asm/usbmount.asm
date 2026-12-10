; SPDX-License-Identifier: GPL-2.0-only
; Read-only mount dispatcher. Only executes fixed sibling DOS programs,
; never a shell, and never a path assembled from command-line text.
cpu 386
bits 16
org 0x100
start:
    push cs
    pop ds
    cli
    mov sp,stack_end
    sti
    cld
    push cs
    pop es
    mov bx,(stack_end-$$+0x100+15) >> 4
    mov ah,0x4a
    int 0x21
    jc ioerr
    movzx cx,byte [0x80]
    cmp cx,127
    ja usage
    mov si,0x81
.leading:
    test cx,cx
    jz usage
    lodsb
    dec cx
    cmp al,' '
    je .leading
    and al,0xdf
    sub al,'A'
    cmp al,2
    jb usage
    cmp al,25
    ja usage
    mov [drive],al
    test cx,cx
    jz usage
    cmp byte [si],':'
    jne usage
    inc si
    dec cx
    test cx,cx
    jz usage
    cmp byte [si],' '
    jne usage
.space:
    test cx,cx
    jz usage
    cmp byte [si],' '
    jne .digit
    inc si
    dec cx
    jmp .space
.digit:
    xor bx,bx
.number:
    jcxz .number_done
    lodsb
    dec cx
    cmp al,' '
    je .trailing
    sub al,'0'
    cmp al,9
    ja usage
    movzx ax,al
    imul bx,10
    add bx,ax
    cmp bx,128
    ja usage
    jmp .number
.trailing:
    jcxz .number_done
    lodsb
    dec cx
    cmp al,' '
    jne usage
    jmp .trailing
.number_done:
    test bx,bx
    jz usage
    mov [slot],bl

    ; Same qualified FreeDOS layout as the two redirectors.
    mov ax,0x3000
    int 0x21
    cmp bx,0xfd2e
    jne kernelerr
    mov ax,0x3306
    int 0x21
    cmp bx,0x0a07
    jne kernelerr
    mov ah,0x52
    int 0x21
    movzx ax,byte [drive]
    cmp al,[es:bx+0x21]
    jae lettererr
    cmp byte [es:bx+0x21],26
    ja kernelerr
    imul ax,88
    les di,[es:bx+0x16]
    add di,ax
    jc kernelerr
    cmp di,0xffa8
    ja kernelerr
    cmp word [es:di+67],0
    jne lettererr

    xor di,di
    mov es,di
    mov ax,0x1684
    mov bx,0xfd0c
    int 0x2f
    mov [provider],di
    mov [provider+2],es
    mov ax,es
    or ax,di
    jz providererr
    xor ax,ax
    call provider_call
    jc providererr
    cmp ax,1
    jne providererr
    cmp bx,0xfd0c
    jne providererr
    cmp cx,0x4641
    jne providererr
    cmp dx,0x4e42
    jne providererr

    xor dx,dx
    movzx bx,byte [slot]
    mov ax,0x68
    call provider_call
    cmp ax,1
    je fat
    cmp ax,2
    je .exfat
    cmp ax,3
    jne volumeerr
    mov dx, ntfs_command
    jmp redirect
.exfat:
    mov dx, exfat_command
redirect:
    mov di,tail+1
    mov al,' '
    stosb
    mov al,[drive]
    add al,'A'
    stosb
    mov al,':'
    stosb
    mov al,' '
    stosb
    push dx
    movzx ax,byte [slot]
    xor cx,cx
    mov bx,10
.digits:
    xor dx,dx
    div bx
    push dx
    inc cx
    test ax,ax
    jnz .digits
.emit:
    pop ax
    add al,'0'
    stosb
    loop .emit
    pop dx
    mov ax,di
    sub ax,tail+1
    mov [tail],al
    mov al,13
    stosb
    call exec_child
    jc ioerr
    test al,al
    jnz mounterr
    jmp success

fat:
    mov bh,[slot]
    mov bl,[drive]
    mov [key],bx
    xor dx,dx
    mov ax,0x69
    call provider_call
    cmp ax,1
    jne volumeerr
    mov si,fat_args
    mov di,tail+1
    mov cx,fat_args_end-fat_args
    rep movsb
    mov byte [tail],fat_args_end-fat_args-1
    mov al,[drive]
    add al,'A'
    mov [tail+4],al
    mov dx,devload
    call exec_child
    pushf
    push ax
    mov bx,[key]
    xor dx,dx
    mov ax,0x6a
    call provider_call
    pop ax
    popf
    jc ioerr
    dec al
    cmp al,[drive]
    jne mounterr
    jmp success

provider_call:
    call far [provider]
    push cs
    pop ds
    push cs
    pop es
    ret

exec_child:
    push ds
    pop es
    mov [param+4],cs
    mov [param+8],cs
    mov [param+12],cs
    mov bx,param
    mov ax,0x4b00
    int 0x21
    push cs
    pop ds
    push cs
    pop es
    jc .failed
    mov ah,0x4d
    int 0x21
    clc
.failed:
    ret

usage:       mov dx,msg_usage
             mov al,1
             jmp output
kernelerr:   mov dx,msg_kernel
             mov al,2
             jmp output
lettererr:   mov dx,msg_letter
             mov al,3
             jmp output
providererr: mov dx,msg_provider
             mov al,4
             jmp output
volumeerr:   mov dx,msg_volume
             mov al,5
             jmp output
ioerr:       mov dx,msg_io
             mov al,6
             jmp output
mounterr:    mov dx,msg_mount
             mov al,7
             jmp output
success:     mov dx,msg_ok
             xor al,al
output:
    push ax
    mov ah,9
    int 0x21
    pop ax
    mov ah,0x4c
    int 0x21

%ifdef NATIVE_EXFAT_WRITER
ntfs_command:  db 'NXREDIR.COM',0
exfat_command: db 'EXNWRDIR.COM',0
%else
ntfs_command:  db 'NREDIR.COM',0
exfat_command: db 'EREDIR.COM',0
%endif
devload:       db 'DEVLOAD.COM',0
%ifdef NATIVE_FAT_WRITER
fat_args:      db ' /DC NECWRT.SYS',13
%else
fat_args:      db ' /DC NECFAT.SYS',13
%endif
fat_args_end:
provider: dd 0
drive: db 0
slot: db 0
key: dw 0
param: dw 0,tail,0,0x5c,0,0x6c,0
tail: times 32 db 0
msg_usage:    db 'Usage: USBMOUNT C: 1 (free letter and partition slot)',13,10,'$'
msg_kernel:   db 'USBMOUNT: FreeDOS 2046 FAT32 required',13,10,'$'
msg_letter:   db 'USBMOUNT: requested drive is unavailable',13,10,'$'
msg_provider: db 'USBMOUNT: guarded FAT-capable provider is not ready',13,10,'$'
msg_volume:   db 'USBMOUNT: partition is absent, unsupported, or not ready',13,10,'$'
msg_io:       db 'USBMOUNT: cannot start the required mount program',13,10,'$'
msg_mount:    db 'USBMOUNT: mount did not claim the requested drive',13,10,'$'
%ifdef NATIVE_FAT_WRITER
msg_ok:       db 'USBMOUNT: drive mounted; write access depends on the media pin',13,10,'$'
%else
msg_ok:       db 'USBMOUNT: read-only drive mounted',13,10,'$'
%endif
align 16
times 1024 db 0
stack_end:
