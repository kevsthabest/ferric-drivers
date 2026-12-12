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
%ifdef USB_EMU_MOUSE
%ifdef USB_EMU_MIX
%define VERB 7
%else
%define VERB 6
%endif
%else
%define VERB 3
%endif
%endif
%endif
%ifdef USB_BLOCK_RO
%undef VERB
%define VERB 8
%define MARKER 0x4e42
%elifdef USB_NEC_TAKEOVER
%define MARKER 0x4e54
%elifdef USB_NEC_MIX
%define MARKER 0x4e4d
%else
%define MARKER 0x5545
%endif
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
%elifdef USB_EHCI_NEC
%ifdef USB_NEC_COLD
%define VERB 0x31
%define MARKER 0x4e43
%else
%define VERB 0x30
%endif
%ifdef USB_NEC_COLD
; marker selected above
%elifdef USB_EHCI_SYNTH
%define MARKER 0x4554
%else
%define MARKER 0x4e45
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
start:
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
%ifdef USB_EHCI_NEC
 cmp dx,MARKER
 jne .refuse
%elifdef USB_NEC_MIX
 cmp dx,MARKER
 jne .refuse
%endif
%ifdef USB_DOS_MOUSE_V2
 cmp si,0x4d33
 jne .refuse
%endif
%ifdef USB_EMU_INT33
 ; Own the vector only in a DOS boot with no existing active mouse.
 mov ax,0x3533
 int 0x21
 mov ax,es
 or ax,bx
 jz .int33_available
 cmp byte [es:bx],0xcf
 jne .refuse
.int33_available:
%endif
%ifdef USB_NEC_COLD
 call check_memory
 jc .refuse
 mov cx,0x434d
%endif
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
%ifdef USB_EMU_MOUSE
%ifdef USB_EMU_INT33
 jz .install_mouse
%else
 jz .poll_mouse
%endif
%else
 jz .keep_success
%endif
%endif
 cmp al,5
 ja .retain
%else
%ifdef USB_NEC_COLD
 test ax,ax
 jz .activated
%endif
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
%ifdef USB_EMU_MOUSE
.poll_mouse:
 mov dx,await_msg
 mov ah,9
 int 0x21
 mov ah,0
 int 0x1a
 mov [start_tick],dx
.poll:
 mov ax,0x1c
 call far [entry]
 push cs
 pop ds
 cmp eax,0x0101f90d
 je .mouse_ok
 mov ah,0
 int 0x1a
 sub dx,[start_tick]
 cmp dx,91
 jb .poll
 mov ax,8
 jmp .keep_success
.mouse_ok:
 xor ax,ax
 jmp .keep_success
%endif
%ifdef USB_EMU_INT33
.install_mouse:
 push cs
 pop ds
 mov dx,int33_handler
 mov ax,0x2533
 int 0x21
 xor ax,ax
 jmp .keep_success

%endif
.retain:
%ifdef USB_NEC_COLD
 mov ax,7
.activated:
 push ax
 call report
 mov dx,((program_end-$)+0x100+15)/16
 pop ax
 mov ah,0x31
 int 0x21
%elifdef USB_EMU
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
%ifdef USB_NEC_START
 jz .normal_report
 mov dx,reason_msg
 mov ah,9
 int 0x21
 mov dl,[classes]
 shr dl,4
 call hex
 mov dl,[classes]
 and dl,15
 call hex
 jmp .eol
.normal_report:
%else
 jnz .eol
%endif
%ifdef USB_EHCI_MOUNT
 jmp .eol
%elifdef USB_EHCI_RUN
 mov dx,verified_msg
 mov ah,9
 int 0x21
%elifdef USB_EMU_MOUSE
%ifndef USB_EMU_INT33
 mov dx,proof_msg
 mov ah,9
 int 0x21
%endif
 jmp .eol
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
%ifdef USB_EMU_INT33
; NECBLK adds DOS transitions and cursor support. Other fixtures retain their ABI.
int33_handler:
%ifdef USB_DOS_MOUSE_V2
 cmp ax,0x21
 je .detect
 cmp ax,0x22
 je .diag_bytes
 cmp ax,1
 je .show
 cmp ax,2
 je .hide
 cmp ax,5
 je .press
 cmp ax,6
 je .release
 cmp ax,0x0a
 je .text_shape
 cmp ax,0x0c
 je .callback
 cmp ax,0x14
 je .swap_callback
