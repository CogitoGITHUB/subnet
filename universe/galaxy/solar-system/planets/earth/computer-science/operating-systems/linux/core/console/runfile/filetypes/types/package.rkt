#lang racket/base
;; package.rkt -- one software package for the package manager.
(require "_base.rkt")
(provide the-type)

(define the-type
  (file-type "package" "one software package"
             (list "title" "summary" "description" "identity"
                   "origin" "forge" "stage" "deliver" "proof"
                   "needs" "notes" "comment" "answer")))
