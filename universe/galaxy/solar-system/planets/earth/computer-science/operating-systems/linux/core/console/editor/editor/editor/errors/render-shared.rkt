#lang racket/base

;; One job: an error as one line of text, formatted by the Rust side
;; (errors/render-shared.rs). This side keeps the err record and asks the
;; hot path for the line.

(require "err-shared.rkt"
         "../join/protocol-shared.rkt"
         "../join/transport-shared.rkt"
         "../machine/directories-shared.rkt")

(define (err-line e)
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "err-line"
                            'args (hasheq 'who (err-who e)
                                          'where (err-where e)
                                          'kind (err-kind e)
                                          'what (err-what e)
                                          'todo (err-what-to-do e)))))
  (hash-ref (response-data answer) 'text ""))

(provide err-line)
