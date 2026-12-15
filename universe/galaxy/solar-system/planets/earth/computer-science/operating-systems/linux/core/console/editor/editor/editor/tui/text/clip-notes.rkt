#lang racket/base
;; One job: the text of the clipboard notes, worded by the Rust side
;; (tui/text/clip-notes.rs); this side only shows it.
(require (only-in "../notify/notify.rkt" notify!)
         "../../join/protocol-shared.rkt"
         "../../join/transport-shared.rkt"
         "../../machine/directories-shared.rkt")

(define (ask-note action [n 0])
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "clip-note"
                            'args (hasheq 'action action
                                          'n (number->string n)))))
  (hash-ref (response-data answer) 'text ""))

(define (clip-note-nothing-to-copy) (notify! "info" (ask-note "nothing-to-copy")))
(define (clip-note-copied n) (notify! "info" (ask-note "copied" n)))
(define (clip-note-select-first) (notify! "info" (ask-note "select-first")))
(define (clip-note-cut n) (notify! "info" (ask-note "cut" n)))
(define (clip-note-nothing-copied) (notify! "info" (ask-note "nothing-copied")))
(define (clip-note-pasted k) (notify! "info" (ask-note "pasted" k)))

(provide clip-note-nothing-to-copy clip-note-copied clip-note-select-first clip-note-cut clip-note-nothing-copied clip-note-pasted)
