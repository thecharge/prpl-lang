; Proof 16: Cooperative Async Fiber Reactor Safety & RwLock Deadlock Freedom
; Inductive proof over the PRPL cooperative fiber reactor state machine:
;   Fiber lifecycle: FREE -> READY -> WAIT_FD / WAIT_TIMER -> READY -> DONE -> FREE
; Properties proved inductively across all 14 transitions:
;   (0) Base case: initial empty reactor state satisfies `inv`.
;   (1) Bounded fiber count: 0 <= active <= 128, where
;       active = n_ready + n_wait_fd + n_wait_timer + n_done.
;   (2) Strict fiber conservation & zero leaks:
;       - internal state moves (`op in 1..7`) conserve `active' = active`.
;       - `spawn` (`op = 0`) increments `active` by 1; `reap` (`op = 8`) decrements by 1.
;       - `destroy` (`op = 13`) reclaims all active fibers (`active' = 0`) and releases all rwlocks.
;   (3) RwLock mutual exclusion and cooperative deadlock freedom:
;       - Mutual exclusion: not (writer and readers > 0).
;       - Non-blocking lock discipline: ONLY READY fibers may hold read/write locks
;         (readers <= n_ready and (writer => n_ready >= 1)), so parked/DONE/FREE
;         fibers never hold a lock and a lock holder is always runnable (release enabled).
;
; Expected result: unsat (negation of inductive invariant is unsatisfiable).

(set-logic QF_LIA)

(define-fun MAX_FIBERS () Int 128)

; Pre-state counts and rwlock state
(declare-const n_ready Int)
(declare-const n_wait_fd Int)
(declare-const n_wait_timer Int)
(declare-const n_done Int)
(declare-const readers Int)
(declare-const writer Bool)

; Post-state counts and rwlock state
(declare-const n_ready_p Int)
(declare-const n_wait_fd_p Int)
(declare-const n_wait_timer_p Int)
(declare-const n_done_p Int)
(declare-const readers_p Int)
(declare-const writer_p Bool)

(define-fun active ((r Int) (wfd Int) (wt Int) (d Int)) Int
    (+ (+ r wfd) (+ wt d)))

; Global safety invariant
(define-fun inv ((r Int) (wfd Int) (wt Int) (d Int) (rds Int) (wrt Bool)) Bool
    (and (>= r 0) (>= wfd 0) (>= wt 0) (>= d 0)
         (>= (active r wfd wt d) 0)
         (<= (active r wfd wt d) MAX_FIBERS)
         (>= rds 0)
         (not (and wrt (> rds 0)))
         ; Cooperative rwlock deadlock-freedom invariant:
         ; Every lock holder is in READY state (never parked, DONE, or FREE).
         (<= rds r)
         (=> wrt (>= r 1))))

; Assume pre-state satisfies invariant
(assert (inv n_ready n_wait_fd n_wait_timer n_done readers writer))

; Transition selector:
;  0 = spawn (FREE -> READY)
;  1 = park_fd (READY -> WAIT_FD, only for unlocked fiber)
;  2 = park_timer (READY -> WAIT_TIMER, only for unlocked fiber)
;  3 = wake_fd (WAIT_FD -> READY)
;  4 = wake_timer (WAIT_TIMER -> READY)
;  5 = timeout_or_cancel_fd (WAIT_FD -> DONE)
;  6 = timeout_or_cancel_timer (WAIT_TIMER -> DONE)
;  7 = finish_ready (READY -> DONE, only for unlocked fiber)
;  8 = reap (DONE -> FREE)
;  9 = acquire_read
; 10 = release_read
; 11 = acquire_write
; 12 = release_write
; 13 = destroy (reclaim all fibers and release all locks)
(declare-const op Int)
(assert (and (>= op 0) (<= op 13)))

; Minimum READY fibers currently holding a lock
(define-fun locked_ready () Int
    (ite writer 1 readers))

