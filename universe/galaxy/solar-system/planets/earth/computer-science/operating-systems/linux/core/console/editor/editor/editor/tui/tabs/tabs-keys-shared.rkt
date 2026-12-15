#lang racket/base

;; One job: the keys of the tabs and of their level mode, kept in Rust
;; (tui/tabs/tabs-keys-shared.rs). This side asks the hot path for them
;; once, as lines of "key command".

(require racket/string
         "../../join/protocol-shared.rkt"
         "../../join/transport-shared.rkt"
         "../../machine/directories-shared.rkt")

(define (pairs-of text)
  (for/list ([line (in-list (string-split text "\n"))])
    (string-split line)))

(define (tab-keys-from-hot-path)
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "tab-keys"
                            'args (hasheq))))
  (define data (response-data answer))
  (values (pairs-of (hash-ref data 'keys ""))
          (pairs-of (hash-ref data 'level ""))))

(define-values (tab-keys tab-level-keys) (tab-keys-from-hot-path))

(provide tab-keys tab-level-keys)
