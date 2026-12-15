#lang racket/base

(require racket/list racket/string "../../bridge/document-shared.rkt" "../../bridge/host-shared.rkt"
         "../../join/protocol-shared.rkt" "../../join/transport-shared.rkt" "../../machine/directories-shared.rkt")

(provide hide-hook blockview-plain (struct-out blockview-box) blockview-prefix blockview-end blockview-boxes blockview-kids blockview-seen blockview-assign blockview-ranges blockview-drawn blockview-inside blockview-target blockview-parent)

(define hide-hook (box (lambda (b) #f)))

(define (blockview-plain line)
  (regexp-replace* #px"\u001b\\[[0-9;]*m" line ""))

(struct blockview-box (from to kids))

(define (blockview-prefix depth)
  (apply string-append (for/list ([i (in-range depth)]) "│ ")))

(define (blockview-end lines from limit close-rx label-rx)
  (let loop ([j (add1 from)] [labelled? #f])
    (cond
      [(>= j limit) #f]
      [(regexp-match? close-rx (vector-ref lines j))
       (if (and (not labelled?) (regexp-match? label-rx (vector-ref lines j)))
           (loop (add1 j) #t)
           j)]
      [else (loop (add1 j) labelled?)])))

(define (blockview-boxes lines from limit depth)
  (define prefix (regexp-quote (blockview-prefix depth)))
  (define top-rx (regexp (string-append "^" prefix "╭─")))
  (define close-rx (regexp (string-append "^" prefix "╰")))
  (define label-rx (regexp (string-append "^" prefix "╰─┤? ")))
  (let loop ([i from] [out null])
    (cond
      [(>= i limit) (reverse out)]
      [(regexp-match? top-rx (vector-ref lines i))
       (define end (blockview-end lines i limit close-rx label-rx))
       (if end
           (loop (add1 end)
                 (cons (blockview-box i end (blockview-boxes lines (add1 i) end (add1 depth))) out))
           (loop (add1 i) out))]
      [else (loop (add1 i) out)])))

(define (blockview-kids blocks b)
  (filter (lambda (k)
            (and (= (block-depth k) (add1 (block-depth b)))
                 (>= (block-start k) (block-start b))
                 (<= (block-end k) (block-end b))))
          blocks))

(define (blockview-seen blocks b)
  (define kids
    (filter (lambda (k) (not ((unbox hide-hook) k))) (blockview-kids blocks b)))
  (if (and (string=? (block-name b) "chapter")
           (pair? kids)
           (string=? (block-name (car kids)) "title"))
      (cdr kids)
      kids))

(define (blockview-assign blocks wanted boxes ranges)
  (if (= (length wanted) (length boxes))
      (for/fold ([found ranges]) ([b (in-list wanted)] [bx (in-list boxes)])
        (define next
          (hash-set found (block-start b) (cons (blockview-box-from bx) (blockview-box-to bx))))
        (if (pair? (blockview-box-kids bx))
            (blockview-assign blocks (blockview-seen blocks b) (blockview-box-kids bx) next)
            next))
      ranges))

(define (blockview-ranges got lines)
  (define data
    (ask-rows "ranges" (hasheq 'blocks (rows-of (page-blocks got))
                              'lines (string-join lines "\n"))))
  (for/hash ([line (in-list (string-split (hash-ref data 'ranges "") "\n"))]
             #:unless (string=? line ""))
    (define parts (string-split line "\t"))
    (values (string->number (car parts))
            (cons (string->number (cadr parts)) (string->number (caddr parts))))))

(define (ask-rows action args)
  (define answer
    (call-over-wire (hot-path-bin) '()
                    (hasheq 'op "blockview-rows"
                            'args (hash-set args 'action action))))
  (response-data answer))

(define (rows-of blocks)
  (string-join
   (for/list ([b (in-list blocks)])
     (format "~a\t~a\t~a\t~a\t~a"
             (block-name b) (block-depth b) (block-start b) (block-end b)
             (if ((unbox hide-hook) b) "1" "0")))
   "\n"))

(define (block-of-index blocks text)
  (and (not (string=? text "")) (list-ref blocks (string->number text))))

(define (blockview-drawn blocks)
  (define data (ask-rows "drawn" (hasheq 'blocks (rows-of blocks))))
  (for/list ([i (in-list (string-split (hash-ref data 'indices "") "\n"))]
             #:unless (string=? i ""))
    (list-ref blocks (string->number i))))

(define (blockview-inside blocks point)
  (define data (ask-rows "inside" (hasheq 'blocks (rows-of blocks)
                                         'point (number->string point))))
  (block-of-index blocks (hash-ref data 'index "")))

(define (blockview-target blocks point ranges)
  (define starts
    (for/list ([b (in-list blocks)] #:when (hash-has-key? ranges (block-start b)))
      (block-start b)))
  (define data (ask-rows "target" (hasheq 'blocks (rows-of blocks)
                                          'point (number->string point)
                                          'starts (string-join (map number->string starts) "\n"))))
  (define start (hash-ref data 'start ""))
  (and (not (string=? start ""))
       (for/first ([b (in-list blocks)] #:when (= (block-start b) (string->number start))) b)))

(define (blockview-parent blocks b)
  (define index
    (for/first ([b* (in-list blocks)] [i (in-naturals)] #:when (eq? b* b)) i))
  (if (not index)
      #f
      (let ([data (ask-rows "parent" (hasheq 'blocks (rows-of blocks)
                                            'index (number->string index)))])
        (block-of-index blocks (hash-ref data 'index "")))))
