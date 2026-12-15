#lang racket/base

;; One job: the small helpers every module shares. A path's file name, its
;; directory and a path relative to another are string work, so the Rust hot
;; path answers them. A port and a thunk that writes to one are Racket values
;; that cannot cross the seam, so they stay here: the port is read here, and
;; its bytes go over for the line splitting and the UTF-8 decode.
;;
;; A path crosses as its string and comes back as one; an empty answer is #f.

(require "../join/hot-path-shared.rkt"
         "../join/protocol-shared.rkt")

(define (ask-data op args)
  (define answer (ask-hot op args))
  (and (response-ok answer) (response-data answer)))

(define (answer-text data name)
  (if data (hash-ref data name "") ""))

(define (path-text p)
  (if (path? p) (path->string p) p))

(define (file-name-from-path p)
  (define data (ask-data "small-file-name-from-path" (hasheq 'p (path-text p))))
  (define name (answer-text data 'path))
  (and data (not (string=? name "")) (string->path name)))

(define (path-only p)
  (define data (ask-data "small-path-only" (hasheq 'p (path-text p))))
  (define path (answer-text data 'path))
  (and data (not (string=? path "")) (string->path path)))

(define (find-relative-path root file)
  (define data
    (ask-data "small-find-relative-path"
              (hasheq 'root (path-text root) 'file (path-text file))))
  (if data (string->path (answer-text data 'path)) file))

(define (with-output-to-string thunk)
  (let ([o (open-output-string)])
    (parameterize ([current-output-port o]) (thunk))
    (get-output-string o)))

(define (open-output-nowhere)
  (make-output-port (quote nowhere) always-evt
                    (lambda (s start end non-block? breakable?) (- end start))
                    void))

(define (bytes->hex b)
  (apply string-append
         (for/list ([x (in-list (bytes->list b))])
           (substring (number->string (+ 256 x) 16) 1))))

(define (port->bytes in)
  (let ([o (open-output-bytes)])
    (let loop ()
      (let ([b (read-bytes 4096 in)])
        (unless (eof-object? b) (write-bytes b o) (loop))))
    (get-output-bytes o)))

;; The lines the Rust side split, back as a list: they crossed joined by a
;; newline, which no line contains, and the count tells the empty lines at
;; the end from no line at all.
(define (split-newlines text)
  (let loop ([chars (string->list text)] [current null] [acc null])
    (cond
      [(null? chars) (reverse (cons (list->string (reverse current)) acc))]
      [(char=? (car chars) #\newline)
       (loop (cdr chars) null (cons (list->string (reverse current)) acc))]
      [else (loop (cdr chars) (cons (car chars) current) acc)])))

(define (port->lines in)
  (define data (ask-data "small-lines" (hasheq 'bytes (bytes->hex (port->bytes in)))))
  (define count (and data (string->number (answer-text data 'count))))
  (cond
    [(not count) null]
    [else
     (define all (split-newlines (answer-text data 'lines)))
     (for/list ([line (in-list all)] [i (in-naturals)] #:break (>= i count)) line)]))

(define (port->string in)
  (define data (ask-data "small-decode-utf8" (hasheq 'bytes (bytes->hex (port->bytes in)))))
  (answer-text data 'text))

(define (call-with-output-string f)
  (let ([o (open-output-string)]) (f o) (get-output-string o)))

(provide file-name-from-path path-only find-relative-path
         with-output-to-string open-output-nowhere
         port->lines port->bytes port->string call-with-output-string)
