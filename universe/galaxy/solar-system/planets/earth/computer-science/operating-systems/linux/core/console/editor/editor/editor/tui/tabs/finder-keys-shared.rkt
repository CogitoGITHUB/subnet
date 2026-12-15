#lang racket/base

;; One job: the keys of the finder, kept in Rust
;; (tui/tabs/finder-keys-shared.rs). This side asks the hot path for them
;; once, as lines of "key<TAB>command" (a key can hold a space).

(require racket/string
         "../../join/protocol-shared.rkt"
         "../../join/transport-shared.rkt"
         "../../machine/directories-shared.rkt")

(define (find-keys-from-hot-path)
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "finder-keys"
                            'args (hasheq))))
  (for/list ([line (in-list (string-split (hash-ref (response-data answer) 'text "") "\n"))])
    (string-split line "\t")))

(define find-keys (find-keys-from-hot-path))

(provide find-keys)
