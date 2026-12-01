; =============================================================================
; CRASHSET.COM - CRASHLOG setup / arm / disarm utility (real-mode DOS)
; =============================================================================
; Everything DOS-shaped in the CRASHLOG design happens here, once, at
; arm time, so the recorder JLM never touches DOS or a filesystem:
;
;   * creates C:\CRASHLOG.BIN (64 records x 512 B, zeroed) if missing
;   * walks the file's FAT chain itself and expands it to one absolute
;     disk LBA per record slot (partition base from the BPB hidden-
;     sectors field, so the LBAs are BIOS-absolute)
;   * probes EDD (INT 13h AH=41h) and captures CHS geometry (AH=08h),
;     precomputing a CHS triple per slot; in CHS mode it refuses to
;     arm if any slot lies beyond CHS reach
;   * scans the existing ring for the highest sequence number, so the
;     recorder resumes numbering where the last boot left off
;   * hands the finished table to CRASHLOG.JLM in one CONFIG call
;
; Usage: CRASHSET [/CREATE]   create-if-missing + arm (default)
;        CRASHSET /DISARM     disarm the recorder
;        CRASHSET /STATUS     print recorder state
;
; Target drive is C:, BIOS drive 80h (the boot hard disk on the
; DynaBook and in the QEMU harness). 386 baseline, real mode.
; =============================================================================

cpu 386
bits 16
org 0x0100

JLM_DEVICE_ID   equ 0xFD07
BIOS_DRIVE      equ 0x80
RING_SECTORS    equ 64

; Config block offsets (mirror crashlog_jlm.asm).
CFG_SIZE        equ 544

start:
    cld
    push cs
    pop ds
    push cs
    pop es

    call parse_args
    call find_jlm
    jc .nojlm

    cmp byte [action], ACT_DISARM
    je do_disarm
    cmp byte [action], ACT_STATUS
    je do_status
    jmp do_arm

.nojlm:
    mov dx, msg_nojlm
    call print
    mov ax, 0x4C01
    int 0x21

; -----------------------------------------------------------------------------
; Argument parsing: scan the PSP command tail for /CREATE /DISARM /STATUS.
; -----------------------------------------------------------------------------
ACT_ARM     equ 0
ACT_DISARM  equ 1
ACT_STATUS  equ 2

parse_args:
    mov byte [action], ACT_ARM
    mov si, 0x81
    mov cl, [0x80]
    xor ch, ch
    jcxz .done
.loop:
    lodsb
    cmp al, '/'
    jne .next
    cmp cx, 1
    jbe .done
    mov al, [si]
    or al, 0x20
    cmp al, 'd'
    je .disarm
    cmp al, 's'
    je .status
    jmp .next
.disarm:
    mov byte [action], ACT_DISARM
    jmp .next
.status:
    mov byte [action], ACT_STATUS
.next:
    loop .loop
.done:
    ret

; -----------------------------------------------------------------------------
; find_jlm: INT 2Fh AX=1684h BX=device -> ES:DI far entry, or CF if absent.
; -----------------------------------------------------------------------------
find_jlm:
    mov ax, 0x1684
    mov bx, JLM_DEVICE_ID
    int 0x2F
    mov ax, es
    test ax, ax
    jz .absent
    mov [jlm_entry], di
    mov [jlm_entry + 2], es
    push cs
    pop es
    clc
    ret
.absent:
    push cs
    pop es
    stc
    ret

; call_jlm: AX = verb; other regs per verb. Preserves DS.
call_jlm:
    call far [jlm_entry]
    ret

; -----------------------------------------------------------------------------
do_disarm:
    mov ax, 2
    call call_jlm
    mov dx, msg_disarmed
    call print
    mov ax, 0x4C00
    int 0x21

do_status:
    mov di, status_blk
    mov ax, 3
    call call_jlm
    cmp dword [status_blk], 0x54534C43      ; "CLST"
    jne .bad
    mov dx, msg_status
    call print
    mov al, [status_blk + 4]
    call print_hex8
    mov dx, msg_status2
    call print
    mov eax, [status_blk + 12]
    call print_dec32
    mov dx, msg_status3
    call print
    mov eax, [status_blk + 16]
    call print_dec32
    mov dx, msg_crlf
    call print
    mov ax, 0x4C00
    int 0x21
