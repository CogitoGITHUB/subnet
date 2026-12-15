#lang racket/base

;; One job: the Racket side of the error seam. An err keeps what kind of
;; error it is, who reported it, where it happened, what went wrong and what
;; to do about it; exn:fail:editor wraps one as a Racket exception, named by
;; the err's "what". The hot path keeps the same record in Rust
;; (errors/err-shared.rs) for its own use, and the two keep the same parts.

(struct err (kind who where what what-to-do) #:transparent)

(struct exn:fail:editor exn:fail (err) #:transparent)

(provide err
         exn:fail:editor
         exn:fail:editor?
         exn:fail:editor-err
         err-kind
         err-who
         err-where
         err-what
         err-what-to-do)
