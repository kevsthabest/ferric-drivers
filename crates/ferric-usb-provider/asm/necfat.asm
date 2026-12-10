; SPDX-License-Identifier: GPL-2.0-only
; NECFAT.SYS - read-only DOS block units for the opt-in standalone provider.
; Load after the provider's guarded activation; never install dummy units.
cpu 386
bits 16
org 0

dd 0xffffffff
dw 0x2002                 ; non-IBM BPB; supports 32-bit sector requests
dw strategy, interrupt
units: db 0
unit_base: db 0
first_dos: db 0
%ifdef USB_FAT_WRITE
writing: db 0
%endif
db 'NECFAT '
req: dd 0
provider: dd 0
result: dw 0
table: dw bpb, bpb+53, bpb+106, bpb+159
bpb: times 4*53 db 0

strategy:
    mov [cs:req],bx
    mov [cs:req+2],es
    retf

; The only caller-supplied arguments the provider receives are a unit,
; a unit-relative sector number and a bounded destination.
invoke:
    pushad
    push ds
    push es
    call far [cs:provider]
    mov [cs:result],ax
    pop es
    pop ds
    popad
    mov ax,[cs:result]
    ret

interrupt:
    pushad
    push ds
    push es
    push cs
    pop ds
    les bx,[req]
    cld
    cmp bx,0xffe2          ; no request-header offset wrap
    ja .done
    mov al,[es:bx+2]
    test al,al
    jz .init
    cmp byte [es:bx],5
    jb .done
%ifndef USB_FAT_WRITE
    cmp al,8
    je .protect
%endif
    cmp al,9
    je .protect
    movzx si,byte [es:bx+1]
    cmp si,4
    jae .unit_bad
    mov al,[es:bx+1]
    cmp al,[units]
    jae .unit_bad
    mov al,[es:bx+2]
    cmp al,1
    je .media
    cmp al,2
    je .geometry
%ifdef USB_FAT_WRITE
    mov byte [writing],0
    cmp al,8
    jne .maybe_read
    mov byte [writing],1
    jmp .read
.maybe_read:
%endif
    cmp al,4
    je .read
.unknown:
    mov ax,0x8103
    jmp .status
.unit_bad:
    mov ax,0x8101
    jmp .status
.not_ready:
    mov ax,0x8102
    jmp .status
.protect:
    cmp byte [es:bx],20
    jb .unknown
    mov word [es:bx+18],0
    mov ax,0x8100
    jmp .status

.init:
    ; DEVLOAD's INIT packet has 32 allocated bytes, but its length
    ; byte stays zero. Accept that compatibility case only for INIT.
    cmp byte [es:bx],0
    je .init_length_ok
    cmp byte [es:bx],23
    jb .unknown
.init_length_ok:
    cmp byte [units],0
    jne .not_ready
    mov al,[es:bx+22]
    mov [first_dos],al
    ; Refusal retains zero bytes and publishes zero units.
    mov byte [es:bx+13],0
    mov word [es:bx+14],0
    mov word [es:bx+16],cs
    mov word [es:bx+18],0
    mov word [es:bx+20],0
    push es
    push bx
    xor di,di
    mov es,di
    mov ax,0x1684
    mov bx,0xfd0c
    int 0x2f
    push cs
    pop ds
    mov [provider],di
    mov [provider+2],es
    mov ax,es
    or ax,di
    jz .init_bad
    xor ax,ax
    call far [provider]
    push cs
    pop ds
    jc .init_bad
    cmp ax,1
    jne .init_bad
    cmp bx,0xfd0c
    jne .init_bad
    cmp dx,0x4e42
    jne .init_bad
    cmp cx,0x4641
    jne .init_bad
%ifdef USB_FAT_WRITE
    mov ax,0x6b
    call invoke
    cmp ax,0x4657
    jne .init_bad
%endif
    movzx bx,byte [first_dos]
    xor dx,dx
    mov ax,0x60
    call invoke
    test al,al
    jz .init_bad
    cmp al,4
    ja .init_bad
    mov [unit_base],ah
    add ah,al
    cmp ah,4
    ja .init_bad
    movzx cx,al
    xor si,si
    push cs
    pop es
