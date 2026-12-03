; DOS guest test for the synthetic JLM. The IRQ0 hook re-enters the
; production V86 dispatch while Yield is servicing a real virtual IRQ.
cpu 386
bits 16
org 100h
    push cs
    pop ds
    mov ax,1684h
    mov bx,0fd09h
    xor di,di
    mov es,di
    int 2fh
    mov [entry],di
    mov [entry+2],es
    mov ax,es
    or ax,di
    jz .fail
    call ping
    jc .fail
    cmp ax,1
    jne .fail
    cmp bx,0fd09h
    jne .fail

    ; Do not send a start request to a production provider if invoked
    ; outside the fixture. Function 8 is a read-only probe.
    mov ax,8
    call far [entry]
    jc .fail
    cmp ax,0cbf1h
    jne .fail
    mov ax,3508h
    int 21h
    mov [old_irq],bx
    mov [old_irq+2],es
    mov ax,2508h
    mov dx,irq
    int 21h

    cli
    mov ax,0bh
    xor bx,bx
    call far [entry]
    pushf
    sti
    pop dx
    test dx,1
    jnz .restore
    cmp ax,2                    ; blocked when the caller's IF is clear
    jne .restore
    mov byte [nested_refused],0 ; count only reentry in the IF-enabled test
    mov ax,0bh
    xor bx,bx
    call far [entry]
    jc .restore
    test ax,ax                  ; mock callback saw a BIOS tick before return
    jnz .restore
    cmp byte [nested_refused],1
    jne .restore
    call ping                   ; after Yield, V86 dispatch is available again
    jc .restore
    cmp ax,1
    jne .restore
    cmp bx,0fd09h
    jne .restore
    mov byte [pass],1
.restore:
    push ds
    lds dx,[old_irq]
    mov ax,2508h
    int 21h
    pop ds
    cmp byte [pass],1
    jne .fail
    mov dx,ok_msg
    xor al,al
    jmp .print
.fail:
    mov dx,fail_msg
    mov al,1
.print:
    push ax
    mov ah,9
    int 21h
    pop ax
    mov ah,4ch
    int 21h
ping:
    xor ax,ax
    call far [cs:entry]
    ret
irq:
    pushad
    push ds
    push es
    push fs
    push gs
    call ping
    jnc .chain
    test ax,ax
    jnz .chain
    mov byte [cs:nested_refused],1
.chain:
    pop gs
    pop fs
    pop es
    pop ds
    popad
    jmp far [cs:old_irq]
entry: dd 0
old_irq: dd 0
pass: db 0
nested_refused: db 0
ok_msg: db "CBIRQ: guest IF gate, IRQ0 during Yield and nested refusal passed",13,10,'$'
fail_msg: db "CBIRQ: FAIL",13,10,'$'