.bad:
    mov dx, msg_badstatus
    call print
    mov ax, 0x4C01
    int 0x21

; =============================================================================
; do_arm: the full setup sequence.
; =============================================================================
do_arm:
    ; --- BIOS addressing facts first -------------------------------------
    call probe_edd
    call probe_chs
    mov byte [err_stage], '0'

    ; --- Volume base discovery (INT 13h; see discover_volume) ------------
    call discover_volume
    jc .ioerr
    mov byte [err_stage], '1'

    ; --- BPB from the volume boot sector (logical sector 0 of C:) --------
    xor eax, eax
    mov di, bpb_buf
    call read_logical
    jc .ioerr
    mov ax, [bpb_buf + 11]
    mov [bps], ax
    cmp ax, 512
    jne .badbpb
    mov al, [bpb_buf + 13]
    mov [spc], al
    mov ax, [bpb_buf + 14]
    mov [reserved], ax
    mov al, [bpb_buf + 16]
    mov [nfats], al
    mov ax, [bpb_buf + 17]
    mov [rootent], ax
    mov ax, [bpb_buf + 22]
    mov [spf], ax
    test ax, ax
    jnz .spf_ok
    mov eax, [bpb_buf + 36]                 ; FAT32 sectors/FAT
    mov [spf], eax
.spf_ok:
    mov eax, [bpb_buf + 28]                 ; hidden sectors = partition base
    mov [part_base], eax
    mov eax, [bpb_buf + 44]
    mov [root_cluster], eax                ; FAT32 only

    ; Derived geometry of the filesystem layout (logical sectors).
    movzx eax, word [reserved]
    movzx ecx, byte [nfats]
    mov edx, [spf]
    imul ecx, edx
    add eax, ecx
    mov [root_start], eax                   ; first root-dir sector (FAT12/16)
    movzx eax, word [rootent]
    shl eax, 5
    add eax, 511
    shr eax, 9
    mov [root_secs], eax
    mov eax, [root_start]
    add eax, [root_secs]
    mov [data_start], eax                   ; first data sector (logical)

    ; FAT flavour by cluster count needs the volume size.
    movzx eax, word [bpb_buf + 19]
    test eax, eax
    jnz .tot_ok
    mov eax, [bpb_buf + 32]
.tot_ok:
    sub eax, [data_start]
    movzx ecx, byte [spc]
    xor edx, edx
    div ecx
    mov [fat_type], byte 16                 ; FAT16 default
    cmp eax, 4085
    jae .not12
    mov [fat_type], byte 12
    jmp .type_done
.not12:
    cmp eax, 65525
    jb .type_done
    mov [fat_type], byte 32
    ; FAT32: root dir is a cluster chain, data starts right after FATs.
    mov eax, [root_start]
    mov [data_start], eax
    mov dword [root_secs], 0
.type_done:

    ; --- locate or create the ring file -----------------------------------
    mov byte [err_stage], '2'
    call find_ring_file
    jnc .found
    mov byte [err_stage], '3'
    call create_ring_file
    jc .ioerr
    mov byte [err_stage], '4'
    call find_ring_file
    jc .ioerr
.found:
    cmp dword [file_size], 32768
    jne .badsize

    ; --- expand the cluster chain to per-sector absolute LBAs -------------
    mov byte [err_stage], '5'
    call expand_chain
    jc .ioerr

    ; --- per-slot CHS + reach check ---------------------------------------
    call build_chs
    cmp byte [edd_present], 0
    jne .chs_reach_ok
    cmp byte [chs_unreachable], 0
    jne .unreach
.chs_reach_ok:

    ; --- scan the ring for the highest sequence ----------------------------
    call scan_ring

    ; --- build the config block and arm ------------------------------------
    call build_config
    mov si, cfg_blk
    mov ax, 1
    call call_jlm
    test ax, ax
    jnz .armfail

    mov dx, msg_armed
    call print
    cmp byte [edd_present], 0
    je .chs_mode
    mov dx, msg_edd
    call print
    jmp .report
.chs_mode:
    mov dx, msg_chs
    call print
