#lang racket/base

;; One job: the notes shown over the frame, kept and shaped by the Rust hot
;; path. notify! shows one for the seconds its level sets, notify-overlay
;; draws the live ones against the right edge, and notify-repaint is the box
;; the caller fills with the function that asks for a new frame when a note
;; is gone.

(require "../../join/hot-path-shared.rkt"
         "../../join/protocol-shared.rkt")

(provide notify! notify-overlay notify-repaint)

;; The caller sets this box to the function that redraws the frame.
(define notify-repaint (box void))

;; One answer from the hot path, or #f when it refused.
(define (ask-data op args)
  (define answer (ask-hot op args))
  (and (response-ok answer) (response-data answer)))

(define (notify! level text)
  (define data (ask-data "notify-add" (hasheq 'level level 'text text)))
  (define secs
    (or (and data (string->number (hash-ref data 'secs "0"))) 0))
  (thread
   (lambda ()
     (sleep (+ secs 0.05))
     (ask-data "notify-expire" (hasheq))
     (with-handlers ([(lambda (e) #t) void]) ((unbox notify-repaint)))))
  (void))

(define (notify-overlay width height row)
  (define data
    (ask-data "notify-overlay"
              (hasheq 'width (number->string width)
                      'height (number->string height)
                      'row (number->string row))))
  (if data (hash-ref data 'text "") ""))
