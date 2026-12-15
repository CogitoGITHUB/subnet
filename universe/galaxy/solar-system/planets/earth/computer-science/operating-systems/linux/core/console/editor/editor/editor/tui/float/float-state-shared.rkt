#lang racket/base
(require racket/string racket/file
         "../../join/protocol-shared.rkt"
         "../../join/transport-shared.rkt"
         "../../machine/directories-shared.rkt")
(provide float-names float-preset-names float-rect float-next-preset float-next-share float-grow-share float-shrink-share float-pane-id-of float-tabs-text float-file-path float-visible float-active float-share float-root float-current-file)

;; One job: the pure part of the float state is answered by Rust
;; (tui/float/float-state-shared.rs); this side keeps the shared boxes, the
;; local date and the files it creates.

(define float-names (quote ("todo" "journal" "notes")))
(define float-preset-names (quote ("small" "medium" "large" "full")))

(define (ask-float action args)
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "float-state"
                            'args (hash-set args 'action action))))
  (response-data answer))

(define (ask-number action n)
  (string->number (hash-ref (ask-float action (hasheq 'n (number->string n))) 'n "0")))

(define (float-next-preset preset) (ask-number "next-preset" preset))
(define (float-pane-id-of index) (ask-number "pane-id" index))
(define (float-next-share share) (ask-number "next-share" share))
(define (float-grow-share share) (ask-number "grow" share))
(define (float-shrink-share share) (ask-number "shrink" share))

(define (float-rect preset columns rows)
  (define data (ask-float "rect" (hasheq 'preset (number->string preset)
                                        'columns (number->string columns)
                                        'rows (number->string rows))))
  (values (string->number (hash-ref data 'x "0"))
          (string->number (hash-ref data 'y "0"))
          (string->number (hash-ref data 'w "0"))
          (string->number (hash-ref data 'h "0"))))

(define (float-tabs-text active)
  (hash-ref (ask-float "tabs-text" (hasheq 'active (number->string active))) 'text ""))

(define (two-digits n) (hash-ref (ask-float "two-digits" (hasheq 'n (number->string n))) 'text ""))

(define (today-text)
  (define d (seconds->date (current-seconds)))
  (string-append (number->string (date-year d)) "-" (two-digits (date-month d)) "-" (two-digits (date-day d))))

(define (file-created-when-missing path text)
  (define-values (base name dir?) (split-path path))
  (make-directory* base)
  (unless (file-exists? path) (display-to-file text path))
  path)

(define (float-file-path name root)
  (cond
    [(string=? name "todo") (build-path root "console/screen" "todo.run")]
    [(string=? name "journal")
     (define day (today-text))
     (file-created-when-missing
      (build-path root "journal" (string-append day ".run"))
      (string-append "title start\nkind: journal\ntags: journal\nJournal " day "\ntitle end\n"))]
    [else
     (file-created-when-missing
      (build-path root "notes.run")
      "title start\nkind: plan\ntags: notes\nNOTES\ntitle end\n")]))

(define float-visible (box #f))
(define float-active (box 0))
(define float-share (box 100))

(define (float-root)
  (define raw (environment-variables-ref (current-environment-variables) #"CONSOLE_ROOT"))
  (if raw (bytes->path raw) (current-directory)))

(define (float-current-file)
  (float-file-path (list-ref float-names (unbox float-active)) (float-root)))
