#lang racket/base

;; One job: the keys of the bar and of its level mode, kept in Rust
;; (tui/bar/bar-keys-shared.rs). This side asks the hot path for them
;; once, as lines of "key command".

(require racket/string
         "../../join/protocol-shared.rkt"
         "../../join/transport-shared.rkt"
         "../../machine/directories-shared.rkt")

(define (pairs-of text)
  (for/list ([line (in-list (string-split text "\n"))])
    (string-split line)))

(define (bar-keys-from-hot-path)
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "bar-keys"
                            'args (hasheq))))
  (define data (response-data answer))
  (values (pairs-of (hash-ref data 'keys ""))
          (pairs-of (hash-ref data 'level ""))))

(define-values (bar-keys bar-level-keys) (bar-keys-from-hot-path))

(provide bar-keys bar-level-keys)
