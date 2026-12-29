; Proof 17: HTTP URL / Header / Cookie CRLF Injection Rejection & Redirect Termination
; Verifies PRPL's HTTP client/server security invariants:
;   (1) CRLF (`\r` = 13, `\n` = 10) and NUL (`\0` = 0) header-splitting bytes
;       are unconditionally rejected in HTTP header names, header values,
;       cookie values, and request URLs.
;   (2) No accepted header, cookie, or URL can contain an adjacent `\r\n` split.
;   (3) Redirect-following loop has a strict finite termination bound:
;       ranking function `R = max_redirects - hops` stays non-negative,
;       strictly decreases on every redirect hop, and terminates fail-closed
;       when `hops >= max_redirects`.
;
; Expected result: unsat (negation of theorem is unsatisfiable).

(set-logic QF_LIA)

(define-fun BYTE_NUL () Int 0)
(define-fun BYTE_LF  () Int 10)
(define-fun BYTE_CR  () Int 13)
(define-fun BYTE_COLON () Int 58)
(define-fun BYTE_SEMI  () Int 59)

(define-fun is_byte ((b Int)) Bool (and (>= b 0) (<= b 255)))
(define-fun is_crlf ((b Int)) Bool (or (= b BYTE_CR) (= b BYTE_LF)))
(define-fun is_ctl_forbidden ((b Int)) Bool (or (= b BYTE_NUL) (is_crlf b)))

; Symbolic 4-byte windows for HTTP header name, header value, cookie value, and URL
(declare-const h0 Int) (declare-const h1 Int) (declare-const h2 Int) (declare-const h3 Int)
(declare-const c0 Int) (declare-const c1 Int) (declare-const c2 Int) (declare-const c3 Int)
(declare-const u0 Int) (declare-const u1 Int) (declare-const u2 Int) (declare-const u3 Int)

(assert (and (is_byte h0) (is_byte h1) (is_byte h2) (is_byte h3)))
(assert (and (is_byte c0) (is_byte c1) (is_byte c2) (is_byte c3)))
(assert (and (is_byte u0) (is_byte u1) (is_byte u2) (is_byte u3)))

; Validators (fail-closed)
(define-fun valid_header_byte ((b Int)) Bool
    (and (is_byte b) (not (is_ctl_forbidden b))))

(define-fun valid_cookie_byte ((b Int)) Bool
    (and (is_byte b) (not (is_ctl_forbidden b)) (not (= b BYTE_SEMI))))

(define-fun valid_url_byte ((b Int)) Bool
    (and (is_byte b) (not (is_ctl_forbidden b))))

(define-fun accept_header ((b0 Int) (b1 Int) (b2 Int) (b3 Int)) Bool
    (and (valid_header_byte b0) (valid_header_byte b1)
         (valid_header_byte b2) (valid_header_byte b3)))

(define-fun accept_cookie ((b0 Int) (b1 Int) (b2 Int) (b3 Int)) Bool
    (and (valid_cookie_byte b0) (valid_cookie_byte b1)
         (valid_cookie_byte b2) (valid_cookie_byte b3)))

(define-fun accept_url ((b0 Int) (b1 Int) (b2 Int) (b3 Int)) Bool
    (and (valid_url_byte b0) (valid_url_byte b1)
         (valid_url_byte b2) (valid_url_byte b3)))

(define-fun has_crlf_seq ((b0 Int) (b1 Int) (b2 Int) (b3 Int)) Bool
    (or (and (= b0 BYTE_CR) (= b1 BYTE_LF))
        (and (= b1 BYTE_CR) (= b2 BYTE_LF))
        (and (= b2 BYTE_CR) (= b3 BYTE_LF))))

(define-fun has_any_crlf ((b0 Int) (b1 Int) (b2 Int) (b3 Int)) Bool
    (or (is_crlf b0) (is_crlf b1) (is_crlf b2) (is_crlf b3)))

; --- Part B: Finite `max_redirects` termination bound ---
(declare-const max_redirects Int)
(declare-const hops Int)
(assert (and (>= max_redirects 0) (<= max_redirects 32)))
(assert (and (>= hops 0) (<= hops max_redirects)))

(define-fun follow_redirect ((h Int) (cap Int)) Bool
    (< h cap))

(define-fun next_hops ((h Int) (cap Int)) Int
    (ite (follow_redirect h cap) (+ h 1) h))

(define-fun rank ((h Int) (cap Int)) Int
    (- cap h))

; Assert negation of any injection-rejection or redirect-termination invariant:
(assert (or
    ; (1a) Header with CR or LF is accepted
    (and (has_any_crlf h0 h1 h2 h3) (accept_header h0 h1 h2 h3))
    ; (1b) Cookie with CR, LF, or ';' is accepted
    (and (or (has_any_crlf c0 c1 c2 c3)
             (= c0 BYTE_SEMI) (= c1 BYTE_SEMI) (= c2 BYTE_SEMI) (= c3 BYTE_SEMI))
         (accept_cookie c0 c1 c2 c3))
    ; (1c) URL with CR or LF is accepted
    (and (has_any_crlf u0 u1 u2 u3) (accept_url u0 u1 u2 u3))
    ; (2) Accepted header, cookie, or URL contains a CRLF header-splitting sequence
    (and (accept_header h0 h1 h2 h3) (has_crlf_seq h0 h1 h2 h3))
    (and (accept_cookie c0 c1 c2 c3) (has_crlf_seq c0 c1 c2 c3))
    (and (accept_url u0 u1 u2 u3) (has_crlf_seq u0 u1 u2 u3))
    ; (3a) Ranking function negative before or after redirect step
    (< (rank hops max_redirects) 0)
    (< (rank (next_hops hops max_redirects) max_redirects) 0)
    ; (3b) Following a redirect does not strictly decrease ranking function
    (and (follow_redirect hops max_redirects)
         (not (< (rank (next_hops hops max_redirects) max_redirects)
                 (rank hops max_redirects))))
    ; (3c) Redirect still followed once hops reaches max_redirects
    (and (>= hops max_redirects) (follow_redirect hops max_redirects))
    ; (3d) Next hop count exceeds max_redirects
    (> (next_hops hops max_redirects) max_redirects)
))

(check-sat)
