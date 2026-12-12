; Included only in the opt-in ATHRECOV client. No persistence except
; a wiped, inert callback allocation if checked release ever fails.
recovery_client:
    mov ax,0x3560
    int 0x21
    mov [pkt_vector],bx
    mov [pkt_vector+2],es
    mov eax,[pkt_vector]
    test eax,eax
    jz .refused

    ; Request fields and generation were captured before traffic.
    mov dx,msg_station_ip
    call puts
    mov di,arp_station_ip
    call read_ipv4
    jc .invalid
    mov dx,msg_gateway_ip
    call puts
    mov di,arp_gateway_ip
    call read_ipv4
    jc .invalid
    mov eax,[arp_station_ip]
    cmp eax,[arp_gateway_ip]
    je .invalid
%ifdef AUTO_RECOVERY_CLIENT
    call pace_has_tsc
    jnc .clock_available
    mov dx,msg_tsc_unavailable
    call bios_puts
    jmp .refused
.clock_available:
%endif

    ; Bounded on-link ARP only; the operator supplies the owned gateway.
    cmp byte [probe+34],1
    jne .refused
    push ds
    pop es
    mov si,probe+36
    mov di,arp_station_mac
    mov cx,6
    cld
    rep movsb
    mov si,arp_station_mac
    mov di,arp_src
    mov cx,6
    rep movsb

    xor bx,bx
    call check_cookie
    jc .refused
    call claim_packet
    jc .refused
    mov dx,msg_baseline
    call bios_puts
    call verify_gateway_reply
%ifdef AUTO_RECOVERY_CLIENT
    jc .baseline_failed
    mov bp,12
.warm_peer:
    mov bx,3
    call check_cookie
    jnc .warm_ready
    call pace
    jc .warm_clock_failed
    dec bp
    jnz .warm_peer
    mov word [precheck_message],msg_precheck_beacon
    jmp .traffic_fail_live
.baseline_failed:
    mov dx,[baseline_failure]
    mov [precheck_message],dx
    jmp .traffic_fail_live
.warm_clock_failed:
    mov word [precheck_message],msg_precheck_clock
    jmp .traffic_fail_live
.warm_ready:
    mov dx,msg_watch
    call bios_puts
    mov bp,90
%else
    jc .traffic_fail_live
    mov dx,msg_begin
    call bios_puts
    call console_key
    jc .cancel_live
    cmp al,'L'
    jne .cancel_live
    call verify_gateway_reply ; refresh the last healthy RX before asking for loss
    jc .traffic_fail_live
    mov dx,msg_interrupt
    call bios_puts
    mov bp,12
%endif
.collect:
%ifdef AUTO_RECOVERY_CLIENT
    call console_cancel
    jc .cancel_live
%endif
    xor bx,bx
    call check_cookie
    jc .traffic_fail_live
    call send_probe
    call pace
    jc .traffic_fail_live
    mov bx,1
    call check_cookie
    jnc .pending
    dec bp
    jnz .collect
    jmp .traffic_fail_live
.pending:
%ifdef AUTO_RECOVERY_CLIENT
    mov dx,msg_wait_return
    call bios_puts
    mov bp,64
.wait_return:
    call console_cancel
    jc .cancel_live
    mov bx,1
    call check_cookie
    jc .traffic_fail_live
    mov bx,2
    call check_cookie
    jnc .handoff
    cmp bp,8             ; 56 x 8 BIOS ticks (~25 s), inside the pending-loss window
    jne .pace_return
    mov byte [request+120],0xa9
    mov dx,msg_cross_scan
    call bios_puts
    jmp .handoff
.pace_return:
    call pace
    jc .traffic_fail_live
    dec bp
    jnz .wait_return
    jmp .traffic_fail_live
.handoff:
%else
    mov dx,msg_restore
    call bios_puts
    ; No additional TX while pending. Operator confirms AP is back.
    call console_key
    jc .cancel_live
    cmp al,'R'
    jne .cancel_live
%endif
    mov bx,1
    call check_cookie
    jc .traffic_fail_live
    call release_packet
    jc .pin_callback
%ifdef AUTO_RECOVERY_CLIENT
    mov dx,msg_resident_enter
    call bios_puts
%endif
    push cs
    pop es
    mov di,request
    mov ax,0x002f
    mov bx,0x5257
    call far [entry]
