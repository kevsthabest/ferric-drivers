; Passive bench client. Does not allocate or free DMA memory.
cpu 386
bits 16
org 0x100
start:
 mov sp,stack_top
 push cs
 pop ds
 push cs
 pop es
 xor cx,cx
 mov cl,[0x80]
 cmp cx,127
 ja .usage
 mov si,0x81
 call spaces
 jcxz .ready                       ; default: channel 6
 xor dx,dx
 cmp byte [si],'A'
 je .all
 cmp byte [si],'a'
 je .all
.digits:
 xor ax,ax
 lodsb
 sub al,'0'
 cmp al,9
 ja .usage
 mov dx,ax
 dec cx
 jz .channel
 cmp byte [si],'0'
 jb .channel
 cmp byte [si],'9'
 ja .channel
 cmp dx,1
 jne .usage
 lodsb
 sub al,'0'
 cmp al,1
 ja .usage
 mov dl,al
 add dl,10
 dec cx
.channel:
 test dx,dx
 jz .usage
 jmp .trailing
.all:
 cmp cx,3
 jb .usage
 lodsb
 or al,0x20
 cmp al,'a'
 jne .usage
 lodsb
 or al,0x20
 cmp al,'l'
 jne .usage
 lodsb
 or al,0x20
 cmp al,'l'
 jne .usage
 sub cx,3
.trailing:
 call spaces
 test cx,cx
 jnz .usage
 mov [mode],dx
.ready:
 mov ax,0x1684
 mov bx,0xfd0a
 xor di,di
 mov es,di
 int 0x2f
 mov [entry],di
 mov [entry+2],es
 mov ax,es
 or ax,di
 jz .missing
 mov bx,[mode]
 push cs
 pop es
 mov di,result
 mov ax,0x2b
 call far [entry]
 jc .refused
 cmp ax,9
 ja .refused
 jmp .report
.usage:
 mov dx,msg_usage
 call puts
 mov al,1
 jmp .exit
.missing:
 mov ax,9
 jmp .report
.refused:
 mov ax,6
.report:
 mov [status],al
 mov dx,msg_status
 call puts
 movzx eax,byte [status]
 call decimal
 cmp byte [result],1
 jne .summary_end
 cmp byte [result+1],5
 ja .summary_end
 cmp byte [result+1],4
 jb .summary_end
 cmp byte [result+2],16
 ja .summary_end
 mov dx,msg_scope
 call puts
 movzx eax,word [mode]
 test ax,ax
 jnz .scope_num
 mov dx,msg_all
 call puts
 jmp .scope_done
.scope_num:
 call decimal
.scope_done:
 mov dx,msg_stage
 call puts
 movzx eax,byte [result+1]
 call decimal
 mov dx,msg_rx
 call puts
 mov eax,[result+4]
 call decimal
 mov dx,msg_ok
 call puts
 mov eax,[result+8]
 call decimal
 mov dx,msg_beacons
 call puts
 mov eax,[result+12]
 call decimal
 mov dx,msg_aps
 call puts
 movzx eax,byte [result+2]
 call decimal
 call newline
 movzx cx,byte [result+2]
 mov si,result+16
.rows:
 jcxz .finish
 push cx
 push si
 call row
 pop si
 pop cx
 add si,44
 loop .rows
 jmp .finish
.summary_end:
 call newline
.finish:
 cmp byte [status],7
 jne .rc
 mov dx,msg_hold
 call puts
.rc:
 mov al,[status]
.exit:
 mov ah,0x4c
 int 0x21

spaces:
 jcxz .done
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

row:
 mov dx,msg_ap_ch
 call puts
 movzx eax,byte [si+6]
 call decimal
 mov dx,msg_rssi
 call puts
 movzx eax,byte [si+7]
 call decimal
 mov dx,msg_bssid
 call puts
 push si
 mov cx,6
.mac:
 lodsb
 push ax
 shr al,4
 call nibble
 pop ax
 call nibble
 dec cx
 jz .mac_done
 mov dl,':'
 call emit
 jmp .mac
.mac_done:
 pop si
 mov dx,msg_ssid
 call puts
 movzx cx,byte [si+10]
 cmp cx,32
 ja newline
 jcxz .hidden
 add si,12
.ssid:
 lodsb
 cmp al,32
 jb .replace
 cmp al,126
 jbe .safe
.replace:
 mov al,'?'
.safe:
 mov dl,al
 call emit
 loop .ssid
 jmp newline
.hidden:
 mov dx,msg_hidden
 call puts
 jmp newline

nibble:
 and al,15
 add al,'0'
 cmp al,'9'
 jbe .out
 add al,7
.out:
 mov dl,al
 jmp emit

decimal:
 pushad
 xor ebx,ebx
 mov ecx,10
.more:
 xor edx,edx
 div ecx
 push dx
 inc bx
 test eax,eax
 jnz .more
.print:
 pop dx
 add dl,'0'
 call emit
 dec bx
 jnz .print
 popad
 ret

emit:
 pusha
 mov ah,2
 int 0x21
 popa
 ret
newline:
 mov dx,crlf
puts:
 pusha
 mov ah,9
 int 0x21
 popa
 ret

entry: dd 0
mode: dw 6
status: db 0
result: times 720 db 0
msg_usage: db 'Usage: ATHBCN [1..11|ALL] (default: 6)',13,10,'$'
msg_status: db 'ATHBCN: status=$'
msg_scope: db ' listen=$'
msg_all: db '1-11$'
msg_stage: db ' stage=$'
msg_rx: db ' rx=$'
msg_ok: db ' ok=$'
msg_beacons: db ' beacons=$'
msg_aps: db ' aps=$'
msg_ap_ch: db 'ap-ch=$'
msg_rssi: db ' raw-rssi=$'
msg_bssid: db ' bssid=$'
msg_ssid: db ' ssid=$'
msg_hidden: db '<hidden>$'
msg_hold: db 'Arena retained. Power off fully before another test. Do not unload.',13,10,'$'
crlf: db 13,10,'$'
align 2
times 768 db 0
stack_top:
