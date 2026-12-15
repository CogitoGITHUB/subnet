#lang racket/base

;; One job: replay the journal of a file, and word the answer. The wording is
;; Rust (journal/replay-shared.rs); the wire call is the hot path's.

(require racket/list
         racket/string
         "../join/protocol-shared.rkt"
         "../join/transport-shared.rkt"
         "../join/hot-path-shared.rkt"
         "../machine/directories-shared.rkt")

(define (replay-state file journal)
  (ask-hot "replay" (hasheq 'file (path->string file)
                            'journal (path->string journal))))

(define (replay-report answer)
  (define data (response-data answer))
  (define entries
    (string-join
     (for/list ([key (in-list (hash-keys data))]
                #:unless (eq? key 'text))
       (format "~a\t~a" key (hash-ref data key)))
     "\n"))
  (define worded
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "replay-report"
                            'args (hasheq 'ok (if (response-ok answer) "1" "0")
                                          'entries entries))))
  (hash-ref (response-data worded) 'text ""))

(provide replay-state
         replay-report)
