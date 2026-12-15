#lang racket/base

;; One job: where a cursor may go in a byte string of text, answered by the
;; Rust hot path. The bytes cross the wire as hex, so text that is not a
;; string -- half a character, a lone continuation byte -- still crosses
;; whole. This side only asks, and turns the answer back into the number,
;; the pair or the boolean the caller expects.

(require "../../join/hot-path-shared.rkt"
         "../../join/protocol-shared.rkt")

(provide multi-cont? multi-left multi-right multi-line-start multi-line-end multi-col multi-at-col multi-up multi-down multi-word? multi-word-fwd multi-word-back multi-word-at)

;; One answer from the hot path, or #f when it refused.
(define (ask-data op args)
  (define answer (ask-hot op args))
  (and (response-ok answer) (response-data answer)))

(define (ask-value op args key)
  (define data (ask-data op args))
  (and data (hash-ref data key #f)))

;; A number the hot path answered, or fallback when it gave none.
(define (ask-number op args key fallback)
  (define text (ask-value op args key))
  (if text (or (string->number text) fallback) fallback))

;; Bytes as two hex digits each, the one shape every byte has.
(define (hex-digit b)
  (define text (number->string b 16))
  (if (= (string-length text) 1) (string-append "0" text) text))

(define (bytes->hex bs)
  (apply string-append (for/list ([b (in-bytes bs)]) (hex-digit b))))

;; A motion of one index: its name picks the Rust function.
(define (motion name bs i)
  (ask-number "text-motion"
              (hasheq 'bytes (bytes->hex bs) 'at (number->string i) 'motion name)
              "at" i))

(define (multi-cont? b)
  (equal? (ask-value "text-motion-predicate"
                     (hasheq 'byte (number->string b) 'kind "cont")
                     "value")
          "1"))

(define (multi-left bs i) (motion "left" bs i))

(define (multi-right bs i) (motion "right" bs i))

(define (multi-line-start bs i) (motion "line-start" bs i))

(define (multi-line-end bs i) (motion "line-end" bs i))

(define (multi-col bs i) (motion "col" bs i))

(define (multi-at-col bs ls le c)
  (ask-number "text-motion-at-col"
              (hasheq 'bytes (bytes->hex bs) 'start (number->string ls) 'end (number->string le) 'col (number->string c))
              "at" ls))

(define (multi-up bs i) (motion "up" bs i))

(define (multi-down bs i) (motion "down" bs i))

(define (multi-word? b)
  (equal? (ask-value "text-motion-predicate"
                     (hasheq 'byte (number->string b) 'kind "word")
                     "value")
          "1"))

(define (multi-word-fwd bs i) (motion "word-fwd" bs i))

(define (multi-word-back bs i) (motion "word-back" bs i))

(define (multi-word-at bs i)
  (define data (ask-data "text-motion-word-at"
                         (hasheq 'bytes (bytes->hex bs) 'at (number->string i))))
  (if data
      (cons (string->number (hash-ref data 'start "0"))
            (string->number (hash-ref data 'end "0")))
      (cons i i)))
