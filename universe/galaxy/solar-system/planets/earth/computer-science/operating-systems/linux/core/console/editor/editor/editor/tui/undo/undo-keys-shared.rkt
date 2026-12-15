#lang racket/base

;; One job: the keys of the undo view, kept in Rust
;; (tui/undo/undo-keys-shared.rs). This side asks the hot path for them
;; once, as lines of "key command".

(require racket/string
         "../../join/protocol-shared.rkt"
         "../../join/transport-shared.rkt"
         "../../machine/directories-shared.rkt")

(define (undo-keys-from-hot-path)
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "undo-move-keys"
                            'args (hasheq))))
  (for/list ([line (in-list (string-split (hash-ref (response-data answer) 'text "") "\n"))])
    (string-split line)))

(define undo-keys (undo-keys-from-hot-path))

(provide undo-keys)