.bpb_next:
    mov bx,si
    add bl,[unit_base]
    xor dx,dx
    mov di,si
    shl di,1
    mov di,[table+di]
    mov ax,0x62
    call invoke
    cmp ax,1
    jne .init_bad
    inc si
    loop .bpb_next
    mov ax,si
    mov [units],al
    pop bx
    pop es
    mov [es:bx+13],al
    mov word [es:bx+14],resident_end
    mov word [es:bx+16],cs
    mov word [es:bx+18],table
    mov word [es:bx+20],cs
    jmp .success
.init_bad:
    pop bx
    pop es
    jmp .not_ready

.media:
    cmp byte [es:bx],15
    jb .unknown
    call .check_unit
    cmp ax,1
    jne .gone
    mov byte [es:bx+14],1
    jmp .success
.gone:
    mov byte [es:bx+14],0xff
    jmp .not_ready

.geometry:
    cmp byte [es:bx],22
    jb .unknown
    call .check_unit
    cmp ax,1
    jne .not_ready
    shl si,1
    mov ax,[table+si]
    mov [es:bx+18],ax
    mov [es:bx+20],cs
    jmp .success

.check_unit:
    push bx
    mov bx,si
    add bl,[unit_base]
    xor dx,dx
    mov ax,0x61
    call invoke
    pop bx
    ret

.read:
    cmp byte [es:bx],22
    jb .unknown
    mov bp,[es:bx+18]
    mov word [es:bx+18],0
    test bp,bp
    jz .success
    movzx ecx,bp
    movzx eax,word [es:bx+20]
    cmp ax,0xffff
    jne .legacy
    cmp byte [es:bx],30
    jb .unknown
    mov eax,[es:bx+26]
.legacy:
    mov edx,eax
    add edx,ecx
    jc .not_ready
    push si
    shl si,1
    mov di,[table+si]
    pop si
    movzx ecx,word [di+8]   ; BPB total sectors, short or long form
    jcxz .bpb_long
    jmp .limit
.bpb_long:
    mov ecx,[di+21]
.limit:
    cmp edx,ecx
    ja .not_ready
    movzx ecx,word [es:bx+16]
    shl ecx,4
    movzx edx,word [es:bx+14]
    add ecx,edx
    cmp ecx,0x500
    jb .not_ready
    movzx edx,bp
    shl edx,9
    add edx,ecx
    cmp edx,0xa0000
    ja .not_ready
    mov edi,eax            ; unit-relative sector index
    call .check_unit       ; full request has passed bounds; now check live media
    cmp ax,1
    jne .not_ready
    push es
    push bx
    xor ax,ax
    mov [done_count],ax
    mov [dest],ecx
.sector:
    mov eax,[dest]
    mov dx,ax
    shr eax,4
    mov es,ax
    and dx,15
    push edi
    mov ax,dx
    mov ebx,edi
    mov edx,edi
    shr edx,16
    mov di,ax
    mov ax,0x64
%ifdef USB_FAT_WRITE
    cmp byte [writing],0
    je .sector_read
    mov ax,0x6c
.sector_read:
%endif
    add al,[unit_base]
    add ax,si
    call invoke
    pop edi
    cmp ax,1
    jne .read_error
    inc edi
    add dword [dest],512
    inc word [done_count]
    dec bp
    jnz .sector
%ifdef USB_FAT_WRITE
    cmp byte [writing],0
    je .transfer_ok
    mov bx,si
    add bl,[unit_base]
    xor dx,dx
    mov ax,0x70
    call invoke
    cmp ax,1
    jne .read_error
.transfer_ok:
%endif
    mov ax,0x0100
    jmp .report_read
.read_error:
    mov ax,0x810b
%ifdef USB_FAT_WRITE
    cmp byte [writing],0
    je .report_read
    mov ax,0x810a
%endif
.report_read:
    pop bx
    pop es
    mov dx,[done_count]
    mov [es:bx+18],dx
    jmp .status

.success:
    mov ax,0x0100
.status:
    mov [es:bx+3],ax
.done:
    pop es
    pop ds
    popad
    retf

done_count: dw 0
dest: dd 0
resident_end:
