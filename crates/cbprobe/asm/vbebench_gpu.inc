; Shared VBEBENCH GPU path. All provider requests use conventional memory
; in the COM image via DPMI 0301h, never protected-mode heap pointers.

bench_preflight:
        push es
        xor di, di
        mov es, di
        mov ax, 1684h
        mov bx, 0FD04h
        int 2Fh
        mov [vbejlm_off], di
        mov ax, es
        mov [vbejlm_seg], ax
        or ax, di
        pop es
        jnz .present
        xor ax, ax
        cmp byte [bench_gpu], 0
        je .done
        inc ax
.done:
        ret
.present:
        push cs
        pop es
        mov di, vbe_caps_buf
        mov ax, 1
        call far [vbejlm_off]
        push cs
        pop es
        test ax, ax
        jnz .bad
        cmp dword [vbe_caps_buf], 0x10000
        jne .bad
        test dword [vbe_caps_buf+4], 0x12
        jnz .bad
        cmp byte [vbe_caps_buf+13], 2
        je .bad
        cmp byte [bench_gpu], 0
        je .ok
        cmp dword [vbe_caps_buf+8], 0x88201023
        jne .bad
.ok:
        xor ax, ax
        ret
.bad:
        mov ax, 1
        ret

; AX=operation, DI=COM buffer offset. Returns AX=status or FFFF on DPMI
; failure. Preserve other registers, including ES and the VRAM selector.
bench_provider:
        pushad
        push es
        mov [gpu_op], ax
        mov [gpu_arg], di
        call clear_rmregs
        mov ax, [gpu_op]
        mov [rm_eax], ax
        mov ax, [gpu_arg]
        mov [rm_edi], ax
        mov ax, [rm_cs]
        mov [rm_es], ax
        mov [rm_ds], ax
        mov [rm_ss], ax
        mov word [rm_sp], rm_stack_top
        mov ax, [vbejlm_seg]
        mov [rm_cs_reg], ax
        mov ax, [vbejlm_off]
        mov [rm_ip], ax
        push ds
        pop es
        xor edi, edi
        mov di, rm_regs
        xor cx, cx
        xor bx, bx
        mov ax, 0301h
        int 31h
        jc .host_error
        mov ax, [rm_eax]
        jmp .save
.host_error:
        mov ax, 0FFFFh
.save:
        mov [gpu_rc], ax
        pop es
        popad
        mov ax, [gpu_rc]
        ret

bench_gpu_test:
        ; mode geometry already validated, BIOS mode set, selector mapped.
        mov ax, [sel_w]
        mov [vbe_mode_desc], ax
        mov ax, [sel_h]
        mov [vbe_mode_desc+2], ax
        movzx eax, word [sel_pitch]
        mov [vbe_mode_desc+4], eax
        mov al, [sel_bpp]
        mov [vbe_mode_desc+8], al
        mov al, [mode_info+32]
        mov [vbe_mode_desc+9], al
        mov al, [mode_info+34]
        mov [vbe_mode_desc+10], al
        mov al, [mode_info+36]
        mov [vbe_mode_desc+11], al
        mov eax, [sel_phys]
        mov [vbe_mode_desc+12], eax
        mov eax, [fb_size]
        mov [vbe_mode_desc+16], eax
        mov ax, [sel_mode]
        or ax, 4000h
        mov [vbe_mode_desc+20], ax
        mov ax, 2
        mov di, vbe_mode_desc
        call bench_provider
        test ax, ax
        jnz .fail
        mov ax, 1
        mov di, vbe_caps_buf
        call bench_provider
        test ax, ax
        jnz .fail
        cmp byte [vbe_caps_buf+13], 2
        jne .fail
        test dword [vbe_caps_buf+4], 2
        jz .fail
        ; Timed GPU full-frame fills: same geometry and 32 passes as CPU.
        mov ax, [sel_w]
        mov [vbe_fill_req+4], ax
        mov ax, [sel_h]
        mov [vbe_fill_req+6], ax
        mov dword [vbe_fill_req+12], 0F0h
        call bench_ticks
        mov [bench_start], eax
        mov word [bench_remaining], 32
.fill_loop:
        movzx eax, word [bench_remaining]
        imul eax, eax, 010101h
        mov [vbe_fill_req+8], eax
        mov ax, 3
        mov di, vbe_fill_req
        call bench_provider
        test ax, ax
        jnz .fail
        dec word [bench_remaining]
        jnz .fill_loop
        call gpu_sync
        test ax, ax
        jnz .fail
        call bench_ticks
        sub eax, [bench_start]
        jnc .fill_ticks
        add eax, 1800B0h
.fill_ticks:
        mov [bench_write_ticks], eax
        ; Last fill is 0x00010101 or 0x0101. Compare entire visible surface.
        push es
        mov es, [lfb_sel]
        xor esi, esi
        xor edi, edi
.fill_row:
        push edi
        movzx ecx, word [sel_w]
.fill_pixel:
        cmp byte [sel_bpp], 32
        jne .fill16
        mov eax, [es:edi]
        and eax, 00FFFFFFh
        cmp eax, 00010101h
        lea edi, [edi+4]
        jmp .fill_compare
.fill16:
        cmp word [es:edi], 0101h
        lea edi, [edi+2]
.fill_compare:
        je .fill_next
        inc dword [bench_mismatches]
.fill_next:
        dec ecx
        jnz .fill_pixel
        pop edi
        movzx edx, word [sel_pitch]
        add edi, edx
        inc esi
        cmp si, [sel_h]
        jb .fill_row
        pop es
        cmp dword [bench_mismatches], 0
        jne .fail
        ; New providers also support bounded packed uploads. The old
        ; qualified ABI remains usable; report skipped rather than fake pass.
        test dword [vbe_caps_buf+4], 0x80
        jz .skip_upload
        call gpu_check_upload
        test ax, ax
        jnz .fail
        mov byte [gpu_upload_verified], 1
.skip_upload:
        ; Each overlap case starts from a fresh coordinate pattern. CPU
        ; accesses occur only after successful sync; one blit then sync.
        mov word [gpu_case], 0
.case_loop:
        call gpu_seed
        mov si, [gpu_case]
        shl si, 3
        mov eax, [gpu_cases+si]
        mov [vbe_blit_req], eax
        mov eax, [gpu_cases+si+4]
        mov [vbe_blit_req+4], eax
        mov dword [vbe_blit_req+8], 0x00400040
        mov dword [vbe_blit_req+12], 0CCh
        mov ax, 4
        mov di, vbe_blit_req
        call bench_provider
        test ax, ax
        jnz .fail
        call gpu_sync
        test ax, ax
        jnz .fail
        call gpu_verify
        cmp dword [bench_mismatches], 0
        jne .fail
        inc word [gpu_case]
        cmp word [gpu_case], 6
        jb .case_loop
        ; Time 32 non-overlapping copies of a half-screen rectangle.
        ; Seed once, then verify the final destination and all neighbors.
        call gpu_seed
        mov dword [vbe_blit_req], 0
        mov ax, [sel_h]
        shr ax, 1
        mov [vbe_blit_req+6], ax
        mov word [vbe_blit_req+4], 0
        mov [vbe_blit_req+10], ax
        mov ax, [sel_w]
        mov [vbe_blit_req+8], ax
        mov word [bench_remaining], 32
        call bench_ticks
        mov [bench_start], eax
.copy_loop:
        mov ax, 4
        mov di, vbe_blit_req
        call bench_provider
        test ax, ax
        jnz .fail
        dec word [bench_remaining]
        jnz .copy_loop
        call gpu_sync
        test ax, ax
        jnz .fail
        call bench_ticks
        sub eax, [bench_start]
        jnc .copy_ticks
        add eax, 1800B0h
