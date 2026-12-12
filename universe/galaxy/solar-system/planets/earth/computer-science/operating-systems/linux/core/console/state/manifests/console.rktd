(spec
  (format-version 2)
  (name console)
  (version "0.1.0")
  (summary "the RUN console")
  (homepage "https://github.com/CogitoGITHUB/subnet")
  (source (local "/data/data/com.termux/files/home/subnet/universe/galaxy/solar-system/planets/earth/computer-science/operating-systems/linux/core/console"))
  (build (steps
   (run #:argv ("cargo" "build" "--release"
     "--target-dir" "target-console" "--manifest-path"
     "console/Cargo.toml" "--bin" "console"))
  ))
  (install (prefix
   (bin "target-console/release/console" "bin/console")
  ))
  (license mit))
