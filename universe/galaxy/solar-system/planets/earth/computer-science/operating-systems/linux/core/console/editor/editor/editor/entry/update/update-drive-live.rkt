#lang racket/base
(require racket/system racket/string racket/list racket/file racket/path "../../join/protocol-shared.rkt" "../../join/transport-shared.rkt" "../../machine/directories-shared.rkt" "update-table.rkt" "update-screen.rkt" "update-evidence.rkt")

(define live-last (box (current-inexact-milliseconds)))

(define (live msg) (when (live-wanted? msg) (live-print msg)))

(define (live-wanted? msg)
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "live-wanted"
                            'args (hasheq 'live (if (getenv "CONSOLE_LIVE") "1" "0")
                                          'msg msg))))
  (equal? (hash-ref (response-data answer) 'wanted "0") "1"))

(define (live-print msg) (let ([now (current-inexact-milliseconds)]) (eprintf "  live +~as ~a\n" (real->decimal-string (/ (- now (unbox live-last)) 1000.0) 1) msg) (set-box! live-last now)) (flush-output (current-error-port)))


(provide live-last live live-wanted? live-print)
