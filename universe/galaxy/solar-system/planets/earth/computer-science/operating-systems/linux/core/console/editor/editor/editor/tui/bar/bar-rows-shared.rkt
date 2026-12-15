#lang racket/base
(require racket/list
         racket/string
         racket/path
         "../../join/protocol-shared.rkt"
         "../../join/transport-shared.rkt"
         "../../machine/directories-shared.rkt"
         "../../commands/commands-shared.rkt"
         "../../commands/lazy-stub-shared.rkt"
         "../../routes/keymaps-shared.rkt"
         "../float/box-shared.rkt" (only-in "bar-menu-shared.rkt" menu-label-of menu-text)
         "../tabs/tabs-shared.rkt"
         "bar-clock-shared.rkt"
         "bar-git-shared.rkt"
         "bar-state-shared.rkt")


;; One job: the string layout is answered by Rust (tui/bar/bar-rows-shared.rs);
;; this side gathers the names and draws with the answers.
(define (ask-rows action args)
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "bar-rows"
                            'args (hash-set args 'action action))))
  (response-data answer))

(define (layer-keys-line layer width)
  (define names (remove-duplicates (for/list ([b (in-list (keys-of layer))]) (string-append (string-join (map bar-kname (sequence-of (car b))) " ") " " (menu-label-of (cadr b))))))
  (hash-ref (ask-rows "keys-line" (hasheq 'all (string-join names "  ") 'width (number->string width))) 'line ""))

(define (layer-key-rows layer width)
  (define names (remove-duplicates (for/list ([b (in-list (keys-of layer))]) (string-append (string-join (map bar-kname (sequence-of (car b))) " ") " " (menu-label-of (cadr b))))))
  (define rows (hash-ref (ask-rows "key-rows" (hasheq 'names (string-join names "\n") 'width (number->string width))) 'rows ""))
  (if (string=? rows "") '() (string-split rows "\n")))

(define (bar-rows layer short pending g width names)
  (define p (unbox name-prompt))
  (if p
      (list (edge-line "╭" "╮" "name" "" width)
            (body-line (format "name for the new ~a: ~a▏" (car p) (cadr p)) width)
            (body-line (format "return creates   escape cancels   ~a" (cadddr p)) width)
            (rule-line "╰" "╯" width))
      (bar-rows-plain layer short pending g width names)))

(define (center-edge l r text width)
  (hash-ref (ask-rows "center-edge" (hasheq 'l l 'r r 'text text 'width (number->string width))) 'text ""))

(define (git-row g width)
  (define t (with-handlers ([void (lambda (e) "git")]) (git-text g)))
  (body-line (if (string? t) t "git") width))

(define (bar-rows-plain layer short pending g width names)
  (define (has? n) (member n names))
  (define title
    (if (has? "mode")
        (format "~a [~a] · ~a" (mode-label layer) (unbox kind-filter) short)
        "bar"))
  (define shown?
    (or (pair? pending) (unbox menu-pinned)
        (not (member layer (list "visual" "write")))))
  (define middle
    (append (cond
              [(and (has? "keys") shown?)
               (map (lambda (r) (body-line r width))
                    (string-split (menu-text layer pending (max 20 (- width 4))) "\n" #:trim? #f))]
              [else (list (git-row g width))])
            (if (and (has? "save") (unbox unsaved))
                (list (edge-line "├" "┤" "save" "" width) (body-line "unsaved  SPC s saves" width))
                null)))
  (if (null? names)
      null
      (append (list (center-edge "╭" "╮" title width)) middle (list (rule-line "╰" "╯" width)))))

(define (cell-chars name layer g)
  (cond
    [(string=? name "mode") (format "~a ~a" (mode-label layer) (unbox kind-filter))]
    [(string=? name "time") (clock-time)]
    [(string=? name "date") (clock-date)]
    [(string=? name "save") "SAVE"]
    [else (let ([t (assoc layer trigger-of)]) (bar-kname (if t (cdr t) "-")))]))

(define (strip-lines names layer g height docked?)
  (cond
    [(null? names) null]
    [else
     (define n (length names))
     (define budget (max 1 (quotient (- height 2 (sub1 n)) n)))
     (define body
       (append*
        (for/list ([nm (in-list names)] [i (in-naturals)])
          (define chars (string->list (cell-chars nm layer g)))
          (define shown (if (> (length chars) budget) (take chars budget) chars))
          (append (if (zero? i) null (list "├───┤"))
                  (for/list ([c (in-list shown)]) (string-append "│ " (string c) " │"))))))
     (define filler
       (if docked?
           (for/list ([i (in-range (max 0 (- height 2 (length body))))]) "│   │")
           null))
     (append (list "╭───╮") body filler (list "╰───╯"))]))


(provide layer-keys-line bar-rows cell-chars strip-lines)
