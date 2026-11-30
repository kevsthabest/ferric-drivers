; CPU RAM-to-VRAM benchmark, independent of Ferric provider.
; Use one precomputed conventional-memory row (max 4096 bytes)
; and stream it into each visible row. Measure repeated source-row
; upload, not cold full-frame RAM or PCI DMA throughput.
bench_upload_test:
        push es
        push ds
        pop es
        xor edi, edi
        mov di, upload_row
        xor ebx, ebx
.seed:
        mov eax, ebx
        mov edx, 0x5A
        call gpu_pattern
        cmp byte [sel_bpp], 32
        jne .seed16
        a32 stosd
        jmp .seed_next
.seed16:
        a32 stosw
.seed_next:
        inc ebx
        cmp bx, [sel_w]
        jb .seed
        pop es

        ; Distinct VRAM background makes an omitted row detectable.
        push es
        mov es, [lfb_sel]
        xor edi, edi
        movzx ebx, word [sel_h]
.clear_row:
        push edi
        xor eax, eax
        movzx ecx, word [sel_w]
        cmp byte [sel_bpp], 32
        jne .clear16
        a32 rep stosd
        jmp .clear_next
.clear16:
        a32 rep stosw
.clear_next:
        pop edi
        movzx edx, word [sel_pitch]
        add edi, edx
        dec ebx
        jnz .clear_row
        pop es

        call bench_ticks
        mov [bench_start], eax
        mov word [bench_remaining], 32
        push es
        mov es, [lfb_sel]
.pass:
        xor edi, edi
        movzx ebx, word [sel_h]
.row:
        push edi
        xor esi, esi
        mov si, upload_row
        movzx ecx, word [sel_w]
        cmp byte [sel_bpp], 32
        jne .copy16
        a32 rep movsd
        jmp .row_next
.copy16:
        a32 rep movsw
.row_next:
        pop edi
        movzx edx, word [sel_pitch]
        add edi, edx
        dec ebx
        jnz .row
        dec word [bench_remaining]
        jnz .pass
        pop es
        call bench_ticks
        sub eax, [bench_start]
        jnc .ticks
        add eax, 1800B0h
.ticks:
        mov [bench_write_ticks], eax

        ; Check every visible pixel against the original RAM row.
        push es
        mov es, [lfb_sel]
        xor edi, edi
        movzx ebx, word [sel_h]
.verify_row:
        push edi
        xor esi, esi
        mov si, upload_row
        movzx ecx, word [sel_w]
.verify_pixel:
        cmp byte [sel_bpp], 32
        jne .verify16
        mov eax, [esi]
        xor eax, [es:edi]
        test eax, 00FFFFFFh
        lea esi, [esi+4]
        lea edi, [edi+4]
        jmp .compare
.verify16:
        mov ax, [esi]
        cmp ax, [es:edi]
        lea esi, [esi+2]
        lea edi, [edi+2]
.compare:
        je .verify_next
        inc dword [bench_mismatches]
.verify_next:
        dec ecx
        jnz .verify_pixel
        pop edi
        movzx edx, word [sel_pitch]
        add edi, edx
        dec ebx
        jnz .verify_row
        pop es
        ret

bench_upload_report:
        mov di, out_buf
        mov si, upload_msg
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
        mov si, msg_bench
        call append_str
        movzx eax, word [sel_w]
        movzx edx, word [sel_h]
        imul eax, edx
        movzx edx, byte [sel_bpp]
        shr edx, 3
        imul eax, edx
        shl eax, 5
        call append_hex32
        mov si, msg_bench_write
        call append_str
        mov eax, [bench_write_ticks]
        call append_hex32
        mov si, msg_bench_mismatch
        call append_str
        mov eax, [bench_mismatches]
        call append_hex32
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
        cmp dword [bench_mismatches], 0
        je .exit
.bad:
        inc ax
.exit:
        int 21h

upload_msg db 'VBEBENCH UPLOAD mode=$'
align 4
upload_row times 4096 db 0
