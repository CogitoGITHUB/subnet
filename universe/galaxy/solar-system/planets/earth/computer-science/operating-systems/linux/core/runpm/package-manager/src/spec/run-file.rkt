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
            [else (values (cons (if (and in?
                           (not (regexp-match? #px"^name: " t)))
                      l "") acc) in?)])))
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

(define (page->text path)
  (define lines (file->lines path))
  (if (for/or ([l (in-list lines)])
        (equal? (string-trim l) "identity start"))
      (package->text (drop-asides lines) path)
      (run->text path)))

(define (drop-asides lines)
  (define-values (kept skip)
    (for/fold ([acc '()] [skip #f]) ([l (in-list lines)])
      (define t (string-trim l))
      (cond [skip (values acc (if (equal? t skip) #f skip))]
            [(equal? t "contract start")
             (values acc "contract end")]
            [(equal? t "answer start")
             (values acc "answer end")]
            [(regexp-match? #rx"^name: " t) (values acc #f)]
            [else (values (cons l acc) #f)])))
  (reverse kept))

(define (box lines name)
  (define (is? mark l) (equal? mark (string-trim l)))
  (define from
    (member (string-append name " start") lines is?))
  (if from
      (for/list ([l (in-list (cdr from))]
                 #:break (is? (string-append name " end") l)
                 #:unless (is? "" l))
        l)
      '()))

(define (words s)
  (for/list ([w (in-list (regexp-match*
                          #px"\"[^\"]*\"|'[^']*'|\\S+" s))])
    (regexp-replace #px"^([\"'])(.*)\\1$" w "\\2")))

(define (package->text ls path)
  (define (bad what) (error 'run-file "~a: ~a" path what))
  (define (need name)
    (define b (box ls name))
    (if (pair? b) b (bad (format "missing ~a box" name))))
  (define title
    (filter (lambda (l)
              (not (regexp-match? #px"^\\s*(kind|tags):" l)))
            (need "title")))
  (define ids
    (for/hash ([l (in-list (need "identity"))])
      (define w (string-split l))
      (unless (member (car w) '("version" "license" "home"))
        (bad (format "unknown identity line ~a" (car w))))
      (values (car w) (string-join (cdr w)))))
  (define (id k)
    (hash-ref ids k (lambda () (bad (format "no ~a" k)))))
  (define home (id "home"))
  (define o (string-split (car (need "origin"))))
  (define source
    (cond [(equal? o '("local" "."))
           (list 'local (source-root path))]
          [(and (= (length o) 2) (equal? (car o) "local"))
           (list 'local (cadr o))]
          [(and (= (length o) 3) (equal? (car o) "git"))
           (cons 'git (cdr o))]
          [else (bad "origin is 'local .' or 'git URL COMMIT'")]))
  (when (pair? (box ls "needs"))
    (bad "needs box is not supported yet"))
  (define cmds '())
  (define ind 1000)
  (define naming? #f)
  (for ([l (in-list (need "forge"))])
    (define t (string-trim l))
    (define d (- (string-length l)
                 (string-length (string-trim l #:right? #f))))
    (cond [(equal? t "stage start")
           (set! naming? #t)
           (set! ind 1000)]
          [(equal? t "stage end") (set! ind 1000)]
          [naming? (set! naming? #f)]
          [(> d ind)
           (set! cmds (cons (string-append (car cmds) " " t)
                            (cdr cmds)))]
          [else (set! cmds (cons t cmds))
                (set! ind d)]))
  (define items
    (let loop ([t (words (string-join (need "deliver") " "))])
      (cond
        [(null? t) '()]
        [else
         (define tree? (equal? (car t) "tree"))
         (define x (if tree? (cdr t) t))
         (unless (and (>= (length x) 3) (equal? (cadr x) "->"))
           (bad "deliver lines look like FROM -> TO"))
         (cons (list (if tree? 'copy-tree 'bin)
                     (car x) (caddr x))
               (loop (cdddr x)))])))
  (format
   "~s"
   `(spec
     (format-version 2)
     (name ,(string->symbol (string-trim (car title))))
     (version ,(id "version"))
     (summary ,(string-join
                (map string-trim (need "summary")) " "))
     (homepage ,(if (regexp-match? #rx"://" home)
                    home
                    (string-append "https://" home)))
     (license ,(string->symbol (id "license")))
     (source ,source)
     (build (steps ,@(for/list ([c (in-list (reverse cmds))])
                       `(run #:argv ,(words c)))))
     (install (prefix ,@items)))))

(define (call-with-spec path proc)
  (if (run-file? path)
      (proc (open-input-string (page->text path) path))
      (call-with-input-file path proc)))
