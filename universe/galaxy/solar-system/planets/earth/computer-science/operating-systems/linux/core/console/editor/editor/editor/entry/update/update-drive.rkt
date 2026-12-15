#lang racket/base
(require racket/system racket/string racket/list racket/file racket/path "../../join/protocol-shared.rkt" "../../join/transport-shared.rkt" "../../machine/directories-shared.rkt" "update-table.rkt" "update-screen.rkt" "update-evidence.rkt" "update-drive-live.rkt" "update-drive-pty.rkt" "update-drive-why.rkt" "update-drive-run.rkt" "update-drive-record.rkt" "update-drive-docs.rkt" "update-module.rkt")

(define (run-all-tests level)
  (define dir (and editor-root (build-path gate-root "tests")))
  (define files
    (if (and dir (directory-exists? dir))
        (sort (filter (lambda (p) (regexp-match? #rx"[.]test$" (path->string p)))
                      (append (find-files (lambda (q) (regexp-match? #rx"[.]test$" (path->string q))) dir) (find-files (lambda (q) (regexp-match? #rx"[.]test$" (path->string q))) (build-path editor-root "editor")) (find-files (lambda (q) (regexp-match? #rx"[.]test$" (path->string q))) (build-path editor-root ".." ".." "FILE" "runfile"))))
              string<? #:key path->string)
        (list)))
  (define only (getenv "CONSOLE_ONLY"))
  (define wanted (filter (lambda (p) (and (<= (test-level p) level) (or (not only) (regexp-match? (regexp-quote only) (path->string p))))) files))
  (run-tests-parallel wanted))

(define (arg-value args flag)
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "arg-value"
                            'args (hasheq 'args (string-join args "\n")
                                          'flag flag))))
  (define data (response-data answer))
  (and (equal? (hash-ref data 'found "0") "1") (hash-ref data 'value "")))


(provide (all-from-out "update-drive-live.rkt") (all-from-out "update-drive-pty.rkt") (all-from-out "update-drive-why.rkt") (all-from-out "update-drive-run.rkt") (all-from-out "update-drive-record.rkt") (all-from-out "update-drive-docs.rkt") (all-from-out "update-module.rkt") run-all-tests arg-value)