; Transition relation
(assert (or
    ; 0: spawn (FREE -> READY)
    (and (= op 0)
         (< (active n_ready n_wait_fd n_wait_timer n_done) MAX_FIBERS)
         (= n_ready_p (+ n_ready 1))
         (= n_wait_fd_p n_wait_fd)
         (= n_wait_timer_p n_wait_timer)
         (= n_done_p n_done)
         (= readers_p readers)
         (= writer_p writer))
    ; 1: park_fd (unlocked READY -> WAIT_FD)
    (and (= op 1)
         (> n_ready locked_ready)
         (= n_ready_p (- n_ready 1))
         (= n_wait_fd_p (+ n_wait_fd 1))
         (= n_wait_timer_p n_wait_timer)
         (= n_done_p n_done)
         (= readers_p readers)
         (= writer_p writer))
    ; 2: park_timer (unlocked READY -> WAIT_TIMER)
    (and (= op 2)
         (> n_ready locked_ready)
         (= n_ready_p (- n_ready 1))
         (= n_wait_fd_p n_wait_fd)
         (= n_wait_timer_p (+ n_wait_timer 1))
         (= n_done_p n_done)
         (= readers_p readers)
         (= writer_p writer))
    ; 3: wake_fd (WAIT_FD -> READY)
    (and (= op 3)
         (> n_wait_fd 0)
         (= n_ready_p (+ n_ready 1))
         (= n_wait_fd_p (- n_wait_fd 1))
         (= n_wait_timer_p n_wait_timer)
         (= n_done_p n_done)
         (= readers_p readers)
         (= writer_p writer))
    ; 4: wake_timer (WAIT_TIMER -> READY)
    (and (= op 4)
         (> n_wait_timer 0)
         (= n_ready_p (+ n_ready 1))
         (= n_wait_fd_p n_wait_fd)
         (= n_wait_timer_p (- n_wait_timer 1))
         (= n_done_p n_done)
         (= readers_p readers)
         (= writer_p writer))
    ; 5: timeout_or_cancel_fd (WAIT_FD -> DONE)
    (and (= op 5)
         (> n_wait_fd 0)
         (= n_ready_p n_ready)
         (= n_wait_fd_p (- n_wait_fd 1))
         (= n_wait_timer_p n_wait_timer)
         (= n_done_p (+ n_done 1))
         (= readers_p readers)
         (= writer_p writer))
    ; 6: timeout_or_cancel_timer (WAIT_TIMER -> DONE)
    (and (= op 6)
         (> n_wait_timer 0)
         (= n_ready_p n_ready)
         (= n_wait_fd_p n_wait_fd)
         (= n_wait_timer_p (- n_wait_timer 1))
         (= n_done_p (+ n_done 1))
         (= readers_p readers)
         (= writer_p writer))
    ; 7: finish_ready (unlocked READY -> DONE)
    (and (= op 7)
         (> n_ready locked_ready)
         (= n_ready_p (- n_ready 1))
         (= n_wait_fd_p n_wait_fd)
         (= n_wait_timer_p n_wait_timer)
         (= n_done_p (+ n_done 1))
         (= readers_p readers)
         (= writer_p writer))
    ; 8: reap (DONE -> FREE)
    (and (= op 8)
         (> n_done 0)
         (= n_ready_p n_ready)
         (= n_wait_fd_p n_wait_fd)
         (= n_wait_timer_p n_wait_timer)
         (= n_done_p (- n_done 1))
         (= readers_p readers)
         (= writer_p writer))
    ; 9: acquire_read (READY fiber acquires shared read lock)
    (and (= op 9)
         (not writer)
         (< readers n_ready)
         (= n_ready_p n_ready)
         (= n_wait_fd_p n_wait_fd)
         (= n_wait_timer_p n_wait_timer)
         (= n_done_p n_done)
         (= readers_p (+ readers 1))
         (= writer_p false))
    ; 10: release_read
    (and (= op 10)
         (> readers 0)
         (= n_ready_p n_ready)
         (= n_wait_fd_p n_wait_fd)
         (= n_wait_timer_p n_wait_timer)
         (= n_done_p n_done)
         (= readers_p (- readers 1))
         (= writer_p writer))
    ; 11: acquire_write (READY fiber acquires exclusive write lock)
    (and (= op 11)
         (not writer)
         (= readers 0)
         (>= n_ready 1)
         (= n_ready_p n_ready)
         (= n_wait_fd_p n_wait_fd)
         (= n_wait_timer_p n_wait_timer)
         (= n_done_p n_done)
         (= readers_p 0)
         (= writer_p true))
    ; 12: release_write
    (and (= op 12)
         writer
         (= n_ready_p n_ready)
         (= n_wait_fd_p n_wait_fd)
         (= n_wait_timer_p n_wait_timer)
         (= n_done_p n_done)
         (= readers_p 0)
         (= writer_p false))
    ; 13: destroy (zero leaked fibers and locks)
    (and (= op 13)
         (= n_ready_p 0)
         (= n_wait_fd_p 0)
         (= n_wait_timer_p 0)
         (= n_done_p 0)
         (= readers_p 0)
         (= writer_p false))
))

(define-fun active_pre () Int (active n_ready n_wait_fd n_wait_timer n_done))
(define-fun active_post () Int (active n_ready_p n_wait_fd_p n_wait_timer_p n_done_p))

; Assert negation of base case, inductive preservation, conservation, or progress:
(assert (or
    ; (0) Base case fails
    (not (inv 0 0 0 0 0 false))
    ; (1) Main inductive invariant violated in post-state
    (not (inv n_ready_p n_wait_fd_p n_wait_timer_p n_done_p readers_p writer_p))
    ; (2a) Spawn failed to increment active count by exactly 1
    (and (= op 0) (not (= active_post (+ active_pre 1))))
    ; (2b) Internal fiber/lock transitions failed to conserve active count
    (and (or (and (>= op 1) (<= op 7)) (and (>= op 9) (<= op 12)))
         (not (= active_post active_pre)))
    ; (2c) Reap failed to decrease active fiber count by exactly 1
    (and (= op 8) (not (= active_post (- active_pre 1))))
    ; (2d) Destroy leaked any active fiber or lock
    (and (= op 13) (or (not (= active_post 0)) (not (= readers_p 0)) writer_p))
    ; (3) Lock held in post-state with zero runnable READY fibers (cooperative deadlock)
    (and (or (> readers_p 0) writer_p) (= n_ready_p 0))
))

(check-sat)
