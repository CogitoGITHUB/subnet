#lang racket/base

;; One job: the style roles of the terminal, answered by the Rust hot path.
;; A role ("text", "dim", "error", "bg", ...) becomes an SGR sequence, or its
;; red, green and blue. The Rust side reads the active style file, keeps the
;; defaults and remembers what it read; this side only asks for the answers
;; and keeps the ones it got, so a repaint does not ask twice for one role.
;; The file is looked at again at most every 150 ms, like the Rust side does.

(require racket/string
         "../../join/hot-path-shared.rkt"
         "../../join/protocol-shared.rkt")

(provide style-sgr style-rgb style-stamp style-refresh! style-reset)

;; The same constant the Rust side writes: SGR that turns every style off.
(define style-reset "\e[0m")

(define checked (box 0.0))
(define version (box 0))
(define file-stamp (box #f))
(define memo (make-hash))
(define memo-rgb (make-hash))

;; One answer from the hot path, or #f when it refused.
(define (ask-data op args)
  (define answer (ask-hot op args))
  (and (response-ok answer) (response-data answer)))

(define (hex->string hex)
  (bytes->string/utf-8
   (list->bytes
    (for/list ([at (in-range 0 (string-length hex) 2)])
      (string->number (substring hex at (+ at 2)) 16)))))

(define (forget-memo!)
  (hash-clear! memo)
  (hash-clear! memo-rgb))

;; Take the version and the file stamp of an answer: a changed file (or a
;; restarted hot path that reports another stamp) drops every kept answer.
(define (take-version! data)
  (set-box! version (string->number (hash-ref data 'stamp "0")))
  (define now (hash-ref data 'file ""))
  (unless (equal? now (unbox file-stamp))
    (set-box! file-stamp now)
    (forget-memo!))
  (unbox version))

(define (maybe-refresh!)
  (define now (current-inexact-milliseconds))
  (when (> (- now (unbox checked)) 150.0)
    (set-box! checked now)
    (define data (ask-data "style-stamp" (hasheq)))
    (when data (take-version! data))))

(define (style-sgr role)
  (maybe-refresh!)
  (hash-ref
   memo role
   (lambda ()
     (define data (ask-data "style-sgr" (hasheq 'role role)))
     (define text (hex->string (if data (hash-ref data 'sgr "") "")))
     (hash-set! memo role text)
     text)))

(define (style-rgb role)
  (maybe-refresh!)
  (hash-ref
   memo-rgb role
   (lambda ()
     (define data (ask-data "style-rgb" (hasheq 'role role)))
     (define text (if data (hash-ref data 'rgb "") ""))
     (define value
       (if (string=? text "")
           #f
           (map string->number (string-split text " "))))
     (hash-set! memo-rgb role value)
     value)))

(define (style-stamp)
  (maybe-refresh!)
  (unbox version))

(define (style-refresh!)
  (define data (ask-data "style-refresh" (hasheq)))
  (cond
    [(not data) (void)]
    [else
     (define new-version (take-version! data))
     (if (string=? (hash-ref data 'changed "0") "1")
         new-version
         (void))]))
