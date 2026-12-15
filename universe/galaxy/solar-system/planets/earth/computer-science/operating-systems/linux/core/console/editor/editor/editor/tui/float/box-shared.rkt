#lang racket/base

;; One job: the text of the floating boxes, shaped by the Rust hot path.
;;
;; box-pad, edge-line, rule-line, body-line and join-edge are answered by the
;; hot path: the Rust side counts characters the way Racket's string-length
;; does and cuts the text there, so a width means the same on both sides. This
;; side keeps what the callers share in this process: the paint-ready box they
;; set and read, the cursor escapes draw-at composes, and white, which asks the
;; style role (itself answered by the same hot path).

(require racket/string
         (only-in "../style/style.rkt" style-sgr)
         "../../join/hot-path-shared.rkt"
         "../../join/protocol-shared.rkt")

(provide paint-ready box-pad edge-line rule-line body-line join-edge draw-at white)

;; Whether drawing has started; the callers in this process set and read it.
(define paint-ready (box #f))

;; The text of one answer from the hot path. A refusal is an error here, as
;; the Racket these functions came from would raise on the same input.
(define (ask-text op args)
  (define answer (ask-hot op args))
  (define data (and (response-ok answer) (response-data answer)))
  (unless data
    (error 'box-shared "the hot path refused ~a" op))
  (hash-ref data 'text ""))

(define (box-pad s n)
  (ask-text "box-pad" (hasheq 's s 'n (number->string n))))

(define (edge-line l r left right width)
  (ask-text "edge-line"
            (hasheq 'l l 'r r 'left left 'right right 'width (number->string width))))

(define (rule-line l r width)
  (ask-text "rule-line" (hasheq 'l l 'r r 'width (number->string width))))

(define (body-line text width)
  (ask-text "body-line" (hasheq 'text text 'width (number->string width))))

(define (join-edge line)
  (ask-text "join-edge" (hasheq 'line line)))

;; The cursor escape in front of each line, composed here: it is terminal
;; text, not shaping.
(define (draw-at lines row col)
  (string-join
   (for/list ([l (in-list lines)] [i (in-naturals)])
     (string-append "\u001b[" (number->string (+ row i)) ";" (number->string col) "H" l))
   ""))

;; The style role "text" around a string; style-sgr is the hot path's answer.
(define (white s) (string-append (style-sgr "text") s "\u001b[0m"))