%ifdef AUTO_RECOVERY_CLIENT
    pushf
    push eax
    mov dx,msg_resident_return
    call bios_puts
    pop eax
    popf
    jc .dispatch_refused
%else
    jc .refused
%endif
    test ax,ax
    jnz .driver_status
%ifdef AUTO_RECOVERY_CLIENT
    cmp eax,0xa8000000
    jne .same_peer
    mov byte [alternate_join],1
.same_peer:
%endif
    ; Build no second request and never try a second recovery.
    call wipe
    call claim_packet
    jc .refused
    mov dx,msg_post
%ifdef AUTO_RECOVERY_CLIENT
    cmp byte [alternate_join],1
    jne .post_message
    mov dx,msg_alternate_join
.post_message:
%endif
    call bios_puts
    call verify_gateway_reply
%ifdef AUTO_RECOVERY_CLIENT
    jnc .post_pass
    cmp byte [alternate_join],1
    jne .traffic_fail_live
    mov word [precheck_message],msg_alternate_gateway
    jmp .traffic_fail_live
.post_pass:
%else
    jc .traffic_fail_live
%endif
    call release_packet
    jc .pin_callback
    xor ax,ax
    ret
.driver_status:
%ifdef AUTO_RECOVERY_CLIENT
    cmp ax,5
    jne .scan_status
    shr eax,16
    mov dx,msg_refusal_unknown
    cmp ah,0xaa
    jne .report_refusal
    and ax,0x00ff
    cmp ax,1
    jb .report_refusal
    cmp ax,9
    ja .report_refusal
    mov bx,ax
    shl bx,1
    mov dx,[refusal_messages+bx-2]
    jmp .report_refusal
.scan_status:
    mov ecx,eax
    and eax,0xff0000ff
    cmp eax,0xac000007
    mov eax,ecx
    je .scan_counts
    cmp eax,0xa9010007
    jne .scan_not_empty
    mov dx,msg_cross_no_peer
    jmp .scan_report
.scan_not_empty:
    cmp eax,0xa9020007
    jne .scan_not_unsafe
    mov dx,msg_cross_unsafe
    jmp .scan_report
.scan_not_unsafe:
    cmp eax,0xa9030007
    jne .driver_return
    mov dx,msg_cross_auth
    jmp .scan_report
.scan_counts:
    shr eax,8
    mov bx,ax
    mov dx,msg_cross_no_peer
    call bios_puts
    mov si,scan_count_labels
    mov cx,4
.count_field:
    mov dx,[si]
    add si,2
    call bios_puts
    rol bx,4
    mov al,bl
    and al,15
    add al,'0'
    cmp al,'9'
    jbe .count_digit
    add al,7
.count_digit:
    pusha
    mov ah,0x0e
    mov bx,7
    int 0x10
    popa
    loop .count_field
    mov dx,crlf
.scan_report:
    call bios_puts
    mov ax,7
.driver_return:
%endif
    ret
%ifdef AUTO_RECOVERY_CLIENT
.dispatch_refused:
    mov dx,msg_refusal_dispatch
.report_refusal:
    call bios_puts
    mov ax,5
    ret
%endif
.cancel_live:
    call release_packet
    jc .pin_callback
%ifdef AUTO_RECOVERY_CLIENT
    mov dx,msg_cancelled
    jmp .report_refusal
%endif
.refused:
    mov ax,5
    ret
.invalid:
    mov ax,1
    ret
.traffic_fail_live:
    call release_packet
    jc .pin_callback
%ifdef AUTO_RECOVERY_CLIENT
    mov dx,[precheck_message]
    test dx,dx
    jz .no_precheck_message
    call bios_puts
.no_precheck_message:
%endif
    mov ax,4
    ret
.pin_callback:
    ; A failed release must never free a still-published callback.
    mov byte [receive_on],0
    mov word [status],7
    mov dx,msg_callback_retained
    call bios_puts
    call wipe
    mov dx,(program_end-$$+0x100+15)/16
    mov ax,0x3107
    int 0x21

check_cookie:
    ; BX=0 established association, BX=1 pending loss for that association.
    mov ax,0x002f
    call far [entry]
    jc .bad
    test ax,ax
    jnz .bad
    cmp ecx,[request+112]
    jne .bad
    cmp edx,[request+116]
    jne .bad
    clc
    ret
.bad:
    stc
    ret

