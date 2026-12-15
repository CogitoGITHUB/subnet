#lang racket/base

;; One job: the bar clock's text -- the time, the date, the day's name, and the
;; stamp that fits a rule line -- shaped by the Rust hot path.
;;
;; Reading the clock stays here: (seconds->date (current-seconds)) knows the
;; phone's local time zone, which the Rust side cannot. It shapes the fields:
;; this side hands them over as one text and keeps the names it read.

(require racket/string
         "../../join/hot-path-shared.rkt"
         "../../join/protocol-shared.rkt")

;; One answer from the hot path, or #f when it refused or could not be asked.
(define (ask-data op args)
  (with-handlers ([exn:fail? (lambda (e) #f)])
    (define answer (ask-hot op args))
    (and (response-ok answer) (response-data answer))))

;; The text of one answer; a refusal is an error here, as the Racket these
;; functions came from would raise on the same input.
(define (ask-text op args)
  (define data (ask-data op args))
  (unless data (error 'bar-clock-shared "the hot path refused ~a" op))
  (hash-ref data 'text ""))

;; The names the Rust side writes, split back into the vectors callers expect;
;; the same names when the hot path is not there to ask.
(define names (or (ask-data "bar-clock-names" (hasheq)) (hasheq)))
(define day-names
  (list->vector (string-split (hash-ref names 'days "Sun Mon Tue Wed Thu Fri Sat"))))
(define month-names
  (list->vector
   (string-split (hash-ref names 'months "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec"))))

;; One reading of the clock's fields, in the order the Rust side reads them:
;; hour minute second year month day week-day.
(define (parts-text d)
  (string-append
   (number->string (date-hour d)) " "
   (number->string (date-minute d)) " "
   (number->string (date-second d)) " "
   (number->string (date-year d)) " "
   (number->string (date-month d)) " "
   (number->string (date-day d)) " "
   (number->string (date-week-day d))))

(define (now-parts) (parts-text (seconds->date (current-seconds))))

(define (two n)
  (ask-text "bar-clock-two" (hasheq 'n (number->string n))))

(define (clock-time)
  (ask-text "bar-clock-time" (hasheq 'parts (now-parts))))

(define (clock-date)
  (ask-text "bar-clock-date" (hasheq 'parts (now-parts))))

(define (clock-stamp room time? date?)
  (ask-text "bar-clock-stamp"
            (hasheq 'room (number->string room)
                    'time (if time? "1" "0")
                    'date (if date? "1" "0")
                    'parts (now-parts))))

(define (clock-rule-line l r width time? date?)
  (ask-text "bar-clock-rule-line"
            (hasheq 'l l 'r r 'width (number->string width)
                    'time (if time? "1" "0")
                    'date (if date? "1" "0")
                    'parts (now-parts))))

(provide day-names month-names two clock-time clock-date clock-stamp clock-rule-line)