%endif
 cmp ax,0
 je .detect
 cmp ax,3
 je .status
 cmp ax,4
 je .position
 cmp ax,7
 je .horizontal
 cmp ax,8
 je .vertical
 cmp ax,0x0b
 je .mickeys
 cmp ax,0x31
 je .bounds
 iret
.detect:
 push ds
 push cs
 pop ds
%ifdef USB_DOS_MOUSE_V2
 ; A prior DOS client's callback may no longer point to live code.
 ; Disable it before draining queued reports, then clear the counters.
 mov word [callback_mask],0
%endif
 call int33_collect
%ifdef USB_DOS_MOUSE_V2
 call mouse_reset
%endif
 mov word [mickey_x],0
 mov word [mickey_y],0
 mov word [min_x],0
 mov word [min_y],0
 mov word [max_x],639
 mov word [max_y],199
 mov word [mouse_x],320
 mov word [mouse_y],100
 pop ds
 mov ax,0xffff
 mov bx,3
 iret
.bounds:
 push ds
 push cs
 pop ds
 mov ax,[min_x]
 mov bx,[min_y]
 mov cx,[max_x]
 mov dx,[max_y]
 pop ds
 iret
.position:
 push ds
 push cs
 pop ds
 call int33_collect
 mov [mouse_x],cx
 mov [mouse_y],dx
 call int33_clamp
%ifdef USB_DOS_MOUSE_V2
 call cursor_refresh
%endif
 pop ds
 iret
.horizontal:
 push ds
 push cs
 pop ds
 cmp cx,dx
 jg .preserve
 mov [min_x],cx
 mov [max_x],dx
 jmp .range_set
.vertical:
 push ds
 push cs
 pop ds
 cmp cx,dx
 jg .preserve
 mov [min_y],cx
 mov [max_y],dx
.range_set:
 call int33_clamp
%ifdef USB_DOS_MOUSE_V2
 call cursor_refresh
%endif
.preserve:
 pop ds
 iret
.status:
 push ds
 push cs
 pop ds
 call int33_collect
 mov bx,[button_state]
 mov cx,[mouse_x]
 mov dx,[mouse_y]
 pop ds
 iret
.mickeys:
 push ds
 push cs
 pop ds
 call int33_collect
 mov cx,[mickey_x]
 mov dx,[mickey_y]
 mov word [mickey_x],0
 mov word [mickey_y],0
 pop ds
 iret
%ifdef USB_DOS_MOUSE_V2
 %include "crates/ferric-usb-provider/asm/dos_mouse.inc"
%endif
int33_collect:
 pushad
 push es
%ifdef USB_DOS_MOUSE_V2
 cmp byte [mouse_busy],0
 jne .busy
 mov byte [mouse_busy],1
 mov bx,1
 mov di,16
.next:
 push di
 xor dx,dx
 mov ax,0x1e
 call far [entry]
 pop di
%else
 mov ax,0x1d
 call far [entry]
%endif
 push cs
 pop ds
 test eax,0x0100_0000
 jz .done
 movsx bx,al
 movsx cx,ah
 add [mickey_x],bx
 add [mickey_y],cx
 ; Add in 32 bits first: signed 16-bit application limits can
 ; include either end point, so do not wrap inside the clamp.
 movsx edx,word [mouse_x]
 movsx esi,bx
 add edx,esi
 movsx esi,word [min_x]
 cmp edx,esi
 jge .x_low
 mov edx,esi
.x_low:
 movsx esi,word [max_x]
 cmp edx,esi
 jle .x_done
 mov edx,esi
.x_done:
 mov [mouse_x],dx
 movsx edx,word [mouse_y]
 movsx esi,cx
 add edx,esi
 movsx esi,word [min_y]
 cmp edx,esi
 jge .y_low
 mov edx,esi
.y_low:
 movsx esi,word [max_y]
 cmp edx,esi
 jle .y_done
 mov edx,esi
.y_done:
 mov [mouse_y],dx
 shr eax,16
 and ax,7