safe_pkt:
    ; Do not call a replacement owner, even when releasing our own handle.
    pushf
    cli
    push fs
    push eax
    xor ax,ax
    mov fs,ax
    mov eax,[fs:0x180]
    cmp eax,[cs:pkt_vector]
    pop eax
    pop fs
    jne .bad
    int 0x60
    jc .bad
    popf
    clc
    ret
.bad:
    popf
    stc
    ret

claim_packet:
    push cs
    pop es
    mov di,receiver
    mov si,arp_type
    mov ax,0x0201
    mov bx,0xffff
    mov cx,2
    xor dx,dx
    call safe_pkt
    jc .done
    mov [pkt_handle],ax
    mov byte [receive_on],1
.done:
    ret

release_packet:
    mov byte [receive_on],0
    mov bx,[pkt_handle]
    mov ax,0x0300
    call safe_pkt
    jc .done
    mov word [pkt_handle],0
.done:
    ret

send_probe:
    push si
    mov si,arp_packet
    mov cx,60
    mov ax,0x0400
    call safe_pkt
    pop si
    ret

verify_gateway_reply:
    mov byte [got_reply],0
    mov bp,12
.poll:
%ifdef AUTO_RECOVERY_CLIENT
    mov word [baseline_failure],msg_precheck_send
%endif
    call send_probe
    jc .miss
%ifdef AUTO_RECOVERY_CLIENT
    mov word [baseline_failure],msg_precheck_clock
%endif
    call pace
    jc .miss
    cmp byte [got_reply],1
    je .seen
    dec bp
    jnz .poll
%ifdef AUTO_RECOVERY_CLIENT
    mov word [baseline_failure],msg_precheck_reply
%endif
.miss:
    stc
    ret
.seen:
    clc
    ret

receiver:
    ; Packet-driver two-phase receive callback, never a DOS or recovery call.
    cmp ax,0
    jne .filled
    push cs
    pop es
    xor di,di
    cmp byte [cs:receive_on],1
    jne .decline
    cmp cx,42
    jb .decline
    cmp cx,1514
    ja .decline
    mov di,arp_reply
    retf
.decline:
    push ax
    xor ax,ax
    mov es,ax
    pop ax
    retf
.filled:
    cmp ax,1
    jne .return
    cmp byte [cs:receive_on],1
    jne .return
    cmp cx,42
    jb .return
    cmp cx,1514
    ja .return
    pusha
    push ds
    push es
    push cs
    pop ds
    push cs
    pop es
    cld
    cmp word [arp_reply+12],0x0608
    jne .skip
    cmp dword [arp_reply+14],0x00080100
    jne .skip
    cmp dword [arp_reply+18],0x02000406
    jne .skip
    mov eax,[arp_reply+28]
    cmp eax,[arp_gateway_ip]
    jne .skip
    mov eax,[arp_reply+38]
    cmp eax,[arp_station_ip]
    jne .skip
    mov cx,6
    mov si,arp_reply
    mov di,arp_station_mac
    repe cmpsb
    jne .skip
    mov cx,6
    mov si,arp_reply+32
    mov di,arp_station_mac
    repe cmpsb
    jne .skip
    mov cx,6
    mov si,arp_reply+6
    mov di,arp_reply+22
    repe cmpsb
    jne .skip
    test byte [arp_reply+22],1
    jnz .skip
    mov eax,[arp_reply+22]
    or ax,[arp_reply+26]
    jz .skip
    ; The second phase must see the same gateway MAC as the baseline.
    mov si,arp_reply+22
    mov di,gateway_mac
    mov cx,6
    cmp byte [gateway_known],0
    jne .same
    rep movsb
    mov byte [gateway_known],1
    jmp .accept
.same:
    repe cmpsb
    jne .skip
.accept:
    mov byte [got_reply],1
.skip:
    pop es
    pop ds
    popa
.return:
    retf

bios_puts:
    ; No DOS calls while registered: DOS Ctrl-Break may terminate an app.
    pusha
    mov si,dx
.next:
    lodsb
    cmp al,'$'
    je .done
    mov ah,0x0e
    mov bx,0x0007
    int 0x10
    jmp .next
.done:
    popa
    ret

%ifdef AUTO_RECOVERY_CLIENT
console_cancel:
    mov ah,1
    int 0x16
    jz .clear
    xor ah,ah
    int 0x16
    cmp al,27
    je .esc
