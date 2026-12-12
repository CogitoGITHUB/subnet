#lang racket/base
;; widgets.rkt -- widgets that draw straight into a frame's cell buffer.
;; A cell is (cons char sgr-string). CELLS is a vector of rows, each row a
;; vector of cells, the shape compose-frame builds. Nothing here writes to
;; the terminal: frame-diff.rkt sends only the cells that changed.
(require (only-in "../style/style.rkt" style-sgr))
(provide widget-put! widget-fill! widget-dim! widget-text! widget-frame!
         widget-button! widget-dialog! widget-edge!)

(define bold "\e[1m")
(define reverse-video "\e[7m")

(define (widget-put! cells columns rows r c ch style)
  (when (and (>= r 0) (< r rows) (>= c 0) (< c columns))
    (vector-set! (vector-ref cells r) c (cons ch style))))

(define (widget-fill! cells columns rows x y w h style)
  (for* ([r (in-range y (+ y h))] [c (in-range x (+ x w))])
    (widget-put! cells columns rows r c #\space style)))

(define (widget-dim! cells columns rows)
  (define quiet (style-sgr "dim"))
  (for* ([r (in-range rows)] [c (in-range columns)])
    (define cell (vector-ref (vector-ref cells r) c))
    (vector-set! (vector-ref cells r) c (cons (car cell) quiet))))

(define (widget-text! cells columns rows r c text style #:max [limit #f])
  (for ([ch (in-string text)] [i (in-naturals)] #:when (or (not limit) (< i limit)))
    (widget-put! cells columns rows r (+ c i) ch style)))

(define (widget-frame! cells columns rows x y w h title style)
  (define (put! r c ch) (widget-put! cells columns rows r c ch style))
  (put! y x #\╭)
  (put! y (+ x w -1) #\╮)
  (put! (+ y h -1) x #\╰)
  (put! (+ y h -1) (+ x w -1) #\╯)
  (for ([c (in-range (+ x 1) (+ x w -1))])
    (put! y c #\─)
    (put! (+ y h -1) c #\─))
  (for ([r (in-range (+ y 1) (+ y h -1))])
    (put! r x #\│)
    (put! r (+ x w -1) #\│))
  (unless (string=? title "")
    (define chip (string-append "┤ " title " ├"))
    (for ([ch (in-string chip)] [i (in-naturals)] #:when (< (+ 2 i) (- w 1)))
      (widget-put! cells columns rows y (+ x 2 i) ch (string-append style bold)))))

(define (widget-button! cells columns rows r c label focused? style)
  (define text (string-append "[ " label " ]"))
  (widget-text! cells columns rows r c text
                (if focused? (string-append style reverse-video bold) style))
  (string-length text))

(define (widget-dialog! cells columns rows #:title title #:lines lines #:buttons buttons #:focus focus)
  (define ink (style-sgr "text"))
  (define widest (apply max 0 (map string-length lines)))
  (define buttons-width
    (+ (apply + (map (lambda (b) (+ 4 (string-length b))) buttons))
       (* 2 (max 0 (sub1 (length buttons))))))
  (define w (min (max 4 (- columns 2))
                 (max 34 (+ 6 widest) (+ 6 buttons-width) (+ 8 (string-length title)))))
  (define h (min rows (+ 4 (length lines))))
  (define x (quotient (- columns w) 2))
  (define y (quotient (- rows h) 2))
  (when (and (>= columns 12) (>= rows 5))
    (widget-dim! cells columns rows)
    (widget-fill! cells columns rows x y w h "")
    (widget-frame! cells columns rows x y w h title ink)
    (for ([l (in-list lines)] [i (in-naturals)] #:when (< (+ 1 i) (- h 3)))
      (widget-text! cells columns rows (+ y 1 i) (+ x 3) l ink #:max (- w 6)))
    (for/fold ([c (+ x (quotient (- w buttons-width) 2))]) ([b (in-list buttons)] [i (in-naturals)])
      (+ c (widget-button! cells columns rows (- (+ y h) 2) c b (eqv? i focus) ink) 2)))
  (void))

;; widget-edge! draws one edge label line (the text edge-line builds) with
;; styled chips. PUT! is (put! row column cell). Borders keep the text colour,
;; chip text is bold, an open marker is dim, the error count uses the error colour.
(define (widget-edge! put! r c text)
  (define line (style-sgr "text"))
  (define chip (string-append line bold))
  (define quiet (style-sgr "dim"))
  (define alert (style-sgr "error"))
  (define found (regexp-match-positions #rx"errors [0-9]+" text))
  (define err-at (and found (caar found)))
  (for/fold ([in-chip #f]) ([ch (in-string text)] [i (in-naturals)])
    (define closes? (char=? ch #\├))
    (define inside (and in-chip (not closes?)))
    (put! r (+ c i)
          (cons ch (cond [(not inside) line]
                         [(and err-at (>= i err-at)) alert]
                         [(char=? ch #\○) quiet]
                         [else chip])))
    (cond [(char=? ch #\┤) #t]
          [closes? #f]
          [else in-chip]))
  (void))
