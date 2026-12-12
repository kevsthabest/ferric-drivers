; Experimental connector. Read 32 private seed bytes from NONCE.BIN,
; prompt without echo for credentials; never pass secrets on command line.
cpu 386
bits 16
org 0x100
%ifdef AUTO_BEACON
 %define FILE_CREDENTIALS 1
%elifdef AUTO_RECOVERY_CLIENT
 %define FILE_CREDENTIALS 1
%endif
%ifdef RECOVERY_CLIENT
  %ifdef AUTO_RECOVERY_CLIENT
   %define CONNECT_NAME 'ATHAUTO: '
  %else
   %define CONNECT_NAME 'ATHRECOV: '
  %endif
 %define CONNECT_CALL 0x2f
%elifdef REJOIN_ONLY
 %define CONNECT_NAME 'ATHJOIN: '
 %define CONNECT_CALL 0x2e
%else
 %define CONNECT_NAME 'ATHCONN: '
 %define CONNECT_CALL 0x25
%endif
start:
 cld
 mov sp,stack_top
 push cs
 pop ds
 push cs
 pop es
 mov bx,(program_end-$$+0x100+15)/16
 mov ah,0x4a
 int 0x21
 jc .allocfail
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
 ; Probe state before prompting or reading secrets.
 push cs
 pop es
 mov di,probe
 mov ax,0x0e
 call far [entry]
 jc .query_fail
 test ax,ax
 jnz .query_fail
 cmp byte [probe+1],4
 jne .unready
 ; Ask before opening the nonce file, accepting credentials or allocating DMA.
%ifdef RECOVERY_CLIENT
%ifdef AUTO_RECOVERY_CLIENT
 xor cx,cx
 mov cl,[0x80]
 cmp cx,127
 ja .invalid
 mov si,0x81
 call tail_spaces
 jcxz .recovery_tail_ok
 cmp cx,2
 jb .invalid
 cmp byte [si],'/'
 jne .invalid
 mov al,[si+1]
 and al,0xdf
 cmp al,'F'
 jne .invalid
 add si,2
 sub cx,2
 call tail_spaces
 test cx,cx
 jnz .invalid
 mov byte [from_file],1
.recovery_tail_ok:
%else
 cmp byte [0x80],0
 jne .invalid
%endif
 mov ax,0x002f
 xor bx,bx
 call far [entry]
 jc .policy_unknown
 test ax,ax
 jnz .policy_refused
 mov [request+112],ecx
 mov [request+116],edx
 jmp .read_seed
%endif
 mov ax,0x26
 call far [entry]
 jc .policy_unknown
 cmp bx,0x5746
 jne .policy_unknown
%ifdef REJOIN_ONLY
 ; Await a real park. Refuse before opening the seed or accepting credentials.
 cmp ax,4
 jne .policy_refused
 cmp byte [0x80],0
 jne .invalid
%endif
 cmp ax,6
 je .dma_blocked
 cmp ax,5
 je .policy_refused
 cmp ax,4
 je .save_mode
 cmp ax,8
 je .save_mode
 test ax,ax
 jnz .policy_unknown
.save_mode:
 mov [mode],al
%ifdef AUTO_BEACON
 ; No switches selects discovery in image mode. /M and /F
 ; are explicit standalone first-connect options.
 xor cx,cx
 mov cl,[0x80]
 cmp cx,127
 ja .invalid
 mov si,0x81
 call tail_spaces
 jcxz .default_mode
 cmp byte [mode],8
 jne .invalid
 cmp cx,2
 jb .invalid
 cmp byte [si],'/'
 jne .invalid
 mov al,[si+1]
 and al,0xdf
 mov bl,al
 add si,2
 sub cx,2
 call tail_spaces
 test cx,cx
 jnz .invalid
 cmp bl,'M'
 je .read_seed
 cmp bl,'F'
 jne .invalid
 mov byte [from_file],1
 jmp .auto_select
.default_mode:
 cmp byte [mode],8
 jne .read_seed
.auto_select:
 mov byte [auto],1
%endif
.read_seed:
 mov ax,0x3d00
 mov dx,nonce_file
 int 0x21
 jc .invalid
 mov bx,ax
 mov dx,request+160
 mov cx,33
 mov ah,0x3f
 int 0x21
 pushf
 push ax
 mov ah,0x3e
 int 0x21
 pop ax
 popf
 jc .invalid
 cmp ax,32
 jne .invalid
