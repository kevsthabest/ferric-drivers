; Nonresident DynaBook Option 6 checks. 386+, real-mode DOS.
; Run /A only after the native VSBHDA /FALITRACE signature check.
bits 16
cpu 386
org 0x100
start:
    cld
    push cs
    pop ds
    mov sp,stack_top
    push cs
    pop es
    mov bx,(stack_top-$$+0x100+15)/16
    mov ah,0x4a
    int 0x21
    jc memory_error
    movzx cx,byte [0x80]
    cmp cx,126
    ja usage
    mov si,0x81
    call spaces
    cmp cx,2
    jb usage
    lodsb
    cmp al,'/'
    jne usage
    lodsb
    sub cx,2
    and al,0xdf
    mov [command],al
    test cx,cx
    jz .dispatch
    cmp byte [si],' '
    je .args
    cmp byte [si],9
    jne usage
.args:
    call spaces
.dispatch:
    cmp byte [command],'M'
    je memory
    test cx,cx
    jnz usage
    cmp byte [command],'V'
    je vectors
    cmp byte [command],'A'
    je audio
usage:
    mov dx,syntax
    mov al,1
    jmp finish
spaces:
    test cx,cx
    jz .done
    cmp byte [si],' '
    je .next
    cmp byte [si],9
    jne .done
.next:
    inc si
    dec cx
    jmp spaces
.done:
    ret

