; Lookup only: do not call any returned API or load a resident.
bits 16
cpu 386
org 0x100

%macro observe 2
    mov ax,0x1684
    mov bx,%1
    xor di,di
    mov es,di
    push ds
    int 0x2f
    mov ax,es
    or ax,di
    pop ds
    jz %%absent
    mov byte [%2],'1'
    mov byte [seen],1
%%absent:
%endmacro

    push cs
    pop ds
    ; FreeCOM may leave spaces before redirected stdout in the PSP tail.
    ; Accept separators only, never an argument or alternate lookup ID.
    cld
    movzx cx,byte [0x80]
    cmp cx,126
    ja .bad_args
    mov si,0x81
    jcxz .scan
.tail:
    lodsb
    cmp al,' '
    je .next
    cmp al,9
    jne .bad_args
.next:
    loop .tail
.scan:
    observe 0xFD01, f_core
    observe 0xFD07, f_res
    observe 0xFD09, f_cb
    observe 0xFD0A, f_ath
    observe 0xFD0B, f_mem
    cld
    mov bx,1
    mov cx,record_end-record
    mov dx,record
    mov ah,0x40
    int 0x21
    jc .write_failed
    cmp ax,record_end-record
    jne .write_failed
    push cs
    pop ds
    mov al,[seen]
    mov ah,0x4c
    int 0x21
.bad_args:
    mov ax,0x4c02
    int 0x21
.write_failed:
    mov ax,0x4c18
    int 0x21

record db 'DDB1 FD01='
f_core db '0'
       db ' FD07='
f_res  db '0'
       db ' FD09='
f_cb   db '0'
       db ' FD0A='
f_ath  db '0'
       db ' FD0B='
f_mem  db '0',13,10
record_end:
seen db 0