.report:
    mov dx, msg_nextseq
    call print
    mov eax, [cfg_blk + 12]
    call print_dec32
    mov dx, msg_crlf
    call print
    mov ax, 0x4C00
    int 0x21

.ioerr:
    mov dx, msg_ioerr
    call print
    mov al, [err_stage]
    call print_hex8_digit
    mov dx, msg_crlf
    call print
    mov ax, 0x4C01
    int 0x21
.badbpb:
    mov dx, msg_badbpb
    call print
    mov ax, 0x4C01
    int 0x21
.badsize:
    mov dx, msg_badsize
    call print
    mov ax, 0x4C01
    int 0x21
.unreach:
    mov dx, msg_unreach
    call print
    mov ax, 0x4C01
    int 0x21
.armfail:
    mov dx, msg_armfail
    call print
    call print_hex16
    mov dx, msg_crlf
    call print
    mov ax, 0x4C01
    int 0x21

; -----------------------------------------------------------------------------
; probe_edd: AH=41h BX=55AAh -> edd_present, and AH=48h total sectors.
; -----------------------------------------------------------------------------
probe_edd:
    mov byte [edd_present], 0
    mov ah, 0x41
    mov bx, 0x55AA
    mov dl, BIOS_DRIVE
    int 0x13
    jc .done
    cmp bx, 0xAA55
    jne .done
    mov byte [edd_present], 1
.done:
    ret

; probe_chs: AH=08h -> max_cyl / max_head / max_spt (translated geometry).
probe_chs:
    mov ah, 0x08
    mov dl, BIOS_DRIVE
    int 0x13
    jc .fallback
    mov [max_spt], cl
    and byte [max_spt], 0x3F
    mov [max_head], dh
    mov al, cl
    and al, 0xC0
    shl ax, 2                       ; cyl high bits into bits 8-9
    mov al, ch
    mov [max_cyl], ax
    ret
.fallback:
    mov word [max_cyl], 1023
    mov byte [max_head], 254
    mov byte [max_spt], 63
    ret

; -----------------------------------------------------------------------------
; read_logical: EAX = logical sector of C:, DI = buffer (512 B).
; Reads through the BIOS at vol_base + sector (read_bios_sector).
; The DOS absolute-read services cannot carry this walk: on the
; DynaBook's DOS 7.10 the INT 25h packet form fails (AX=0207h) and
; INT 21h AX=7305h fails (AX=0057h) -- both proven by CL25PROBE on
; silicon, 2026-12-01 -- while the classic INT 25h form cannot
; address past logical sector 65535. vol_base is discovered once
; (discover_volume) and cross-checked against the VBR's own
; hidden-sectors field, so the translation cannot silently point
; at the wrong volume. Returns CF on error. Clobbers AX.
; -----------------------------------------------------------------------------
read_logical:
    add eax, [vol_base]
    jmp read_bios_sector

; -----------------------------------------------------------------------------
; bpb_plausible: SI = candidate volume boot sector. CF clear when the
; BPB is sane enough to trust as a FAT VBR: 512 bytes/sector, a
; nonzero power-of-two sectors/cluster, at least one FAT, and the
; 55AAh signature. Clobbers AX.
; -----------------------------------------------------------------------------
bpb_plausible:
    cmp word [si + 11], 512
    jne .no
    mov al, [si + 13]
    test al, al
    jz .no
    mov ah, al
    dec ah
    and ah, al
    jnz .no
    cmp byte [si + 16], 0
    je .no
    cmp word [si + 510], 0xAA55
    jne .no
    clc
    ret
.no:
    stc
    ret

; -----------------------------------------------------------------------------
; discover_volume: find C:'s physical base LBA -> [vol_base].
; LBA 0 is tried as a superfloppy VBR first (BPB-plausible with
; hidden sectors 0 -- the QEMU harness image form). Otherwise the
; MBR partition entries are scanned and each candidate's VBR must
; be BPB-plausible AND state its own base in the hidden-sectors
; field, equal to the entry's LBA start. CF set when no volume
; qualifies. Prints the discovered base for the arm log.
; -----------------------------------------------------------------------------
discover_volume:
    xor eax, eax
    mov di, probe_buf
    call read_bios_sector
    jc .fail
    mov si, probe_buf
    call bpb_plausible
    jc .scan
    cmp dword [si + 28], 0
    jne .scan
    mov dword [vol_base], 0
    jmp .found
