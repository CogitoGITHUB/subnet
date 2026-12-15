#lang racket/base

;; One job: the keys of split mode, kept in Rust
;; (tui/split/split-keys-shared.rs). This side asks the hot path for them
;; once, as lines of "key command".

(require racket/string
         "../../join/protocol-shared.rkt"
         "../../join/transport-shared.rkt"
         "../../machine/directories-shared.rkt")

(define (split-keys-from-hot-path)
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "split-keys"
                            'args (hasheq))))
  (for/list ([line (in-list (string-split (hash-ref (response-data answer) 'text "") "\n"))])
    (string-split line)))

(define split-keys (split-keys-from-hot-path))

(provide split-keys)
