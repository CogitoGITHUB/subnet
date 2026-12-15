#lang racket/base

(require racket/lazy-require racket/list racket/string racket/file racket/path racket/system (only-in racket/port port->string)
         (prefix-in mux: (file "../../console/screen/multiplexer/entry/mux.rkt"))
         (prefix-in state: (file "../package-manager/src/entry/dispatch.rkt"))
         (prefix-in pin: (file "../package-manager/src/store/local-source-pin.rkt"))
         (prefix-in addr: (file "../package-manager/src/store/content-address.rkt"))
         (only-in (file "../../console/editor/editor/editor/tui/float/shadow.rkt")))

(lazy-require
 [(file "../../console/editor/editor/editor/entry/quick.rkt") ([quick-show quick-show])]
 [(file "../../console/editor/editor/editor/entry/lean.rkt") ([lean-edit lean-edit])]
 [(file "../../console/editor/editor/editor/entry/cli-full.rkt") ([main full-main])]
 [(file "../../console/editor/editor/editor/entry/update/update.rkt") ([run update-run])])

(with-handlers ([exn:fail? void])
  (file-stream-buffer-mode (current-output-port) 'line))

(define (find-root)
  (define named (getenv "CONSOLE_SOURCE_ROOT"))
  (if (and named (not (string=? named "")))
      (path->complete-path named)
      (let loop ([at (simplify-path (current-directory))])
        (define up (simplify-path (build-path at "..")))
        (cond [(directory-exists? (build-path at "state" "manifests")) at]
              [(equal? at up) (saved-root)]
              [else (loop up)]))))

(define (saved-root)
  (define f (build-path (find-system-path (quote home-dir)) ".local" "state" "console" "root"))
  (define s (and (file-exists? f) (string-trim (file->string f))))
  (and s (directory-exists? s) (string->path s)))

(define (data-home)
  (define named (getenv "XDG_DATA_HOME"))
  (if (and named (not (string=? named "")))
      (path->complete-path named)
      (build-path (find-system-path (quote home-dir)) ".local" "share")))

(define (prefix-dir)
  (build-path (data-home) "state" "prefix"))

(define (racket-bin)
  (define named (getenv "CONSOLE_RACKET_BIN"))
  (if (and named (not (string=? named "")))
      named
      (path->string (build-path (find-system-path (quote home-dir)) "opt" "racket-full" "bin" "racket"))))

(define (state-cli root)
  (define named (getenv "CONSOLE_PM_CLI"))
  (if (and named (not (string=? named "")))
      (path->complete-path named)
      (build-path root "state" "package-manager" "src" "entry" "cli.rkt")))

(require "../package-manager/src/spec/run-file.rkt")

(define (spec-path root name)
  (define (at ext)
    (build-path root "state" "manifests" (string-append name ext)))
  (if (file-exists? (at ".run")) (at ".run") (at ".rktd")))

(define (src-root root leaf)
  (if (regexp-match? #rx"^(runpm|console-entry)[.]run$"
                     (path->string leaf))
      (simplify-path (build-path root 'up) #f)
      root))

(define (copy-spec root file tmp)
  (copy-spec-text root file tmp)
  (define-values (base name must) (split-path file))
  (define out (build-path tmp name))
  (define src (trim-slash (src-root root name)))
  (display-to-file
   (regexp-replace
    #px"(?m:^([ \t]*)local [.][ \t]*$)"
    (file->string out)
    (lambda (all ind) (string-append ind "local " src)))
   out #:exists (quote truncate)))

(define (copy-spec-text root file tmp)
  (define-values (base name must) (split-path file))
  (define src (string-append "(local \"" (trim-slash (src-root root name)) "\""))
  (display-to-file
   (regexp-replace #px"[(]local \"[^\"]*\""
                   (file->string file)
                   (regexp-replace-quote src))
   (build-path tmp name)
   #:exists (quote truncate)))

(define (manifest-names root)
  (define dir (build-path root "state" "manifests"))
  (sort (for/list ([f (in-list (directory-list dir))]
                   #:when (spec-file-name? f))
          (regexp-replace #rx"[.](rktd|run)$" (path->string f) ""))
        string<?))

(define (package-state name)
  (define cur (build-path (prefix-dir) name "current"))
  (cond [(link-exists? cur)
         (let ([leaf (file-name-from-path (resolve-path cur))])
           (if leaf (path->string leaf) "installed"))]
        [(directory-exists? cur) "installed"]
        [else "not installed"]))

(define (do-status root)
  (for ([n (in-list (manifest-names root))])
    (printf "~a  ~a\n" n (package-state n)))
  0)

(define (do-apply-all root)
  (define cli (state-cli root))
  (cond [(not (file-exists? cli))
         (displayln "package manager not found: set CONSOLE_PM_CLI")
         1]
        [else
         (system*/exit-code (racket-bin)
                            (path->string cli)
                            "apply"
                            (path->string (build-path root "state" "manifests"))
                            "--confirm")]))

(define (run-editor args)
  (define edit? (and (pair? args) (string=? (car args) "edit")))
  (define tool? (and (pair? args) (member (car args) (list "update" "test" "docs" "trace" "record" "record-module")) #t))
  (when (or (not (getenv "RUNFILE_BIN"))
          (string=? (getenv "RUNFILE_BIN") ""))
      (let ([runfile-bin
             (build-path (prefix-dir) "runfile"
                         "current" "bin" "runfile")])
        (when (file-exists? runfile-bin)
          (putenv "RUNFILE_BIN"
                  (path->string runfile-bin)))))

    (when edit?
    (quick-show (and (pair? (cdr args)) (cadr args))))
  (cond [tool? (update-run args)]
        [(and edit? (terminal-port? (current-input-port)))
         (lean-edit (cdr args))
         0]
        [else
         (parameterize ([current-command-line-arguments (list->vector args)])
           (full-main))
         0]))

(define (run-embedded args)
  (define verb (car args))
  (define rest (cdr args))
  (cond [(equal? verb "edit") (run-editor args)]
        [(equal? verb "editor") (run-editor rest)]
        [(equal? verb "screen") (mux:run-multiplexer) 0]
        [else (state:run-cli (list->vector rest))]))

(define (link-target name)
  (define cur (build-path (prefix-dir) name "current"))
  (and (link-exists? cur) (resolve-path cur)))

(define (flip-link! name target)
  (define cur (build-path (prefix-dir) name "current"))
  (define tmp (build-path (prefix-dir) name "current-dev-tmp"))
  (when (link-exists? tmp) (delete-file tmp))
  (make-file-or-directory-link target tmp)
  (rename-file-or-directory tmp cur #t))

(define (run-quiet seconds exe . args)
  (define-values (sp out in err) (apply subprocess #f #f #f exe args))
  (close-output-port in)
  (define done (sync/timeout seconds sp))
  (cond [done (let ([code (subprocess-status sp)])
                (close-input-port out)
                (close-input-port err)
                code)]
        [else (subprocess-kill sp #t) 124]))

(define (package-healthy? name)
  (define bin (build-path (prefix-dir) name "current" "bin"))
  (define files (if (directory-exists? bin) (directory-list bin) (list)))
  (and (pair? files)
       (andmap (lambda (f) (memq (quote execute) (file-or-directory-permissions (build-path bin f)))) files)
       (or (not (equal? name "console"))
           (= 0 (run-quiet 60 (path->string (build-path bin "console")) "--version")))))

(define (do-dev root names)
  (define wanted (if (null? names) (list "console") names))
  (define known (manifest-names root))
  (cond
    [(not (andmap (lambda (n) (member n known)) wanted))
     (displayln "dev: unknown package name; console-entry status lists the names")
     1]
    [else
     (define before (for/list ([n (in-list wanted)]) (cons n (link-target n))))
     (define tmp (make-temporary-file "console-dev-~a" (quote directory)))
     (for ([n (in-list wanted)])
       (copy-spec root (spec-path root n) tmp))
     (printf "dev: building ~a, this can take minutes\n" (string-join wanted " "))
     (define nice (find-executable-path "nice"))
     (define rc
       (if nice
           (system*/exit-code nice "-n" "0" (racket-bin) (path->string (state-cli root)) "apply" (path->string tmp) "--confirm")
           (system*/exit-code (racket-bin) (path->string (state-cli root)) "apply" (path->string tmp) "--confirm")))
     (delete-directory/files tmp)
     (define bad (if (= rc 0) (filter (lambda (n) (not (package-healthy? n))) wanted) wanted))
     (cond
       [(null? bad)
        (for ([n (in-list wanted)]) (printf "dev: ~a is good: ~a\n" n (package-state n)))
        0]
       [else
        (printf "dev: FAILED for ~a (state exit ~a)\n" (string-join bad " ") rc)
        (for ([p (in-list before)] #:when (member (car p) bad))
          (cond [(not (cdr p)) (printf "dev: ~a had no earlier version, nothing to return to\n" (car p))]
                [(directory-exists? (cdr p))
                 (flip-link! (car p) (cdr p))
                 (printf "dev: ~a returned to the last good version ~a\n" (car p) (package-state (car p)))]
                [else (printf "dev: ~a last good version is gone from the store: ~a\n" (car p) (cdr p))]))
        1])]))

(define (do-live-one root name)
  (define spec-file (spec-path root name))
  (cond
    [(not (file-exists? spec-file))
     (printf "live: unknown package name ~a\n" name)
     1]
    [(git-commit root name)
     (printf "live: ~a is a git package, use i\n" name)
     1]
    [else
     (define spec (call-with-spec spec-file read))
     (define src (bytes->path (string->bytes/utf-8 (cadr (cadr (assq (quote source) (cdr spec)))))))
     (define steps (cdr (cadr (assq (quote build) (cdr spec)))))
     (define cargo-step
       (for/first ([s (in-list steps)]
                   #:when (and (pair? s) (eq? (car s) (quote run)) (>= (length s) 3)
                               (list? (list-ref s 2)) (member "cargo" (list-ref s 2))))
         s))
     (define argv (and cargo-step (list-ref cargo-step 2)))
     (define td-tail (and argv (member "--target-dir" argv)))
     (cond
       [(not cargo-step) (do-live-racket spec name src)]
       [(not (and td-tail (pair? (cdr td-tail))))
        (printf "live: ~a has no cargo build with --target-dir, use console-entry dev ~a\n" name name)
        1]
       [else
        (define td-name (cadr td-tail))
        (define target (build-path (find-system-path (quote home-dir)) ".local" "share" "state" "cache" name td-name))
        (make-directory* target)
        (define live-argv
          (let loop ([l argv])
            (cond [(null? l) l]
                  [(and (equal? (car l) "--target-dir") (pair? (cdr l)))
                   (list* (car l) (path->string target) (loop (cddr l)))]
                  [else (cons (car l) (loop (cdr l)))])))
        (putenv "RUSTC_WRAPPER" "")
        (printf "live: building ~a in its source folder, target ~a\n" name (path->string target))
        (putenv "PATH" (string-append (getenv "HOME") "/.cargo/bin:" (or (getenv "PATH") "")))
        (define exe (find-executable-path (car live-argv)))
        (define rc
          (if exe
              (parameterize ([current-directory src])
                (apply system*/exit-code exe (cdr live-argv)))
              127))
        (define installs (cdr (cadr (assq (quote install) (cdr spec)))))
        (define pairs
          (for/list ([b (in-list installs)] #:when (and (pair? b) (eq? (car b) (quote bin))))
            (cons (if (and (> (string-length (cadr b)) (string-length td-name)) (string=? (substring (cadr b) 0 (string-length td-name)) td-name)) (build-path target (substring (cadr b) (add1 (string-length td-name)))) (build-path src (cadr b))) (caddr b))))
        (cond
          [(not (= rc 0))
           (printf "live: build failed for ~a (exit ~a), the installed version is untouched\n" name rc)
           1]
          [(not (ormap (lambda (p) (file-exists? (car p))) pairs))
           (printf "live: build finished but a binary is missing, the installed version is untouched\n")
           1]
          [else
           (define live (build-path (prefix-dir) name "live"))
           (for ([p (in-list pairs)] #:when (file-exists? (car p)))
             (define link (build-path live (cdr p)))
             (define-values (base file-name must-be-dir) (split-path link))
             (make-directory* base)
             (when (link-exists? link) (delete-file link))
             (make-file-or-directory-link (car p) link)) (for ([b (in-list installs)] #:when (and (pair? b) (eq? (car b) (quote copy-tree)))) (define tl (build-path live (caddr b))) (when (or (link-exists? tl) (file-exists? tl)) (delete-file tl)) (make-file-or-directory-link (build-path src (cadr b)) tl))
           (flip-link! name live)
           (printf "live: ~a runs from the live build; console-entry dev ~a on exit makes the full build\n" name name)
           0])])]))

(define (do-live-racket spec name src)
  (define installs (cdr (cadr (assq (quote install) (cdr spec)))))
  (define steps (cdr (cadr (assq (quote build) (cdr spec)))))
  (define exe-step
    (for/first ([s (in-list steps)]
                #:when (and (pair? s) (eq? (car s) (quote run)) (>= (length s) 3)
                            (list? (list-ref s 2)) (member "exe" (list-ref s 2))))
      s))
  (define entry
    (and exe-step (path->string (build-path src (car (reverse (list-ref exe-step 2)))))))
  (define live (build-path (prefix-dir) name "live"))
  (make-directory* live)
  (define (clear! link)
    (define-values (base file-name must-be-dir) (split-path link))
    (make-directory* base)
    (when (or (link-exists? link) (file-exists? link)) (delete-file link)))
  (define n
    (for/sum ([b (in-list installs)])
      (cond
        [(and (pair? b) (eq? (car b) (quote copy-tree)))
         (define link (build-path live (caddr b)))
         (clear! link)
         (make-file-or-directory-link (build-path src (cadr b)) link)
         1]
        [(and (pair? b) (eq? (car b) (quote bin)) entry)
         (define link (build-path live (caddr b)))
         (clear! link)
         (display-to-file
          (string-append "#!/bin/sh\nexport LANG=C.UTF-8 LC_ALL=C.UTF-8 PLTCOMPILEDROOTS=\"$HOME/run-compiled\"\nexec \"" (racket-bin) "\" -y \"" entry "\" \"$@\"\n")
          link)
         (file-or-directory-permissions link #o755)
         1]
        [else 0])))
  (cond
    [(= n 0) (printf "live: ~a has nothing to link\n" name) 1]
    [else
     (flip-link! name live)
     (printf "live: ~a runs from its source folder, edits load after a restart, no build\n" name)
     0]))
(define (do-live-racket-old spec name src)
  (define installs (cdr (cadr (assq (quote install) (cdr spec)))))
  (define live (build-path (prefix-dir) name "live"))
  (make-directory* live)
  (define n
    (for/sum ([b (in-list installs)] #:when (and (pair? b) (eq? (car b) (quote copy-tree))))
      (define from (build-path src (cadr b)))
      (define link (build-path live (caddr b)))
      (define-values (base file-name must-be-dir) (split-path link))
      (make-directory* base)
      (when (or (link-exists? link) (file-exists? link)) (delete-file link))
      (make-file-or-directory-link from link)
      1))
  (cond
    [(= n 0) (printf "live: ~a has nothing to link\n" name) 1]
    [else
     (flip-link! name live)
     (printf "live: ~a runs from its source folder, edits load without a build\n" name)
     0]))

(define (do-live root names)
  (cond [(null? names) (displayln "live: name a package, for example console-entry live console") 1]
        [else (for/fold ([rc 0]) ([n (in-list names)]) (max rc (do-live-one root n)))]))

(define (server-bin)
  (define named (getenv "CONSOLE_SERVER_BIN"))
  (if (and named (not (string=? named "")))
      (path->complete-path named)
      (build-path (prefix-dir) "console-server" "current" "bin" "console-server")))

(define (server-log-path)
  (build-path (find-system-path (quote home-dir)) ".local" "state" "console" "server.log"))

(define (server-up? bin)
  (= 0 (run-quiet 5 (path->string bin) "ping")))

(define (do-serve)
  (define bin (server-bin))
  (cond [(not (file-exists? bin))
         (displayln "server not installed: console-entry dev console-server")
         1]
        [(server-up? bin)
         (displayln "server already running")
         0]
        [else
         (define log (server-log-path))
         (make-directory* (path-only log))
         (define out (open-output-file log #:exists (quote append)))
         (define in (open-input-file "/dev/null"))
         (define setsid (find-executable-path "setsid"))
         (define-values (sp o i e)
           (if setsid
               (subprocess out in out setsid (path->string bin) "serve")
               (subprocess out in out bin "serve")))
         (close-output-port out)
         (close-input-port in)
         (displayln "server starting in the background")
         0]))

(define (do-stop)
  (define bin (server-bin))
  (cond [(not (file-exists? bin))
         (displayln "server not installed: console-entry dev console-server")
         1]
        [else (system*/exit-code bin "stop")]))

(define (server-ask bin . words)
  (define-values (sp out in err) (apply subprocess #f #f #f (path->string bin) words))
  (close-output-port in)
  (define text (port->string out))
  (close-input-port out)
  (close-input-port err)
  (subprocess-wait sp)
  (string-trim text))

(define (do-dev-forward root names)
  (define bin (server-bin))
  (cond [(and (file-exists? bin) (server-up? bin))
         (printf "dev: the server runs it\n")
         (define started (apply server-ask bin "dev" names))
         (printf "dev: ~a\n" started)
         (cond [(regexp-match? #rx"^busy" started) 1]
               [else
                (let loop ()
                  (define s (server-ask bin "dev-status"))
                  (cond [(regexp-match? #rx"^dev running" s) (sleep 2) (loop)]
                        [else
                         (displayln s)
                         (define m (regexp-match #rx" last rc (-?[0-9]+) " s))
                         (if (and m (equal? (cadr m) "0")) 0 1)]))])]
        [else (do-dev root names)]))

(define (fingerprint-dir)
  (build-path (find-system-path (quote home-dir)) ".local" "state" "console" "fingerprints"))

(define (fingerprint-file name) (build-path (fingerprint-dir) name))

(define (spec-folder root name)
  (define form (call-with-spec (spec-path root name) read))
  (cadr (cadr (assq (quote source) (cdr form)))))

(require (only-in racket/string string-join)
         (only-in file/sha1 [sha1 fp-sha1]))
(define (fp-skipped? n)
  (or (member n '("compiled" "target" ".git" "node_modules"))
      (regexp-match? #rx"^target" n)))
(define (fp-names dir)
  (sort (map path->string (directory-list dir)) string<?))
(define (fp-entries dir rel)
  (apply append
    (for/list ([n (in-list (fp-names dir))]
               #:unless (fp-skipped? n))
      (define p (build-path dir n))
      (define r (string-append rel "/" n))
      (cond [(link-exists? p) (list (string-append r " l"))]
            [(directory-exists? p) (fp-entries p r)]
            [(file-exists? p)
             (list (format "~a ~a ~a" r (file-size p)
                           (file-or-directory-modify-seconds p)))]
            [else '()]))))
(define (fp-newest dir)
  (for/fold ([t 0]) ([n (in-list (fp-names dir))]
                     #:unless (fp-skipped? n))
    (define p (build-path dir n))
    (cond [(link-exists? p) t]
          [(directory-exists? p) (max t (fp-newest p))]
          [(file-exists? p)
           (max t (file-or-directory-modify-seconds p))]
          [else t])))
(define (git-commit root name)
  (define form (call-with-spec (spec-path root name) read))
  (define src (cadr (assq (quote source) (cdr form))))
  (and (pair? src) (eq? (car src) (quote git)) (pair? (cddr src))
       (caddr src)))
(define (source-newer? root name)
  (define cur (build-path (prefix-dir) name "current"))
  (with-handlers ([exn:fail? (lambda (e) #f)])
    (and (not (git-commit root name))
         (or (link-exists? cur) (directory-exists? cur))
         (> (fp-newest (spec-folder root name))
            (file-or-directory-modify-seconds cur)))))
(define (current-fingerprint root name)
  (or (let ([c (git-commit root name)])
        (and c (string-append "git-" c)))
      (current-fingerprint-local root name)))
(define (current-fingerprint-local root name)
  (string-append "m1-"
    (fp-sha1 (open-input-string
      (string-join (fp-entries (spec-folder root name) "") "\n")))))

(define (stored-fingerprint name)
  (define p (fingerprint-file name))
  (and (file-exists? p)
       (let ([t (string-trim (file->string p))])
         (and (regexp-match? #rx"^(m1|git)-" t) t))))

(define (record-fingerprints! marks)
  (make-directory* (fingerprint-dir))
  (for ([m (in-list marks)])
    (display-to-file (cdr m) (fingerprint-file (car m)) #:exists (quote truncate))))

(define (do-dev-marked root names)
  (define wanted (if (null? names) (list "console") names))
  (define known (manifest-names root))
  (define marks
    (if (andmap (lambda (n) (member n known)) wanted)
        (for/list ([n (in-list wanted)]) (cons n (current-fingerprint root n)))
        (list)))
  (define rc (do-dev-forward root names))
  (when (and (= rc 0) (pair? marks)) (record-fingerprints! marks))
  rc)

(define (do-update root dry?)
  (define marks (for/list ([n (in-list (manifest-names root))]) (cons n (current-fingerprint root n))))
  (define (installed? m) (not (equal? (package-state (car m)) "not installed")))
  (define baseline
    (filter (lambda (m) (and (installed? m)
                             (not (stored-fingerprint (car m)))
                             #t))
            marks))
  (define changed
    (filter (lambda (m) (and (installed? m) (not (member m baseline))
                             (not (equal? (stored-fingerprint (car m)) (cdr m)))))
            marks))
  (for ([m (in-list marks)])
    (printf "update: ~a ~a\n" (car m)
            (cond [(not (installed? m)) "not installed: skipped, console-entry dev NAME installs it"]
                  [(member m baseline) "installed, no earlier fingerprint: baseline"]
                  [(member m changed) "changed: will rebuild"]
                  [else "unchanged"])))
  (cond [dry? 0]
        [else
         (record-fingerprints! baseline)
         (cond [(null? changed) (displayln "update: nothing changed") 0]
               [else
                (define rc (do-dev-forward root (map car changed)))
                (when (= rc 0) (record-fingerprints! changed))
                rc])]))

(define (changed-files folder stamp)
  (define o (open-output-string))
  (parameterize ([current-output-port o] [current-error-port (open-output-string)])
    (system* (find-executable-path "find") folder "-newer" (path->string stamp) "-type" "f" "-not" "-path" "*/.git/*" "-not" "-path" "*/target*/*" "-not" "-path" "*/compiled/*" "-print" "-quit"))
  (get-output-string o))

(define (start-devwatch!)
  (define exe (build-path (prefix-dir) "console-entry" "current" "bin" "console-entry"))
  (define log (build-path (devmode-dir) "devwatch.log"))
  (define setsid (find-executable-path "setsid"))
  (when (file-exists? exe)
    (define out (open-output-file log #:exists (quote append)))
    (define in (open-input-file "/dev/null"))
    (define-values (sp o i e)
      (if setsid
          (subprocess out in out setsid (path->string exe) "devwatch")
          (subprocess out in out exe "devwatch")))
    (close-output-port out)
    (close-input-port in)))

(define (do-devwatch root)
  (define rootfile (build-path (devmode-dir) "root"))
  (define known
    (cond [root (if (path? root) (path->string root) root)]
          [(file-exists? rootfile) (string-trim (file->string rootfile))]
          [else #f]))
  (define flag (build-path (devmode-dir) "dev-mode"))
  (define running (build-path (devmode-dir) "devwatch-running"))
  (make-directory* (devmode-dir))
  (make-directory* (fingerprint-dir))
  (cond
    [(not known) (displayln "devwatch: console root unknown") 1]
    [(and (file-exists? running) (< (- (current-seconds) (file-or-directory-modify-seconds running)) 15))
     (displayln "devwatch: already running")
     0]
    [else
     (let loop ()
       (when (file-exists? flag)
         (display-to-file "x" running #:exists (quote truncate))
         (for ([n (in-list (manifest-names known))]
               #:when (not (equal? (package-state n) "not installed")))
           (define stamp (build-path (fingerprint-dir) (string-append "live-" n)))
           (define folder (with-handlers ([void (lambda (why) #f)]) (spec-folder known n)))
           (cond
             [(not folder) (void)]
             [(not (file-exists? stamp)) (display-to-file "x" stamp #:exists (quote truncate))]
             [(not (equal? "" (changed-files folder stamp)))
              (display-to-file "x" stamp #:exists (quote truncate))
              (printf "devwatch: ~a changed, live build\n" n)
              (flush-output)
              (define o (open-output-string))
              (define rc (parameterize ([current-output-port o] [current-error-port o]) (do-live known (list n))))
              (define text (get-output-string o))
              (display text)
              (if (= rc 0) (clear-error! n) (record-error! n text))
              (flush-output)]))
         (sleep 4)
         (loop)))
     (when (file-exists? running) (delete-file running))
     0]))

(define (errors-dir) (build-path (devmode-dir) "dev-errors"))
(define (error-file name) (build-path (errors-dir) (string-append name ".log")))
(define (last-lines text n)
  (define ls (string-split text "\n" #:trim? #f))
  (string-join (if (> (length ls) n) (list-tail ls (- (length ls) n)) ls) "\n"))
(define (record-error! name text)
  (make-directory* (errors-dir))
  (display-to-file (string-append (last-lines text 150) "\n") (error-file name) #:exists (quote truncate)))
(define (clear-error! name)
  (when (file-exists? (error-file name)) (delete-file (error-file name))))
(define (error-count)
  (if (directory-exists? (errors-dir)) (length (directory-list (errors-dir))) 0))
(define (do-deverrors args)
  (cond
    [(and (pair? args) (equal? (car args) "clear"))
     (when (directory-exists? (errors-dir))
       (for ([f (in-list (directory-list (errors-dir) #:build? #t))]) (delete-file f)))
     (displayln "dev errors cleared")
     0]
    [(= 0 (error-count)) (displayln "no dev errors") 0]
    [else
     (for ([f (in-list (directory-list (errors-dir) #:build? #t))])
       (printf "===== ~a\n" (file-name-from-path f))
       (display (file->string f)))
     1]))
(define (update-recorded root dry?)
  (define o (open-output-string))
  (define rc (parameterize ([current-output-port o] [current-error-port o]) (with-handlers ([exn:fail? (lambda (e) (displayln (string-append "update failed: " (exn-message e))) 1)]) (do-update root dry?))))
  (define text (get-output-string o))
  (display text)
  (define devlog
    (let ([s (getenv "CONSOLE_SERVER_SOCKET")])
      (if (and s (not (string=? s "")))
          (build-path (path-only (path->complete-path s)) "dev.log")
          (build-path (devmode-dir) "dev.log"))))
  (define extra
    (if (file-exists? devlog)
        (string-append "\n----- server build log, last lines\n" (last-lines (file->string devlog) 150))
        ""))
  (unless dry? (if (= rc 0) (clear-error! "update") (record-error! "update" (string-append text extra))))
  rc)

(define (devmode-dir) (build-path (find-system-path (quote home-dir)) ".local" "state" "console"))

(define (do-devmode root args)
  (define verb (if (null? args) "toggle" (car args)))
  (define flag (build-path (devmode-dir) "dev-mode"))
  (define rootfile (build-path (devmode-dir) "root"))
  (define on? (file-exists? flag))
  (define known
    (let ([from-file (and (file-exists? rootfile) (string-trim (file->string rootfile)))])
      (cond [root (if (path? root) (path->string root) root)]
            [(and from-file (directory-exists? from-file)) from-file]
            [else #f])))
  (make-directory* (devmode-dir))
  (when known (display-to-file known rootfile #:exists (quote truncate)))
  (cond
    [(equal? verb "status") (displayln (if on? "dev mode on" "dev mode off")) 0]
    [(not known) (displayln "devmode: console root unknown, run console-entry devmode status once inside it") 1]
    [(or (equal? verb "on") (and (equal? verb "toggle") (not on?)))
     (display-to-file "on\n" flag #:exists (quote truncate))
     (start-devwatch!)
     (displayln "dev mode on")
     0]
    [(or (equal? verb "off") (equal? verb "toggle"))
     (when on? (delete-file flag))
     (displayln "dev mode off: building everything changed")
     (update-recorded known #f)]
    [else (displayln "console-entry devmode [on|off|toggle|status]") 1]))

(define (usage)
  (for-each displayln
            (list "console-entry status   what is installed"
                  "console-entry update [--dry]  rebuild only changed packages (fingerprints)"
                 "console-entry apply    apply the whole manifest"
                  "console-entry serve    start the shared server in the background"
                  "console-entry dev [NAME]  build through state, health check, roll back on failure"
                  "console-entry stop      stop the shared server"
                  "console-entry devmode [on|off|toggle|status]  dev mode, off builds everything changed"
                  "console-entry edit      the editor: edit FILE"
                  "console-entry editor    the editor verbs"
                  "console-entry screen the screen"
                  "console-entry devwatch  live builds of changed packages while dev mode is on"
                  "console-entry deverrors [clear]  print the build errors of dev mode"
                  "console-entry state        the package manager")))

(define (home-bin . parts)
  (apply build-path
         (find-system-path (quote home-dir)) parts))

(define (trim-slash p)
  (define s (path->string p))
  (if (regexp-match? #rx"/$" s)
      (substring s 0 (- (string-length s) 1))
      s))

(define fetch-list
  (list "console/Cargo.toml"
        "editor/editor/editor/Cargo.toml"
        "runfile/Cargo.toml"
        "brochure/Cargo.toml"
        "server/Cargo.toml"
        "web-interface/Cargo.toml"))

(define (write-specs root tmp)
  (define dir (build-path root "state" "manifests"))
  (for ([f (in-list (directory-list dir #:build? #t))]
        #:when (spec-file-name? f))
    (copy-spec root f tmp)))

(define (add-profile-path)
  (define prof (home-bin ".profile"))
  (define mark "# console")
  (unless (and (file-exists? prof)
               (regexp-match? (regexp-quote mark)
                              (file->string prof)))
    (display-to-file
     (string-append
      mark "\n"
      "export PATH=\"$HOME/.cargo/bin:"
      "$HOME/opt/racket-full/bin:$PATH\"\n"
      "for d in \"" (path->string (prefix-dir))
      "\"/*/current/bin; do [ -d \"$d\" ] && "
      "PATH=\"$d:$PATH\"; done\n"
      "export PATH\n")
     prof #:exists (quote append))
    (displayln "PATH lines added to ~/.profile")))

(define (set-login-shell)
  (define sh
    (build-path (prefix-dir) "console" "current" "bin" "console"))
  (define s (path->string sh))
  (cond
    [(not (and (file-exists? sh)
               (zero? (system*/exit-code sh "--version"))))
     (displayln "console not installed: login shell unchanged")]
    [else
     (with-handlers ([void void])
       (unless (member s (file->lines "/etc/shells"))
         (display-to-file (string-append s "\n") "/etc/shells"
                          #:exists (quote append))))
     (define chsh (find-executable-path "chsh"))
     (if (and chsh (zero? (system*/exit-code chsh "-s" s)))
         (displayln "login shell set")
         (printf "set the login shell by hand: ~a\n" s))]))

(define (do-install root)
  (define rk (racket-bin))
  (define cli (state-cli root))
  (define cargo
    (or (let ([p (home-bin ".cargo" "bin" "cargo")])
          (and (file-exists? p) p))
        (find-executable-path "cargo")
        (let ([pfx (getenv "PREFIX")])
          (if pfx
              (build-path pfx "bin" "cargo")
              (build-path "/usr" "bin" "cargo")))))
  (define (fetch-ok? rel)
    (printf "== cargo fetch ~a\n" rel)
    (zero? (system*/exit-code
            cargo "fetch" "--manifest-path"
            (path->string (build-path root rel)))))
  (putenv "PATH"
          (string-append
           (path->string (home-bin ".cargo" "bin")) ":"
           (path->string (path-only rk)) ":"
           (or (getenv "PATH") "")))
  (cond
    [(not (file-exists? cargo))
     (displayln "cargo not found: run install.sh") 1]
    [(not (file-exists? cli))
     (displayln "package manager not found") 1]
    [else
     (define bad
       (for/first ([rel (in-list fetch-list)]
                   #:unless (fetch-ok? rel))
         rel))
     (cond
       [bad (printf "cargo fetch failed: ~a\n" bad) 1]
       [else
        (define tmp
          (make-temporary-file "specs~a" (quote directory)))
        (write-specs root tmp)
        (displayln "== applying the manifests")
        (define rc
          (system*/exit-code rk (path->string cli) "apply"
                             (path->string tmp) "--confirm"))
        (delete-directory/files tmp)
        (cond [(zero? rc) (add-profile-path)
                          (set-login-shell)
                          0]
              [else (printf "apply failed: ~a\n" rc) rc])])]))

(require (only-in racket/string string-split string-trim))
(define (vault-dir)
  (build-path (find-system-path 'home-dir) ".local" "share"
              "state" "vault" "vault.git"))
(define (vgit . args)
  (define o (open-output-string))
  (define rc
    (parameterize ([current-output-port o] [current-error-port o])
      (apply system*/exit-code (find-executable-path "git")
             (string-append "--git-dir=" (path->string (vault-dir)))
             "-c" "credential.helper="
             "-c" "credential.helper=!gh auth git-credential"
             args)))
  (cons rc (get-output-string o)))
(define (vault-remote)
  (define r (vgit "remote" "get-url" "backup"))
  (and (= (car r) 0) (string-trim (cdr r))))
(define (vault-local-refs)
  (for/hash ([l (in-list (string-split
                (cdr (vgit "for-each-ref"
                  "--format=%(refname) %(objectname)" "refs/vault/"))
                "\n"))])
    (define p (string-split l))
    (values (car p) (cadr p))))
(define (vault-remote-refs)
  (define r (vgit "ls-remote" "backup" "refs/vault/*"))
  (and (= (car r) 0)
       (for/hash ([l (in-list (string-split (cdr r) "\n"))]
                  #:when (regexp-match? #rx"\t" l)
                  #:unless (regexp-match? #rx"\\^\\{\\}$" l))
         (define p (string-split l "\t"))
         (values (cadr p) (car p)))))
(define (do-vault args)
  (define sub (if (null? args) "status" (car args)))
  (cond
    [(not (directory-exists? (vault-dir)))
     (displayln "vault: no vault yet") 0]
    [(and (equal? sub "remote") (pair? (cdr args)))
     (vgit "remote" "remove" "backup")
     (define r (vgit "remote" "add" "backup" (cadr args)))
     (printf "vault: remote ~a\n"
             (if (= (car r) 0) (cadr args) (cdr r)))
     (car r)]
    [(equal? sub "remote")
     (printf "vault: remote ~a\n" (or (vault-remote) "none")) 0]
    [(equal? sub "setup")
     (define gh (find-executable-path "gh"))
     (define (ghrun . a)
       (define o (open-output-string))
       (define rc
         (parameterize ([current-output-port o] [current-error-port o])
           (apply system*/exit-code gh a)))
       (cons rc (string-trim (get-output-string o))))
     (define u (if gh (ghrun "api" "user" "--jq" ".login") (cons 1 "")))
     (cond
       [(not (= (car u) 0)) (displayln "vault: gh not logged in") 1]
       [else
        (define name "source-packages-vault")
        (ghrun "repo" "create" name "--public")
        (define url (format "https://github.com/~a/~a.git" (cdr u) name))
        (vgit "remote" "remove" "backup")
        (vgit "remote" "add" "backup" url)
        (printf "vault: remote ~a\n" url)
        0])]
    [(not (vault-remote))
     (displayln "vault: no backup remote") 0]
    [(equal? sub "push")
     (define r (vgit "push" "backup" "+refs/vault/*:refs/vault/*"))
     (display (cdr r))
     (printf "vault: push ~a\n" (if (= (car r) 0) "done" "FAILED"))
     (car r)]
    [else
     (define rem (vault-remote-refs))
     (cond
       [(not rem) (displayln "vault: remote unreachable") 1]
       [else
        (define loc (vault-local-refs))
        (define ahead
          (for/sum ([(k v) (in-hash loc)])
            (if (equal? (hash-ref rem k #f) v) 0 1)))
        (define behind
          (for/sum ([k (in-hash-keys rem)])
            (if (hash-has-key? loc k) 0 1)))
        (cond [(and (= ahead 0) (= behind 0))
               (displayln "vault: up to date")]
              [else (printf "vault: ~a to push, ~a only on remote\n"
                            ahead behind)])
        0])]))

(define (gitq d . args)
  (define o (open-output-string))
  (define rc
    (parameterize ([current-output-port o]
                   [current-error-port (open-output-string)])
      (apply system*/exit-code (find-executable-path "git")
             "-C" d args)))
  (cons rc (string-trim (get-output-string o))))
(define (git-sign root n rem loc)
  (cond
    [(git-commit root n)
     (define pre (string-append "^refs/vault/" (regexp-quote n) "/"))
     (define mine
       (for/list ([(k v) (in-hash loc)] #:when (regexp-match? pre k))
         (cons k v)))
     (if (and rem (andmap (lambda (p)
                            (equal? (hash-ref rem (car p) #f) (cdr p)))
                          mine))
         "pushed" "unpushed")]
    [else
     (define d (spec-folder root n))
     (cond
       [(not (= (car (gitq d "rev-parse" "--is-inside-work-tree")) 0))
        "untracked"]
       [(not (equal? (cdr (gitq d "status" "--porcelain" "--" ".")) ""))
        "modified"]
       [else
        (define a (gitq d "rev-list" "--count" "@{u}..HEAD"))
        (if (and (= (car a) 0) (equal? (cdr a) "0")) "pushed" "unpushed")])]))
(define (do-gitsigns root)
  (define rem (and (vault-remote) (vault-remote-refs)))
  (define loc (vault-local-refs))
  (for ([n (in-list (manifest-names root))])
    (printf "gitsign: ~a ~a\n" n
            (with-handlers ([exn:fail? (lambda (e) "untracked")])
              (git-sign root n rem loc)))))

(define (run args)
  (define root (find-root))
  (cond [(null? args) (usage) 0]
        [(member (car args) (list "edit" "editor" "screen" "state")) (run-embedded args)]
        [(equal? (car args) "serve") (do-serve)]
        [(equal? (car args) "stop") (do-stop)]
        [(member (car args) (list "deverrors" "dev-errors")) (do-deverrors (cdr args))]
        [(equal? (car args) "devmode") (do-devmode root (cdr args))]
        [(equal? (car args) "devwatch") (do-devwatch root)]
        [(not root)
         (displayln "manifests not found: run in the console root or set CONSOLE_SOURCE_ROOT")
         1]
        [else
         (define verb (car args))
         (cond [(equal? verb "status") (do-status root)]
               [(equal? verb "dev") (do-dev-marked root (cdr args))]
               [(equal? verb "dev-local")
                (let* ([ns (filter (lambda (n) (member n (manifest-names root))) (cdr args))]
                       [marks (for/list ([n (in-list ns)]) (cons n (current-fingerprint root n)))]
                       [rc (do-dev root (cdr args))])
                  (when (and (= rc 0) (pair? marks)) (record-fingerprints! marks))
                  rc)]
               [(equal? verb "live") (do-live root (cdr args))]
               [(equal? verb "vault") (do-vault (cdr args))]
               [(equal? verb "gitsigns") (do-gitsigns root) 0]
               [(equal? verb "path") (for ([n (in-list (cdr args))] #:when (directory-exists? (build-path (prefix-dir) n "current" "bin"))) (for ([x (in-list (directory-list (build-path (prefix-dir) n "current" "bin")))]) (displayln (path->string (build-path (prefix-dir) n "current" "bin" x))))) 0]
         [(equal? verb "update") (update-recorded root (and (member "--dry" (cdr args)) #t))]
                    [(equal? verb "apply") (do-apply-all root)]
    [(equal? verb "install") (do-install root)]
               
               [else (usage) 1])]))

(module+ main
  (exit (run (vector->list (current-command-line-arguments)))))