.scan:
    mov cx, 4
    mov si, probe_buf + 0x1BE
.entry:
    cmp byte [si + 4], 0
    je .next
    mov eax, [si + 8]
    mov [cand_base], eax
    push cx
    push si
    mov di, bpb_buf
    call read_bios_sector
    pop si
    pop cx
    jc .next
    push si
    mov si, bpb_buf
    call bpb_plausible
    pop si
    jc .next
    mov eax, [cand_base]
    cmp eax, [bpb_buf + 28]
    jne .next
    mov [vol_base], eax
    jmp .found
.next:
    add si, 16
    loop .entry
.fail:
    stc
    ret
.found:
    mov dx, msg_volbase
    call print
    mov eax, [vol_base]
    call print_dec32
    mov dx, msg_crlf
    call print
    clc
    ret

; read_bios_sector: EAX = absolute LBA, DI = buffer. EDD if available,
; else CHS via the precomputed geometry. CF on error.
read_bios_sector:
    pushad
    mov [rb_lba], eax
    mov [rb_buf], di
    cmp byte [edd_present], 0
    je .chs
    mov byte [dap_blk], 0x10
    mov byte [dap_blk + 1], 0
    mov word [dap_blk + 2], 1
    ; The LBA goes into the packet BEFORE AX is loaded with DS for
    ; the segment field: AX is EAX's low half, so the other order
    ; stores the data segment as the LBA's low word (an early build
    ; read every ring sector from a nonsense LBA and concluded the
    ; ring was empty).
    mov [dap_blk + 8], eax
    mov dword [dap_blk + 12], 0
    mov [dap_blk + 4], di
    mov ax, ds
    mov [dap_blk + 6], ax
    ; A single transient EDD failure must not fail the whole arm:
    ; on the target machine the discovery reads intermittently fail
    ; once and succeed on an immediate retry (observed repeatedly in
    ; the silicon leg, 2026-12-01). Three attempts, with a drive
    ; reset between them; the DAP in memory is unchanged by a failed
    ; transfer, so a retry only reloads SI/AH/DL.
    mov byte [rb_tries], 3
.edd_try:
    mov si, dap_blk
    mov ah, 0x42
    mov dl, BIOS_DRIVE
    int 0x13
    jnc .edd_ok
    dec byte [rb_tries]
    jz .edd_fail
    mov ah, 0x00
    mov dl, BIOS_DRIVE
    int 0x13
    jmp .edd_try
.edd_fail:
    stc
.edd_ok:
    popad
    ret
.chs:
    ; LBA -> CHS with the AH=08h geometry.
    movzx ecx, byte [max_spt]
    xor edx, edx
    div ecx                         ; EAX = temp, EDX = sector-1
    inc edx
    mov [rb_sec], dl
    movzx ecx, byte [max_head]
    inc ecx
    xor edx, edx
    div ecx                         ; EAX = cylinder, EDX = head
    mov [rb_head], dl
    mov [rb_cyl], ax
    mov ax, [rb_buf]
    push es
    push ds
    pop es
    mov bx, ax
    mov ch, [rb_cyl]                ; CH = cyl low
    mov cl, [rb_sec]
    mov ax, [rb_cyl]
    shr ax, 2
    and al, 0xC0
    or cl, al
    mov dh, [rb_head]
    mov dl, BIOS_DRIVE
    mov ax, 0x0201
    int 0x13
    pop es
    popad
    ret

; -----------------------------------------------------------------------------
; find_ring_file: locate C:\CRASHLOG.BIN in the root directory.
; Out: CF clear + [first_cluster], [file_size]; CF set if absent.
; -----------------------------------------------------------------------------
find_ring_file:
    cmp byte [fat_type], 32
    je .fat32
    mov eax, [root_start]
    mov ecx, [root_secs]
.dir_sec_loop:
    push eax
    push ecx
    mov di, dir_buf
    call read_logical
    pop ecx
    pop eax
    jc .err
    ; scan_dir_sector clobbers AX (name compares, entry fields) and
    ; CX (its entry counter); EAX is this loop's sector pointer and
    ; ECX its remaining count, so both are preserved across the call.
    ; The pops do not affect flags, so the scan's CF survives. (On
    ; silicon the ring file sits in root sector 6: the unpreserved
    ; scan corrupted the sector pointer after sector 0 and the walk
    ; read a data sector, saw a zero "entry", and reported the file
    ; absent. QEMU never caught it -- there the file is in sector 0.)
    push eax
    push ecx
    call scan_dir_sector
    pop ecx
    pop eax
    jnc .hit
    cmp byte [dir_end], 0
    jne .absent
    inc eax
    loop .dir_sec_loop
.absent:
    stc
    ret
.hit:
    clc
    ret
.err:
    stc
    ret
.fat32:
    mov eax, [root_cluster]
.chain:
    call scan_cluster_dir
    jnc .hit
    cmp byte [dir_end], 0
    jne .absent
    call fat_entry
    cmp eax, 0x0FFFFFF8
    jae .absent
    jmp .chain

; scan_cluster_dir: EAX = cluster; scan its sectors for the name.
scan_cluster_dir:
    pushad
    mov [sc_cluster], eax
    call cluster_logical            ; -> EAX first logical sector
    movzx ecx, byte [spc]
.sc_loop:
    push eax
    push ecx
    mov di, dir_buf
    call read_logical
    pop ecx
    pop eax
    jc .sc_err
    ; Preserve the sector pointer (EAX) and the sector count (ECX)
    ; across scan_dir_sector, which clobbers AX and CX; see the
    ; matching note in find_ring_file's FAT16 loop.
    push eax
    push ecx
    call scan_dir_sector
    pop ecx
    pop eax
    jnc .sc_hit
    cmp byte [dir_end], 0
    jne .sc_end
    inc eax
    loop .sc_loop
    popad
    stc
    ret
.sc_hit:
    popad
    clc
    ret
.sc_end:
    popad
    stc
    ret
.sc_err:
    popad
    stc
    ret

; scan_dir_sector: search dir_buf for "CRASHLOGBIN".
; Out: CF clear + fills first_cluster/file_size; CF set if not here.
; Sets dir_end when a zero entry terminates the directory.
scan_dir_sector:
    mov byte [dir_end], 0
    mov si, dir_buf
    mov cx, 16
.entry:
    mov al, [si]
    test al, al
    jz .endmark
    cmp al, 0xE5
    je .skip
    push si
    push cx
    mov di, ring_name
    mov cx, 11
    repe cmpsb
    pop cx
    pop si
    je .match
.skip:
    add si, 32
    loop .entry
    stc
    ret
.endmark:
    mov byte [dir_end], 1
    stc
    ret
.match:
    mov ax, [si + 26]
    mov [first_cluster], ax
    mov word [first_cluster + 2], 0
    cmp byte [fat_type], 32
    jne .sz
    mov ax, [si + 20]
    mov [first_cluster + 2], ax
.sz:
    mov eax, [si + 28]
    mov [file_size], eax
    clc
    ret

; cluster_logical: EAX = cluster -> first logical sector of it.
cluster_logical:
    sub eax, 2
    movzx ecx, byte [spc]
    imul eax, ecx
    add eax, [data_start]
    ret

; fat_entry: EAX = cluster -> EAX = next cluster value (type-aware).
fat_entry:
    push ebx
    push esi
    mov esi, eax
    cmp byte [fat_type], 12
    je .f12
    cmp byte [fat_type], 32
    je .f32
    mov eax, esi
    shl eax, 1                      ; FAT16: offset = cluster * 2
    call fat_word
    movzx eax, ax
    jmp .out
.f12:
    mov eax, esi
    shr eax, 1
    add eax, esi                    ; FAT12: offset = cluster + cluster/2
    call fat_word
    movzx ebx, ax
    test esi, 1
    jz .even
    shr ebx, 4
.even:
    and ebx, 0xFFF
    mov eax, ebx
    jmp .out
.f32:
    mov eax, esi
    shl eax, 2                      ; FAT32: offset = cluster * 4
    call fat_dword
    and eax, 0x0FFFFFFF
.out:
    pop esi
    pop ebx
    ret

; fat_word: EAX = byte offset into the FAT -> AX = little-endian word.
fat_word:
    push ebx
    mov ebx, eax
    call fat_read_byte
    movzx ebx, al
    push ebx
    mov eax, [fat_last_off]
    inc eax
    call fat_read_byte
    movzx eax, al
    shl eax, 8
    pop ebx
    or eax, ebx
    pop ebx
    ret

; fat_dword: EAX = byte offset into the FAT -> EAX = little-endian dword.
fat_dword:
    push ebx
    push ecx
    push edx
    push esi
    mov esi, eax                    ; base offset
    xor ebx, ebx                    ; accumulated value
    xor ecx, ecx                    ; shift: 0, 8, 16, 24
.b:
    mov eax, esi
    mov edx, ecx
    shr edx, 3                      ; byte index = shift / 8
    add eax, edx
    call fat_read_byte              ; preserves EBX/ECX/EDX/ESI
    movzx eax, al
    shl eax, cl
    or ebx, eax
    add ecx, 8
    cmp ecx, 32
    jb .b
    mov eax, ebx
    pop esi
    pop edx
    pop ecx
    pop ebx
    ret

; fat_read_byte: EAX = byte offset into the FAT -> AL = byte.
; One FAT sector is cached in fat_buf; the FAT starts at logical
; sector [reserved] of the volume. Read errors return zero, which
; reads as an end-of-chain / empty value to the walkers.
fat_read_byte:
    push ebx
    push ecx
    push edx
    push esi
    push edi
    mov [fat_last_off], eax
    mov ebx, eax
    shr eax, 9
    movzx ecx, word [reserved]
    add eax, ecx                    ; logical sector holding this byte
    cmp eax, [fat_cache_sec]
    je .cached
    mov [fat_cache_sec], eax
    mov di, fat_buf
    call read_logical
    jc .zero
.cached:
    ; The byte index comes from fat_last_off, not EBX: read_logical
    ; clobbers BX (it loads the packet pointer there), so the saved
    ; offset in EBX does not survive the read.
    mov eax, [fat_last_off]
    and eax, 0x1FF
    mov al, [fat_buf + eax]
    jmp .out
.zero:
    xor al, al
.out:
    pop edi
    pop esi
    pop edx
    pop ecx
    pop ebx
    ret

; -----------------------------------------------------------------------------
; create_ring_file: INT 21h create + write 32768 zero bytes.
; -----------------------------------------------------------------------------
create_ring_file:
    mov dx, ring_path
    xor cx, cx
    mov ah, 0x3C
    int 0x21
    jc .ret
    mov bx, ax
    mov dx, msg_created
    call print
    mov cx, 4                       ; 4 x 8192 zero bytes
.wloop:
    push cx
    push bx
    mov cx, 8192
    mov dx, zero_buf
    mov ah, 0x40
    int 0x21
    pop bx
    pop cx
    jc .close_err
    loop .wloop
    mov ah, 0x3E
    int 0x21
    clc
    ret
.close_err:
    mov ah, 0x3E
    int 0x21
.ret:
    ret

; -----------------------------------------------------------------------------
; expand_chain: walk the file's cluster chain, filling cfg_lba with
; one absolute LBA per sector, 64 entries exactly.
; -----------------------------------------------------------------------------
expand_chain:
    mov dword [lba_count], 0
    mov eax, [first_cluster]
.walk:
    push eax
    call cluster_logical            ; EAX = first logical sector
    add eax, [part_base]            ; -> absolute
    movzx ecx, byte [spc]
.sec:
    mov edx, [lba_count]
    cmp edx, RING_SECTORS
    jae .full
    mov [cfg_lba + edx * 4], eax
    inc dword [lba_count]
    inc eax
    loop .sec
    pop eax
    call fat_entry
    cmp byte [fat_type], 12
    je .chk12
    cmp byte [fat_type], 32
    je .chk32
    cmp eax, 0xFFF8
    jae .eoc
    jmp .walk
.chk12:
    cmp eax, 0xFF8
    jae .eoc
    jmp .walk
.chk32:
    cmp eax, 0x0FFFFFF8
    jae .eoc
    jmp .walk
.full:
    pop eax
.eoc:
    cmp dword [lba_count], RING_SECTORS
    jne .short
    clc
    ret
.short:
    stc
    ret

