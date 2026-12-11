; SPDX-License-Identifier: GPL-2.0-only
; Empty: inventory. /G: check ABI grade. /P or /S: legacy refusals.
cpu 386
bits 16
org 100h
%ifdef AUDIO_EVIDENCE
 %ifdef AUDIO_SETUP
  %error setup and evidence clients are mutually exclusive
 %endif
 ; Reuse the exact report printer but refuse setup/legacy verbs below.
 %define AUDIO_SETUP 1
%endif
 cld
 push cs
 pop ds
 xor cx,cx
 mov cl,[80h]
 mov si,81h
 mov bp,1
.leading:
 jcxz .claimed_arg
 lodsb
 dec cx
 cmp al,' '
 je .leading
 cmp al,9
 je .leading
 cmp al,'/'
 jne .bad
 test cx,cx
 jz .bad
 lodsb
 dec cx
%ifdef AUDIO_EVIDENCE
 ; FreeDOS can preserve the case of a switch in the PSP command tail.
 ; Only the option letter is normalized, not its prefix or trailing input.
 and al,0xdf
%endif
 cmp al,'P'
 je .prep_arg
 cmp al,'S'
 je .status_arg
%ifdef AUDIO_SETUP
 cmp al,'E'
 jne .test_cold
 mov bp,7
 jmp .trailing
.test_cold:
 cmp al,'C'
 jne .test_setup
 mov bp,6
 jmp .trailing
.test_setup:
 cmp al,'N'
 jne .test_grade
 mov bp,3
 jmp .trailing
.test_grade:
%endif
 cmp al,'G'
 jne .bad
 mov bp,2
 jmp .trailing
.status_arg:
 mov bp,0x22
 jmp .trailing
.prep_arg:
 mov bp,0x2b
.trailing:
 jcxz .claimed_arg
 lodsb
 dec cx
 cmp al,' '
 je .trailing
 cmp al,9
 je .trailing
 jmp .bad
.claimed_arg:
%ifdef AUDIO_EVIDENCE
 cmp bp,1
 je .evidence_arg_ok
 cmp bp,2
 je .evidence_arg_ok
 cmp bp,7
 jne .bad
.evidence_arg_ok:
%endif
 mov si,bp
.lookup:
 mov [verb],si
 mov ax,1684h
 mov bx,0fd0dh
 xor di,di
 mov es,di
 int 2fh
 push cs
 pop ds
 mov ax,es
 or ax,di
 jz .missing
 mov [entry],di
 mov [entry+2],es
 xor ax,ax
 call far [entry]
 jc .bad
%ifdef AUDIO_EVIDENCE
 cmp cx,4556h
 jne .bad
 cmp ax,0102h
%elifdef AUDIO_SETUP
 cmp ax,0101h
%else
 cmp ax,0100h
%endif
 jne .bad
 cmp bx,0fd0dh
 jne .bad
 cmp dx,414ch
 jne .bad
 mov ax,[verb]
%ifdef AUDIO_SETUP
 cmp ax,7
 jne .cold_arg
 mov cx,0x4556
 jmp .call
.cold_arg:
 cmp ax,6
 jne .setup_arg
 mov cx,0x434c
 jmp .call
.setup_arg:
 cmp ax,3
 jne .call
 mov cx,0x5345
.call:
%endif
 call far [entry]
 pushf
 push cs
 pop ds
 popf
 jc .unsupported
 cmp word [verb],2
 je .grade
%ifdef AUDIO_SETUP
 cmp word [verb],3
 je .setup
 cmp word [verb],6
 je .cold
 cmp word [verb],7
 je .evidence
%endif
 cmp word [verb],1
 jne .bad
 cmp dx,414ch
 jne .bad
 cmp bx,0fd0dh
 jne .bad
 cmp ax,3
 ja .bad
 jmp .exit
%ifdef AUDIO_SETUP
.evidence:
 cmp dx,414ch
 jne .bad
 test ax,ax
 jz .print_evidence
 cmp ax,7
 je .exit
 cmp ax,1
 jb .bad
 cmp ax,3
 ja .bad
 jmp .exit
