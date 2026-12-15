#lang racket/base

;; One job: the split panes' state: the layout tree, the focused pane, the
;; last id handed out and the file each pane shows. The Rust hot path walks
;; the tree and answers what an operation makes of it; this side keeps the
;; boxes every caller reads and carries the state over the wire, as
;; split-paint carries its values. The tree is JSON on the wire, its ids,
;; directions and ratios written out element by element.

(require json
         racket/list
         "split-layout.rkt"
         "../../join/hot-path-shared.rkt"
         "../../join/protocol-shared.rkt")

(provide split-files split-state-file-set! split-state-file-of split-tree split-focus
         split-state-split! split-state-close! split-state-focus! split-state-swap!
         split-state-resize! split-state-flip! split-state-turn! split-state-equalise!)

(define split-tree (box (split-layout-single 1)))

(define split-focus (box 1))

(define split-last-id (box 1))

(define split-files (box (hash)))

;; The state as the request's arguments: the tree and the files as JSON, the
;; focus and last id as numbers, and the action with its own fields.
(define (state-args action extra)
  (define args
    (for/fold ([args (hasheq 'state
                             (jsexpr->string
                              (hasheq 'tree (unbox split-tree)
                                      'focus (unbox split-focus)
                                      'last-id (unbox split-last-id)
                                      'files (for/list ([(id file) (in-hash (unbox split-files))])
                                               (list id file))))
                             'action action)])
              ([(name value) (in-hash extra)])
      (hash-set args name value)))
  args)

;; What the hot path answered: the new state goes back into the boxes.
(define (apply-state! data)
  (define state (string->jsexpr (hash-ref data 'state "{}")))
  (set-box! split-tree (hash-ref state 'tree (split-layout-single 1)))
  (set-box! split-focus (hash-ref state 'focus 1))
  (set-box! split-last-id (hash-ref state 'last-id 1))
  (set-box! split-files
            (for/hash ([pair (in-list (hash-ref state 'files '()))])
              (values (car pair) (cadr pair)))))

;; One answer's data from the hot path, or #f when it refused.
(define (ask-state action [extra (hasheq)])
  (define answer (ask-hot "split-state" (state-args action extra)))
  (define data (and (response-ok answer) (response-data answer)))
  (when data
    (apply-state! data))
  data)

(define (answer-field data name default)
  (if data (hash-ref data name default) default))

(define (answer-ok? data)
  (equal? (answer-field data 'ok "0") "1"))

(define (split-state-file-set! file)
  (ask-state "file-set"
             (hasheq 'file (if file file "")
                     'has-file (if file "1" "0")))
  (void))

(define (split-state-file-of id)
  (define data (ask-state "file-of" (hasheq 'id (number->string id))))
  (and (equal? (answer-field data 'has-file "0") "1")
       (answer-field data 'file "")))

(define (split-state-split! direction)
  (define data (ask-state "split" (hasheq 'direction direction)))
  (and data (string->number (hash-ref data 'id "0"))))

(define (split-state-close!)
  (answer-ok? (ask-state "close")))

(define (split-state-focus! direction)
  (answer-ok? (ask-state "focus" (hasheq 'direction direction))))

(define (split-state-swap! direction)
  (answer-ok? (ask-state "swap" (hasheq 'direction direction))))

(define (split-state-resize! axis delta)
  (answer-ok? (ask-state "resize"
                         (hasheq 'axis axis
                                 'delta (number->string delta)))))

(define (split-state-flip!)
  (ask-state "flip")
  #t)

(define (split-state-turn!)
  (ask-state "turn")
  #t)

(define (split-state-equalise!)
  (ask-state "equalise")
  #t)
