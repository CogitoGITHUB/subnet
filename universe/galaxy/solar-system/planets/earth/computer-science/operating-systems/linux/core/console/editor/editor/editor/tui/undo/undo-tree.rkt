#lang racket/base

;; One job: the undo tree -- the versions of a file as a tree of commits.
;; The Rust hot path builds the tree from git's history, places it in rows
;; and columns, and walks it; this side keeps the hashes and lists the undo
;; view reads and asks for every answer. A tree crosses the wire as a list of
;; entries, so any commit id can be a key.

(require json
         "undo-git.rkt"
         "../../join/hot-path-shared.rkt"
         "../../join/protocol-shared.rkt")

(provide (struct-out undo-node) undo-nodes undo-kids undo-roots undo-order undo-pos undo-rows-count undo-cols-count undo-prefer undo-texts
         undo-older? undo-load-tree! undo-place! undo-layout! undo-parent-of undo-next-of undo-newest)

(struct undo-node (id parent time subject))
(define undo-nodes (make-hash))
(define undo-kids (make-hash))
(define undo-roots (list))
(define undo-order (list))
(define undo-pos (make-hash))
(define undo-rows-count 1)
(define undo-cols-count 1)
(define undo-prefer (make-hash))
(define undo-texts (make-hash))

;; One answer from the hot path, or #f when it refused.
(define (ask-data op args)
  (define answer (ask-hot op args))
  (and (response-ok answer) (response-data answer)))

;; A field of an answer, or the fallback.
(define (answer data key fallback)
  (if data (hash-ref data key fallback) fallback))

;; The versions as the wire carries them: id, parent ("" for none), time, subject.
(define (nodes-text)
  (for/list ([(id n) (in-hash undo-nodes)])
    (list id (or (undo-node-parent n) "") (undo-node-time n) (undo-node-subject n))))

;; The children as the wire carries them: id and its list.
(define (kids-text)
  (for/list ([(id ks) (in-hash undo-kids)])
    (list id ks)))

;; The positions as the wire carries them: id, column, row.
(define (pos-text pos)
  (for/list ([(id p) (in-hash pos)])
    (list id (car p) (cdr p))))

;; Take a hash of positions from an answer into pos.
(define (take-pos! pos text)
  (for ([entry (in-list (string->jsexpr text))])
    (hash-set! pos (car entry) (cons (cadr entry) (caddr entry)))))

(define (undo-older? a b)
  (define data
    (ask-data "undo-tree-older"
              (hasheq 'nodes (jsexpr->string (nodes-text)) 'a a 'b b)))
  (equal? (answer data 'answer "0") "1"))

(define (undo-load-tree! top rel)
  (hash-clear! undo-nodes)
  (hash-clear! undo-kids)
  (hash-clear! undo-texts)
  (hash-clear! undo-prefer)
  (set! undo-roots (list))
  (set! undo-order (list))
  (define revs (undo-git top "rev-list" "--parents" "--topo-order" "run-undo" "--glob=refs/run-undo-old/*" "--" rel))
  (define meta (undo-git top "log" "--format=%H%x09%at%x09%s" "run-undo" "--glob=refs/run-undo-old/*" "--" rel))
  (define data
    (ask-data "undo-tree-load" (hasheq 'revs (or revs "") 'meta (or meta ""))))
  (when data
    (for ([entry (in-list (string->jsexpr (hash-ref data 'nodes "[]")))])
      (define parent (cadr entry))
      (hash-set! undo-nodes (car entry)
                 (undo-node (car entry)
                            (and (not (string=? parent "")) parent)
                            (caddr entry)
                            (cadddr entry))))
    (for ([entry (in-list (string->jsexpr (hash-ref data 'kids "[]")))])
      (hash-set! undo-kids (car entry) (cadr entry)))
    (set! undo-roots (string->jsexpr (hash-ref data 'roots "[]")))
    (set! undo-order (string->jsexpr (hash-ref data 'order "[]")))))

(define (undo-place! pos id col row)
  (define data
    (ask-data "undo-tree-place"
              (hasheq 'pos (jsexpr->string (pos-text pos))
                      'kids (jsexpr->string (kids-text))
                      'id id
                      'col (number->string col)
                      'row (number->string row))))
  (cond
    [(not data) row]
    [else
     (take-pos! pos (hash-ref data 'pos "[]"))
     (string->number (hash-ref data 'last (number->string row)))]))

(define (undo-layout!)
  (define data
    (ask-data "undo-tree-layout"
              (hasheq 'kids (jsexpr->string (kids-text))
                      'roots (jsexpr->string undo-roots))))
  (define pos (make-hash))
  (when data
    (take-pos! pos (hash-ref data 'pos "[]")))
  (set! undo-pos pos)
  (set! undo-rows-count (string->number (answer data 'rows "1")))
  (set! undo-cols-count (string->number (answer data 'cols "1"))))

(define (undo-parent-of id)
  (define data
    (ask-data "undo-tree-parent"
              (hasheq 'nodes (jsexpr->string (nodes-text)) 'id id)))
  (define p (answer data 'id ""))
  (and (not (string=? p "")) p))

(define (undo-next-of id)
  (define data
    (ask-data "undo-tree-next"
              (hasheq 'kids (jsexpr->string (kids-text))
                      'prefer (or (hash-ref undo-prefer id #f) "")
                      'id id)))
  (define n (answer data 'id ""))
  (and (not (string=? n "")) n))

(define (undo-newest)
  (define data
    (ask-data "undo-tree-newest" (hasheq 'order (jsexpr->string undo-order))))
  (define id (answer data 'id ""))
  (and (not (string=? id "")) id))