%ifdef FILE_CREDENTIALS
 cmp byte [from_file],1
 jne .prompt
 call load_creds
 jnc .credentials_ready
 mov dx,msg_credentials
 call puts
 jmp .invalid
.prompt:
%endif
 ; SSID, channel and BSSID input. Password is never echoed.
 mov dx,msg_ssid
 call puts
 mov di,request+16
 mov cx,32
 call line
 jc .invalid
 test ax,ax
 jz .invalid
 mov [request],al
%ifdef AUTO_BEACON
 cmp byte [auto],1
 je .password
%endif
 mov dx,msg_channel
 call puts
 mov di,small
 mov cx,2
 call line
 jc .invalid
 cmp ax,1
 jb .invalid
 cmp ax,2
 ja .invalid
 mov al,[small]
 sub al,'0'
 cmp al,9
 ja .invalid
 cmp byte [small+1],0
 je .channel
 cmp al,1
 jne .invalid
 mov al,[small+1]
 sub al,'0'
 cmp al,1
 ja .invalid
 add al,10
.channel:
 test al,al
 jz .invalid
 mov [request+3],al
 mov dx,msg_bssid
 call puts
 mov di,small
 mov cx,12
 call line
 jc .invalid
 cmp ax,12
 jne .invalid
 mov si,small
 mov di,request+4
 mov cx,6
.hexloop:
 lodsb
 call hex
 jc .invalid
 shl al,4
 mov bl,al
 lodsb
 call hex
 jc .invalid
 or al,bl
 stosb
 loop .hexloop
.password:
 mov dx,msg_pass
 call puts
 mov di,request+48
 mov cx,63
 call line
 jc .invalid
 cmp ax,8
 jb .invalid
 mov [request+1],al
%ifdef FILE_CREDENTIALS
.credentials_ready:
%endif
%ifdef RECOVERY_CLIENT
%ifdef AUTO_RECOVERY_CLIENT
 push cs
 pop es
 mov di,request
 mov ax,0x002f
 mov bx,4
 call far [entry]
 jc .recovery_profile_refused
 test ax,ax
 jnz .recovery_profile_status
%endif
 call recovery_client
 mov [status],ax
 jmp .exit
%ifdef AUTO_RECOVERY_CLIENT
.recovery_profile_status:
 cmp ax,6
 jne .recovery_profile_refused
 mov dx,msg_profile_ssid
 jmp .recovery_profile_report
.recovery_profile_refused:
 mov dx,msg_profile_refused
.recovery_profile_report:
 call puts
 mov word [status],5
 jmp .exit
%endif
%endif
%ifdef REJOIN_ONLY
 jmp .reuse
%else
 cmp byte [mode],4
 je .reuse
 cmp byte [mode],8
 je .image
 mov bx,1024
 mov ah,0x48
 int 0x21
 jc .allocfail
 mov [dma],ax
 mov bx,ax
 jmp .connect
.image:
%ifdef CONNECT_RESULT
%ifdef AUTO_BEACON
 cmp byte [auto],1
 je .discover_notice
%endif
 call report_target
%ifdef AUTO_BEACON
 jmp .image_call
.discover_notice:
 mov dx,msg_discover
 call puts
.image_call:
%endif
%endif
 mov bx,0xffff
 jmp .connect
%endif
.reuse:
 xor bx,bx
.connect:
 push cs
 pop es
 mov di,request
 mov ax,CONNECT_CALL
 call far [entry]
 pushf
 cmp byte [mode],0
 jne .reconnect_result
 popf
 jc .retain
 mov [status],ax
 test ax,ax
 jz .resident
 cmp ax,7
 je .retain
 mov es,[dma]
 mov ah,0x49
 int 0x21
 jc .retain
 jmp .exit
.reconnect_result:
 popf
%ifdef REJOIN_ONLY
 jc .reconnect_carry
 cmp ax,7
 jne .reconnect_exit
 mov edx,eax
 shr edx,16
 cmp dh,0xa7
 jne .reconnect_exit
 cmp dl,1
 jb .reconnect_exit
 cmp dl,12
 ja .reconnect_exit
 mov [join_detail],dl
 jmp .reconnect_exit
.reconnect_carry:
%elifdef AUTO_BEACON
 jc .reconnect_carry
 cmp byte [auto],1
 jne .reconnect_exit
 ; Read the separately tagged resolved AP without altering retained diagnostics.
 cmp byte [request+14],0xb1
 jne .reconnect_exit
 cmp byte [request+15],1
 jb .reconnect_exit
 cmp byte [request+15],11
 ja .reconnect_exit
 test byte [request+16],1
 jnz .reconnect_exit
 push ax
 mov al,[request+15]
 mov si,request+16
 call report_at
 pop ax
 jmp .reconnect_exit
.reconnect_carry:
%else
 jnc .reconnect_exit
%endif
 mov ax,7
%ifdef CONNECT_RESULT
 jmp .store_result
%endif
.reconnect_exit:
%ifdef CONNECT_RESULT
 ; Preserve the numeric return. Only a matching, carry-clear image
 ; transaction with status 7 may populate a reason before wipe.
 cmp byte [mode],8
 jne .store_result
 cmp ax,7
 jne .store_result
 cmp word [request+1],0x524b
 jne .store_result
 cmp byte [request+3],0xa7
 jne .store_result
 mov dl,[request]
 cmp dl,1
 jb .store_result
%ifdef AUTO_BEACON
 cmp dl,5
%else
 cmp dl,3
%endif
 ja .store_result
 mov [retain_stage],dl
%ifdef START_DETAIL
 cmp dl,1
 jne .session_reply
 cmp byte [request+5],0xd3
 jne .store_result
 cmp byte [request+8],0xd6
 jne .store_result
 mov dl,[request+4]
 cmp dl,1
 jb .store_result
 cmp dl,9
 ja .store_result
 mov [start_check],dl
 cmp dl,3
 jne .store_result
 mov dl,[request+6]
 mov [start_radio],dl
 jmp .store_result
.session_reply:
%endif
 cmp dl,2
 jne .store_result
 cmp byte [request+5],0xd3
 jne .store_result
 mov dl,[request+4]
 cmp dl,11
 ja .store_result
 mov [session_detail],dl
 cmp dl,6
 jne .store_result
 cmp byte [request+8],0xd4
 jne .store_result
 cmp byte [request+6],0x3f
 ja .store_result
 cmp byte [request+7],7
 ja .store_result
 mov dl,[request+6]
 mov [auth_tx],dl
 mov dl,[request+7]
 mov [auth_rx],dl
 mov byte [auth_valid],1
 test byte [auth_tx],4
 jz .store_result
 cmp byte [request+9],0xd5
 jne .store_result
 test byte [request+10],1
 jnz .store_result
 mov dx,[request+10]
 mov [auth_s0],dx
 mov dx,[request+12]
 mov [auth_s0+2],dx
 mov byte [auth_s0_valid],1
.store_result:
%endif
 mov [status],ax ; existing resident owns the DMA block, not this process
 jmp .exit
.retain:
 mov word [status],7
.resident:
 call wipe
 call report
 mov dx,(program_end-$$+0x100+15)/16
 mov ax,[status]
 mov ah,0x31
 int 0x21
.invalid:
 mov word [status],1
 jmp .exit
.query_fail:
 mov dx,msg_query_fail
 call puts
 mov word [status],5
 jmp .exit
.unready:
 mov dx,msg_unready
 call puts
 mov word [status],5
 jmp .exit
.policy_refused:
 mov dx,msg_policy_refused
 call puts
 mov word [status],5
 jmp .exit
.allocfail:
 mov word [status],3
 jmp .exit
.dma_blocked:
 mov dx,msg_dma_blocked
 call puts
 mov word [status],6
 jmp .exit
.policy_unknown:
 mov dx,msg_policy_unknown
 call puts
 mov word [status],5
 jmp .exit
.missing:
 mov word [status],9
.exit:
 call wipe
 call report
 mov ax,[status]
 mov ah,0x4c
 int 0x21
; Read bounded line without echo; backspace supported, ESC aborts.
; Drain overlong line and reject rather than truncate.
line:
 push bx
 push dx
 push si
 push es
 push ds
 pop es
 mov si,di
 xor bx,bx
.next:
 mov ah,8
 int 0x21
 cmp al,13
 je .done
 cmp al,27
 je .bad
 cmp al,8
 je .back
 cmp al,32
 jb .bad
 cmp bx,cx
 jae .drain
 stosb
 inc bx
 jmp .next
