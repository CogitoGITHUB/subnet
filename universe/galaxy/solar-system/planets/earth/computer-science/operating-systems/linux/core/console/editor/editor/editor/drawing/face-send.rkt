#lang racket/base

;; One job: send frames to the face, the Rust program that draws the terminal
;; with ratatui. A frame is the cell grid the drawing already builds, as runs
;; of text that share a style; the face diffs it against the last frame, so
;; nothing here writes cursor moves or decides which cells changed.
;;
;; The face owns the terminal output only: this side keeps raw mode, the
;; alternate screen and the keyboard.

(require racket/file
         racket/path
         racket/port
         racket/string
         racket/system
         json
         "../machine/directories-shared.rkt"
         "screen-grid.rkt")

(provide face-start
         face-stop
         face-on?
         face-reset!
         face-send!)

(define process (box #f))
(define to-face (box #f))
(define frames-dir (box #f))

(define (face-bin)
  ;; The face sits next to the hot path: the same build writes both.
  (build-path (path-only (hot-path-bin)) "face"))

(define (face-on?)
  (define want (getenv "CONSOLE_FACE"))
  (and want
       (not (member want (list "" "0" "no" "off")))
       (file-exists? (face-bin))))

(define (face-start)
  (unless (unbox process)
    (define bin (face-bin))
    (when (file-exists? bin)
      (define dir (make-temporary-directory "editor-face-~a"))
      (define path (build-path dir "frames"))
      (cond
        [(and (file-exists? "/usr/bin/mkfifo")
              (system* "/usr/bin/mkfifo" (path->string path)))
         ;; Opened read-write so neither side blocks on the open; closing this
         ;; port closes both ends, so the face reads end of file and exits.
         (define-values (_read to-child) (open-input-output-file path #:exists 'update))
         (define-values (proc _out _in _err)
           (subprocess (current-output-port) #f #f (path->string bin) (path->string path)))
         (set-box! frames-dir dir)
         (set-box! process proc)
         (set-box! to-face to-child)]
        [else (delete-directory/files dir)]))))

(define (face-stop)
  (when (unbox to-face)
    (with-handlers ([void void]) (close-output-port (unbox to-face))))  (when (unbox process)
    (with-handlers ([void void])
      (unless (sync/timeout 0.5 (unbox process))
        (subprocess-kill (unbox process) #t))))
  (when (unbox frames-dir)
    (with-handlers ([void void]) (delete-directory/files (unbox frames-dir))))
  (set-box! to-face #f)
  (set-box! process #f)
  (set-box! frames-dir #f))

(define (face-reset!)
  (define port (unbox to-face))
  (when port
    (display "{\"reset\":true}" port)
    (newline port)
    (flush-output port)))

;; One style string (a chain of SGR sequences) as the parameters a terminal
;; would apply in order: "\e[1m\e[31m" is "1;31". The same few style strings
;; repeat across the whole screen, so each is worked out once.
(define style-params-cache (make-hash))

(define (style-params style)
  (define hit (hash-ref style-params-cache style #f))
  (or hit
      (let ([params
             (string-join
              (regexp-match* #rx"\u001b\\[([0-9;]*)m" style #:match-select cadr)
              ";")])
        (hash-set! style-params-cache style params)
        params)))

;; One row of cells as runs of [text params], dropping the empty right half
;; of a wide character: the face lays the text out by its width. A run's text
;; is collected as characters and made a string once, not appended per cell.
(define (row-runs cells)
  (define runs '())
  (define chars '())
  (define style #f)
  (define (flush!)
    (unless (null? chars)
      (set! runs (cons (list (list->string (reverse chars)) (style-params style)) runs))
      (set! chars '())))
  (for ([cell (in-vector cells)])
    (define ch (car cell))
    (define cell-style (cdr cell))
    (unless (char=? ch #\nul)
      (when (and style (not (eq? cell-style style)) (not (equal? cell-style style)))
        (flush!))
      (set! style cell-style)
      (set! chars (cons ch chars))))
  (flush!)
  (reverse runs))

;; When set (and not 0), send the raw frame text and let the face parse it;
;; otherwise send the grid as runs.
(define (face-text?)
  (define want (getenv "CONSOLE_FACE_TEXT"))
  (and want (not (member want (list "" "0")))))

(define (face-send! text columns rows)
  (face-start)
  (define port (unbox to-face))
  (when port
    (define frame
      (if (face-text?)
          (hasheq 'w columns 'h rows 'text text)
          (let ([grid (make-pane-grid columns rows)])
            (pane-grid-feed! grid text)
            (hasheq 'w columns
                    'h rows
                    'cx (pane-grid-cursor-column grid)
                    'cy (pane-grid-cursor-row grid)
                    'shown (pane-grid-shown grid)
                    'rows (for/list ([row (in-vector (pane-grid-rows grid))])
                            (row-runs row))))))
    (display (jsexpr->string frame) port)
    (newline port)
    (flush-output port)))
