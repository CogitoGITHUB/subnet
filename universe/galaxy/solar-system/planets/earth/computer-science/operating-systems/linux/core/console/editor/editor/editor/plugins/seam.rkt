#lang racket/base

;; One job: the plugin seam, answered by the Rust hot path.
;; A call has a name and a meaning; a request is the JSON line a plugin
;; reads, and an answer is the JSON it wrote back. The Rust side writes and
;; reads the files; this side only carries the values across the wire.

(require json
         racket/string
         "../join/hot-path-shared.rkt"
         "../join/protocol-shared.rkt")

(provide seam-calls
         seam-call-names
         seam-known?
         seam-meaning
         seam-request
         seam-answer
         ensure-place)

;; The same calls the Rust side keeps; this one is a value, so it stays here.
(define seam-calls
  '(("describe" "the plugin says what it is and what it provides")
    ("read-file" "the plugin answers the text of a file")
    ("insert-text" "the plugin puts text into the buffer")
    ("save-file" "the plugin writes the buffer to a file")))

(define (ask-data op args)
  (define answer (ask-hot op args))
  (and (response-ok answer) (response-data answer)))

(define (field op args name)
  (define data (ask-data op args))
  (if data (hash-ref data name "") ""))

(define (seam-call-names)
  (define names (field "seam-call-names" (hasheq) "names"))
  (if (string=? names "")
      (map car seam-calls)
      (string-split names)))

(define (seam-known? call)
  (string=? (field "seam-known" (hasheq 'call call) "answer") "1"))

(define (seam-meaning call)
  (define text (field "seam-meaning" (hasheq 'call call) "meaning"))
  (if (string=? text "") #f text))

(define (seam-request path call args)
  (define answer
    (ask-hot "seam-request"
             (hasheq 'path path 'call call 'args (jsexpr->string args))))
  (cond
    [(response-ok answer) (hash-ref (response-data answer) 'path path)]
    [else
     (error 'seam-request "~a"
            (hash-ref (response-data answer) 'what "the hot path refused"))]))

(define (seam-answer path)
  (define text (field "seam-answer" (hasheq 'path path) "answer"))
  (if (string=? text "") #f (read-json (open-input-string text))))

(define (ensure-place path)
  (define answer (ask-hot "ensure-place" (hasheq 'path path)))
  (cond
    [(response-ok answer) (hash-ref (response-data answer) 'path path)]
    [else
     (error 'ensure-place "~a"
            (hash-ref (response-data answer) 'what "the hot path refused"))]))