.back:
 test bx,bx
 jz .next
 dec bx
 dec di
 mov byte [di],0
 jmp .next
.drain:
 mov ah,8
 int 0x21
 cmp al,13
 jne .drain
.bad:
 stc
 jmp .return
.done:
 mov ax,bx
 clc
.return:
 pushf
 push ax
 mov dx,crlf
 call puts
 pop ax
 popf
 pop es
 pop si
 pop dx
 pop bx
 ret
%ifdef FILE_CREDENTIALS
; The file is read-only and opt-in. A short/malformed file must never
; reach the resident; neither contents nor the passphrase are printed.
load_creds:
 mov ax,0x3d00
 mov dx,credentials_file
 int 0x21
 jc .bad
 mov bx,ax
 mov dx,credentials_buf
 mov cx,100
 mov ah,0x3f
 int 0x21
 pushf
 push ax
 mov ah,0x3e
 int 0x21
 pop cx
 jc .close_bad
 popf
 jc .bad
 cmp cx,100
 jae .bad
 push ds
 pop es
 mov si,credentials_buf
 mov di,request+16
 mov bx,32
 call credential_line
 jc .bad
 test ax,ax
 jz .bad
 mov [request],al
 mov di,request+48
 mov bx,63
 call credential_line
 jc .bad
 cmp ax,8
 jb .bad
 test cx,cx
 jnz .bad
 mov [request+1],al
 clc
 jmp .clean
.close_bad:
 popf
.bad:
 stc
.clean:
 pushf
 push ds
 pop es
 mov di,credentials_buf
 mov cx,100
 xor ax,ax
 cld
 rep stosb
 popf
 ret

; DS:SI source, CX bytes left, ES:DI destination and BX max length.
; Preserve spaces and DOS code-page bytes in SSIDs, reject control bytes.
; A WPA2 passphrase is printable ASCII (7-bit).
credential_line:
 xor dx,dx
.next:
 jcxz .done
 lodsb
 dec cx
 cmp al,10
 je .done
 cmp al,13
 je .cr
 cmp al,32
 jb .bad
 cmp al,127
 je .bad
 cmp bx,63
 jne .copy
 cmp al,126
 ja .bad
.copy:
 cmp dx,bx
 jae .bad
 stosb
 inc dx
 jmp .next
.cr:
 jcxz .bad
 lodsb
 dec cx
 cmp al,10
 jne .bad
.done:
 mov ax,dx
 clc
 ret
.bad:
 stc
 ret

%ifdef AUTO_RECOVERY_CLIENT
msg_profile_ssid: db CONNECT_NAME,'precheck=ssid-mismatch (use the same profile as ATHCONN).',13,10,'$'
msg_profile_refused: db CONNECT_NAME,'precheck=active-association-refused.',13,10,'$'
%endif
from_file: db 0
credentials_file: db 'WIFI.CFG',0
credentials_buf: times 100 db 0
msg_credentials: db CONNECT_NAME,'Cannot read valid WIFI.CFG (two lines: SSID and WPA2 passphrase).',13,10,'$'

tail_spaces:
 jcxz .done
 cmp byte [si],' '
 je .next
 cmp byte [si],9
 jne .done
.next:
 inc si
 dec cx
 jmp tail_spaces
.done:
 ret
%endif
hex:
 cmp al,'0'
 jb .bad
 cmp al,'9'
 jbe .digit
 and al,0xdf
 cmp al,'A'
 jb .bad
 cmp al,'F'
 ja .bad
 sub al,'A'-10
 clc
 ret
.digit:
 sub al,'0'
 clc
 ret
.bad:
 stc
 ret
wipe:
 push es
 push ds
 pop es
 xor ax,ax
 mov di,request
 mov cx,193
 rep stosb
 pop es
 ret
puts:
 mov ah,9
 int 0x21
 ret
report:
 mov dx,msg_status
 call puts
 mov dl,[status]
 add dl,'0'
 mov ah,2
 int 0x21
%ifdef REJOIN_ONLY
 cmp word [status],7
 jne .join_newline
 movzx bx,byte [join_detail]
 shl bx,1
 mov dx,[join_details+bx]
 call puts
