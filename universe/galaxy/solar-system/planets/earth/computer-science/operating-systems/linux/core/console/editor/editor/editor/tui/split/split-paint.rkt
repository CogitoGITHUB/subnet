#lang racket/base

;; One job: the painted pieces of split panes, answered by the Rust hot path.
;; A line is fitted to a width, a pane becomes a titled box, and the panes
;; covering a row become that row of the frame. The Rust side does the
;; counting and drawing; this side only carries the values over the wire and
;; keeps the split layout it re-exports. A fit function cannot cross the
;; wire, so a box asked for with another fit is painted here.

(require json
         racket/list
         racket/string
         "split-layout.rkt"
         "../../join/hot-path-shared.rkt"
         "../../join/protocol-shared.rkt")

(provide (all-from-out "split-layout.rkt") split-paint-fit-plain split-pane-box split-compose)

;; One answer from the hot path, or #f when it refused.
(define (ask-data op args)
  (define answer (ask-hot op args))
  (and (response-ok answer) (response-data answer)))

(define (number->wire n)
  (number->string (inexact->exact n)))

(define (split-paint-fit-plain text width)
  (define data (ask-data "split-fit-plain" (hasheq 'text text 'width (number->wire width))))
  (if data
      (hash-ref data 'text "")
      (if (> (string-length text) width)
          (substring text 0 width)
          (string-append text (make-string (- width (string-length text)) #\space)))))

(define (split-pane-box fit title lines width height focused?)
  (define data
    (and (eq? fit split-paint-fit-plain)
         (ask-data "split-pane-box"
                   (hasheq 'title title
                           'lines (jsexpr->string lines)
                           'width (number->wire width)
                           'height (number->wire height)
                           'focused (if focused? "1" "0")))))
  (cond
    [data (string->jsexpr (hash-ref data 'lines "[]"))]
    [(eq? fit split-paint-fit-plain) '()]
    [else (paint-pane-box fit title lines width height focused?)]))

;; The box as it is painted when the fit is not the plain one.
(define (paint-pane-box fit title lines width height focused?)
  (define inner (max 1 (- width 2)))
  (define corner-left-top (if focused? "┏" "╭"))
  (define corner-right-top (if focused? "┓" "╮"))
  (define corner-left-bottom (if focused? "┗" "╰"))
  (define corner-right-bottom (if focused? "┛" "╯"))
  (define rule (if focused? "━" "─"))
  (define edge (if focused? "┃" "│"))
  (define shown-title (if (> (+ (string-length title) 3) inner) (substring title 0 (max 0 (- inner 3))) title))
  (define used (+ 3 (string-length shown-title)))
  (define top-line
    (string-append corner-left-top rule " " shown-title " "
                   (apply string-append (for/list ([i (in-range (max 0 (- inner used)))]) rule))
                   corner-right-top))
  (define bottom-line
    (string-append corner-left-bottom (apply string-append (for/list ([i (in-range inner)]) rule)) corner-right-bottom))
  (define body-rows (max 0 (- height 2)))
  (append (list top-line)
          (for/list ([i (in-range body-rows)])
            (string-append edge (fit (if (< i (length lines)) (list-ref lines i) "") inner) edge))
          (list bottom-line)))

(define (split-compose rects boxes height)
  (define data
    (ask-data "split-compose"
              (hasheq 'rects (jsexpr->string rects)
                      'boxes (jsexpr->string boxes)
                      'height (number->wire height))))
  (if data (hash-ref data 'text "") ""))