.copy_ticks:
        mov [gpu_copy_ticks], eax
        call gpu_verify
        cmp dword [bench_mismatches], 0
        jne .fail
        mov byte [gpu_copy_done], 1
        jmp .release
.fail:
        mov byte [bench_error], 1
.release:
        mov ax, 6
        xor di, di
        call bench_provider
        test ax, ax
        jz .done
        mov byte [bench_error], 1
        mov byte [bench_release_failed], 1
.done:
        ret

; Validate the new upload opcode using a 16x16 rectangle and a
; coordinate oracle shared with the independent copy verification.
gpu_check_upload:
        call gpu_seed
        mov dword [vbe_blit_req], 0x00200020
        mov dword [vbe_blit_req+4], 0x00300030
        mov dword [vbe_blit_req+8], 0x00100010
        mov dword [vbe_blit_req+12], 0xCC
        mov dword [gpu_upload_packet], 0x00300030
        mov dword [gpu_upload_packet+4], 0x00100010
        mov dword [gpu_upload_packet+8], 1024
        cmp byte [sel_bpp],32
        je .length_ok
        mov dword [gpu_upload_packet+8],512
.length_ok:
        ; Reject a malformed length before any write.
        dec dword [gpu_upload_packet+8]
        mov ax,7
        mov di,gpu_upload_packet
        call bench_provider
        cmp ax,4
        jne .bad
        inc dword [gpu_upload_packet+8]
        ; Verify the untouched seed after rejected upload.
        push dword [vbe_blit_req+4]
        mov eax,[vbe_blit_req]
        mov [vbe_blit_req+4],eax
        call gpu_verify
        pop dword [vbe_blit_req+4]
        cmp dword [bench_mismatches],0
        jne .bad
        ; Fill tightly packed payload from independent source coordinates.
        push es
        push ds
        pop es
        xor edi,edi
        mov di,gpu_upload_packet+16
        mov esi,32
.row:
        mov ebx,32
.pixel:
        mov eax,ebx
        mov edx,esi
        call gpu_pattern
        cmp byte [sel_bpp],32
        jne .word
        a32 stosd
        jmp .next
.word:
        a32 stosw
.next:
        inc ebx
        cmp ebx,48
        jb .pixel
        inc esi
        cmp esi,48
        jb .row
        pop es
        mov ax,7
        mov di,gpu_upload_packet
        call bench_provider
        test ax,ax
        jnz .bad
        call gpu_verify
        cmp dword [bench_mismatches],0
        jne .bad
        xor ax,ax
        ret
.bad:
        mov ax,1
        ret

gpu_sync:
        mov ax, 5
        xor di, di
        jmp bench_provider

; Pattern derived from coordinates, not from VRAM after the blit.
; Input EAX=x, EDX=y, output EAX. 16-bit uses a mixed coordinate hash.
gpu_pattern:
        cmp byte [sel_bpp], 32
        jne .p16
        shl edx, 12
        or eax, edx
        xor eax, 005A1234h
        ret
.p16:
        imul edx, edx, 257
        xor eax, edx
        xor eax, 1234h
        ret

gpu_seed:
        push es
        mov es, [lfb_sel]
        xor esi, esi
        xor edi, edi
.row:
        push edi
        xor ebx, ebx
.pixel:
        mov eax, ebx
        mov edx, esi
        call gpu_pattern
        cmp byte [sel_bpp], 32
        jne .w16
        a32 stosd
        jmp .next
.w16:
        a32 stosw
.next:
        inc ebx
        cmp bx, [sel_w]
        jb .pixel
        pop edi
        movzx edx, word [sel_pitch]
        add edi, edx
        inc esi
        cmp si, [sel_h]
        jb .row
        pop es
        ret

gpu_verify:
        push es
        mov es, [lfb_sel]
        xor esi, esi
        xor edi, edi
.row:
        push edi
        xor ebx, ebx