.join_newline:
%endif
%ifdef CONNECT_RESULT
 cmp byte [mode],8
 jne .newline
 cmp word [status],7
 jne .newline
 mov dx,msg_unknown
 cmp byte [retain_stage],1
 jne .not_start
 mov dx,msg_start
.not_start:
 cmp byte [retain_stage],2
 jne .not_cleanup
 mov dx,msg_cleanup
.not_cleanup:
 cmp byte [retain_stage],3
 jne .stage_text
 mov dx,msg_state
.stage_text:
%ifdef AUTO_BEACON
 cmp byte [retain_stage],4
 jne .not_scan_miss
 mov dx,msg_scan_miss
.not_scan_miss:
 cmp byte [retain_stage],5
 jne .not_scan_io
 mov dx,msg_scan_io
.not_scan_io:
%endif
 call puts
%ifdef START_DETAIL
 cmp byte [retain_stage],1
 jne .session_report
 cmp byte [start_check],0
 je .newline
 mov dx,msg_start_check
 call puts
 mov al,[start_check]
 call hex_byte
 cmp byte [start_check],3
 jne .newline
 mov dx,msg_start_radio
 call puts
 mov al,[start_radio]
 call hex_byte
 jmp .newline
.session_report:
%endif
 cmp byte [retain_stage],2
 jne .newline
 xor bx,bx
 mov bl,[session_detail]
 shl bx,1
 mov dx,[details+bx]
 call puts
 cmp byte [auth_valid],1
 jne .newline
 mov dx,msg_auth_tx
 call puts
 mov al,[auth_tx]
 call hex_byte
 mov dx,msg_auth_rx
 call puts
 mov al,[auth_rx]
 call hex_byte
 cmp byte [auth_s0_valid],1
 jne .newline
 mov dx,msg_auth_s0
 call puts
 mov al,[auth_s0+3]
 call hex_byte
 mov al,[auth_s0+2]
 call hex_byte
 mov al,[auth_s0+1]
 call hex_byte
 mov al,[auth_s0]
 call hex_byte
.newline:
%endif
 mov dx,crlf
 call puts
 ret
%ifdef CONNECT_RESULT
; Print non-secret decoded request BSSID/channel and probed station MAC
; before AX=0x25 so blind-input typos are visible without exposing secrets.
report_target:
%ifdef AUTO_BEACON
 ; report_at takes the channel in AL and decoded BSSID at DS:SI.
 push ax
 push si
 mov al,[request+3]
 mov si,request+4
 call report_at
 pop si
 pop ax
 ret
report_at:
%endif
 push ax
 push bx
 push cx
 push dx
 push si
%ifdef AUTO_BEACON
 push ax
%endif
 mov dx,msg_target_bssid
 call puts
%ifndef AUTO_BEACON
 mov si,request+4
%endif
 call print_mac
 mov dx,msg_target_ch
 call puts
%ifdef AUTO_BEACON
 pop ax
%else
 mov al,[request+3]
%endif
 cmp al,10
 jb .ch_one
 sub al,10
 push ax
 mov dl,'1'
 mov ah,2
 int 0x21
 pop ax
.ch_one:
 add al,'0'
 mov dl,al
 mov ah,2
 int 0x21
 mov dx,msg_target_sta
 call puts
 cmp byte [probe+34],1
 jne .sta_invalid
 mov si,probe+36
 call print_mac
 jmp .target_done
.sta_invalid:
 mov dx,msg_sta_invalid
 call puts
.target_done:
 mov dx,crlf
 call puts
 pop si
 pop dx
 pop cx
 pop bx
 pop ax
 ret

print_mac:
 mov cx,6
.mac_next:
 lodsb
 call hex_byte
 dec cx
 jz .mac_done
 mov dl,':'
 mov ah,2
 int 0x21
 jmp .mac_next
.mac_done:
 ret

hex_byte:
 push ax
 shr al,4
 call hex_digit
 pop ax
 and al,15
hex_digit:
 add al,'0'
 cmp al,'9'
 jbe .ready
 add al,7
.ready:
 mov dl,al
 mov ah,2
 int 0x21
 ret
