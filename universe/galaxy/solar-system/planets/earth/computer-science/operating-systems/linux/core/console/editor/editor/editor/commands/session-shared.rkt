#lang racket/base

;; One job: the session a command reads and edits through -- its file, its
;; journal and where the reader is -- and the line one answer reads as.
;;
;; Racket keeps the boxes: every caller shares and mutates them, and a box is
;; a Racket object no other process can reach. The Rust hot path orders an
;; answer's names and joins them; Racket still prints each value with ~a, its
;; own printer, so the line reads exactly as it did before that part moved.

(require json
         racket/list
         racket/path
         racket/string
         "../buffer/selection-shared.rkt"
         "../join/protocol-shared.rkt"
         "../join/hot-path-shared.rkt")

(struct session (file journal point selection layer level view-top) #:transparent)

(define (name<? a b)
  (string<? (if (symbol? a) (symbol->string a) a)
            (if (symbol? b) (symbol->string b) b)))

(define (ask session op args)
  (ask-hot op (hash-set (hash-set args 'file (path->string (session-file session)))
                         'journal (path->string (session-journal session)))))

(define (session-text session)
  (define answer (ask session "show" (hasheq)))
  (if (response-ok answer) (hash-ref (response-data answer) 'text "") ""))

;; One answer's text from the hot path, or #f when it refused or could not be
;; asked.
(define (ask-text op args)
  (with-handlers ([exn:fail? (lambda (e) #f)])
    (define answer (ask-hot op args))
    (and (response-ok answer)
         (let ([data (response-data answer)])
           (and (hash? data) (hash-ref data 'text #f))))))

(define (answer-line answer)
  (define data (response-data answer))
  (define ok (response-ok answer))
  (define what (hash-ref data 'what "the hot path refused the request"))
  (define pairs
    (for/list ([key (sort (hash-keys data) name<?)])
      (hasheq 'key (format "~a" key) 'value (format "~a" (hash-ref data key)))))
  (or (ask-text "session-answer-line"
                (hasheq 'ok (if ok "1" "0")
                        'what what
                        'pairs (jsexpr->string pairs)))
      (if ok
          (string-join
           (for/list ([pair pairs])
             (format "~a=~a" (hash-ref pair 'key) (hash-ref pair 'value)))
           " ")
          (format "FAIL ~a" what))))

(define (make-session file journal)
  (session file journal (box 0) (box #f) (box "visual") (box 2) (box 0)))

(define (the-layer session)
  (unbox (session-layer session)))

(define (set-layer! session layer)
  (set-box! (session-layer session) layer)
  layer)

(define (the-level session)
  (unbox (session-level session)))

(define (set-level! session level)
  (set-box! (session-level session) level)
  level)

(define (the-view-top session)
  (unbox (session-view-top session)))

(define (set-view-top! session line)
  (set-box! (session-view-top session) (max 0 line))
  (the-view-top session))

(define (the-point session)
  (unbox (session-point session)))

(define (move-to session at)
  (set-box! (session-point session) at)
  at)

(define (the-selection session)
  (unbox (session-selection session)))

(define (select-from session at)
  (set-box! (session-selection session) (start-region at))
  at)

(define (select-off session)
  (set-box! (session-selection session) #f)
  #f)

(define (selection-text session)
  (define answer
    (region-text (lambda (op args) (ask session op args)) (the-selection session)))
  (if (hash? answer)
      (hash-ref answer 'text "")
      ""))

(provide session make-session session-file session-journal session-point
         session-selection session-layer session-level
         the-point move-to the-selection select-from select-off selection-text
         the-layer set-layer! the-level set-level! the-view-top set-view-top!
         answer-line session-text ask name<?)
