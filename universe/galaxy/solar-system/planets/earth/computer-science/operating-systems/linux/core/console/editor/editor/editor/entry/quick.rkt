#lang racket/base

(provide quick-show
         quick-restore)

(define changed (box #f))

(define (run-stty line)
  (define sh (find-executable-path "sh"))
  (if sh
      (with-handlers ([exn:fail? (lambda (why) "")])
        (let-values ([(proc out in err)
                      (subprocess #f (current-input-port) (quote stdout) sh "-c" line)])
          (let ([text (read-string 200 out)])
            (close-input-port out)
            (subprocess-wait proc)
            (if (eof-object? text) "" text))))
      ""))

;; One job: the frame's text is Rust (entry/quick.rs); this side runs stty,
;; reads the file and writes to the terminal.
(define (ask-quick action args)
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "quick"
                            'args (hash-set args 'action action))))
  (response-data answer))

(define (size-of text)
  (define data (ask-quick "size" (hasheq 'text text)))
  (values (string->number (hash-ref data 'rows "24"))
          (string->number (hash-ref data 'cols "80"))))

(define (head-of file)
  (with-handlers ([exn:fail? (lambda (why) "")])
    (call-with-input-file file
      (lambda (in)
        (let ([text (read-string 20000 in)])
          (if (eof-object? text) "" text))))))

(define (frame lines rows cols name)
  (hash-ref (ask-quick "frame" (hasheq 'lines (string-join lines "\n")
                                       'rows (number->string rows)
                                       'cols (number->string cols)
                                       'name name))
            'text ""))

(require "../bridge/location.rkt"
         racket/string
         "../join/protocol-shared.rkt"
         "../join/transport-shared.rkt"
         "../machine/directories-shared.rkt")

(define (runfile-path)
  (define s (runfile-bin-from (current-directory)))
  (and s (string->path s)))

(define (boxed-lines file cols)
  (with-handlers ([exn:fail? (lambda (why) #f)])
    (define bin (runfile-path))
    (and bin (file-exists? bin)
         (let-values ([(proc out in err) (subprocess #f #f (current-error-port) bin "view" (if (path? file) (path->string file) file) "--width" (number->string cols))])
           (close-output-port in)
           (let ([text (let loop ([acc null]) (let ([b (read-string 4096 out)]) (if (eof-object? b) (apply string-append (reverse acc)) (loop (cons b acc)))))])
             (close-input-port out)
             (subprocess-wait proc)
             (and (zero? (subprocess-status proc)) (not (string=? (regexp-replace* #px"\\s" text "") ""))
                  (regexp-split #rx"\n" text)))))))

(define (quick-show file)
  (when (and (terminal-port? (current-input-port))
             (terminal-port? (current-output-port)))
    (define size (run-stty "stty -echo -icanon; stty size"))
    (set-box! changed #t)
    (plumber-add-flush! (current-plumber) (lambda (handle) (quick-restore)))
    (define-values (rows cols) (size-of size))
    (define lines
      (if file
          (or (and (regexp-match? #rx"[.]run$" (if (path? file) (path->string file) file)) (boxed-lines file cols)) (regexp-split #rx"\n" (head-of file)))
          (list "EDITOR" "" "opening the page")))
    (write-string (frame lines rows cols (or file "RUN editor")))
    (flush-output)))

(define (quick-restore)
  (when (unbox changed)
    (set-box! changed #f)
    (run-stty "stty echo icanon")))