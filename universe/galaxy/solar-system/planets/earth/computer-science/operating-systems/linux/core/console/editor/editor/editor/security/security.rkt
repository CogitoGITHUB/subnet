#lang racket/base

;; One job: what an action does to the user's files, answered by the Rust
;; hot path. An action that only reads leaves them alone; the others change
;; them, and only the reversible ones can be undone. The lists live on the
;; Rust side; this side asks for one answer at a time.

(require "../join/hot-path-shared.rkt"
         "../join/protocol-shared.rkt")

(provide state-changing?
         reversible?
         checkpoint-needed?)

;; One yes/no answer from the hot path, or fallback when it refused or the
;; action is not text: the Rust side speaks strings, and a value that is not
;; a string matches no list, exactly as member did.
(define (ask-yes? op action fallback)
  (cond
    [(not (string? action)) fallback]
    [else
     (define answer (ask-hot op (hasheq 'action action)))
     (cond
       [(not (response-ok answer)) fallback]
       [else (string=? (hash-ref (response-data answer) 'answer "false") "true")])]))

(define (state-changing? action)
  (ask-yes? "security-state-changing" action #t))

(define (reversible? action)
  (ask-yes? "security-reversible" action #f))

(define (checkpoint-needed? action)
  (ask-yes? "security-checkpoint-needed" action #t))
