(spec
  (format-version 2)
  (name console-entry)
  (version "0.1.0")
  (summary "console entry launcher")
  (homepage "https://github.com/CogitoGITHUB/subnet")
  (source (local "/root/home/shape/subnet/universe/galaxy/solar-system/planets/earth/computer-science/operating-systems/linux/core/console"))
  (build (steps
   (run #:argv ("raco" "exe" "-o" "console-built"
     "entry/entry/console.rkt"))
  ))
  (install (prefix
   (bin "console-built" "bin/console-entry")
  ))
  (license mit))
