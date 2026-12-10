; Ordinary real-mode DOS client, unaware of SHRFAT or Jemm. Same as PR #117.
cpu 386
bits 16
org 0x100
%ifdef OLD_OWNER
 push cs
 pop ds
 cld
 mov si,0x81
skip_space:
 lodsb
 cmp al,' '
 je skip_space
 cmp al,'C'
 je check_old
 mov dx,old_handler
 mov ax,0x2533
 int 0x21
 mov dx,(old_end-$$+0x100+15)/16
 mov ax,0x3100
 int 0x21
check_old:
 xor ax,ax
 int 0x33
 cmp ax,0xa533
 jne not_old
 mov dx,old_ok
 mov ah,9
 int 0x21
 mov ax,0x4c00
 int 0x21
not_old:
 mov ax,0x4c09
 int 0x21
old_handler:
 mov ax,0xa533
 iret
old_ok: db 'M33OLD: owner unchanged',13,10,'$'
old_end:
%else
 xor ax,ax
 int 0x33
 cmp ax,0xffff
 jne fail
 cmp bx,3
 jne fail
 mov ax,7
 mov cx,100
 mov dx,329
 int 0x33
 mov ax,8
 mov cx,90
 mov dx,120
 int 0x33
 ; Inverted ranges must not replace a valid application range.
 mov ax,7
 mov cx,400
 mov dx,200
 int 0x33
 mov ax,0x31
 int 0x33
 cmp ax,100
 jne fail
 cmp bx,90
 jne fail
 cmp cx,329
 jne fail
 cmp dx,120
 jne fail
 mov ax,4
 mov cx,320
 mov dx,100
 int 0x33
 mov dx,await
 mov ah,9
 int 0x21
 xor ax,ax
 int 0x1a
 mov [start],dx
poll:
 mov ax,3
 int 0x33
 test bx,1
 jnz sample
 xor ax,ax
 int 0x1a
 sub dx,[start]
 cmp dx,91
 jb poll
 jmp fail
sample:
 cmp cx,329
 jne fail
 cmp dx,93
 jne fail
 mov ax,0x0b
 int 0x33
 cmp cx,13
 jne fail
 cmp dx,-7
 jne fail
 mov ax,0x0b
 int 0x33
 or cx,dx
 jnz fail
 mov ax,4
 mov cx,0
 mov dx,1000
 int 0x33
 mov ax,3
 int 0x33
 cmp cx,100
 jne fail
 cmp dx,120
 jne fail
 ; Verify the release is delivered, not left stuck as a held click.
 test bx,1
 jz fail
 mov dx,await_release
 mov ah,9
 int 0x21
 xor ax,ax
 int 0x1a
 mov [start],dx
poll_release:
 mov ax,3
 int 0x33
 test bx,1
 jz released
 xor ax,ax
 int 0x1a
 sub dx,[start]
 cmp dx,91
 jb poll_release
 jmp fail
released:
 cmp cx,100
 jne fail
 cmp dx,120
 jne fail
 mov ax,0x0b
 int 0x33
 or cx,dx
 jnz fail
 mov dx,release_proof
 mov ah,9
 int 0x21
 mov dx,proof
 mov ah,9
 int 0x21
 mov ax,0x4c00
 int 0x21
fail:
 mov dx,bad
 mov ah,9
 int 0x21
 mov ax,0x4c08
 int 0x21
start: dw 0
await: db 'M33TEST: awaiting',13,10,'$'
await_release: db 'M33TEST: release awaiting',13,10,'$'
release_proof: db 'M33TEST: release=verified',13,10,'$'
proof: db 'M33TEST: button=1 relative=13,-7 cleared=1 range=verified',13,10,'$'
bad: db 'M33TEST: FAIL',13,10,'$'

%endif
