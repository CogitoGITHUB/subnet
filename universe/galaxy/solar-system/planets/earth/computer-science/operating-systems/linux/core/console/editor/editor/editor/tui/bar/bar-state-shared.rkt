#lang racket/base

;; One job: the bar's shared state -- where it sits, its style, its count, the
;; rows it keeps -- and the name a key shows as. Racket keeps the boxes: every
;; caller shares and mutates them, and a box is a Racket object no other
;; process can reach. The Rust hot path owns the values they start from and
;; answers the key names; this side asks once, keeps the answers, and falls
;; back to the same values when the hot path is not there to ask.

(require racket/string
         "../../join/hot-path-shared.rkt"
         "../../join/protocol-shared.rkt")

;; One answer from the hot path, or #f when it refused or could not be asked.
(define (ask-data op args)
  (with-handlers ([exn:fail? (lambda (e) #f)])
    (define answer (ask-hot op args))
    (and (response-ok answer) (response-data answer))))

(define state (or (ask-data "bar-state" (hasheq)) (hasheq)))

(define (default name fallback) (hash-ref state name fallback))

(define (flag name fallback)
  (equal? (default name (if fallback "1" "0")) "1"))

(define (words name fallback) (string-split (default name fallback)))

(define bar-place (box (default 'bar-place "bottom")))

(define bar-saved (box (default 'bar-saved "bottom")))

(define bar-style (box (default 'bar-style "docked")))

(define bar-count (box (or (string->number (default 'bar-count "5")) 5)))

(define focus-on (box (flag 'focus-on #f)))

(define bar-order (words 'bar-order "mode keys time save date"))

(define bar-places (words 'bar-places "bottom top left right sides"))

;; The key names are pure, so one answer per name is kept.
(define kname-memo (make-hash))

(define (bar-kname s)
  (hash-ref
   kname-memo s
   (lambda ()
     (define fallback (if (string=? s "space") "SPC" s))
     (define data (ask-data "bar-kname" (hasheq 's s)))
     (define text (if data (hash-ref data 'text fallback) fallback))
     (hash-set! kname-memo s text)
     text)))

(define split-panes-on (box (flag 'split-panes-on #f)))

(define title-rows (box (list))) (define pin-bottom-rows (box (list))) (provide pin-bottom-rows)

(provide split-panes-on title-rows bar-place bar-saved bar-style bar-count focus-on bar-order bar-places bar-kname)

(define name-prompt (box (flag 'name-prompt #f)))

(define menu-pinned (box (flag 'menu-pinned #f)))

(provide name-prompt menu-pinned)