; -----------------------------------------------------------------------------
; build_chs: per-slot CHS triples from the LBAs; sets chs_unreachable.
; -----------------------------------------------------------------------------
build_chs:
    mov byte [chs_unreachable], 0
    xor esi, esi
.loop:
    mov eax, [cfg_lba + esi * 4]
    movzx ecx, byte [max_spt]
    xor edx, edx
    div ecx
    inc edx
    mov [chs_sec], dl
    movzx ecx, byte [max_head]
    inc ecx
    xor edx, edx
    div ecx
    mov [chs_head], dl
    mov [chs_cyl], eax
    movzx eax, word [max_cyl]
    cmp [chs_cyl], eax
    jbe .ok
    mov byte [chs_unreachable], 1
.ok:
    mov eax, [chs_cyl]
    mov [cfg_chs + esi * 4], ax
    mov al, [chs_head]
    mov [cfg_chs + esi * 4 + 2], al
    mov al, [chs_sec]
    mov [cfg_chs + esi * 4 + 3], al
    inc esi
    cmp esi, RING_SECTORS
    jb .loop
    ret

; -----------------------------------------------------------------------------
; scan_ring: read every slot through the BIOS, validate magic + tail +
; CRC, and set [next_seq] to highest valid sequence + 1 (0 if none).
; -----------------------------------------------------------------------------
scan_ring:
    mov dword [next_seq], 0
    xor esi, esi
.loop:
    mov eax, [cfg_lba + esi * 4]
    mov di, sec_buf
    call read_bios_sector
    jc .next
    cmp dword [sec_buf], 0x31474C43         ; "CLG1"
    jne .next
    cmp word [sec_buf + 0x1FE], 0x4C43
    jne .next
    ; CRC check over the first 508 bytes.
    push esi
    mov si, sec_buf
    mov cx, 508
    call crc16
    pop esi
    cmp ax, [sec_buf + 0x1FC]
    jne .next
    mov eax, [sec_buf + 8]
    inc eax
    cmp eax, [next_seq]
    jbe .next
    mov [next_seq], eax
.next:
    inc esi
    cmp esi, RING_SECTORS
    jb .loop
    ret

; crc16: SI = data, CX = length -> AX = CRC-16/CCITT-FALSE.
crc16:
    push bx
    push cx
    push dx
    push si
    mov dx, 0xFFFF
.byte_loop:
    movzx ax, byte [si]
    inc si
    shl ax, 8
    xor dx, ax
    push cx
    mov cx, 8
.bit_loop:
    add dx, dx                      ; outgoing bit lands in CF
    jnc .no_poly
    xor dx, 0x1021
.no_poly:
    loop .bit_loop
    pop cx
    loop .byte_loop
    mov ax, dx
    pop si
    pop dx
    pop cx
    pop bx
    ret

; -----------------------------------------------------------------------------
; build_config: assemble the 544-byte config block for the JLM.
; -----------------------------------------------------------------------------
build_config:
    push cs
    pop es
    mov di, cfg_blk
    xor al, al
    mov cx, CFG_SIZE
    rep stosb
    mov dword [cfg_blk], 0x46434C43         ; "CLCF"
    mov word [cfg_blk + 4], 1
    mov word [cfg_blk + 6], CFG_SIZE
    mov byte [cfg_blk + 8], BIOS_DRIVE
    mov al, 2                               ; MODE_CHS
    cmp byte [edd_present], 0
    je .mode_set
    mov al, 1                               ; MODE_EDD
.mode_set:
    mov [cfg_blk + 9], al
    mov eax, [next_seq]
    mov [cfg_blk + 12], eax
    mov si, cfg_lba
    mov di, cfg_blk + 16
    mov cx, 64
    rep movsd
    mov si, cfg_chs
    mov di, cfg_blk + 272
    mov cx, 64
    rep movsd
    ret

; -----------------------------------------------------------------------------
; Printing helpers.
; -----------------------------------------------------------------------------
print:
    mov ah, 0x09
    int 0x21
    ret

print_hex8_digit:
    push dx
    mov dl, al
    mov ah, 0x02
    int 0x21
    pop dx
    ret

print_hex8:
    ; The byte rides in BL for the same reason as FLTGEN's
    ; print_hex16: INT 21h AH=02h clobbers AX (AL = char, AH = 02h),
    ; so a second nibble read from AX would print garbage.
    push bx
    push dx
    mov bl, al
    mov dl, bl
    shr dl, 4
    call .nib
    mov dl, bl
    call .nib
    pop dx
    pop bx
    ret
.nib:
    and dl, 0x0F
    add dl, '0'
    cmp dl, '9'
    jbe .ok
    add dl, 7
.ok:
    mov ah, 0x02
    int 0x21
    ret

print_hex16:
    push ax
    xchg al, ah
    call print_hex8
    pop ax
    call print_hex8
    ret

print_dec32:
    pushad
    mov ebx, 10
    xor ecx, ecx
    test eax, eax
    jnz .conv
    push word '0'
    inc ecx
    jmp .out
.conv:
    xor edx, edx
    div ebx
    add dl, '0'
    push dx
    inc ecx
    test eax, eax
    jnz .conv
.out:
    pop dx
    mov ah, 0x02
    int 0x21
    loop .out
    popad
    ret

; =============================================================================
; Data.
; =============================================================================
action:         db 0
err_stage:      db '0'
jlm_entry:      dd 0
edd_present:    db 0
max_cyl:        dw 0
max_head:       db 0
max_spt:        db 0
bps:            dw 0
spc:            db 0
reserved:       dw 0
nfats:          db 0
rootent:        dw 0
spf:            dd 0
part_base:      dd 0
root_cluster:   dd 0
root_start:     dd 0
root_secs:      dd 0
data_start:     dd 0
fat_type:       db 0
first_cluster:  dd 0
file_size:      dd 0
dir_end:        db 0
fat_cache_sec:  dd 0xFFFFFFFF
fat_last_off:   dd 0
lba_count:      dd 0
next_seq:       dd 0
chs_unreachable: db 0
chs_cyl:        dd 0
chs_head:       db 0
chs_sec:        db 0
rb_lba:         dd 0
rb_buf:         dw 0
rb_tries:       db 0
rb_cyl:         dw 0
rb_head:        db 0
rb_sec:         db 0
sc_cluster:     dd 0

ring_name:      db "CRASHLOGBIN"
ring_path:      db "C:\CRASHLOG.BIN", 0

msg_nojlm:      db "CRASHSET: CRASHLOG.JLM not loaded", 13, 10, "$"
msg_disarmed:   db "CRASHSET: recorder disarmed", 13, 10, "$"
msg_status:     db "CRASHSET: armed=$"
msg_status2:    db " next_seq=$"
msg_status3:    db " written=$"
msg_badstatus:  db "CRASHSET: bad STATUS reply", 13, 10, "$"
msg_created:    db "CRASHSET: created C:\CRASHLOG.BIN (32768 bytes)", 13, 10, "$"
msg_armed:      db "CRASHSET: recorder armed, mode=$"
msg_edd:        db "EDD", 13, 10, "$"
msg_chs:        db "CHS", 13, 10, "$"
msg_nextseq:    db "CRASHSET: next_seq=$"
msg_volbase:    db "CRASHSET: volume base LBA $"
msg_ioerr:      db "CRASHSET: disk I/O error at stage $"
msg_badbpb:     db "CRASHSET: unexpected BPB (bytes/sector != 512)", 13, 10, "$"
msg_badsize:    db "CRASHSET: CRASHLOG.BIN has wrong size (want 32768)", 13, 10, "$"
msg_unreach:    db "CRASHSET: ring beyond CHS reach; refusing to arm in CHS mode", 13, 10, "$"
msg_armfail:    db "CRASHSET: JLM CONFIG refused, code=$"
msg_crlf:       db 13, 10, "$"

status_blk:     times 48 db 0
cfg_blk:        times CFG_SIZE db 0
cfg_lba:        times 64 dd 0
cfg_chs:        times 64 dd 0
vol_base:       dd 0
cand_base:      dd 0
dap_blk:        times 16 db 0
probe_buf:      times 512 db 0
bpb_buf:        times 512 db 0
dir_buf:        times 512 db 0
fat_buf:        times 512 db 0
sec_buf:        times 512 db 0
zero_buf:       times 8192 db 0
