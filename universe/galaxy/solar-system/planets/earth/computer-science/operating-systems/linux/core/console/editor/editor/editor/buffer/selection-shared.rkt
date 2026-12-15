#lang racket/base

;; One job: the Racket side of the selection seam. A region keeps the anchor
;; (where a selection started) and the point (where it is now); growing and
;; shrinking move only the point, and region-from orders the two ends. The hot
;; path keeps the same region in Rust (buffer/selection.rs) for its own use.
;;
;; The selected text is not read here: region-text hands the ordered ends to
;; `ask`, the request the meaning side answers, so this side never needs the
;; buffer. A region's ends are numbers, and they cross the wire as their text,
;; like every other number on it.

(require racket/list
         racket/string)

(struct region (anchor point) #:transparent)

(define (start-region at)
  (region at at))

(define (grow-region the-region at)
  (region (region-anchor the-region) at))

(define (shrink-region the-region at)
  (region (region-anchor the-region) at))

(define (region-from a b)
  (if (<= a b) (region a b) (region b a)))

(define (region-text ask the-region)
  (if (not the-region)
      ""
      (let* ([ends (region-from (region-anchor the-region) (region-point the-region))])
        (ask "select" (hasheq 'from (number->string (region-anchor ends))
                              'to (number->string (region-point ends)))))))

(define (region-line the-region)
  (if (not the-region)
      "no selection"
      (format "selection: ~a to ~a" (region-anchor the-region) (region-point the-region))))

(provide region
         region-anchor
         region-point
         start-region
         grow-region
         shrink-region
         region-from
         region-text
         region-line)