%ifdef USB_DOS_MOUSE_V2
 call mouse_transitions
 xor bx,bx
 dec di
 jnz .next
%else
 mov [button_state],ax
%endif
.done:
%ifdef USB_DOS_MOUSE_V2
 call cursor_refresh
 mov byte [mouse_busy],0
.busy:
%endif
 pop es
 popad
 ret
int33_clamp:
 push ax
 mov ax,[mouse_x]
 cmp ax,[min_x]
 jge .x_min
 mov ax,[min_x]
.x_min:
 cmp ax,[max_x]
 jle .clamped_x
 mov ax,[max_x]
.clamped_x:
 mov [mouse_x],ax
 mov ax,[mouse_y]
 cmp ax,[min_y]
 jge .y_min
 mov ax,[min_y]
.y_min:
 cmp ax,[max_y]
 jle .clamped_y
 mov ax,[max_y]
.clamped_y:
 mov [mouse_y],ax
 pop ax
 ret
min_x: dw 0
min_y: dw 0
max_x: dw 639
max_y: dw 199
button_state: dw 0
mickey_x: dw 0
mickey_y: dw 0
mouse_x: dw 320
mouse_y: dw 100
%endif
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
%ifdef USB_EMU_MOUSE
%ifdef USB_EMU_INT33
%ifdef USB_EMU_MIX
%ifdef USB_NEC_MIX
%ifdef USB_BLOCK_RO
msg: db 'NECBLK: status=','$'
%elifdef USB_NEC_TAKEOVER
msg: db 'NECNEW: status=','$'
%else
msg: db 'NECMIX: status=','$'
%endif
reason_msg: db ' reason=','$'
%else
msg: db 'USBMIX: status=','$'
%endif
%else
msg: db 'USBM33: status=','$'
%endif
%else
msg: db 'USBMSE: status=','$'
%endif
await_msg: db 'USBMSE: awaiting',13,10,'$'
proof_msg: db ' relative=13,-7 button=1 verified','$'
start_tick: dw 0
%else
%ifdef USB_NEC_START
msg: db 'NECRUN: status=','$'
reason_msg: db ' reason=','$'
%else
msg: db 'USBRUN: status=','$'
%endif
%endif
%endif
%endif
%elifdef USB_EHCI_NEC
%ifdef USB_NEC_COLD
msg: db 'NECCOLD: status=','$'
%elifdef USB_EHCI_SYNTH
msg: db 'NECETST: status=','$'
%else
msg: db 'NECEHCI: status=','$'
%endif
%elifdef USB_EHCI
msg: db 'EHCPREP: status=','$'
%else
msg: db 'USBPREP: status=','$'
%endif
crlf: db 13,10,'$'
%ifdef USB_NEC_COLD
; Extra veto only. E820 cannot certify chipset reservations by itself.
; Reject overlap with ANY reported extent (RAM, firmware, ROM or reserved).
check_memory:
 xor ebx,ebx
 mov byte [left],64
 mov byte [ram_seen],0
.next:
 push cs
 pop es
 mov di,record
 mov eax,0xe820
 mov edx,0x534d4150
 mov ecx,20
 push ds
 int 0x15
 pop ds
 jc .bad
 cmp eax,0x534d4150
 jne .bad
 cmp ecx,20
 jb .bad
 cmp dword [record+4],0
 jne .more
 mov eax,[record]
 cmp eax,0xfe002000
 jae .more
 cmp dword [record+12],0
 jne .bad
 mov edx,[record+8]
 test edx,edx
 jz .more
 add edx,eax
 jc .bad
 cmp dword [record+16],1
 jne .ranges
 mov byte [ram_seen],1
.ranges:
 cmp eax,0xf7ec0000
 jae .pair
 cmp edx,0xf7ebf000
 ja .bad
.pair:
 cmp edx,0xfe000000
 ja .bad
.more:
 test ebx,ebx
 jz .done
 dec byte [left]
 jnz .next
.bad:
 stc
 ret
.done:
 cmp byte [ram_seen],1
 ret
left: db 0
ram_seen: db 0
record: times 24 db 0
%endif
align 16, db 0
%ifdef USB_EHCI_SHARED
arena: times (3 * 16384) db 0
%else
arena: times 16384 db 0
%endif
program_end:
