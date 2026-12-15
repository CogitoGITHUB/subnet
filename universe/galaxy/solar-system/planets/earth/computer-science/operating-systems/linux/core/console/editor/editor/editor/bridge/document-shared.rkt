#lang racket/base

;; One job: the page the editor draws, read out of the RUNFILE-DOCUMENT text
;; by the Rust reader. This side keeps the structs every caller matches on and
;; hands the text over the same file wire the hot path answers on; it does not
;; parse the page itself.
;;
;; The Rust side sends a number as the text the page wrote, so number-of stays
;; here: string->number is Racket's reader, with its rationals, radixes and
;; exactness, and a page keeps exactly the number it had before.

(require json
         racket/path
         "../join/protocol-shared.rkt"
         "../join/transport-shared.rkt"
         "../machine/directories-shared.rkt")

(struct block (name start-line start end-line end depth decls) #:transparent)

(struct decl (keyword value line) #:transparent)

(struct fault (kind line offset opener-line what what-to-do) #:transparent)

(struct page (file version blocks faults) #:transparent)

;; The document reader sits next to the hot path: the same build writes both.
(define (document-bin)
  (build-path (path-only (hot-path-bin)) "document"))

(define (ask-document op args)
  (call-over-wire (document-bin) '() (hasheq 'op op 'args args)))

(define (answer-data answer name)
  (hash-ref (response-data answer) name ""))

(define (answer-json answer name)
  (string->jsexpr (answer-data answer name)))

(define (fields-of line)
  (define answer (ask-document "fields-of" (hasheq 'line line)))
  (for/list ([field (in-list (answer-json answer 'fields))])
    field))

(define (number-of field)
  (or (string->number field) 0))

(define (row-block row)
  (block (list-ref row 0)
         (number-of (list-ref row 1))
         (number-of (list-ref row 2))
         (number-of (list-ref row 3))
         (number-of (list-ref row 4))
         (number-of (list-ref row 5))
         (for/list ([d (in-list (list-ref row 6))])
           (decl (list-ref d 0)
                 (list-ref d 1)
                 (number-of (list-ref d 2))))))

(define (row-fault row)
  (fault (list-ref row 0)
         (number-of (list-ref row 1))
         (number-of (list-ref row 2))
         (number-of (list-ref row 3))
         (list-ref row 4)
         (list-ref row 5)))

(define (read-page text)
  (define answer (ask-document "read-page" (hasheq 'text text)))
  (define data (answer-json answer 'page))
  (cond
    [(equal? (hash-ref data 'kind) "refused")
     (format "the page is not a RUNFILE-DOCUMENT this editor reads: its first line is ~s"
             (hash-ref data 'first-line))]
    [else
     (page (hash-ref data 'file)
           (hash-ref data 'version)
           (for/list ([b (in-list (hash-ref data 'blocks))]) (row-block b))
           (for/list ([f (in-list (hash-ref data 'faults))]) (row-fault f)))]))

(provide block
         block?
         block-name
         block-start-line
         block-start
         block-end-line
         block-end
         block-depth
         block-decls
         decl
         decl-keyword
         decl-value
         decl-line
         fault
         fault-kind
         fault-line
         fault-offset
         fault-opener-line
         fault-what
         fault-what-to-do
         page
         page?
         page-file
         page-version
         page-blocks
         page-faults
         fields-of
         read-page)