; Observe DOS-visible vectors without invoking any incumbent handler.
; Keep INT 60h strict. F1h is a JemmEx V86 hook, not an IVT write.
; Only recognize the observed DynaBook base image (#189) at its exact
; far address. A mismatch there is drift, even if byte zero is now IRET.
vectors:
    mov ax,0x3560
    int 0x21
    call vacant
    mov dx,owner60
    jc refuse
    mov ax,0x35f1
    int 0x21
    mov ax,es
    cmp ax,0x00c0
    jne .generic
    cmp bx,0x6e64
    jne .generic
    mov si,f1_baseline
    mov di,bx
    mov cx,f1_baseline_len
    cld
    repe cmpsb
    mov dx,ownerf1
    jne refuse
    mov dx,baseline_ok
    jmp success
.generic:
    call vacant
    mov dx,ownerf1
    jc refuse
    mov dx,vectors_ok
    jmp success
vacant:
    mov ax,es
    movzx eax,ax
    shl eax,4
    movzx edx,bx
    add eax,edx
    jz .free
    cmp eax,0x500
    jb .bad
    cmp eax,0xa0000
    jb .check
    cmp eax,0xf0000
    jb .bad
    cmp eax,0xfffff
    ja .bad
.check:
    cmp byte [es:bx],0xcf
    jne .bad
.free:
    clc
    ret
.bad:
    stc
    ret
refuse:
    mov al,2
    jmp finish

; A fresh E0 read latches a trace. Require the accepted ALi IRQ counter
; to advance twice. Do not count shared PIC activity or merely a valid ID.
audio:
    call sample
    jc no_trace
    mov eax,[report+6]
    mov [baseline],eax
    mov ax,0x40
    mov es,ax
    mov ax,[es:0x6c]
    mov [start_tick],ax
    mov dword [budget],65536
.wait:
    call sample
    jc no_trace
    mov eax,[report+6]
    sub eax,[baseline]
    cmp eax,2
    jb .time
    cmp eax,0x80000000
    jae .stalled
    mov dx,audio_ok
    jmp success
.time:
    mov ax,[es:0x6c]
    sub ax,[start_tick]
    cmp ax,18
    jae .stalled
    dec dword [budget]
    jnz .wait
.stalled:
    mov dx,stall
    mov al,4
    jmp finish
no_trace:
    mov dx,invalid
    mov al,3
    jmp finish
sample:
    mov dx,0x224
    mov bl,0xe0
    mov di,report
    mov cx,10
.read:
    mov al,bl
    out dx,al
    inc dx
    in al,dx
    dec dx
    mov [di],al
    inc di
    inc bl
    loop .read
    mov al,0x22
    out dx,al
    cmp word [report],0x4146
    jne .bad
    cmp byte [report+2],1
    jne .bad
    clc
    ret
.bad:
    stc
    ret

; A failed FFFFh paragraph request returns the largest available block.
; Keep the DOS allocation policy unchanged. Decline a high-memory policy
; if it could give a misleading result for a conventional-only client.
memory:
    xor bx,bx
    test cx,cx
    jz .measure
.digit:
    lodsb
    dec cx
    sub al,'0'
    cmp al,9
    ja usage
    movzx ax,al
    imul bx,bx,10
    add bx,ax
    cmp bx,640
    ja usage
    test cx,cx
    jz .measure
    cmp byte [si],' '
    je .tail
    cmp byte [si],9
    jne .digit
.tail:
    call spaces
    test cx,cx
    jnz usage
.measure:
    mov [minimum],bx
    mov ax,0x5800
    int 0x21
    jc memory_error
    test ax,0xc0
    jnz memory_error
    mov ah,0x48
    mov bx,0xffff
    int 0x21
    jnc memory_error
    cmp ax,8
    jne memory_error
    shr bx,6
    cmp bx,640
    ja memory_error
    mov [largest],bx
    mov ax,bx
    mov di,number+2
    mov bx,10
    mov cx,3
.print:
    xor dx,dx
    div bx
    add dl,'0'
    mov [di],dl
    dec di
    loop .print
    mov dx,mem_line
    mov ah,9
    int 0x21
    mov ax,[largest]
    cmp ax,[minimum]
    jb .low
    mov ax,0x4c00
    int 0x21
.low:
    mov dx,low
    mov al,5
    jmp finish
memory_error:
    mov dx,unknown
    mov al,6
    jmp finish
success:
    xor al,al
finish:
    push ax
    mov ah,9
    int 0x21
    pop ax
    mov ah,0x4c
    int 0x21

syntax db 'S6CHECK /V | /A | /M [minimum KiB]',13,10,'$'
owner60 db 'S6CHECK: INT 60h busy or unknown. Stop before ATHINIT.',13,10,'$'
ownerf1 db 'S6CHECK: INT F1h busy or unknown. Stop before ATHINIT.',13,10,'$'
f1_baseline db 0x40,0xff,0x64,0xfb,0xa0,0x02,0xa4,0xf5,0xf0,0xfb
f1_baseline_len equ $-f1_baseline
baseline_ok db 'S6CHECK: INT 60h available. F1h matches DynaBook baseline.',13,10,' 'S6CHECK: DOS vectors 60h and F1h available.',13,10,'$'
audio_ok db 'S6CHECK: native audio IRQ count advancing.',13,10,'$'
stall db 'S6CHECK: native audio IRQ progress unconfirmed.',13,10,'$'
invalid db 'S6CHECK: ALITRACE v1 missing or changed.',13,10,'$'
mem_line db 'S6CHECK: largest free DOS block during check = '
number db '000 KiB',13,10,'$'
low db 'S6CHECK: below requested game threshold.',13,10,'$'
unknown db 'S6CHECK: conventional memory measurement unavailable.',13,10,'$'
command db 0
report times 10 db 0
baseline dd 0
budget dd 0
start_tick dw 0
minimum dw 0
largest dw 0
align 2
times 512 db 0
stack_top:

vectors_ok db 'S6CHECK: DOS vectors 60h and F1h available.',13,10,'$'
audio_ok db 'S6CHECK: native audio IRQ count advancing.',13,10,'$'
stall db 'S6CHECK: native audio IRQ progress unconfirmed.',13,10,'$'
invalid db 'S6CHECK: ALITRACE v1 missing or changed.',13,10,'$'
mem_line db 'S6CHECK: largest free DOS block during check = '
number db '000 KiB',13,10,'$'
low db 'S6CHECK: below requested game threshold.',13,10,'$'
unknown db 'S6CHECK: conventional memory measurement unavailable.',13,10,'$'
command db 0
report times 10 db 0
baseline dd 0
budget dd 0
start_tick dw 0
minimum dw 0
largest dw 0
align 2
times 512 db 0
stack_top:
