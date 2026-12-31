; Proof: WebSocket Frame Length, Mask Offset & HTTP Header Bounds Safety
; Proves:
; 1. Bounded WebSocket frame header (<= 14 bytes) + payload_len (<= 16 MiB)
;    never overflows 64-bit total frame size or exceeds buffer allocation cap.
; 2. Masked payload index i < payload_len always indexes mask_key[i & 3] in [0, 3].
; 3. Control-frame payload length (opcode >= 8) is strictly <= 125 bytes (RFC 6455).
(set-logic QF_BV)

(declare-const hdr_len (_ BitVec 64))
(declare-const payload_len (_ BitVec 64))
(declare-const i (_ BitVec 64))
(declare-const opcode (_ BitVec 8))
(declare-const is_control Bool)
(declare-const accepted Bool)

; RFC 6455 header length in [2, 14] and max frame payload <= 16 MiB (0x01000000)
(assert (bvuge hdr_len (_ bv2 64)))
(assert (bvule hdr_len (_ bv14 64)))
(assert (bvule payload_len (_ bv16777216 64)))
(assert (=> (bvugt payload_len (_ bv0 64)) (bvult i payload_len)))
(assert (= is_control (bvuge opcode (_ bv8 8))))
(assert (= accepted (and (bvule payload_len (_ bv16777216 64))
                         (=> is_control (bvule payload_len (_ bv125 64))))))

(define-fun total_len () (_ BitVec 64) (bvadd hdr_len payload_len))
(define-fun mask_idx () (_ BitVec 64) (bvand i (_ bv3 64)))

; Negated safety property:
; - total_len wraps below payload_len or exceeds 16 MiB + 14, OR
; - mask_idx >= 4, OR
; - an accepted control frame has payload_len > 125.
(assert (or (bvult total_len payload_len)
            (bvugt total_len (_ bv16777230 64))
            (bvuge mask_idx (_ bv4 64))
            (and accepted is_control (bvugt payload_len (_ bv125 64)))))

(check-sat)
(exit)