.clear:
    clc
    ret
.esc:
    stc
    ret
%endif

console_key:
    push ebx
    push ecx
    push edx
    call ticks
    mov edx,eax
    mov ecx,4000000
.poll:
    mov ah,1
    int 0x16
    jnz .read
    call ticks
    cmp eax,edx
    jb .escape
    sub eax,edx
    cmp eax,540
    jae .escape
    dec ecx
    jnz .poll
    jmp .escape
.read:
    xor ah,ah
    int 0x16
    cmp al,27
    je .escape
    and al,0xdf
    clc
    jmp .done
.escape:
    stc
.done:
    pop edx
    pop ecx
    pop ebx
    ret

ticks:
    push fs
    pushf
    cli
    xor ax,ax
    mov fs,ax
    mov eax,[fs:0x46c]
    popf
    pop fs
    ret

%ifdef AUTO_RECOVERY_CLIENT
%include "crates/ferric-ath-provider/asm/athauto_tsc.inc"
%endif

pace:
%ifdef AUTO_RECOVERY_CLIENT
    ; BIOS ticks still pace each probe. The TSC only bounds the wait;
    ; it never substitutes for BIOS progress. 1.5B cycles is ~2 s on
    ; the 750 MHz target, comfortably beyond eight normal BIOS ticks.
    push ebx
    push ecx
    push edx
    push esi
    push edi
    call ticks
    mov ebx,eax
    call read_pace_cycles
    mov esi,eax
    mov edi,edx
    mov ecx,64000000    ; backstop if both clocks stop
.spin:
    call read_pace_cycles
    sub eax,esi
    sbb edx,edi
    jnz .stop           ; wrapped/backward or already above budget
    cmp eax,1500000000
    jae .stop
    call ticks
    cmp eax,ebx
    jb .stop            ; midnight or clock anomaly
    sub eax,ebx
    cmp eax,8
    jae .ok
    dec ecx
    jnz .spin
.stop:
    stc
    jmp .out
.ok:
    clc
.out:
    pop edi
    pop esi
    pop edx
    pop ecx
    pop ebx
    ret
%else
    ; 8 BIOS ticks between trials; capped spins refuse a stalled BIOS clock.
    push ecx
    push edx
    call ticks
    mov edx,eax
    mov ecx,4000000
.spin:
    call ticks
    cmp eax,edx
    jb .stop       ; midnight or clock anomaly
    sub eax,edx
    cmp eax,8
    jae .ok
    dec ecx
    jnz .spin
.stop:
    stc
    jmp .out
.ok:
    clc
.out:
    pop edx
    pop ecx
    ret
%endif

read_ipv4:
    push di
    mov di,ip_input
    push ds
    pop es
    mov cx,16
    xor ax,ax
    rep stosb
    mov di,ip_input
    mov cx,15
    call line
    pop di
    jc .bad
    mov si,ip_input
    mov cx,4
.octet:
    xor bx,bx
    xor dx,dx
.digits:
    lodsb
    cmp al,'0'
    jb .delimiter
    cmp al,'9'
    ja .bad
    and ax,0x000f
    inc dx
    cmp dx,3
    ja .bad
    imul bx,bx,10
    add bx,ax
    cmp bx,255
    ja .bad
    jmp .digits
.delimiter:
    test dx,dx
    jz .bad
    mov [di],bl
    inc di
    dec cx
    jz .final
    cmp al,'.'
    jne .bad
    jmp .octet
.final:
    test al,al
    jnz .bad
    cmp byte [di-4],0
    je .bad
    cmp byte [di-4],127
    je .bad
    cmp byte [di-4],224
    jae .bad
    cmp byte [di-1],0xff
    je .bad
    clc
    ret
.bad:
    stc
    ret

pkt_vector: dd 0
pkt_handle: dw 0
receive_on: db 0
got_reply: db 0
gateway_known: db 0
gateway_mac: times 6 db 0
arp_type: db 8,6
arp_packet: times 6 db 0xff
arp_src: times 6 db 0
    db 8,6, 0,1, 8,0, 6,4, 0,1
arp_station_mac: times 6 db 0
arp_station_ip: times 4 db 0
    times 6 db 0
arp_gateway_ip: times 4 db 0
    times 18 db 0
