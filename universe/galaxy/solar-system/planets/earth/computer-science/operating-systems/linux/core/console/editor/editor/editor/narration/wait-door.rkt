#lang racket/base

;; One job: announce a wait and its end. The words are Rust
;; (narration/wait-door.rs); the blank check and the say/error-of calls stay here.

(require racket/string
         "events-shared.rkt"
         "narration.rkt"
         "../errors/raise-shared.rkt"
         "../join/protocol-shared.rkt"
         "../join/transport-shared.rkt"
         "../machine/directories-shared.rkt")

(define (ask-wait action args)
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "wait-door"
                            'args (hash-set args 'action action))))
  (hash-ref (response-data answer) 'text ""))

(define (wait-for who what why on-event)
  (if (or (blank? why) (blank? on-event))
      (error-of 'err-blank-why who "the wait door"
                "a wait was announced without a reason, or without the event that ends it"
                "say why the wait happens and name the event that ends it")
      (say 'ev-wait who (ask-wait "wait-text" (hasheq 'what what 'why why 'on-event on-event)))))

(define (wait-done who what on-event)
  (say 'ev-wait-done who (ask-wait "done-text" (hasheq 'what what 'on-event on-event))))

(define (blank? s)
  (or (not (string? s)) (string=? (string-trim s) "")))

(provide wait-for
         wait-done)
