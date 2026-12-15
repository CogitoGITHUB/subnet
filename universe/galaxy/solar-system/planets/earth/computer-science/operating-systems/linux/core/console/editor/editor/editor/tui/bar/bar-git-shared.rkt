#lang racket/base
(require racket/list racket/string
         "../float/box-shared.rkt"
         "../tabs/tabs-shared.rkt"
         "../../join/protocol-shared.rkt"
         "../../join/transport-shared.rkt"
         "../../machine/directories-shared.rkt")

;; One job: the git row. This side runs git, keeps the boxes and the refresh
;; thread; the Rust side (tui/bar/bar-git-shared.rs) reads the porcelain text
;; and words the row.

(define git-info (box #f))

(define git-stamp (box 0))

(define git-busy (box #f))

(define (git-out dir args)
  (define git (find-executable-path "git"))
  (if git
      (let-values ([(sp out in err) (let ([nice (find-executable-path "nice")]) (if nice (apply subprocess #f #f #f nice "-n" "19" git "-C" dir args) (apply subprocess #f #f #f git "-C" dir args)))])
        (close-output-port in)
        (let ([s (read-string 100000 out)])
          (close-input-port out)
          (close-input-port err)
          (subprocess-wait sp)
          (if (string? s) s "")))
      ""))

(define (ask-git action args)
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "bar-git"
                            'args (hash-set args 'action action))))
  (response-data answer))

;; A row is a list of strings and numbers; the wire carries it as
;; "one field per line", a plain string row as itself, #f as "".
(define (row->string g)
  (cond [(not g) ""]
        [(string? g) g]
        [else (string-join (for/list ([v (in-list g)] [i (in-naturals)])
                             (if (number? v) (number->string v) v))
                           "\n")]))

(define (string->row s)
  (cond [(string=? s "") #f]
        [(string=? s "no repository") s]
        [else (for/list ([part (in-list (string-split s "\n"))] [i (in-naturals)])
                (if (member i (list 1 2 3 5 6 7 8)) (string->number part) part))]))

(define (git-facts dir)
  (define status (git-out dir (list "status" "--porcelain" "-b" "-uno")))
  (define log (git-out dir (list "log" "-1" "--format=%h  %s")))
  (string->row (hash-ref (ask-git "facts" (hasheq 'status status 'log log)) 'row "")))

(define (git-text g)
  (hash-ref (ask-git "text" (hasheq 'row (row->string g))) 'text ""))

(define (git-letters g)
  (hash-ref (ask-git "letters" (hasheq 'row (row->string g))) 'letters ""))

(define (git-refresh-maybe dir again)
  (when (and (unbox paint-ready) (not (unbox git-busy)) (>= (- (current-seconds) (unbox git-stamp)) 60))
    (set-box! git-busy #t)
    (define first? (zero? (unbox git-stamp)))
    (set-box! git-stamp (current-seconds))
    (thread
     (lambda ()
       (void)
       (define row (with-handlers ([(lambda (e) #t) (lambda (e) "git unavailable")])
                     (git-facts dir)))
       (define changed? (not (equal? row (unbox git-info))))
       (set-box! git-info row)
       (set-box! tab-git-text (git-text row))
       (set-box! git-busy #f)
       (when changed? (again))))))

(define (git-stale!) (set-box! git-stamp (- (current-seconds) 50)))

(provide git-info git-stamp git-busy git-out git-facts git-text git-letters git-refresh-maybe git-stale!)
