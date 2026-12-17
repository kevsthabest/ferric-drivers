; SPDX-License-Identifier: GPL-2.0-only
; Disposable FreeDOS fixture: two bounded DMA3 uploads from a resident-owned
; conventional-memory window. Use only with the dedicated test driver.
bits 16
org 100h

%ifdef AUTO_DMA
    %define CLOCK_TEST 1
%endif
%ifdef IRQ_DMA
    %define CLOCK_TEST 1
%endif
%ifdef NO_DMA
    %define CLOCK_TEST 1
%endif

%ifndef RIGHT_SLOT
%define RIGHT_SLOT 1
%endif
%if RIGHT_SLOT >= 14
  %define VOICE_COUNT 32
  %define FREQ 09f2h
%else
  %define VOICE_COUNT 14
  %define FREQ 045ah
%endif

%macro reg 2
    mov dx,343h
    mov al,%1
    out dx,al
    inc dx
    mov ax,%2
    out dx,ax
%endmacro
%macro sel 1
    mov dx,342h
    mov al,%1
    out dx,al
%endmacro
%macro voice 4
    sel %1
    reg 1,FREQ
    reg 2,%2 >> 7
    reg 3,(%2 << 9) & 0ffffh
    reg 4,%3 >> 7
    reg 5,(%3 << 9) & 0ffffh
    reg 0ah,%2 >> 7
    reg 0bh,(%2 << 9) & 0ffffh
    reg 0ch,%4 << 8
    reg 09h,0fff0h
    reg 00h,0800h
%endmacro
%macro transfer 6
    mov si,%1
    mov di,%2
    mov bp,%3
    mov bx,%4
    mov byte [start_width],%5
    mov byte [mask_test],%6
    call upload_readback
    jc bad
%endmacro

start:
    cld
    mov dx,33ah
    in al,dx
    mov [linear],al
    inc dx
    in al,dx
    mov [linear+1],al
    inc dx
    in al,dx
    mov [linear+2],al
    mov eax,[linear]
    test eax,03fffh
    jnz bad
    cmp eax,05000h
    jb bad
    cmp eax,09c000h
    ja bad
    shr eax,4
%ifdef IRQ_DMA
    push ax
    mov ax,350fh
    int 21h
    mov [irq_old],bx
    mov [irq_old+2],es
    mov dx,irq7
    mov ax,250fh
    int 21h
    in al,21h
    mov [irq_mask],al
    or al,80h
    out 21h,al
    pop ax
%endif
    mov es,ax

    reg 4ch,0000h
    reg 4ch,0100h
    reg 4ch,0300h
    reg 0eh,(VOICE_COUNT-1) << 8

    ; First transfer exercises byte high lane and one masked pump.
    transfer tone_left,0,384,0200h,1,1
%ifdef IRQ_DMA
    call wait_preserved
    cmp byte [irq_seen],1
    jne bad
    mov dx,33eh
    in al,dx
    cmp al,1
    jne bad
    call restore_irq
    mov dx,irq_pass
    call print
    mov ax,4c00h
    int 21h
%endif
    ; Second exercises low word lane with a distinct source and destination.
    transfer tone_right,1024,512,0600h,2,0
    mov dx,checks_msg
    call print
%ifdef AUTO_DMA
    mov dx,33eh
    in al,dx
    cmp al,4                  ; 384 and 512 bytes each required two service slices
    jne bad
    mov dx,clock_msg
    call print
%endif
    voice 0,0200h,0380h,0
    voice RIGHT_SLOT,0600h,0800h,15
    mov dx,both_msg
    call print
    call wait_phase
    sel RIGHT_SLOT
    reg 00h,0300h
    mov dx,left_msg
    call print
    call wait_phase
    sel 0
    reg 00h,0300h
    mov dx,stop_msg
    call print
    call wait_phase
    mov ax,4c00h
    int 21h

; SI=reference bytes DI=offset into resident pinned window BP=length
; BX=GF1 DRAM target (byte address, paragraph aligned).
upload_readback:
    push si
    mov eax,[linear]
    movzx ecx,di
    add eax,ecx
    mov [source],eax
    mov cx,bp
    rep movsb
    pop si

    mov al,7
    out 0ah,al                ; mask 8237 channel 3 while programming
    xor al,al
    out 0ch,al                ; reset the shared byte phase
    mov ax,[source]
    out 6,al
    mov al,ah
    out 6,al
    mov ax,bp
    dec ax
    out 7,al
    mov al,ah
    out 7,al
    mov al,[source+2]
    out 82h,al
    mov al,4bh
    out 0bh,al
    mov al,3
    out 0ah,al
    mov ax,bx
    shr ax,4
    push ax
    mov dx,343h
    mov al,42h
    out dx,al
    inc dx
    pop ax
    out dx,ax
    mov dx,343h
    mov al,41h
    out dx,al
    cmp byte [start_width],1
    jne .word_start
    add dx,2
    mov al,21h
    out dx,al
    jmp short .started
.word_start:
    inc dx
    mov ax,2100h
    out dx,ax
