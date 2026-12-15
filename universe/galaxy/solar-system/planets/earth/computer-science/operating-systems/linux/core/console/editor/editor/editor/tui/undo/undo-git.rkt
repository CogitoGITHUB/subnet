#lang racket/base

;; One job: the small helpers the undo view shares with git, answered by the
;; Rust hot path. A git command and its output, a date, a cut text, a list's
;; first items, where an item is, a text's byte length. Two answers cannot
;; cross the wire and stay here: the git program found when this loads, and
;; reading a port.

(require json
         "../../join/hot-path-shared.rkt"
         "../../join/protocol-shared.rkt")

(provide undo-git-exe undo-slurp undo-git undo-two undo-when undo-cut undo-first undo-index undo-blen)

;; The git program, or #f: a load-time value, so it cannot be an answer.
(define undo-git-exe (find-executable-path "git"))

;; A port cannot cross the wire, so reading it stays here.
(define (undo-slurp in)
  (let ([out (open-output-string)])
    (let loop ()
      (let ([s (read-string 4096 in)])
        (unless (eof-object? s) (write-string s out) (loop))))
    (get-output-string out)))

;; One answer from the hot path, or #f when it refused.
(define (ask-data op args)
  (define answer (ask-hot op args))
  (and (response-ok answer) (response-data answer)))

(define (ask-value op args key)
  (define data (ask-data op args))
  (and data (hash-ref data key #f)))

;; A path, string or #f as the text the wire carries.
(define (undo-text v)
  (cond [(path? v) (path->string v)]
        [(string? v) v]
        [(not v) ""]
        [else (format "~a" v)]))

(define (undo-git dir . args)
  (define data
    (ask-data "undo-git"
              (hasheq 'dir (undo-text dir)
                      'args (jsexpr->string (map undo-text args)))))
  (and data
       (equal? (hash-ref data 'ok "0") "1")
       (hash-ref data 'out "")))

(define (undo-two n)
  (or (ask-value "undo-two" (hasheq 'n (number->string n)) "text") ""))

(define (undo-when secs)
  (define d (seconds->date secs))
  ;; The hot path does the calendar; the zone is this machine's, added here.
  (define local (+ secs (date-time-zone-offset d)))
  (or (ask-value "undo-when" (hasheq 'secs (number->string local)) "text") ""))

(define (undo-cut s n)
  (or (ask-value "undo-cut" (hasheq 's s 'n (number->string n)) "text") s))

(define (undo-first n l)
  (define text
    (ask-value "undo-first" (hasheq 'n (number->string n) 'list (jsexpr->string l)) "list"))
  (if text (string->jsexpr text) '()))

(define (undo-index id lst)
  (define text
    (ask-value "undo-index" (hasheq 'id (jsexpr->string id) 'list (jsexpr->string lst)) "index"))
  (if (and text (not (string=? text ""))) (string->number text) #f))

(define (undo-blen s)
  (define text (ask-value "undo-blen" (hasheq 's s) "n"))
  (if text (or (string->number text) 0) 0))
