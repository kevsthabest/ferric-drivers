; =============================================================================
; Ferric Drivers - CRASHLOG exception recorder JLM (CRASHLOG.JLM, DDB 0xFD07)
; =============================================================================
; A pstore-style recorder for JemmEx exception displays: it sits in
; JLOAD's V86 unhandled-fault chain, writes one fixed 512-byte record
; of the fault to a preallocated circular buffer on disk
; (C:\CRASHLOG.BIN, resolved to sector addresses by CRASHSET.COM at arm
; time), then chains to the previous handler so the monitor's display
; proceeds exactly as stock. Design: docs/crashlog-design.md.
;
; Coverage is V86-mode faults only. DPMI-client and ring-0 faults have
; no hook surface in Jemm v5.87 and are a documented gap, not an error.
;
; Chain discipline is the safety core of this file: in the V86 chain a
; bare RET means "handled" and resumes at the faulting instruction, so
; a hook that returns without chaining swallows the fault. Every exit
; from every hook below is a jump through the hook's chain cell. There
; is no other way out.
;
; Verbs (V86 API, INT 2Fh AX=1684h BX=0xFD07):
;   AX=0x0000  Ping / version (AX=0x0001, BX=0xFD07)
;   AX=0x0001  CONFIG/arm:  DS:SI -> config block (see crashset.asm)
;   AX=0x0002  DISARM
;   AX=0x0003  STATUS:      ES:DI -> status block
;   AX=0x0004  SETTAG:      DS:SI -> 16 tag bytes
;
; Strictly 386 baseline (`cpu 386`). No DOS calls anywhere in this
; file: DOS work (file creation, FAT walking) belongs to CRASHSET.COM
; at arm time; at fault time the only I/O is one BIOS INT 13h sector
; write issued through Jemm's nested execution.
; =============================================================================

cpu 386
bits 32

CRASHLOG_DEVICE_ID      equ 0xFD07
DLL_PROCESS_ATTACH      equ 1
DLL_PROCESS_DETACH      equ 0
DDB_STRUCT_SIZE         equ 80

; VMM services (Jemm Include/JLM.INC order).
VMM_SIMULATE_FAR_RET    equ 13
VMM_HOOK_V86_FAULT      equ 21
VMM_BEGIN_NEST_EXEC     equ 23
VMM_EXEC_INT            equ 24
VMM_END_NEST_EXEC       equ 26
VMM_SAVE_CLIENT_STATE   equ 27
VMM_RESTORE_CLIENT_STATE equ 28
VMM_UNHOOK_V86_FAULT    equ 37
VMM_GET_DOS_BUFFER      equ 50

; Client_Reg_Struc offsets (Jemm Include/JLM.INC).
CLIENT_EDI              equ 0
CLIENT_ESI              equ 4
CLIENT_EBP              equ 8
CLIENT_EBX              equ 16
CLIENT_EDX              equ 20
CLIENT_ECX              equ 24
CLIENT_EAX              equ 28
CLIENT_EFLAGS           equ 48
CLIENT_ESP              equ 52
CLIENT_SS               equ 56
CLIENT_ES               equ 60
CLIENT_DS               equ 64

; Record layout (crates/crashlog/tools/crashlog_parse.py is the
; defining copy; these offsets mirror it).
REC_VERSION             equ 0x004
REC_SEQUENCE            equ 0x008
REC_RTC                 equ 0x00C
REC_EXCEPTION           equ 0x014
REC_FLAGS               equ 0x015
REC_ERROR               equ 0x018
REC_REGS                equ 0x01C
REC_CSIP                equ 0x070
REC_STACK               equ 0x080
REC_TAG                 equ 0x140
REC_CRC                 equ 0x1FC
REC_TAIL                equ 0x1FE
REC_TAIL_MAGIC          equ 0x4C43
REC_SIZE                equ 512
STACK_FILL              equ 0xA5

FLAG_EDD                equ 0x01
FLAG_CHS                equ 0x02
FLAG_RETRIED            equ 0x04
FLAG_STACK_PADDED       equ 0x08
FLAG_CSIP_PADDED        equ 0x10

; Places inside JLOAD's 4 kB DOS buffer: the record at the base, the
; EDD disk-address packet right behind it, and a scratch V86 stack
; growing down from offset 2048 for the nested-exec BIOS call.
DAP_OFF                 equ 512
NEST_STACK_TOP          equ 2048

; Config block (client -> JLM), built by CRASHSET.COM.
CFG_MAGIC               equ 0
CFG_VERSION             equ 4
CFG_LENGTH              equ 6
CFG_DRIVE               equ 8
CFG_MODE                equ 9
CFG_NEXT_SEQ            equ 12
CFG_LBA                 equ 16
CFG_CHS                 equ 272
CFG_TAG                 equ 528
CFG_SIZE                equ 544
MODE_EDD                equ 1
MODE_CHS                equ 2

%macro VMMCall 1
    int 0x20
    dw %1
    dw 1
%endmacro

section .data align=4

    align 16
global _ddb
_ddb:
    dd 0                    ; +00 DDB_Next
    dw 0x0100               ; +04 DDB_Version (1.0)
    dw CRASHLOG_DEVICE_ID   ; +06 DDB_Req_Device_Number (0xFD07)
    db 1                    ; +08 DDB_Dev_Major_Version
    db 0                    ; +09 DDB_Dev_Minor_Version
    dw 0                    ; +10 DDB_Flags
    db "CRASHLOG"           ; +12 DDB_Name (8 bytes)
    dd 0x80000000           ; +20 DDB_Init_Order (UNDEFINED_INIT_ORDER)
    dd _jlm_control_proc    ; +24 DDB_Control_Proc
    dd _v86_dispatch        ; +28 DDB_V86_API_Proc
    dd 0                    ; +32 DDB_PM_API_Proc
    dd 0                    ; +36 DDB_V86_API_CSIP
    dd 0                    ; +40 DDB_PM_API_CSIP
    dd 0                    ; +44 DDB_Reference_Data
    dd 0                    ; +48 DDB_Service_Table_Ptr
    dd 0                    ; +52 DDB_Service_Table_Size
    dd 0                    ; +56 DDB_Win32_Service_Table
    dd 0                    ; +60 DDB_Prev
    dd DDB_STRUCT_SIZE      ; +64 DDB_Size (80)
    dd 0                    ; +68 DDB_Reserved1 (PE module handle)
    dd 0                    ; +72 DDB_Reserved2
    dd 0                    ; +76 DDB_Reserved3

; --- recorder state ---------------------------------------------------
; Written at load/arm time, read at fault time. The fault path never
; writes anything except next_seq/counters after a completed write.
dosbuf_linear:  dd 0        ; JLOAD DOS buffer linear addr (0 = none)
dosbuf_seg:     dw 0        ; same, as a V86 segment:offset pair
dosbuf_off:     dw 0
has_cr4:        db 0        ; CPUID present (EFLAGS ID bit writable)
hooked_mask:    dd 0        ; bit n set once fault n is hooked
armed:          db 0
cfg_drive:      db 0
cfg_mode:       db 0
rec_busy:       db 0        ; reentrancy guard (see header)
cur_fault:      db 0
; Milestone of the most recent record_fault execution (see the
; milestone stores in record_fault/write_record). A crash recorder's
; own failure mode is silence, so the status verb reports how far
; the last fault got: a leg that arms and hooks but never writes is
; otherwise indistinguishable from one that never hooked at all.
last_stage:     db 0
next_seq:       dd 0
written_count:  dd 0
failed_count:   dd 0
last_bios_status: db 0
ctx_tag:        times 16 db 0
slot_lba:       times 64 dd 0
slot_chs:       times 64 dd 0   ; per slot: cyl word, head byte, sec byte
frame_save:     times 76 db 0   ; Client_Reg_Struc copy for nested exec
fault_frame:    dd 0            ; frame pointer, record_fault -> write_record
write_result:   dd 0            ; write_record's result across its popad
hook_prev:      times 32 dd 0   ; previous-handler variables, one per
                                ; fault; the pointer cells before the
                                ; hook stubs hold these addresses

; CMOS register numbers for the record's RTC snapshot, in record order:
; seconds, minutes, hours, day-of-week, day, month, year, century.
cmos_regs:      db 0x00, 0x02, 0x04, 0x06, 0x07, 0x08, 0x09, 0x32

; Client_Reg_Struc source offsets for the record's register block, in
; record order (frame order minus the reserved dword at +12).
frame_offsets:  db 0, 4, 8, 16, 20, 24, 28, 32, 36, 40, 44, 48, 52, 56, 60, 64, 68, 72

; Fault-hook entry points, for the attach/detach loops.
hook_table:
%assign n 0
%rep 32
    dd hook_%+n
%assign n n+1
%endrep

section .text align=4

_jlm_control_proc:
    clc
    ret

; =============================================================================
; Fault hooks. One stub per fault number. The dword immediately
; before each stub holds the ADDRESS of that fault's previous-handler
; variable (hook_prev + 4*n in .data): Hook_V86_Fault reads the
; address from [stub-4] and writes the displaced handler into the
; variable, and Unhook threads the chain through the same variables
; (VMM.ASM Hook_V86_Fault/Unhook_V86_Fault; gate1-svc's chain hooks
; document the same contract). The stub's only exit jumps through
; its variable. An early QEMU run proved the cost of getting this
; wrong: treating the cell itself as the storage made the service
; write the previous handler to linear address 0 and the chain jump
; land there too.
; =============================================================================
%assign n 0
%rep 32
    align 4
    dd hook_prev + (n * 4)          ; pointer cell (see above)
hook_%+n:
    pushfd
    cmp byte [rec_busy], 0
    jne .chain_%+n
    cmp byte [armed], 0
    je .chain_%+n
    mov byte [rec_busy], 1
    mov byte [cur_fault], n
    call record_fault
    mov byte [rec_busy], 0
.chain_%+n:
    popfd
    jmp dword [hook_prev + (n * 4)]
%assign n n+1
%endrep

; =============================================================================
; record_fault: assemble the record in the DOS buffer and write it.
; Entered with the faulting client's frame in EBP (the chain
; contract). Preserves every register and flag: the caller stub and
; the handlers behind us are entitled to the state the monitor
; presented, and the frame itself is restored byte-for-byte after the
; nested-exec BIOS call borrows it.
; =============================================================================
record_fault:
    pushad
    pushfd
    ; After pushad + pushfd, the saved EBP (the frame pointer) sits at
    ; [esp+12]: flags(4) + pushad EDI(4) + ESI(4) precede it.
    mov ebx, [esp + 12]
    ; Normalise ES to the module data selector before any string op.
    ; The record assembly uses rep stosd/movsb, which write through
    ; ES, and the fault chain's entry state does not guarantee ES:
    ; on the DynaBook the hook is entered (via the monitor's
    ; interactive exception display) with an ES that makes the first
    ; rep stosd fault, abandoning the hook mid-record — silicon leg 4
    ; read back STAGE=01 with the busy flag still set, while the
    ; DS-addressed milestone store beside it landed. DS is proven
    ; correct at entry (every [label] access in the stub works), so
    ; ES := DS covers every string op in this path.
    push es
    mov ax, ds
    mov es, ax
    mov byte [last_stage], 1            ; milestone: entered

    mov edi, [dosbuf_linear]
    test edi, edi
    jz .done                    ; no buffer: nothing we can do; chain

    ; --- zero the record -------------------------------------------------
    xor eax, eax
    mov ecx, REC_SIZE / 4
    push edi
    rep stosd
    pop edi

    ; --- header ----------------------------------------------------------
    mov dword [edi], 0x31474C43         ; "CLG1"
    mov word [edi + REC_VERSION], 1     ; format version (length follows)
    mov word [edi + REC_VERSION + 2], REC_SIZE
    mov eax, [next_seq]
    mov [edi + REC_SEQUENCE], eax
    mov al, [cur_fault]
    mov [edi + REC_EXCEPTION], al
    mov al, [cfg_mode]
    cmp al, MODE_EDD
    je .mode_edd
    mov byte [edi + REC_FLAGS], FLAG_CHS
    jmp .mode_done
.mode_edd:
    mov byte [edi + REC_FLAGS], FLAG_EDD
.mode_done:
    mov byte [last_stage], 11           ; milestone: buffer zeroed + header in
    mov eax, [ebx + 36]                 ; Client_Error
    mov [edi + REC_ERROR], eax
    mov byte [last_stage], 12           ; milestone: frame Error read survived

    ; --- RTC snapshot (CMOS ports, best effort, no waiting) --------------
    xor ecx, ecx
.rtc_loop:
    mov al, [cmos_regs + ecx]
    out 0x70, al
    in al, 0x71
    mov [edi + REC_RTC + ecx], al
    inc ecx
    cmp ecx, 8
    jb .rtc_loop
    mov byte [last_stage], 2            ; milestone: header + RTC done

    ; --- register block: frame dwords, then CR0/CR2/CR4 ------------------
    xor ecx, ecx
.reg_loop:
    movzx eax, byte [frame_offsets + ecx]
    mov eax, [ebx + eax]
    mov [edi + REC_REGS + ecx * 4], eax
    inc ecx
    cmp ecx, 18
    jb .reg_loop
    mov eax, cr0
    mov [edi + REC_REGS + 72], eax
    mov eax, cr2
    mov [edi + REC_REGS + 76], eax
    xor eax, eax
    cmp byte [has_cr4], 0
    je .no_cr4
    mov eax, cr4
.no_cr4:
    mov [edi + REC_REGS + 80], eax

    ; --- 16 bytes at [CS:IP], clamped at the 1 MiB V86 boundary ----------
    movzx esi, word [ebx + 44]          ; Client_CS (segment)
    shl esi, 4
    movzx eax, word [ebx + 40]          ; Client_EIP (IP)
    add esi, eax
    push edi
    lea edi, [edi + REC_CSIP]
    mov ecx, 16
    call copy_clamped
    pop edi
    cmp ecx, 16
    je .csip_full
    or byte [edi + REC_FLAGS], FLAG_CSIP_PADDED
.csip_full:

    ; --- 192 bytes of stack from SS:ESP, same clamp ----------------------
    movzx esi, word [ebx + 56]          ; Client_SS (segment)
    shl esi, 4
    movzx eax, word [ebx + 52]          ; Client_ESP (SP)
    add esi, eax
    push edi
    lea edi, [edi + REC_STACK]
    mov ecx, 192
    call copy_clamped
    pop edi
    cmp ecx, 192
    je .stack_full
    or byte [edi + REC_FLAGS], FLAG_STACK_PADDED
.stack_full:

    ; --- context tag ------------------------------------------------------
    lea esi, [ctx_tag]
    push edi
    lea edi, [edi + REC_TAG]
    mov ecx, 16
    rep movsb
    pop edi
    mov byte [last_stage], 3            ; milestone: copies + tag done

    ; --- CRC-16 + tail magic ----------------------------------------------
    call store_crc

    ; --- the one bounded disk write ---------------------------------------
    mov byte [last_stage], 4            ; milestone: record assembled
    mov [fault_frame], ebx
    call write_record
    mov byte [last_stage], 9            ; milestone: write_record returned
    test eax, eax
    jz .write_ok
    ; One retry, with the record marked as retried (CRC redone, since
    ; the flags byte is inside the covered range).
    or byte [edi + REC_FLAGS], FLAG_RETRIED
    call store_crc
    call write_record
    mov byte [last_stage], 9            ; milestone: write_record returned
    test eax, eax
    jz .write_ok
    mov byte [last_stage], 10           ; milestone: failure booked
    inc dword [failed_count]
    jmp .done
.write_ok:
    mov byte [last_stage], 10           ; milestone: success booked
    inc dword [next_seq]
    inc dword [written_count]
.done:
    pop es                      ; balances the entry ES normalisation
    popfd
    popad
    ret

; copy_clamped: copy a field of ECX bytes from linear ESI to linear
; EDI, never reading at or above 0x100000 (V86 addresses wrap at
; 1 MiB; the capture records what the V86 machine could actually
; address). Any shortfall is padded with STACK_FILL.
; Out: ECX = bytes actually copied, EDI advanced past the field.
copy_clamped:
    push eax
    push ebx
    mov ebx, ecx                    ; EBX = field length
    cmp esi, 0x100000
    jae .pad_all
    mov eax, 0x100000
    sub eax, esi                    ; EAX = bytes available below 1 MiB
    cmp eax, ebx
    jb .partial
    mov ecx, ebx
    rep movsb
    mov ecx, ebx
    jmp .out
.partial:
    mov ecx, eax
    rep movsb
    push eax                        ; copied count, for the return
    mov ecx, ebx
    sub ecx, eax
    mov al, STACK_FILL
    rep stosb
    pop ecx                         ; ECX = copied count
    jmp .out
.pad_all:
    mov ecx, ebx
    mov al, STACK_FILL
    rep stosb
    xor ecx, ecx
.out:
    pop ebx
    pop eax
    ret

; store_crc: CRC-16/CCITT-FALSE over the record's first REC_CRC bytes,
; stored at REC_CRC, tail magic at REC_TAIL. EDI = record base.
store_crc:
    pushad
    xor edx, edx                    ; crc
    mov dx, 0xFFFF
    xor ecx, ecx
.byte_loop:
    movzx eax, byte [edi + ecx]
    shl eax, 8
    xor edx, eax
    push ecx
    mov ecx, 8
.bit_loop:
    add edx, edx
    test edx, 0x10000
    jz .no_poly
    xor edx, 0x11021
.no_poly:
    loop .bit_loop
    pop ecx
    inc ecx
    cmp ecx, REC_CRC
    jb .byte_loop
    mov [edi + REC_CRC], dx
    mov word [edi + REC_TAIL], REC_TAIL_MAGIC
    popad
    ret

; write_record: one BIOS INT 13h write of the record sector through
; nested execution. Out: EAX = 0 on success, nonzero on failure.
; Borrows the faulting client's frame ([fault_frame]) for the V86
; call and restores it exactly, so the display that follows sees an
; untouched frame.
write_record:
    pushad
    mov ebx, [fault_frame]
    mov byte [last_stage], 5            ; milestone: write_record entered
    ; Save the faulting frame before borrowing it.
    lea edi, [frame_save]
    VMMCall VMM_SAVE_CLIENT_STATE
    ; Point the frame's V86 stack into the DOS buffer scratch area.
    movzx eax, word [dosbuf_seg]
    mov [ebx + CLIENT_SS], eax
    movzx eax, word [dosbuf_off]
    add eax, NEST_STACK_TOP
    mov [ebx + CLIENT_ESP], eax
    ; Interrupts on and direction clear for the BIOS; the rest of the
    ; faulting client's flags are preserved.
    or dword [ebx + CLIENT_EFLAGS], 0x200
    and dword [ebx + CLIENT_EFLAGS], ~0x400
    cmp byte [cfg_mode], MODE_EDD
    je .edd
    ; --- CHS form: AH=03h, AL=1 sector, ES:BX = record -------------------
    mov dword [ebx + CLIENT_EAX], 0x0301
    mov eax, [next_seq]
    and eax, 63
    lea esi, [slot_chs + eax * 4]   ; entry bytes: [cyl lo, cyl hi, head, sec]
    movzx ecx, word [esi]           ; cylinder
    movzx edx, byte [esi + 2]       ; head
    movzx eax, byte [esi + 3]       ; sector
    ; CL = sector | ((cyl >> 2) & 0xC0); CH = cyl & 0xFF
    mov edi, ecx
    shr edi, 2
    and edi, 0xC0
    or eax, edi
    and ecx, 0xFF
    shl ecx, 8
    or ecx, eax
    mov [ebx + CLIENT_ECX], ecx
    shl edx, 8                      ; DH = head
    movzx eax, byte [cfg_drive]
    or edx, eax                     ; DL = drive
    mov [ebx + CLIENT_EDX], edx
    movzx eax, word [dosbuf_seg]
    mov [ebx + CLIENT_ES], eax
    movzx eax, word [dosbuf_off]
    mov [ebx + CLIENT_EBX], eax
    jmp .exec
.edd:
    ; --- EDD form: AH=43h, DS:SI = disk-address packet -------------------
    mov edi, [dosbuf_linear]
    mov eax, [next_seq]
    and eax, 63
    mov eax, [slot_lba + eax * 4]
    mov byte [edi + DAP_OFF], 0x10
    mov byte [edi + DAP_OFF + 1], 0
    mov word [edi + DAP_OFF + 2], 1
    mov cx, [dosbuf_off]
    mov [edi + DAP_OFF + 4], cx
    mov cx, [dosbuf_seg]
    mov [edi + DAP_OFF + 6], cx
    mov [edi + DAP_OFF + 8], eax
    mov dword [edi + DAP_OFF + 12], 0
    mov dword [ebx + CLIENT_EAX], 0x4300
    movzx eax, byte [cfg_drive]
    mov [ebx + CLIENT_EDX], eax
    movzx eax, word [dosbuf_seg]
    mov [ebx + CLIENT_DS], eax
    movzx eax, word [dosbuf_off]
    add eax, DAP_OFF
    mov [ebx + CLIENT_ESI], eax
.exec:
    mov byte [last_stage], 6            ; milestone: nested exec entered
    VMMCall VMM_BEGIN_NEST_EXEC
    mov eax, 0x13
    VMMCall VMM_EXEC_INT
    VMMCall VMM_END_NEST_EXEC
    mov byte [last_stage], 7            ; milestone: nested exec returned
    ; Result: CF and AH in the (borrowed) frame.
    mov eax, [ebx + CLIENT_EAX]
    mov [last_bios_status], ah
    mov eax, [ebx + CLIENT_EFLAGS]
    and eax, 1                      ; CF -> 1 on failure
    mov [write_result], eax
    ; Restore the faulting frame exactly.
    lea esi, [frame_save]
    VMMCall VMM_RESTORE_CLIENT_STATE
    mov byte [last_stage], 8            ; milestone: frame restored
    popad
    mov eax, [write_result]
    ret

; =============================================================================
; V86 API dispatcher (INT 2Fh AX=1684h BX=0xFD07 far call).
; =============================================================================
_v86_dispatch:
    VMMCall VMM_SIMULATE_FAR_RET
    and dword [ebp + CLIENT_EFLAGS], ~1
    movzx eax, word [ebp + CLIENT_EAX]
    test eax, eax
    jz .ping
    cmp eax, 1
    je .config
    cmp eax, 2
    je .disarm
    cmp eax, 3
    je .status
    cmp eax, 4
    je .settag
    or dword [ebp + CLIENT_EFLAGS], 1
    mov word [ebp + CLIENT_EAX], 0xFFFF
    ret

.ping:
    mov word [ebp + CLIENT_EAX], 0x0001
    mov word [ebp + CLIENT_EBX], CRASHLOG_DEVICE_ID
    ret

.disarm:
    mov byte [armed], 0
    mov word [ebp + CLIENT_EAX], 0
    ret

.config:
    ; DS:SI -> config block in client memory.
    movzx esi, word [ebp + CLIENT_DS]
    shl esi, 4
    movzx eax, word [ebp + CLIENT_ESI]
    add esi, eax
    cmp dword [esi + CFG_MAGIC], 0x46434C43     ; "CLCF"
    jne .cfg_err1
    cmp word [esi + CFG_VERSION], 1
    jne .cfg_err2
    cmp word [esi + CFG_LENGTH], CFG_SIZE
    jne .cfg_err2
    cmp dword [dosbuf_linear], 0
    je .cfg_err4
    cmp dword [hooked_mask], 0xFFFFFFFF
    jne .cfg_err5
    mov al, [esi + CFG_MODE]
    cmp al, MODE_EDD
    je .cfg_mode_ok
    cmp al, MODE_CHS
    jne .cfg_err6
.cfg_mode_ok:
    mov [cfg_mode], al
    mov al, [esi + CFG_DRIVE]
    mov [cfg_drive], al
    mov eax, [esi + CFG_NEXT_SEQ]
    mov [next_seq], eax
    ; Slot tables. After the LBA copy, ESI sits exactly on the CHS
    ; table (CFG_LBA + 256 = CFG_CHS), so the second copy just runs on.
    lea edi, [slot_lba]
    lea esi, [esi + CFG_LBA]
    mov ecx, 64
    rep movsd
    lea edi, [slot_chs]
    mov ecx, 64
    rep movsd
    ; No zero LBA may arm: a zero would aim the write at the disk's
    ; first sector (the MBR), which is precisely what must never
    ; happen by accident.
    lea esi, [slot_lba]
    mov ecx, 64
.cfg_lba_loop:
    cmp dword [esi], 0
    je .cfg_err3
    add esi, 4
    loop .cfg_lba_loop
    ; Initial tag from the config block.
    jmp .cfg_tag
.cfg_err1:
    mov word [ebp + CLIENT_EAX], 1
    ret
.cfg_err2:
    mov word [ebp + CLIENT_EAX], 2
    ret
.cfg_err3:
    mov byte [armed], 0
    mov word [ebp + CLIENT_EAX], 3
    ret
.cfg_err4:
    mov word [ebp + CLIENT_EAX], 4
    ret
.cfg_err5:
    mov word [ebp + CLIENT_EAX], 5
    ret
.cfg_err6:
    mov word [ebp + CLIENT_EAX], 6
    ret
.cfg_tag:
    ; ESI was advanced by the table copies; the config base is
    ; recomputed from the client frame.
    movzx esi, word [ebp + CLIENT_DS]
    shl esi, 4
    movzx eax, word [ebp + CLIENT_ESI]
    add esi, eax
    lea esi, [esi + CFG_TAG]
    lea edi, [ctx_tag]
    mov ecx, 16
    rep movsb
    mov byte [armed], 1
    mov word [ebp + CLIENT_EAX], 0
    ret

.status:
    ; ES:DI -> status block in client memory (48 bytes, zeroed first
    ; so reserved fields never leak a previous call's bytes).
    movzx edi, word [ebp + CLIENT_ES]
    shl edi, 4
    movzx eax, word [ebp + CLIENT_EDI]
    add edi, eax
    push edi
    xor eax, eax
    mov ecx, 12
    rep stosd
    pop edi
    mov dword [edi], 0x54534C43             ; "CLST"
    mov al, [armed]
    mov [edi + 4], al
    mov al, [cfg_mode]
    mov [edi + 5], al
    mov eax, [hooked_mask]
    mov [edi + 8], eax                      ; (offsets 6..7 below)
    mov al, [last_stage]
    mov [edi + 6], al
    mov al, [rec_busy]
    mov [edi + 7], al
    mov eax, [next_seq]
    mov [edi + 12], eax
    mov eax, [written_count]
    mov [edi + 16], eax
    mov eax, [failed_count]
    mov [edi + 20], eax
    mov al, [last_bios_status]
    mov [edi + 24], al
    mov al, [cur_fault]
    mov [edi + 25], al
    mov eax, [dosbuf_linear]
    mov [edi + 44], eax                 ; diag: fault-time buffer address
    lea esi, [ctx_tag]
    lea edi, [edi + 28]
    mov ecx, 16
    rep movsb
    mov word [ebp + CLIENT_EAX], 0
    ret

.settag:
    movzx esi, word [ebp + CLIENT_DS]
    shl esi, 4
    movzx eax, word [ebp + CLIENT_ESI]
    add esi, eax
    lea edi, [ctx_tag]
    mov ecx, 16
    rep movsb
    mov word [ebp + CLIENT_EAX], 0
    ret

; =============================================================================
; DllMain: attach hooks all 32 V86 fault chains and captures the DOS
; buffer; detach disarms and unhooks. Hooking is all-or-nothing for
; arming purposes (CONFIG refuses unless every fault is hooked), but a
; partially hooked load still loads: it simply can never arm, and its
; hooks chain like any other.
; =============================================================================
global DllMain
DllMain:
    mov eax, [esp + 8]              ; reason
    cmp eax, DLL_PROCESS_ATTACH
    je .attach
    cmp eax, DLL_PROCESS_DETACH
    je .detach
    mov eax, 1
    ret 12

.attach:
    pushad
    ; DOS buffer first: GetDOSBuffer is only valid during init.
    VMMCall VMM_GET_DOS_BUFFER
    mov [dosbuf_linear], eax
    test eax, eax
    jz .no_buf
    mov ecx, eax
    shr ecx, 4
    mov [dosbuf_seg], cx
    and eax, 0xF
    mov [dosbuf_off], ax
.no_buf:
    ; CR4 gate: CPUID exists iff the EFLAGS ID bit (21) is writable.
    ; The cpuid instruction itself is post-386 and off-limits here;
    ; the ID-bit test is the period-correct probe and matches the
    ; monitor's own gating for its CR4 display field.
    pushfd
    mov ecx, [esp]                  ; ECX = original flags
    mov eax, ecx
    xor eax, 0x200000
    push eax
    popfd
    pushfd
    mov eax, [esp]
    xor eax, ecx                    ; EAX = bits that changed
    pop edx                         ; discard the modified flags copy
    popfd                           ; restore the original flags
    test eax, 0x200000
    jz .no_cr4
    mov byte [has_cr4], 1
.no_cr4:
    ; Hook faults 0..31.
    xor ecx, ecx
.hook_loop:
    mov eax, ecx
    mov esi, [hook_table + ecx * 4]
    VMMCall VMM_HOOK_V86_FAULT
    jc .hook_next                   ; failure: leave the mask bit clear
    mov eax, 1
    shl eax, cl
    or [hooked_mask], eax
.hook_next:
    inc ecx
    cmp ecx, 32
    jb .hook_loop
    popad
    mov eax, 1
    ret 12

.detach:
    pushad
    mov byte [armed], 0
    xor ecx, ecx
.unhook_loop:
    mov eax, 1
    shl eax, cl
    test [hooked_mask], eax
    jz .unhook_next
    mov eax, ecx
    mov esi, [hook_table + ecx * 4]
    VMMCall VMM_UNHOOK_V86_FAULT
.unhook_next:
    inc ecx
    cmp ecx, 32
    jb .unhook_loop
    mov dword [hooked_mask], 0
    popad
    mov eax, 1
    ret 12
