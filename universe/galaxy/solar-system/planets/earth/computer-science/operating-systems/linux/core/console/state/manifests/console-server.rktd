(spec
  (format-version 2)
  (name console-server)
  (version "0.1.0")
  (summary "console server")
  (homepage "https://github.com/CogitoGITHUB/subnet")
  (source (local "/data/data/com.termux/files/home/subnet/universe/galaxy/solar-system/planets/earth/computer-science/operating-systems/linux/core/console"))
  (build (steps
   (run #:argv ("cargo" "build" "--release"
     "--target-dir" "target-server" "--manifest-path"
     "server/Cargo.toml"))
  ))
  (install (prefix
   (bin "target-server/release/console-server"
        "bin/console-server")
  ))
  (license mit))
