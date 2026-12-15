#lang racket/base

;; One job: the keys that move blocks, kept in Rust
;; (tui/blocks/blocks-keys-shared.rs). This side asks the hot path for
;; them once, as lines of "key command".

(require racket/string
         "../../join/protocol-shared.rkt"
         "../../join/transport-shared.rkt"
         "../../machine/directories-shared.rkt")

(define (move-keys-from-hot-path)
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "blocks-move-keys"
                            'args (hasheq))))
  (for/list ([line (in-list (string-split (hash-ref (response-data answer) 'text "") "\n"))])
    (string-split line)))

(define move-keys (move-keys-from-hot-path))

(provide move-keys)
