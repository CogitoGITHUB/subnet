#lang racket/base

;; One job: the hunks of a file's Git diff, for the gutter.
;;
;; The diff and its hunk headers are read by the Rust hot path, which answers
;; the hunks as a Racket-readable list. This side keeps what only this process
;; can: the last answer, the file it was for, when it was read, whether a read
;; is running, and the thread that reads.

(require (only-in "../float/box-shared.rkt" paint-ready)
         "../../join/hot-path-shared.rkt"
         "../../join/protocol-shared.rkt")

(define kept (box null))

(define kept-file (box #f))

(define busy (box #f))

(define stamp (box 0))

;; One answer from the hot path, or #f when it refused.
(define (ask-data op args)
  (define answer (ask-hot op args))
  (and (response-ok answer) (response-data answer)))

;; The hunks of a file, read by the hot path: a list of (at end mark).
(define (read-hunks file)
  (define data (ask-data "gutter-hunks" (hasheq 'file file)))
  (if data
      (read (open-input-string (hash-ref data 'hunks "()")))
      null))

(define (gutter-hunks file)
  (if (equal? (unbox kept-file) file) (unbox kept) null))

(define (gutter-refresh-maybe file again)
  (when (and (unbox paint-ready) (not (unbox busy))
             (or (not (equal? (unbox kept-file) file))
                 (>= (- (current-seconds) (unbox stamp)) 15)))
    (set-box! busy #t)
    (set-box! stamp (current-seconds))
    (thread
     (lambda ()
       (define hunks
         (with-handlers ([(lambda (e) #t) (lambda (e) null)])
           (read-hunks file)))
       (define changed? (not (and (equal? (unbox kept-file) file) (equal? hunks (unbox kept)))))
       (set-box! kept hunks)
       (set-box! kept-file file)
       (set-box! busy #f)
       (when changed? (again))))))

(define (gutter-stale!) (set-box! stamp 1))

(provide gutter-stale! gutter-hunks gutter-refresh-maybe)
