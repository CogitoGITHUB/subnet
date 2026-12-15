#lang racket/base

(require racket/file
         racket/list
         racket/runtime-path
         racket/string
         "../join/protocol-shared.rkt"
         "../join/transport-shared.rkt"
         "../machine/directories-shared.rkt"
         "../narration/print-console-shared.rkt"
         "../commands/commands-shared.rkt")

(define-runtime-path tasks-source "tasks.rkt")

(define dry-run? (make-parameter #f))

(define source-lines (if (file-exists? tasks-source) (file->lines tasks-source) (list)))
(define source-text (string-join source-lines "\n"))

;; One job: the wording is Rust (commands/tasks.rs); this side keeps the task
;; table and the effects.
(define (ask-tasks action args)
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "tasks"
                            'args (hash-set args 'action action))))
  (response-data answer))

(define (task-say session args)
  (string-join args " "))

(define (insert session args)
  (define text (string-join args " "))
  (if (dry-run?)
      (format "would insert: ~a" text)
      (answer-line (ask session "insert" (hasheq 'text text)))))

(define tasks
  (hash "say" task-say
        "insert" insert))

(define task-names
  (sort (hash-keys tasks) string<?))

(define (doc-line-of name)
  (define data (ask-tasks "doc-line" (hasheq 'source source-text 'name name)))
  (and (equal? (hash-ref data 'found "0") "1")
       (hash-ref data 'doc "")))

(define (task-lines)
  (for/list ([name (in-list task-names)])
    (define doc (doc-line-of name))
    (hash-ref (ask-tasks "task-line" (hasheq 'name name
                                             'found (if doc "1" "0")
                                             'doc (or doc "")))
              'line "")))

(define (run-task session name args)
  (define task (hash-ref tasks name #f))
  (if task
      (task session args)
      (hash-ref (ask-tasks "no-task" (hasheq 'name name
                                             'names (string-join task-names "\n")))
                'text "")))

(define (run-tasks session groups)
  (for/list ([group (in-list groups)])
    (run-task session (car group) (cdr group))))

(provide dry-run?
         task-say
         insert
         tasks
         task-names
         task-lines
         doc-line-of
         run-task
         run-tasks)
