(spec
  (format-version 2)
  (name screen)
  (version "0.1.0")
  (summary "terminal multiplexer")
  (homepage "https://github.com/CogitoGITHUB/subnet")
  (source (local "/data/data/com.termux/files/home/subnet/universe/galaxy/solar-system/planets/earth/computer-science/operating-systems/linux/core/console"))
  (build (steps
   (run #:argv ("raco" "exe" "-o" "screen-built"
     "screen/multiplexer/entry/mux.rkt"))
  ))
  (install (prefix
   (bin "screen-built" "bin/screen")
  ))
  (license mit))