.pixel:
        mov eax, ebx
        mov edx, esi
        ; For destination rectangle, translate to original source.
        movzx ecx, word [vbe_blit_req+4]
        cmp eax, ecx
        jb .expected
        sub eax, ecx
        movzx ecx, word [vbe_blit_req+8]
        cmp eax, ecx
        jae .original
        movzx ecx, word [vbe_blit_req+6]
        cmp edx, ecx
        jb .original
        sub edx, ecx
        movzx ecx, word [vbe_blit_req+10]
        cmp edx, ecx
        jae .original
        movzx ecx, word [vbe_blit_req]
        add eax, ecx
        movzx ecx, word [vbe_blit_req+2]
        add edx, ecx
        jmp .expected
.original:
        mov eax, ebx
        mov edx, esi
.expected:
        call gpu_pattern
        cmp byte [sel_bpp], 32
        jne .r16
        and eax, 00FFFFFFh
        mov ecx, [es:edi]
        and ecx, 00FFFFFFh
        cmp eax, ecx
        lea edi, [edi+4]
        jmp .compare
.r16:
        cmp ax, [es:edi]
        lea edi, [edi+2]
.compare:
        je .next
        inc dword [bench_mismatches]
.next:
        inc ebx
        cmp bx, [sel_w]
        jb .pixel
        pop edi
        movzx edx, word [sel_pitch]
        add edi, edx
        inc esi
        cmp si, [sel_h]
        jb .row
        pop es
        ret

bench_gpu_report:
        mov di, out_buf
        mov si, gpu_msg
        call append_str
        mov ax, [sel_w]
        call append_dec16
        mov al, 'x'
        call append_ch
        mov ax, [sel_h]
        call append_dec16
        mov al, 'x'
        call append_ch
        movzx ax, byte [sel_bpp]
        call append_dec16
        mov si, msg_bench_write
        call append_str
        mov eax, [bench_write_ticks]
        call append_hex32
        mov si, gpu_msg_upload
        call append_str
        movzx ax, byte [gpu_upload_verified]
        call append_dec16
        mov si, gpu_msg_copy
        call append_str
        mov eax, [gpu_copy_ticks]
        call append_hex32
        mov si, gpu_msg_copy_done
        call append_str
        movzx ax, byte [gpu_copy_done]
        call append_dec16
        mov si, gpu_msg_cases
        call append_str
        mov ax, [gpu_case]
        call append_dec16
        mov si, msg_bench_mismatch
        call append_str
        mov eax, [bench_mismatches]
        call append_hex32
        mov si, gpu_msg_release
        call append_str
        movzx ax, byte [bench_release_failed]
        call append_dec16
        mov si, msg_bench_error
        call append_str
        movzx ax, byte [bench_error]
        call append_dec16
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov dx, out_buf
        call print_str_pm
        mov ax, 4C00h
        cmp byte [bench_error], 0
        jne .bad
        cmp word [gpu_case], 6
        jne .bad
        cmp byte [gpu_copy_done], 1
        je .exit
.bad:
        inc ax
.exit:
        int 21h

gpu_op dw 0
gpu_arg dw 0
gpu_rc dw 0
gpu_case dw 0
gpu_copy_ticks dd 0
gpu_copy_done db 0
gpu_upload_verified db 0
gpu_msg_upload db ' upload_verified=$'
align 4
gpu_upload_packet times 1040 db 0
; sx,sy,dx,dy: horizontal both directions, vertical both directions,
; diagonal both directions. All 64x64 and overlapping.
gpu_cases:
        dw 32,32,48,32
        dw 48,32,32,32
        dw 32,32,32,48
        dw 32,48,32,32
        dw 32,32,48,48
        dw 48,48,32,32
gpu_msg db 'VBEBENCH GPU mode=$'
gpu_msg_copy db ' copy_ticks=$'
gpu_msg_copy_done db ' copy_verified=$'
gpu_msg_cases db ' overlap_cases=$'
gpu_msg_release db ' release_failed=$'
