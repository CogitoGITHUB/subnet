#lang racket/base
;; build-systems/run.rkt -- the run word: argv exactly as written, with
;; every $PREFIX expanded; the escape hatch for steps the vocabulary
;; cannot name. It builds the command only; build-executor.rkt spawns
;; it. The builder is named run-step-command so process/run.rkt's
;; spawn-and-wait (the spawner itself) stays unambiguous.

(require racket/list
         "../build-env.rkt"
         "../../errors/error-type.rkt")

(provide
 ;; (listof any) path path string -> (values string (listof string) path)
 run-step-command)

;; (listof any) path path string -> (values string (listof string) path)
(define (persist-target argv work)
  (define w (if (path? work) work (string->path work)))
  (define-values (b1 n1 d1) (split-path w))
  (define-values (b2 n2 d2) (split-path b1))
  (define root (build-path b2 "cache" n1))
  (let loop ([l argv])
    (cond
      [(null? l) l]
      [(and (equal? (car l) "--target-dir")
            (pair? (cdr l))
            (string? (cadr l))
            (relative-path? (cadr l)))
       (list* (car l)
              (path->string (build-path root (cadr l)))
              (loop (cddr l)))]
      [else (cons (car l) (loop (cdr l)))])))

(define (run-step-command args work source prefix)
  (define raw-argv (as-strings (arg-val args '#:argv '())))
  (when (null? raw-argv)
    (raise-state-error 'config 'execute-build-step
                    "run needs #:argv"
                    #:fields `(("step" . "run"))))
  (define dir (resolve-dir 'run (as-string (arg-val args '#:dir ".")
                                           ".")
                           work source))
  (define argv (map (lambda (a) (expand-prefix a prefix)) raw-argv))
  (values (first argv) (rest argv) dir))