%endif
%ifdef AUTO_BEACON
auto: db 0
msg_discover: db 'ATHCONN: selecting AP from beacons',13,10,'$'
msg_scan_miss: db ' stage=no-matching-wpa2-ap-retained$'
msg_scan_io: db ' stage=scan-incomplete-retained$'
%endif
entry: dd 0
mode: db 0
dma: dw 0
status: dw 0
%ifdef CONNECT_RESULT
retain_stage: db 0
%ifdef START_DETAIL
start_check: db 0
start_radio: db 0
msg_start_check: db ' start-check=$'
msg_start_radio: db ' radio=$'
%endif
session_detail: db 0
auth_valid: db 0
auth_tx: db 0
auth_rx: db 0
auth_s0_valid: db 0
auth_s0: dd 0
msg_target_bssid: db 'ATHCONN: bssid=$'
msg_target_ch: db ' ch=$'
msg_target_sta: db ' sta=$'
msg_sta_invalid: db 'invalid$'
msg_auth_s0: db ' auth-s0=$'
msg_auth_tx: db ' auth-tx=$'
msg_auth_rx: db ' auth-rx=$'
details: dw det_unknown,det_check,det_quiesce,det_tune,det_tx,det_rx,det_auth
         dw det_assoc,det_handshake,det_key,det_transport,det_input
det_unknown: db ' detail=unknown$'
det_check: db ' detail=session-input$'
det_quiesce: db ' detail=pre-rx-stop$'
det_tune: db ' detail=channel-tune$'
det_tx: db ' detail=tx-setup$'
det_rx: db ' detail=rx-start$'
det_auth: db ' detail=80211-auth$'
det_assoc: db ' detail=association$'
det_handshake: db ' detail=wpa2-handshake$'
det_key: db ' detail=key-install$'
det_transport: db ' detail=post-rx-transport$'
det_input: db ' detail=post-rx-link-input$'
msg_unknown: db ' stage=unknown$'
msg_start: db ' stage=start-retained$'
msg_cleanup: db ' stage=session-cleanup-retained$'
msg_state: db ' stage=state-unavailable$'
%endif
%ifdef REJOIN_ONLY
join_detail: db 0
join_details: dw join_unknown,join_retained,join_endpoint,join_tx,join_raw_entry
              dw join_auth,join_assoc,join_wpa2,join_transport,join_keys
              dw join_raw_restore,join_filter,join_input
join_unknown: db ' stage=rejoin-retained detail=unreported$'
join_retained: db ' stage=rejoin-retained detail=retained-state$'
join_endpoint: db ' stage=rejoin-retained detail=endpoint$'
join_tx: db ' stage=rejoin-retained detail=tx-not-retired$'
join_raw_entry: db ' stage=rejoin-retained detail=raw-rx-entry$'
join_auth: db ' stage=rejoin-retained detail=80211-auth$'
join_assoc: db ' stage=rejoin-retained detail=association$'
join_wpa2: db ' stage=rejoin-retained detail=wpa2-handshake$'
join_transport: db ' stage=rejoin-retained detail=session-transport$'
join_keys: db ' stage=rejoin-retained detail=key-install$'
join_raw_restore: db ' stage=rejoin-retained detail=raw-rx-restore$'
join_filter: db ' stage=rejoin-retained detail=connected-filter$'
join_input: db ' stage=rejoin-retained detail=invalid-session-input$'
%endif
probe: times 44 db 0
small: times 12 db 0
request: times 193 db 0
nonce_file: db 'NONCE.BIN',0
msg_ssid: db 'SSID (hidden input): $'
msg_channel: db 'Channel 1-11: $'
msg_bssid: db 'BSSID (12 hex digits): $'
msg_pass: db 'WPA2 passphrase (hidden): $'
msg_dma_blocked: db CONNECT_NAME,'Standalone Wi-Fi DMA is disabled in this driver.',13,10,'$'
msg_policy_unknown: db CONNECT_NAME,'Cannot verify Wi-Fi DMA policy; use matching driver and client.',13,10,'$'
msg_query_fail: db CONNECT_NAME,'Could not read probe state.',13,10,'$'
msg_unready: db CONNECT_NAME,'No active probe. Run ATHPROBE after CBSTART; ATHDIAG stops its probe.',13,10,'$'
msg_policy_refused: db CONNECT_NAME,'The resident refused this connection state.',13,10,'$'
msg_status: db CONNECT_NAME,'status=$'
crlf: db 13,10,'$'
%ifdef RECOVERY_CLIENT
%include "crates/ferric-ath-provider/asm/athrecov.inc"
%endif
align 2
times 512 db 0
stack_top:
program_end:
