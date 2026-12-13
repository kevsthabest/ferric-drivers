; NECBLK DOS mouse extensions. All state lives in the resident COM.
; Reports and callbacks are delivered from foreground INT 33h calls only.
.show:
 push ds
 push cs
 pop ds
 cmp word [cursor_depth],0
 jge .visibility
 inc word [cursor_depth]
 jmp .visibility
.hide:
 push ds
 push cs
 pop ds
 cmp word [cursor_depth],0x8000
 je .visibility
 dec word [cursor_depth]
.visibility:
 cmp byte [mouse_busy],0
 jne .visibility_only
 call int33_collect
 jmp .visibility_done
.visibility_only:
 ; A nested callback may toggle visibility, but must not poll USB.
 call cursor_refresh
.visibility_done:
 pop ds
 iret
.text_shape:
 test bx,bx                 ; only the software text cursor is supported
 jnz .shape_done
 push ds
 push cs
 pop ds
 call cursor_erase
 mov [cursor_and],cx
 mov [cursor_xor],dx
 call cursor_refresh
 pop ds
.shape_done:
 iret
.press:
 push si
 xor si,si
 jmp .edge
.release:
 push si
 mov si,6
.edge:
 push ds
 push cs
 pop ds
 call int33_collect
 cmp bx,3
 jae .bad_button
 shl bx,1
 add si,bx
 mov bx,[edge_count+si]
 mov word [edge_count+si],0
 mov cx,[edge_x+si]
 mov dx,[edge_y+si]
 jmp .edge_done
.bad_button:
 xor bx,bx
 xor cx,cx
 xor dx,dx
.edge_done:
 mov ax,[button_state]
 pop ds
 pop si
 iret
.callback:
 mov [cs:callback_mask],cx
 mov [cs:callback_offset],dx
 mov [cs:callback_segment],es
 iret
.swap_callback:
 xchg cx,[cs:callback_mask]
 xchg dx,[cs:callback_offset]
 push ax
 mov ax,es
 xchg ax,[cs:callback_segment]
 mov es,ax
 pop ax
 iret
.diag_bytes:
 push ds
 push cs
 pop ds
 push ax
 push di
 push dx
 mov di,dx
 xor bx,bx
 xor dx,dx
 mov ax,0x1f
 call far [entry]
 mov bx,dx
 mov cx,ax
 pop dx
 pop di
 pop ax
 pop ds
 iret

mouse_reset:
 call cursor_erase
 mov word [cursor_depth],-1
 mov word [cursor_and],0xffff
 mov word [cursor_xor],0x7700
 mov word [callback_mask],0
 mov word [callback_offset],0
 mov word [callback_segment],0
 push es
 push cx
 push di
 push ax
 push cs
 pop es
 mov di,edge_count
 mov cx,18
 xor ax,ax
 cld
 rep stosw
 pop ax
 pop di
 pop cx
 pop es
 ret

; AX = new buttons, BX/CX = this report's signed deltas. An edge is
; recorded before another OHCI report can replace the current state.
mouse_transitions:
 pushad
 mov si,[button_state]
 mov [button_state],ax
 xor si,ax
 mov bp,ax
 mov [report_dy],cx
 xor dx,dx
 test bx,bx
 jnz .moved
 test cx,cx
 jz .begin
.moved:
 inc dx
.begin:
 xor di,di
 mov ax,1
 mov ch,2
.next_button:
 test si,ax
 jz .advance
 push di
 push cx
 test bp,ax
 jnz .record
 add di,6
 shl ch,1
.record:
 or dl,ch
 cmp word [edge_count+di],0xffff
 je .saturated
 inc word [edge_count+di]
.saturated:
 mov cx,[mouse_x]
 mov [edge_x+di],cx
 mov cx,[mouse_y]
 mov [edge_y+di],cx
 pop cx
 pop di
.advance:
 add di,2
 shl ax,1
 shl ch,2
 cmp di,6
 jb .next_button
 and dx,[callback_mask]
 jz .done
 mov ax,[callback_segment]
 or ax,[callback_offset]
 jz .done
 ; Standard DOS callback registers; don't allow nested polls to drain.
 ; Restore all caller registers even for a callback that clobbers them.
 mov ax,dx
 mov si,bx
 mov di,[cs:report_dy]
 mov bx,bp
 mov cx,[mouse_x]
 mov dx,[mouse_y]
 push ds
 push es
 push fs
 push gs
 pushf
 cld
 call far [callback_offset]
 popf
 pop gs
 pop fs
 pop es
 pop ds
.done:
 popad
 ret

; Use only the active BIOS text page. Restore a cell only if it still
; contains our exact overlay and the active mode/page still match.
cursor_erase:
 pushad
 push es
 cmp byte [cursor_drawn],0
 je .done
 mov byte [cursor_drawn],0
 call cursor_geometry
 jc .done
 cmp ax,[cursor_seg]
 jne .done
 cmp dx,[cursor_page]
 jne .done
 call cursor_layout_matches
 jne .done
 mov es,ax
 mov di,[cursor_pos]
 mov ax,[es:di]
 cmp ax,[cursor_painted]
 jne .done
 mov ax,[cursor_saved]
 mov [es:di],ax
.done:
 pop es
 popad
 ret

; BX/CX are text dimensions and BP contains the BIOS mode and page.
cursor_layout_matches:
 cmp bp,[cursor_mode_page]
 jne .return
 cmp bx,[cursor_cols]
 jne .return
 cmp cx,[cursor_rows]
.return:
 ret

; Called only on INT 33h reset. Graphics clients set ranges via 07h/08h.
; 40-column DOS applications still use a 640-unit horizontal axis.
cursor_text_bounds:
 pushad
 push es
 call cursor_geometry
 jc .done
 cmp bx,40
 jne .width
 mov bx,80
.width:
 shl bx,3
 shl cx,3
 dec bx
 dec cx
 mov [max_x],bx
 mov [max_y],cx
 inc bx
 inc cx
 shr bx,1
 shr cx,1
 mov [mouse_x],bx
 mov [mouse_y],cx
.done:
 pop es
 popad
 ret

; AX=VRAM segment, BX=columns, CX=rows, DX=active page offset.
cursor_geometry:
 xor ax,ax
 mov es,ax
 mov ah,[es:0x462]
 mov al,[es:0x449]
 mov bp,ax
 cmp al,7
 mov ax,0xb000
 je .text
 cmp byte [es:0x449],3
 ja .bad
 mov ax,0xb800
.text:
 mov bx,[es:0x44a]
 cmp bx,40
 jb .bad
 cmp bx,132
 ja .bad
 movzx cx,byte [es:0x484]
 cmp cx,24
 jb .default_rows
 cmp cx,60
 jbe .rows
.default_rows:
 mov cx,24
.rows:
 inc cx
 mov dx,[es:0x44e]
 test dx,1
 jnz .bad
 clc
 ret
.bad:
 stc
 ret

cursor_refresh:
 cmp word [cursor_depth],0
 jl .hidden
 pushad
 push es
 call cursor_geometry
 jc .done
 mov es,ax
 mov si,ax
 mov ax,[mouse_y]
 test ax,ax
 js .done
 shr ax,3
 cmp ax,cx
 jb .row_ok
 mov ax,cx
 dec ax
.row_ok:
 imul ax,bx
 mov di,ax
 mov ax,[mouse_x]
 test ax,ax
 js .done
 shr ax,3
 cmp bx,40
 jne .column
 shr ax,1
.column:
 cmp ax,bx
 jb .col_ok
 mov ax,bx
 dec ax
.col_ok:
 add di,ax
 shl di,1
 add di,dx
 jc .done
 cmp di,0x7ffe
 ja .done
 cmp byte [cursor_drawn],0
 je .paint
 cmp di,[cursor_pos]
 jne .paint
 cmp si,[cursor_seg]
 jne .paint
 cmp dx,[cursor_page]
 jne .paint
 call cursor_layout_matches
 jne .paint
 mov ax,[es:di]
 cmp ax,[cursor_painted]
 je .unchanged
.paint:
 call cursor_erase
 mov [cursor_mode_page],bp
 mov [cursor_cols],bx
 mov [cursor_rows],cx
 mov [cursor_pos],di
 mov [cursor_seg],si
 mov [cursor_page],dx
 mov ax,[es:di]
 mov [cursor_saved],ax
 and ax,[cursor_and]
 xor ax,[cursor_xor]
 mov [cursor_painted],ax
 mov [es:di],ax
 mov byte [cursor_drawn],1
 jmp .unchanged
.done:
 call cursor_erase
.unchanged:
 pop es
 popad
 ret
.hidden:
 jmp cursor_erase

report_dy: dw 0
mouse_busy: db 0
cursor_drawn: db 0
cursor_depth: dw -1
cursor_and: dw 0xffff
cursor_xor: dw 0x7700
cursor_mode_page: dw 0
cursor_cols: dw 0
cursor_rows: dw 0
cursor_pos: dw 0
cursor_page: dw 0
cursor_seg: dw 0
cursor_saved: dw 0
cursor_painted: dw 0
callback_mask: dw 0
callback_offset: dw 0
callback_segment: dw 0
edge_count: times 6 dw 0
edge_x: times 6 dw 0
edge_y: times 6 dw 0
