 ; Disposable emulator fixture only. No packet signature.
bits 16
org 100h
    cmp byte [80h],0
    jne verify
    mov [owner],cs
    mov dx,handler
    mov ax,2560h
    int 21h
    mov dx,(last-$$+100h+15)/16
    mov ax,3100h
    int 21h
handler:
    iret
    db 'ETH-TEST'
owner: dw 0
last:
verify:
    mov ax,3560h
    int 21h
    cmp bx,handler
    jne done
    mov ax,es
    cmp ax,[es:owner]
    jne done
    cmp byte [es:bx],0cfh
    jne done
    mov dx,msg
    mov ah,9
    int 21h
done:
    mov ax,4c00h
    int 21h
msg: db 'OWN60: intact',13,10,'$'