ip_input: times 16 db 0
arp_reply: times 1514 db 0
msg_station_ip: db 'Your current leased DOS IPv4 address: $'
msg_gateway_ip: db 'Your local gateway IPv4 address: $'
msg_baseline: db 'Checking the local gateway before the interruption.',13,10,'$'
msg_begin: db 'Press L when ready for a brief controlled AP interruption; Esc cancels.',13,10,'$'
msg_interrupt: db 'Interrupt the same AP now. Waiting for bounded loss evidence.',13,10,'$'
msg_restore: db 'Loss observed. After the same AP returns press R; Esc cancels.',13,10,'$'
msg_post: db 'Fresh WPA2 rejoin succeeded. Checking the same local gateway.',13,10,'$'
msg_callback_retained: db 'Packet release could not be verified. Wiped, inert callback kept; reboot before reuse.',13,10,'$'
%ifdef AUTO_RECOVERY_CLIENT
msg_watch: db 'Watching this association for a brief local AP interruption. Esc cancels.',13,10,'$'
msg_wait_return: db 'Loss observed. Looking for the saved network on this channel; Esc cancels.',13,10,'$'
%endif

%ifdef AUTO_RECOVERY_CLIENT
msg_tsc_unavailable: db 'ATHAUTO: precheck=cpu-timestamp-counter-unavailable',13,10,'$'
refusal_messages: dw msg_rf1,msg_rf2,msg_rf3,msg_rf4,msg_rf5,msg_rf6,msg_rf7,msg_rf8,msg_rf9
msg_rf1: db 'ATHAUTO: handoff=packet-vector-changed',13,10,'$'
msg_rf2: db 'ATHAUTO: handoff=checkpoint-ineligible',13,10,'$'
msg_rf3: db 'ATHAUTO: handoff=request-or-callback',13,10,'$'
msg_rf4: db 'ATHAUTO: handoff=resident-state',13,10,'$'
msg_rf5: db 'ATHAUTO: handoff=association-or-arena-changed',13,10,'$'
msg_rf6: db 'ATHAUTO: handoff=ssid-mismatch',13,10,'$'
msg_rf7: db 'ATHAUTO: handoff=scan-selector-invalid',13,10,'$'
msg_rf8: db 'ATHAUTO: handoff=return-evidence-not-ready',13,10,'$'
msg_rf9: db 'ATHAUTO: handoff=loss-evidence-not-pending',13,10,'$'
msg_refusal_dispatch: db 'ATHAUTO: handoff=dispatch-refused',13,10,'$'
msg_refusal_unknown: db 'ATHAUTO: handoff=unclassified-refusal',13,10,'$'
msg_cancelled: db 'ATHAUTO: watch-cancelled',13,10,'$'
msg_resident_enter: db 'ATHAUTO: entering resident recovery.',13,10,'$'
msg_resident_return: db 'ATHAUTO: resident recovery returned.',13,10,'$'
msg_cross_scan: db 'No return on the original channel. Trying one passive scan.',13,10,'$'
msg_cross_no_peer: db 'Cross-channel scan: saved WPA2 network not confirmed.',13,10,'$'
scan_count_labels: dw msg_count_rx,msg_count_ssid,msg_count_channel,msg_count_eligible
msg_count_rx: db 'ATHAUTO: scan rx=$'
msg_count_ssid: db ' ssid=$'
msg_count_channel: db ' channel-reject=$'
msg_count_eligible: db ' eligible=$'
msg_cross_unsafe: db 'Cross-channel scan: retained RX checks refused.',13,10,'$'
msg_cross_auth: db 'Cross-channel scan finished, but the fresh connection failed.',13,10,'$'
alternate_join: db 0
msg_alternate_join: db 'New AP authenticated. Checking the previous gateway.',13,10,'$'
msg_alternate_gateway: db 'Previous gateway not verified. Run DHCP before using network apps.',13,10,'$'
baseline_failure: dw 0
precheck_message: dw 0
msg_precheck_send: db 'ATHAUTO: precheck=arp-send-refused',13,10,'$'
msg_precheck_clock: db 'ATHAUTO: precheck=clock-wait-failed',13,10,'$'
msg_precheck_reply: db 'ATHAUTO: precheck=no-matching-gateway-reply',13,10,'$'
msg_precheck_beacon: db 'ATHAUTO: precheck=no-matching-current-ap-beacon',13,10,'$'
%endif
