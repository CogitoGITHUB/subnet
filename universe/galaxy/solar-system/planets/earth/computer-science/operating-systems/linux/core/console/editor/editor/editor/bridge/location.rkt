#lang racket/base

;; One job: where the FILE engine's binary is, found by the Rust side.
;; This side keeps the names under a project root and asks the hot path,
;; over the same file wire every bridge uses, which binary it found.

(require "../join/protocol-shared.rkt"
         "../join/transport-shared.rkt"
         "../machine/directories-shared.rkt")

;; Kept in step with RUNFILE_TAIL in bridge/location.rs.
(define runfile-tail (list "FILE" "runfile" "target" "debug" "runfile"))

(define (runfile-bin-from dir)
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "runfile-location"
                            'args (hasheq 'dir dir))))
  (define bin (hash-ref (response-data answer) 'bin ""))
  (if (string=? bin "") #f bin))

(provide runfile-tail
         runfile-bin-from)