.started:
%ifdef IRQ_DMA
    ; No GF1 port read, dispatch or pump until the real BIOS ticks advance.
    call wait_preserved
    cmp byte [irq_seen],0
    jne .bad
    in al,8
    test al,8
    jz .bad
    in al,8
    test al,8
    jnz .bad
    in al,21h
    test al,80h
    jz .bad
    and al,7fh
    out 21h,al
    call wait_preserved
    cmp byte [irq_seen],1
    jne .bad
    test byte [irq_status],40h
    jz .bad
    jmp .readback_entry
%endif
%ifdef CLOCK_TEST
%ifdef NO_DMA
    call dma3_count
    mov [count_before],ax
    mov ax,bp
    dec ax
    cmp ax,[count_before]
    jne .bad
%else
    cmp byte [mask_test],0
    je .background_wait
    mov al,7
    out 0ah,al
    call dma3_count
    mov [count_before],ax
%endif
    call wait_preserved       ; only BIOS time, never the private service port
    call dma3_count
    cmp ax,[count_before]
    jne .bad
    mov dx,343h
    mov al,41h
    out dx,al
    add dx,2
    in al,dx
    and al,41h
    cmp al,1                  ; still pending and not terminal
    jne .bad
    in al,8
    test al,8
    jnz .bad
%ifdef NO_DMA
    reg 41h,0
    mov dx,no_clock_msg
    call print
    mov ax,4c00h
    int 21h
%else
    mov al,3
    out 0ah,al
.background_wait:
    call wait_preserved
    jmp short .done
%endif
%else
    mov dx,33dh
    in al,dx
    cmp al,1                  ; first bounded slice must leave work pending
    jne .bad
    cmp byte [mask_test],0
    je .wait_start
    mov al,7
    out 0ah,al
    in al,dx                  ; masked virtual DMA3 must remain incomplete
    cmp al,1
    jne .bad
    mov al,3
    out 0ah,al
.wait_start:
    mov cx,32
.wait:
    in al,dx
    cmp al,2
    je .done
    cmp al,1
    jne .bad
    loop .wait
    jmp short .bad
%endif
.done:
    mov dx,343h
    mov al,41h
    out dx,al
    add dx,2
    in al,dx
    test al,40h               ; GF1 terminal count is latched until consumed
    jz .bad
    in al,dx
    test al,40h
    jnz .bad
    in al,8
    test al,8                 ; separate 8237 terminal count is one-shot
    jz .bad
    in al,8
    test al,8
    jnz .bad
.readback_entry:
    mov cx,bp
.readback:
    reg 43h,bx
    reg 44h,0
    mov dx,347h
    in al,dx
    cmp al,[si]
    jne .bad
    inc si
    inc bx
    loop .readback
    clc
    ret
.bad:
    stc
    ret

bad:
%ifdef IRQ_DMA
    call restore_irq
%endif
    mov dx,bad_msg
    call print
    mov ax,4c01h
    int 21h

%ifdef CLOCK_TEST
dma3_count:
    xor al,al
    out 0ch,al
    in al,7
    mov ah,al
    in al,7
    xchg al,ah
    ret
wait_preserved:
    push bx
    push cx
    push dx
    call wait_phase
    pop dx
    pop cx
    pop bx
    ret
%endif

wait_phase:
    mov ah,0
    int 1ah
    mov bx,dx
.next:
    mov ah,0
    int 1ah
    sub dx,bx
    cmp dx,12
    jb .next
    ret

%ifdef IRQ_DMA
irq7:
    push ax
    push dx
    mov dx,343h
    mov al,41h
    out dx,al
    add dx,2
    in al,dx
    mov [cs:irq_status],al
    inc byte [cs:irq_seen]
    mov al,67h
    out 20h,al
    pop dx
    pop ax
    iret
restore_irq:
    cmp word [irq_old+2],0
    je .done
    mov al,[irq_mask]
    out 21h,al
    push ds
    lds dx,[irq_old]
    mov ax,250fh
    int 21h
    pop ds
.done:
    ret
irq_old dd 0
irq_seen db 0
irq_status db 0
irq_mask db 0
irq_pass db 'GF1IRQ7: masked completion, exactly one ordinary IRQ7, exact bytes and specific EOI PASS',13,10,36
%endif
print:
    mov ah,9
    int 21h
    ret

linear dd 0
source dd 0
start_width db 0
mask_test db 0
count_before dw 0
clock_msg db 'GF1DMA: four bounded BIOS service slices before either voice started PASS',13,10,'$'
no_clock_msg db 'GF1DMA: BIOS ticked; ordinary status polls did not advance an unserviced transfer PASS',13,10,'$'
checks_msg db 'GF1DMA: two uploads, masked wait, TC and complete DRAM readback PASS',13,10,'$'
both_msg db 'GF1DMA: both voices',13,10,'$'
left_msg db 'GF1DMA: left only',13,10,'$'
stop_msg db 'GF1DMA: both stopped',13,10,'$'
bad_msg db 'GF1DMA: upload, TC or DRAM mismatch',13,10,'$'
tone_left:
%rep 4
    times 48 db 32
    times 48 db -32
%endrep
tone_right:
%rep 8
    times 32 db 32
    times 32 db -32
%endrep
