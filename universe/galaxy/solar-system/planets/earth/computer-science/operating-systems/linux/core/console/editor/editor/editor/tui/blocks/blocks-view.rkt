#lang racket/base

(require racket/list racket/string "../../join/protocol-shared.rkt" "../../join/transport-shared.rkt" "../../machine/directories-shared.rkt" "../../commands/commands-shared.rkt" "../../machine/terminal.rkt" "../../bridge/document-shared.rkt" "../../bridge/host-shared.rkt" "../float/pins.rkt" "blocks-kind.rkt" "blockview.rkt" "blocks-text.rkt")

(require (only-in "../style/style.rkt" style-sgr))
(provide block-overlay auto-pins)

(define (blockview-view-overlay-base session height got lines ranges target)
  (define range (and target (hash-ref ranges (block-start target))))
  (and range
       (let* ([focus? (and (getenv "CONSOLE_FOCUS_COLOURS") #t)]
              [multi (blockview-multi-lit session got ranges)]
              [flags (hash-ref (ask-view "lit" (hasheq 'from (number->string (car range))
                                                       'to (number->string (cdr range))
                                                       'count (number->string (length lines))
                                                       'multi (string-join (for/list ([r multi]) (format "~a\t~a" (car r) (cdr r))) "\n")))
                                'flags "")])
         (list (for/list ([l (in-list lines)] [i (in-naturals)] [flag (in-string flags)])
                 (define lit? (char=? flag #\1))
                 (cond
                   [(and focus? (not lit?)) (blockview-kind-line got target range i)]
                   [lit? (string-append (style-sgr "text") l "\u001b[0m")]
                   [else (string-append (style-sgr "dim") (blockview-plain l) "\u001b[0m")]))
               (the-point session)
               (blockview-place (add1 (car range)) (add1 (cdr range)) (max 1 (- height 1)))))))

(define (blockview-view-overlay session raw width height got)
  (define lines (drawn-lines session raw width))
  (define ranges (blockview-ranges got lines))
  (define bl (page-blocks got))
  (define target (blockview-target bl (the-point session) ranges))
  (set-box! cur-start (and target (block-start target)))
  (when (pair? bl) (set-box! first-start (block-start (car bl))))
  (define r (blockview-view-overlay-float session height got
                                         (blockview-view-overlay-base session height got lines ranges target)))
  (define focus? (and (getenv "CONSOLE_FOCUS_COLOURS") #t))
  (define out
    (cond
      [(and r (pair? (pins-now)))
       (define ls0 (list->vector (car r)))
       (define lv (list->vector lines))
       (define plain-cache (make-vector (vector-length lv) #f))
       (define (plain-at idx)
         (or (vector-ref plain-cache idx)
             (let ([p (blockview-plain (vector-ref lv idx))])
               (vector-set! plain-cache idx p)
               p)))
       (define top (caddr r))
       (define visible (max 1 (- height 1)))
       (define lo (- top 1))
       (define hi (+ lo visible -1))
       (define v (make-vector (max (vector-length ls0) (+ hi 1)) ""))
       (for ([i (in-range (vector-length ls0))]) (vector-set! v i (vector-ref ls0 i)))
       (let loop ([all (pins-now)] [i 0] [to 0] [bo 0])
         (unless (null? all)
           (define p (car all))
           (define rng (hash-ref ranges (car p) #f))
           (define shown? (and rng (not (caddr p)) (or (not focus?) (cadddr p)) (not (and (equal? (car p) (unbox first-start)) (pair? (unbox title-rows))))))
           (define k (if rng (+ (- (cdr rng) (car rng)) 1) 0))
           (define inside? (and rng (>= (car rng) lo) (<= (cdr rng) hi)))
           (cond
             [(and shown? (or (= (length p) 5) (not inside?)) (<= (+ to bo k) visible))
              (define top? (equal? (cadr p) "top"))
              (define start (if top? (+ lo to) (+ (- hi bo k) 1)))
              (define colour (if (= i (unbox pin-sel)) (style-sgr "text") (style-sgr "dim")))
              (for ([j (in-range k)])
                (define idx (+ (car rng) j))
                (vector-set! v (+ start j) (if (< idx (vector-length lv)) (string-append colour (plain-at idx) "\u001b[0m") "")))
              (loop (cdr all) (add1 i) (if top? (+ to k) to) (if top? bo (+ bo k)))]
             [else (loop (cdr all) (add1 i) to bo)])))
       (vector->list v)]
      [r (car r)]
      [else #f]))
  (and out
       (list (string-join out "\n") (cadr r) (caddr r))))

(require (only-in "../bar/bar-state-shared.rkt" title-rows))

(define (blockview-view-overlay-float session height got base)
  (define rng (unbox lit-range))
  (cond
    [(and base (unbox free-block) rng)
     (define ls (list->vector (car base)))
     (define n (vector-length ls))
     (define visible (max 1 (- height 1)))
     (define top (max 1 (min (caddr base) (max 1 n))))
     (set-box! top-line top)
     (define from (car rng))
     (define to (cdr rng))
     (define k (+ (- to from) 1))
     (define v (make-vector (max n (+ top visible)) ""))
     (for ([i (in-range n)]) (vector-set! v i (vector-ref ls i)))
     (define start
       (cond [(>= k visible) #f]
             [(< to top) (- top 1)]
             [(> from (+ top visible -1)) (+ (- top 1) (- visible k))]
             [else #f]))
     (when start
       (for ([j (in-range k)])
         (vector-set! v (+ start j) (if (< (+ (- from 1) j) n) (vector-ref ls (+ (- from 1) j)) ""))))
     (list (vector->list v) (cadr base) top)]
    [else base]))

(define (blockview-edit-overlay session raw width height got)
  (define start (unbox edit-start))
  (define b
    (for/first ([x (in-list (page-blocks got))] #:when (= (block-start x) start))
      x))
  (define lines (drawn-lines session raw width))
  (define range (and b (hash-ref (blockview-ranges got lines) start #f)))
  (cond
    [(not range)
     (set-box! edit-start #f)
     #f]
    [else
     (define bs (string->bytes/utf-8 raw))
     (define end (min (block-end b) (bytes-length bs)))
     (define edge (blockview-prefix (block-depth b)))
     (define before (take lines (car range)))
     (define after (drop lines (min (length lines) (add1 (cdr range)))))
     (define wb (max 12 (- (string-length (blockview-plain (list-ref lines (car range)))) (* 4 (block-depth b)))))
     (define tail (apply string-append (for/list ([i (in-range (block-depth b))]) " │")))
     (define cw wb)
     (define rel (max 0 (min (- (the-point session) start) (- end start))))
     (define text-lines
       (string-split (bytes->string/utf-8 (subbytes bs start end) #\?) "\n" #:trim? #f))
     (define k
       (min (sub1 (length text-lines))
            (for/sum ([c (in-bytes (subbytes bs start (+ start rel)))]) (if (= c 10) 1 0))))
     (define line-start
       (let loop ([i (+ start rel)])
         (if (or (<= i start) (= (bytes-ref bs (sub1 i)) 10)) (max i start) (loop (sub1 i)))))
     (define col
       (string-length (bytes->string/utf-8 (subbytes bs line-start (+ start rel)) #\?)))
     (define parts (for/list ([l (in-list text-lines)]) (blockview-chunks l cw)))
     (define shown
       (for*/list ([(l ps) (in-parallel text-lines parts)] [p (in-list ps)])
         (string-append edge (blockview-pad (substring l (car p) (cdr p)) cw) tail)))
     (define mine (list-ref parts k))
     (define ci
       (or (for/first ([p (in-list mine)] [n (in-naturals)]
                       #:when (or (< col (cdr p)) (eq? p (last mine))))
             n)
           0))
     (define before-count
       (for/sum ([ps (in-list parts)] [n (in-range k)]) (length ps)))
     (define idx (+ before-count ci))
     (define cp (list-ref mine ci))
     (define cur (list-ref text-lines k))
     (define head-bytes
       (for/sum ([l (in-list before)]) (add1 (bytes-length (string->bytes/utf-8 l)))))
     (define pre-bytes
       (for/sum ([x (in-list (take shown idx))])
         (add1 (bytes-length (string->bytes/utf-8 x)))))
     (define at-bytes
       (+ (bytes-length (string->bytes/utf-8 edge))
          (bytes-length
           (string->bytes/utf-8
            (substring cur (car cp) (max (car cp) (min col (string-length cur))))))))
     (define row (+ (length before) 1 idx))
     (list (string-join (append before shown after) "\n")
           (+ head-bytes pre-bytes at-bytes)
           (blockview-follow row row (max 1 (- height 1))))]))

;; One job: the focus numbers are Rust (tui/blocks/blocks-view.rs); this side
;; keeps the session and the overlay strings.
(define (ask-view action args)
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "blocks-view"
                            'args (hash-set args 'action action))))
  (response-data answer))

(define (blockview-focus-pad range height res)
  (define data (ask-view "focus-pad" (hasheq 'from (number->string (car range))
                                             'to (number->string (cdr range))
                                             'height (number->string height)
                                             'text (car res)
                                             'at (number->string (cadr res))
                                             'top (number->string (caddr res)))))
  (list (hash-ref data 'text "")
        (string->number (hash-ref data 'at "0"))
        (string->number (hash-ref data 'top "0"))))
(define (blockview-focus-top r range height)
  (hash-ref (ask-view "focus-top" (hasheq 'from (number->string (car range))
                                          'to (number->string (cdr range))
                                          'height (number->string height)
                                          'top (number->string (caddr r))))
            'top 0))
(define (block-overlay session raw width height)
  (define r0 (block-overlay-base session raw width height))
  (define pg (and (not r0) (getenv "CONSOLE_FOCUS_COLOURS") (string=? (the-layer session) "write") (page-of (session-file session) (session-journal session))))
  (define r (or r0 (and pg (page? pg) (blockview-view-overlay session raw width height pg))))
  (define got (and r (getenv "CONSOLE_FOCUS_COLOURS") (string=? (the-layer session) "write") (unbox edit-start) (page-of (session-file session) (session-journal session))))
  (cond
    [(and got (page? got))
     (define lines (drawn-lines session raw width))
     (define range (hash-ref (blockview-ranges got lines) (unbox edit-start) #f))
     (cond
       [range
        (define out (string-split (car r) "\n" #:trim? #f))
        (define nb (car range))
        (define na (max 0 (- (length lines) (cdr range) 1)))
        (define total (length out))
        (define lost (for/sum ([l (in-list out)] [i (in-range nb)]) (bytes-length (string->bytes/utf-8 l))))
        (blockview-focus-pad range height (list (string-join (for/list ([l (in-list out)] [i (in-naturals)]) (if (or (< i nb) (>= i (- total na))) "" l)) "\n")
              (- (cadr r) lost)
              (blockview-focus-top r range height)))]
       [else r])]
    [else r]))

(define (block-overlay-base session raw width height)
  (define got (page-of (session-file session) (session-journal session)))
  (define writing? (string=? (the-layer session) "write"))
  (unless writing? (set-box! edit-start #f) (set-box! edit-mode "raw"))
  (cond
    [(not (page? got))
     (set-box! edit-start #f)
     #f]
    [(and writing? (unbox edit-start))
       (if (string=? (unbox edit-mode) "text")
           (blockview-text-overlay session raw width height got)
           (blockview-edit-overlay session raw width height got))]
    [writing? #f]
    [else (blockview-view-overlay session raw width height got)]))


(define (auto-pins session raw bl)
  (define manual (pins-now))
  (define lines (list->vector (string-split raw "\n" #:trim? #f)))
  (define now (if (unbox read-mode) "read" "write"))
  (define (words b)
    (define n (block-start-line b))
    (or (for/first ([i (in-range n (min (vector-length lines) (+ n 3)))]
                    #:when (let ([ws (string-split (vector-ref lines i))])
                             (and (pair? ws) (member (car ws) (list "top" "bottom")))))
          (string-split (vector-ref lines i)))
        (list "top")))
  (define (mode-of ws)
    (if (and (pair? (cdr ws)) (member (cadr ws) (list "read" "write")))
        (cadr ws)
        "both"))
  (define mine
    (for/list ([b (in-list bl)]
               #:when (and (string=? (block-name b) "pin")
                           (not (ormap (lambda (p) (equal? (car p) (block-start b))) manual))
                           (member (mode-of (words b)) (list "both" now))))
      (cons b (words b))))
  (define (make e) (list (block-start (car e)) (cadr e) #f #t (quote auto)))
  (append (map make (filter (lambda (e) (string=? (mode-of (cdr e)) "both")) mine))
          (map make (filter (lambda (e) (not (string=? (mode-of (cdr e)) "both"))) mine))
          manual))
