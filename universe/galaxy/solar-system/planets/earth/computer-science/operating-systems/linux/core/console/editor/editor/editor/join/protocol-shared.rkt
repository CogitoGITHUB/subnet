#lang racket/base

;; One job: one line of the wire between the meaning side and the hot path.
;; The structs stay here, where callers match on them, and so do the ports;
;; the Rust side writes and reads the text that goes on them.

(require json
         racket/file
         racket/port
         "../machine/directories-shared.rkt")

(struct request (op args) #:transparent)

(struct response (ok data) #:transparent)

;; ask-rust sends one request to the hot path without this module's own wire
;; functions: the bootstrap line is plain JSON, so the protocol cannot ask
;; itself how to speak.
(define (ask-rust op args)
  (define work (make-temporary-directory "run-protocol-~a"))
  (dynamic-wind
    void
    (lambda ()
      (define request-path (build-path work "request.jsonl"))
      (define answer-path (build-path work "answer.jsonl"))
      (define voice-path (build-path work "voice.log"))
      (call-with-output-file request-path #:exists 'truncate
        (lambda (port)
          (displayln (jsexpr->string (hasheq 'op op 'args args)) port)))
      (define exit-code
        (let-values ([(sub stdout-in stdin-out voice-or-false)
                      (subprocess (open-output-file answer-path #:exists 'truncate)
                                  (open-input-file request-path)
                                  (open-output-file voice-path #:exists 'truncate)
                                  (hot-path-bin)
                                  request-path
                                  answer-path)])
          (subprocess-wait sub)))
      (define answer
        (and (file-exists? answer-path)
             (call-with-input-file answer-path
               (lambda (port)
                 (define line (read-line port 'any))
                 (and (not (eof-object? line)) (string->jsexpr line))))))
      (unless answer
        (error 'protocol-refused
               "the hot path gave no answer (exit ~a): ~a"
               exit-code
               (if (file-exists? voice-path) (file->string voice-path) "")))
      answer)
    (lambda () (delete-directory/files work))))

(define (rust-data op args)
  (define answer (ask-rust op args))
  (define data (hash-ref answer 'data (hasheq)))
  (unless (hash-ref answer 'ok #f)
    (error 'protocol-refused
           (hash-ref data 'what "the hot path refused the line")))
  data)

(define (rust-text op args)
  (hash-ref (rust-data op args) 'text ""))

(define (write-text port text)
  (displayln text port)
  (flush-output port))

(define (write-message port value)
  (write-text port
              (rust-text "protocol-message"
                         (hasheq 'value (jsexpr->string value)))))

(define (write-request port op args)
  (write-text port
              (rust-text "protocol-request"
                         (hasheq 'op op 'args (jsexpr->string args)))))

(define (read-request port)
  (define line (read-line port 'any))
  (cond
    [(eof-object? line) #f]
    [else
     (define data (rust-data "protocol-read-request" (hasheq 'line line)))
     (request (string->jsexpr (hash-ref data 'op "null"))
              (string->jsexpr (hash-ref data 'args "{}")))]))

(define (write-response port ok data)
  (write-text port
              (rust-text "protocol-response"
                         (hasheq 'ok (if ok "1" "0")
                                 'data (jsexpr->string data)))))

(define (read-response port)
  (define line (read-line port 'any))
  (cond
    [(eof-object? line) #f]
    [else
     (define data (rust-data "protocol-read-response" (hasheq 'line line)))
     (response (equal? (hash-ref data 'ok "0") "1")
               (string->jsexpr (hash-ref data 'data "false")))]))

(provide request
         response
         request-op
         request-args
         response-ok
         response-data
         write-request
         read-request
         write-response
         read-response
         write-message)