.print_evidence:
 mov [ev_bar],ebx
 mov [ev_cmdpin],ecx
 mov [ev_route],esi
 mov [ev_meta],edi
 shr eax,16
 mov [ev_pic],ax
 mov ax,3573h ; DOS read of the conventional real-mode IRQ11 vector
 int 21h
 mov [ev_vector],bx
 mov [ev_vector+2],es
 mov dx,lab_bar
 mov ah,9
 int 21h
 mov eax,[ev_bar]
 call .hex8
 mov dx,lab_cmdpin
 mov ah,9
 int 21h
 mov eax,[ev_cmdpin]
 call .hex8
 mov dx,lab_route
 mov ah,9
 int 21h
 mov eax,[ev_route]
 call .hex8
 mov dx,lab_meta
 mov ah,9
 int 21h
 mov eax,[ev_meta]
 call .hex8
 mov dx,lab_pic
 mov ah,9
 int 21h
 mov ax,[ev_pic]
 call .hex4
 mov dx,lab_vec
 mov ah,9
 int 21h
 mov ax,[ev_vector+2]
 call .hex4
 mov dl,':'
 mov ah,2
 int 21h
 mov ax,[ev_vector]
 call .hex4
 mov dx,eol
 mov ah,9
 int 21h
 xor ax,ax
 jmp .exit
.hex4:
 shl eax,16
 mov cx,4
 jmp .hex
.hex8:
 mov cx,8
.hex:
 mov ebx,eax
.digit:
 rol ebx,4
 mov dl,bl
 and dl,0x0f
 add dl,'0'
 cmp dl,'9'
 jbe .put_digit
 add dl,'A'-'9'-1
.put_digit:
 push ebx
 push cx
 mov ah,2
 int 21h
 pop cx
 pop ebx
 loop .digit
 ret
.cold:
 cmp dx,414ch
 jne .bad
 cmp bx,0fd0dh
 jne .bad
 test cx,cx
 jnz .bad
 cmp ax,6
 je .exit
 cmp ax,7
 je .exit
 cmp ax,1
 jb .bad
 cmp ax,3
 ja .bad
 jmp .exit
.setup:
 cmp dx,414ch
 jne .bad
 cmp bx,0fd0dh
 jne .bad
 cmp ax,7
 ja .bad
 cmp ax,5
 je .bad
 cmp ax,6
 je .bad
 jmp .exit
%endif
.unsupported:
%ifdef AUDIO_SETUP
 cmp word [verb],3
 je .bad
 cmp word [verb],6
 je .bad
 cmp word [verb],7
 je .bad
%endif
 cmp word [verb],2
 je .bad
 cmp word [verb],1
 je .bad
 cmp ax,4
 jne .bad
 cmp dx,414ch
 jne .bad
 cmp bx,0fd0dh
 jne .bad
 jmp .exit
.grade:
%ifdef AUDIO_SETUP
 cmp ax,2
 je .grade_common
 cmp ax,3
 je .grade_common
%endif
 cmp ax,1
 jne .bad
%ifdef AUDIO_SETUP
.grade_common:
%endif
 test bx,bx
 jnz .bad
 test cx,cx
 jnz .bad
 cmp dx,414ch
 jne .bad
 mov dx,only_inventory
%ifdef AUDIO_SETUP
 cmp ax,1
 je .print_grade
 mov dx,codec_only
 cmp ax,2
 je .print_grade
 mov dx,retained
.print_grade:
%endif
 mov ah,9
 int 21h
 mov ax,4c00h
 int 21h
.bad:
 mov ax,8
 jmp .exit
.missing:
 mov ax,9
.exit:
 push ax
 mov ah,9
 mov dx,msg
 int 21h
 pop ax
 push ax
 mov dl,al
 add dl,'0'
 mov ah,2
 int 21h
 mov dx,eol
 mov ah,9
 int 21h
 pop ax
 mov ah,4ch
 int 21h
entry dd 0
verb dw 0
%ifdef AUDIO_SETUP
msg db 'ALISCHK: status=','$'
codec_only db 'ALISCHK: codec only; no playback lease',13,10,'$'
retained db 'ALISCHK: setup incomplete, resources retained; no playback lease',13,10,'$'
lab_bar db 'ALISCHK: BAR0=','$'
lab_cmdpin db ' CMDPIN=','$'
lab_route db ' ROUTE=','$'
lab_meta db ' ROUTEMETA=','$'
lab_pic db ' PICELCR=','$'
lab_vec db ' IRQ11VEC=','$'
ev_bar dd 0
ev_cmdpin dd 0
ev_route dd 0
ev_meta dd 0
ev_pic dw 0
ev_vector dd 0
%else
msg db 'ALIINFO: status=','$'
%endif
only_inventory db 'ALIINFO: inventory only; no setup or playback lease',13,10,'$'
eol db 13,10,'$'
