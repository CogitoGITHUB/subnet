#lang racket/base
;; packages-ready.rkt -- per-package live and dev readiness for the install TUI.
;; Mirrors console.rkt do-live-one and do-live-racket: same manifest, same
;; shared cache. It never builds, spawns or writes anything.
(require racket/list racket/string)
(provide live-state dev-state ready-note)

(define home (getenv "HOME"))
(define state (build-path home ".local" "share" "state"))
(define manifests (build-path "state" "manifests"))

(define (read-spec n)
  (with-handlers ([exn:fail? (lambda (e) #f)])
    (call-with-input-file (build-path manifests (string-append n ".rktd")) read)))
(define (field spec key)
  (define s (and (pair? spec) (list? spec) (assq key (cdr spec))))
  (and s (pair? (cdr s)) (cadr s)))
(define (source-path spec)
  (define s (field spec 'source))
  (and (pair? s) (pair? (cdr s)) (string? (cadr s)) (cadr s)))
(define (build-steps spec)
  (define b (field spec 'build))
  (if (and (pair? b) (list? b)) (cdr b) '()))
(define (install-forms spec)
  (define i (field spec 'install))
  (if (and (pair? i) (list? i)) (cdr i) '()))
(define (run-argv s)
  (and (pair? s) (list? s) (eq? (car s) 'run) (>= (length s) 3)
       (list? (list-ref s 2)) (list-ref s 2)))
(define (cargo-argv spec)
  (for/or ([s (in-list (build-steps spec))])
    (define a (run-argv s))
    (and a (member "cargo" a) a)))
(define (exe-step? spec)
  (for/or ([s (in-list (build-steps spec))])
    (define a (run-argv s))
    (and a (member "exe" a) #t)))
(define (target-dir-of argv)
  (define t (member "--target-dir" argv))
  (and t (pair? (cdr t)) (string? (cadr t)) (cadr t)))
(define (installed? n)
  (define c (build-path state "prefix" n "current"))
  (or (link-exists? c) (directory-exists? c)))
(define (live-on? n)
  (define c (build-path state "prefix" n "current"))
  (and (link-exists? c)
       (regexp-match? #rx"/live/?$" (path->string (resolve-path c)))))
(define (dev-linked? n)
  (define f (build-path state "dev-links.rktd"))
  (and (file-exists? f)
       (with-handlers ([exn:fail? (lambda (e) #f)])
         (let ([links (call-with-input-file f read)])
           (and (list? links) (assoc n links) #t)))))
(define (racket-linkable? spec)
  (define exe? (exe-step? spec))
  (for/or ([b (in-list (install-forms spec))])
    (and (pair? b)
         (or (eq? (car b) 'copy-tree)
             (and exe? (eq? (car b) 'bin))))))
(define (cache-has-bin? n td spec src)
  (define pre (string-append td "/"))
  (for/or ([b (in-list (install-forms spec))])
    (and (pair? b) (eq? (car b) 'bin) (pair? (cdr b)) (string? (cadr b))
         (let ([rel (cadr b)])
           (file-exists?
            (if (string-prefix? rel pre)
                (build-path state "cache" n td (substring rel (string-length pre)))
                (build-path src rel)))))))
(define (live-of n spec inst? src src-ok?)
  (cond
    [(not inst?) "-"]
    [(live-on? n) "on"]
    [(not src-ok?) "no"]
    [else
     (define argv (cargo-argv spec))
     (cond
       [(not argv) (if (racket-linkable? spec) "ready" "no")]
       [else
        (define td (target-dir-of argv))
        (cond [(not td) "no"]
              [(cache-has-bin? n td spec src) "ready"]
              [else "build"])])]))
(define (compute n)
  (with-handlers ([exn:fail? (lambda (e) (list "no" "no"))])
    (define spec (read-spec n))
    (define inst? (installed? n))
    (define src (source-path spec))
    (define src-ok? (and src (directory-exists? src) #t))
    (list (live-of n spec inst? src src-ok?)
          (cond [(dev-linked? n) "linked"]
                [(not inst?) "-"]
                [src-ok? "ready"]
                [else "no"]))))

(define cache (make-hash))
(define (cached n)
  (define now (current-inexact-milliseconds))
  (define hit (hash-ref cache n #f))
  (cond [(and hit (< (- now (car hit)) 2000)) (cdr hit)]
        [else (let ([v (compute n)])
                (hash-set! cache n (cons now v))
                v)]))
(define (live-state n) (car (cached n)))
(define (dev-state n) (cadr (cached n)))
(define (ready-note n)
  (define l (live-state n))
  (define d (dev-state n))
  (string-append
   (cond [(equal? l "-") "not installed yet"]
         [(equal? l "on") "running the live build"]
         [(equal? l "ready") (string-append "live: console-entry live " n)]
         [(equal? l "build") (string-append "live: console-entry live " n " (compiles once)")]
         [else "live: needs the source folder or a cargo target dir"])
   (if (member d '("ready" "linked"))
       (string-append "   dev: console-entry dev " n)
       "")))
