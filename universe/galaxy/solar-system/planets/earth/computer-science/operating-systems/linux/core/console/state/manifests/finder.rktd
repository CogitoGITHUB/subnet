(spec
  (format-version 2)
  (name finder)
  (version "0.1.0")
  (summary "finder")
  (homepage "https://github.com/CogitoGITHUB/subnet")
  (source (local "/data/data/com.termux/files/home/subnet/universe/galaxy/solar-system/planets/earth/computer-science/operating-systems/linux/core/console"))
  (build (steps
   (run #:argv ("cargo" "build" "--release"
     "--target-dir" "finder/target"
     "--manifest-path" "finder/Cargo.toml" "--bin" "finder"))
  ))
  (install (prefix
   (bin "finder/target/release/finder"
        "bin/finder")
  ))
  (license mit))
