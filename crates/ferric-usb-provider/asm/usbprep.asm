; Unstarted OHCI prepare/release only. Keep the DOS arena on an unknown return.
cpu 386
bits 16
org 0x100
%ifdef USB_EHCI_RUN
 ; Reuse the fixed 512-byte fixture check and resident-on-return path.
%define USB_EMU 1
%ifndef USB_EHCI_MOUNT
%define USB_EMU_READ 1
%endif
%endif
%ifdef USB_EMU
%ifdef USB_EMU_READ
%define VERB 4
%else
%ifdef USB_EMU_MOUNT
%define VERB 5
%else
%define VERB 3
%endif
%endif
%define MARKER 0x5545
%ifdef USB_EHCI_RUN
%undef VERB
%undef MARKER
%ifdef USB_EHCI_MOUNT
%define VERB 9
%define MARKER 0x454A
%else
%define VERB 8
%define MARKER 0x4549
%endif
%endif
%elifdef USB_EHCI
%define VERB 7
%define MARKER 0x4548
%else
%define VERB 2
%define MARKER 0x5550
%endif
%ifdef USB_EHCI_COEXIST
%define USB_DDB 0xfd0e
%else
%define USB_DDB 0xfd0c
%endif
 cld
 push cs
 pop ds
 mov ax,0x1684
 mov bx,USB_DDB
 xor di,di
 mov es,di
 int 0x2f
 push cs
 pop ds
 mov ax,es
 or ax,di
 jz .missing
 mov [entry],di
 mov [entry+2],es
 xor ax,ax
 call far [entry]
 jc .refuse
 cmp ax,1
 jne .refuse
 cmp bx,USB_DDB
 jne .refuse
 mov bx,cs
 add bx,((arena-$$)+0x100)/16
 jc .refuse
 mov ax,VERB
 call far [entry]
 pushf
 push cs
 pop ds
 popf
 jc .retain
 cmp dx,MARKER
 jne .retain
%ifdef USB_EMU
 mov [classes],cl
 test al,al
%ifdef USB_EMU_READ
 jz .check_read
%else
 jz .keep_success
%endif
 cmp al,5
 ja .retain
%else
 cmp ax,5
 ja .retain
%endif
 jmp .exit
.missing:
 mov ax,9
 jmp .exit
.refuse:
 mov ax,5
 jmp .exit
%ifdef USB_EMU_READ
.check_read:
 ; Validate every returned byte after the fixture stops. The comparison
 ; buffer is private to this .COM and never published to OHCI.
 push ax
 push cs
 pop es
 mov si,arena+16384-512
 mov di,expected_sector
 mov cx,512
 cld
 repe cmpsb
 pop ax
 je .keep_success
 mov ax,8
 jmp .keep_success
%endif
.retain:
%ifdef USB_EMU
 mov ax,7
.keep_success:
 push ax
 call report
 mov dx,((program_end-$$)+0x100+15)/16
 pop ax
 mov ah,0x31
%else
 mov al,7
 call report
 mov dx,((program_end-$$)+0x100+15)/16
 mov ax,0x3107
%endif
 int 0x21
.exit:
 push ax
 call report
 pop ax
 mov ah,0x4c
 int 0x21
report:
 push ax
 mov dx,msg
 mov ah,9
 int 0x21
 pop ax
 mov dl,al
 add dl,'0'
%ifdef USB_EMU
 push ax
%endif
 mov ah,2
 int 0x21
%ifdef USB_EMU
 pop ax
 test al,al
 jnz .eol
%ifdef USB_EHCI_MOUNT
 jmp .eol
%elifdef USB_EHCI_RUN
 mov dx,verified_msg
 mov ah,9
 int 0x21
%else
 mov [count],ah
 mov dx,dev_msg
 mov ah,9
 int 0x21
 mov dl,[count]
 shr dl,4
 call hex
 mov dl,[count]
 and dl,15
 call hex
 mov dx,classes_msg
 mov ah,9
 int 0x21
 mov dl,[classes]
 shr dl,4
 call hex
 mov dl,[classes]
 and dl,15
 call hex
%ifdef USB_EMU_READ
 mov dx,verified_msg
 mov ah,9
 int 0x21
%endif
%endif
.eol:
%endif
 mov dx,crlf
 mov ah,9
 int 0x21
 ret
entry: dd 0
%ifdef USB_EMU
hex:
 add dl,'0'
 cmp dl,'9'
 jbe .print
 add dl,7
.print:
 mov ah,2
 int 0x21
 ret
count: db 0
classes: db 0
dev_msg: db ' devices=','$'
classes_msg: db ' classes=','$'
%ifdef USB_EMU_READ
%ifdef USB_EHCI_RUN
msg: db 'EHCSECT: status=','$'
%else
msg: db 'USBREAD: status=','$'
%endif
verified_msg: db ' sector=7 bytes=512 verified','$'
expected_sector:
%assign idx 0
%rep 512
 db (((idx * 17 + 3) ^ (idx >> 3)) & 255)
%assign idx idx+1
%endrep
%else
%ifdef USB_EHCI_MOUNT
%ifdef USB_EHCI_COEXIST
%ifdef USB_EHCI_SHARED
msg: db 'SHRFAT: status=','$'
%else
msg: db 'MIXFAT: status=','$'
%endif
%else
msg: db 'EHCFAT: status=','$'
%endif
%elifdef USB_EMU_MOUNT
msg: db 'USBFAT: status=','$'
%else
msg: db 'USBRUN: status=','$'
%endif
%endif
%elifdef USB_EHCI
msg: db 'EHCPREP: status=','$'
%else
msg: db 'USBPREP: status=','$'
%endif
crlf: db 13,10,'$'
align 16, db 0
%ifdef USB_EHCI_SHARED
arena: times (3 * 16384) db 0
%else
arena: times 16384 db 0
%endif
program_end:
