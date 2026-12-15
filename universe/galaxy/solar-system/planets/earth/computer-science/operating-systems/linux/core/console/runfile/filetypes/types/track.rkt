#lang racket/base
;; track.rkt -- the file type "track": a file of ordered references.
;; Why: a track walks marked blocks in order, so it holds a title, a
;; goal and references, grouped in phases when needed.
;; Called by: filetypes.rkt (found by scanning filetypes/types/).
(require "_base.rkt")
(provide the-type)

;; The track type.
(define the-type
  (file-type "track" "a track: a title, a goal and ordered references"
             (list "title" "paragraph" "reference" "group" "comment" "answer" "code" "repeat" "timer")))
