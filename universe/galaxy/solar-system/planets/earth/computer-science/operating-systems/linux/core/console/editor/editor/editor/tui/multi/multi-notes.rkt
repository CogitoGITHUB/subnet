#lang racket/base
;; One job: the text of the multi-cursor notes, worded by the Rust side
;; (tui/multi/multi-notes.rs); this side only shows it.
(require (only-in "../notify/notify.rkt" notify!)
         "../../join/protocol-shared.rkt"
         "../../join/transport-shared.rkt"
         "../../machine/directories-shared.rkt")

(define (ask-note action [n 0])
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "multi-note"
                            'args (hasheq 'action action
                                          'n (number->string n)))))
  (hash-ref (response-data answer) 'text ""))

(define (multi-note-no-line) (notify! "info" (ask-note "no-line")))
(define (multi-note-cursors n) (notify! "info" (ask-note "cursors" n)))
(define (multi-note-no-block) (notify! "info" (ask-note "no-block")))
(define (multi-note-no-word) (notify! "info" (ask-note "no-word")))
(define (multi-note-no-more-matches) (notify! "info" (ask-note "no-more-matches")))
(define (multi-note-only-main) (notify! "info" (ask-note "only-main")))
(define (multi-note-cleared) (notify! "info" (ask-note "cleared")))
(define (multi-note-cursor-help) (notify! "info" (ask-note "cursor-help")))
(define (multi-note-select-help) (notify! "info" (ask-note "select-help")))

(provide multi-note-no-line multi-note-cursors multi-note-no-block multi-note-no-word multi-note-no-more-matches multi-note-only-main multi-note-cleared multi-note-cursor-help multi-note-select-help)
