#lang racket/base

;; One job: the bundle a send carries to an agent, answered by the Rust hot path.
;; A bundle is a header (boundary, program, project, target), the reason for the
;; send, and the references taken from the session: the file, the position, the
;; address and the selection. This side keeps the struct every caller matches on
;; and asks the Rust side (send/bundle.rs) to build it, to decide whether a send
;; can happen at all, and to write its document, lines and text.
;;
;; A reference value crosses as the text ~a showed, so a number keeps its
;; printed form; the struct still holds the value the caller gave.

(require json
         "../join/hot-path-shared.rkt"
         "../join/protocol-shared.rkt")

(struct bundle (header selection file position address why) #:transparent)

(define boundary-version "1")

;; One answer's data, or #f when the hot path refused the request.
(define (ask-data op args)
  (define answer (ask-hot op args))
  (and (response-ok answer) (response-data answer)))

;; A value as the text ~a shows it, or #f: a number keeps its printed form.
(define (optional-text value)
  (and value (format "~a" value)))

;; The bundle as the JSON the Rust side reads: the header, each optional as its
;; text or null, and the why.
(define (bundle-json b)
  (jsexpr->string
   (hasheq 'header (bundle-header b)
           'selection (optional-text (bundle-selection b))
           'file (optional-text (bundle-file b))
           'position (optional-text (bundle-position b))
           'address (optional-text (bundle-address b))
           'why (bundle-why b))))

(define (ask-bundle what b)
  (ask-data "bundle" (hasheq 'what what 'bundle (bundle-json b))))

(define (make-bundle program project target selection file position address why)
  (define data
    (ask-data "bundle"
              (hasheq 'what "make"
                      'bundle
                      (jsexpr->string
                       (hasheq 'header (hasheq 'boundary boundary-version
                                               'program program
                                               'project project
                                               'target target)
                               'selection (optional-text selection)
                               'file (optional-text file)
                               'position (optional-text position)
                               'address (optional-text address)
                               'why why)))))
  (if (and data (string=? (hash-ref data 'valid "0") "1"))
      (bundle (hash 'boundary boundary-version
                    'program program
                    'project project
                    'target target)
              selection file position address why)
      #f))

(define (bundle-target b)
  (define data (ask-bundle "target" b))
  (if data (hash-ref data 'target "") ""))

;; One reference as the caller's own hash: its keys sorted, as the lines sort
;; them, and each value as the text the Rust side wrote.
(define (reference-of json)
  (for/hash ([key (in-list (sort (hash-keys json) string<?))])
    (values (string->symbol key) (hash-ref json key))))

(define (bundle-document b)
  (define data (ask-bundle "document" b))
  (define references
    (if data
        (for/list ([reference (in-list (string->jsexpr (hash-ref data 'references "[]")))])
          (reference-of reference))
        '()))
  (list (bundle-header b) (hash 'references references)))

(define (bundle-lines b)
  (define data (ask-bundle "lines" b))
  (if data (string->jsexpr (hash-ref data 'lines "[]")) '()))

(define (bundle-text b)
  (define data (ask-bundle "text" b))
  (if data (hash-ref data 'text "") ""))

(provide bundle
         bundle?
         bundle-header
         bundle-selection
         bundle-file
         bundle-position
         bundle-address
         bundle-why
         boundary-version
         make-bundle
         bundle-document
         bundle-lines
         bundle-text
         bundle-target)
