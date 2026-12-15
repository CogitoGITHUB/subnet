#lang racket/base

;; One job: the keys of selection mode and of cursor mode, kept in Rust
;; (tui/multi/multi-keys-shared.rs). This side asks the hot path for them
;; once, as lines of "key<TAB>command" (a key can hold a space).

(require racket/string
         "../../join/protocol-shared.rkt"
         "../../join/transport-shared.rkt"
         "../../machine/directories-shared.rkt")

(define (pairs-of text)
  (for/list ([line (in-list (string-split text "\n"))])
    (string-split line "\t")))

(define (multi-keys-from-hot-path)
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "multi-keys"
                            'args (hasheq))))
  (define data (response-data answer))
  (values (pairs-of (hash-ref data 'select ""))
          (pairs-of (hash-ref data 'cursor ""))))

(define-values (select-keys cursor-keys) (multi-keys-from-hot-path))

(provide select-keys cursor-keys)
