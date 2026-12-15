#lang racket/base

;; One job: the keys of the pin overlay, kept in Rust
;; (tui/float/pins-keys-shared.rs). This side asks the hot path for them
;; once, as lines of "key command".

(require racket/string
         "../../join/protocol-shared.rkt"
         "../../join/transport-shared.rkt"
         "../../machine/directories-shared.rkt")

(define (pin-keys-from-hot-path)
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "pin-keys"
                            'args (hasheq))))
  (for/list ([line (in-list (string-split (hash-ref (response-data answer) 'text "") "\n"))])
    (string-split line)))

(define pin-keys (pin-keys-from-hot-path))

(provide pin-keys)
