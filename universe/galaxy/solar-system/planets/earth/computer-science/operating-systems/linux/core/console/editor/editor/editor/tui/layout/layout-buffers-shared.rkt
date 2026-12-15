#lang racket/base

;; One job: the list of open layout buffers, kept by the Rust side.
;; This side keeps the structs every caller matches on and turns a layout
;; into the plain data the wire carries; it does not keep the list itself.
;; A tab id and a size cross as the text Racket wrote them, so an id of any
;; shape and an exact size such as 1/3 come back exactly as they went.

(require json
         racket/hash
         "../../join/hot-path-shared.rkt"
         "../../join/protocol-shared.rkt"
         "layout-tree-shared.rkt")

(provide (struct-out layout-buffer) (struct-out layout-buffer-list)
         layout-buffers-new layout-buffers-update-current layout-buffers-add layout-buffers-next
         layout-buffers-previous layout-buffers-close layout-buffers-rename layout-buffers-names
         layout-buffers-current-index layout-buffers-tab-ids layout-buffers-move)

(struct layout-buffer (name layout) #:transparent)
(struct layout-buffer-list (buffers current) #:transparent)

;; A Racket value as text, and back: ids and names keep their exact shape.
(define (value->text value)
  (let ([out (open-output-string)])
    (write value out)
    (get-output-string out)))

(define (text->value text)
  (read (open-input-string text)))

(define (layout->jsexpr l)
  (cond
    [(layout-tab? l)
     (hasheq 'kind "tab" 'id (value->text (layout-tab-id l)))]
    [(layout-strip? l)
     (hasheq 'kind "strip"
             'axis (symbol->string (layout-strip-axis l))
             'items (for/list ([item (in-list (layout-strip-items l))])
                      (layout->jsexpr item))
             'sizes (for/list ([size (in-list (layout-strip-sizes l))])
                      (number->string size)))]
    [else
     (hasheq 'kind "state"
             'root (layout->jsexpr (layout-state-root l))
             'focus (for/list ([at (in-list (layout-state-focus l))]) at)
             'direction (symbol->string (layout-state-direction l)))]))

(define (jsexpr->layout j)
  (define kind (hash-ref j 'kind))
  (cond
    [(string=? kind "tab") (layout-tab (text->value (hash-ref j 'id)))]
    [(string=? kind "strip")
     (layout-strip (string->symbol (hash-ref j 'axis))
                   (for/list ([item (in-list (hash-ref j 'items))])
                     (jsexpr->layout item))
                   (for/list ([size (in-list (hash-ref j 'sizes))])
                     (string->number size)))]
    [else
     (layout-state (jsexpr->layout (hash-ref j 'root))
                   (for/list ([at (in-list (hash-ref j 'focus))]) at)
                   (string->symbol (hash-ref j 'direction)))]))

(define (layout-text l)
  (jsexpr->string (layout->jsexpr l)))

(define (state->text state)
  (jsexpr->string
   (hasheq 'buffers
           (for/list ([b (in-list (layout-buffer-list-buffers state))])
             (hasheq 'name (layout-buffer-name b)
                     'layout (layout->jsexpr (layout-buffer-layout b))))
           'current (layout-buffer-list-current state))))

(define (text->state text)
  (define data (string->jsexpr text))
  (layout-buffer-list
   (for/list ([row (in-list (hash-ref data 'buffers))])
     (layout-buffer (hash-ref row 'name) (jsexpr->layout (hash-ref row 'layout))))
   (hash-ref data 'current)))

(define (ask-layout-buffers action args)
  (define answer (ask-hot "layout-buffers" (hash-union (hasheq 'action action) args)))
  (cond
    [(response-ok answer) (response-data answer)]
    [else
     (error 'layout-buffers-refused
            "the layout buffers action ~a was refused" action)]))

(define (answer-state data)
  (text->state (hash-ref data 'state)))

(define (layout-buffers-new name tab-id)
  (answer-state
   (ask-layout-buffers "new"
                       (hasheq 'name name
                               'layout (layout-text (layout-new tab-id))))))

(define (layout-buffers-update-current state change)
  (define buffer (list-ref (layout-buffer-list-buffers state)
                           (layout-buffer-list-current state)))
  (define changed (change (layout-buffer-layout buffer)))
  (answer-state
   (ask-layout-buffers "update-current"
                       (hasheq 'state (state->text state)
                               'layout (layout-text changed)))))

(define (layout-buffers-add state name tab-id)
  (answer-state
   (ask-layout-buffers "add"
                       (hasheq 'state (state->text state)
                               'name name
                               'layout (layout-text (layout-new tab-id))))))

(define (layout-buffers-next state)
  (answer-state (ask-layout-buffers "next" (hasheq 'state (state->text state)))))

(define (layout-buffers-previous state)
  (answer-state (ask-layout-buffers "previous" (hasheq 'state (state->text state)))))

(define (layout-buffers-close state)
  (answer-state (ask-layout-buffers "close" (hasheq 'state (state->text state)))))

(define (layout-buffers-rename state name)
  (answer-state
   (ask-layout-buffers "rename" (hasheq 'state (state->text state) 'name name))))

(define (layout-buffers-names state)
  (define data (ask-layout-buffers "names" (hasheq 'state (state->text state))))
  (for/list ([name (in-list (string->jsexpr (hash-ref data 'names)))])
    name))

(define (layout-buffers-current-index state)
  (define data (ask-layout-buffers "current-index" (hasheq 'state (state->text state))))
  (string->number (hash-ref data 'index)))

(define (layout-buffers-tab-ids state)
  (define data (ask-layout-buffers "tab-ids" (hasheq 'state (state->text state))))
  (for/list ([id (in-list (string->jsexpr (hash-ref data 'ids)))])
    (text->value id)))

(define (layout-buffers-move state delta)
  (answer-state
   (ask-layout-buffers "move"
                       (hasheq 'state (state->text state)
                               'delta (number->string delta)))))
