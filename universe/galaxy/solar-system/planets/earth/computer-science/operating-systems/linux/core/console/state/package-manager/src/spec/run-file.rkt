#lang racket/base
(require racket/string racket/file)
(provide run-file? spec-file-name? call-with-spec)

(define (text-of p) (if (path? p) (path->string p) p))

(define (run-file? p)
  (regexp-match? #rx"[.]run$" (text-of p)))

(define (spec-file-name? p)
  (regexp-match? #rx"[.](rktd|run)$" (text-of p)))

(define (source-root path)
  (define-values (dir name must) (split-path (path->complete-path path)))
  (regexp-replace
   #rx"/+$"
   (path->string (simplify-path (build-path dir 'up 'up) #f))
   ""))

(define (run->text path)
  (define-values (kept open?)
    (for/fold ([acc '()] [in? #f]) ([l (in-list (file->lines path))])
      (define t (string-trim l #:left? #f))
      (cond [(equal? t "code start") (values (cons "" acc) #t)]
            [(equal? t "code end") (values (cons "" acc) #f)]
            [else (values (cons (if in? l "") acc) in?)])))
  (when open?
    (error 'run-file "unclosed code block in ~a" path))
  (define body (reverse kept))
  (string-replace
   (string-join
    (append (list "(spec (format-version 2)")
            (if (pair? body) (cdr body) '())
            (list ")"))
    "\n")
   "(local \".\")"
   (format "(local ~s)" (source-root path))))

(define (call-with-spec path proc)
  (if (run-file? path)
      (proc (open-input-string (run->text path) path))
      (call-with-input-file path proc)))
