#lang racket/base
;; One job: which command asks for which block kind. The table lives in Rust
;; (tui/blocks/blocks-kind.rs); this side registers it into the commands hash.
(require racket/string
         "../../commands/commands-shared.rkt"
         "../../join/protocol-shared.rkt"
         "../../join/transport-shared.rkt"
         "../../machine/directories-shared.rkt")

(define (kind-commands-from-hot-path)
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "blocks-kind"
                            'args (hasheq))))
  (for/list ([line (in-list (string-split (hash-ref (response-data answer) 'text "") "\n"))])
    (define parts (string-split line "\t"))
    (cons (car parts) (cadr parts))))

(define (blockview-kind-setter want)
  (lambda (session words)
    (set-box! kind-filter want)
    (cons #t (format "kind: ~a" want))))

(for-each
 (lambda (pair) (hash-set! commands (car pair) (blockview-kind-setter (cdr pair))))
 (kind-commands-from-hot-path))
