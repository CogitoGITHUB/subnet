#lang racket/base

;; One job: where things are in a page, answered by the Rust hot path.
;; A page is a file's blocks and faults; this side keeps the structs every
;; caller matches on and asks the Rust side (bridge/where-shared.rs) for the
;; answers, one request per call. The page crosses as the JSON rows the
;; document reader already answers in, and a chosen block comes back as its
;; index in the page, so the shim hands back the caller's own struct.

(require json
         "document-shared.rkt"
         "../join/hot-path-shared.rkt"
         "../join/protocol-shared.rkt")

(provide block-at
         block-line
         blocks-text
         fault-as-text
         faults-text
         block-start-after
         block-start-before
         block-closing)

;; A number as the text the Rust side reads: the same text ~a showed.
(define (number-text value)
  (number->string value))

(define (decl-row decl)
  (list (decl-keyword decl)
        (decl-value decl)
        (number-text (decl-line decl))))

(define (block-row block)
  (list (block-name block)
        (number-text (block-start-line block))
        (number-text (block-start block))
        (number-text (block-end-line block))
        (number-text (block-end block))
        (number-text (block-depth block))
        (for/list ([decl (in-list (block-decls block))])
          (decl-row decl))))

(define (fault-row fault)
  (list (fault-kind fault)
        (number-text (fault-line fault))
        (number-text (fault-offset fault))
        (number-text (fault-opener-line fault))
        (fault-what fault)
        (fault-what-to-do fault)))

(define (page-json page)
  (jsexpr->string
   (hasheq 'kind "page"
           'file (page-file page)
           'version (page-version page)
           'blocks (for/list ([block (in-list (page-blocks page))])
                     (block-row block))
           'faults (for/list ([fault (in-list (page-faults page))])
                     (fault-row fault)))))

;; One answer's data, or #f when the hot path refused the request.
(define (ask-data op args)
  (define answer (ask-hot op args))
  (and (response-ok answer) (response-data answer)))

(define (ask-text op args)
  (define data (ask-data op args))
  (if data (hash-ref data 'text "") ""))

;; The chosen block, by the index the Rust side answered.
(define (ask-index op args page)
  (define data (ask-data op args))
  (define at (if data (hash-ref data 'index "") ""))
  (if (string=? at "")
      #f
      (list-ref (page-blocks page) (string->number at))))

(define (block-at page offset)
  (ask-index "where-block-at"
             (hasheq 'page (page-json page) 'offset (number-text offset))
             page))

(define (block-line block)
  (ask-text "where-block-line"
            (hasheq 'block (jsexpr->string (block-row block)))))

(define (blocks-text page)
  (ask-text "where-blocks-text" (hasheq 'page (page-json page))))

(define (fault-as-text fault)
  (ask-text "where-fault-as-text"
            (hasheq 'fault (jsexpr->string (fault-row fault)))))

(define (faults-text page)
  (ask-text "where-faults-text" (hasheq 'page (page-json page))))

(define (block-start-after page offset)
  (ask-index "where-block-start-after"
             (hasheq 'page (page-json page) 'offset (number-text offset))
             page))

(define (block-start-before page offset)
  (ask-index "where-block-start-before"
             (hasheq 'page (page-json page) 'offset (number-text offset))
             page))

(define (block-closing page offset)
  (ask-index "where-block-closing"
             (hasheq 'page (page-json page) 'offset (number-text offset))
             page))
