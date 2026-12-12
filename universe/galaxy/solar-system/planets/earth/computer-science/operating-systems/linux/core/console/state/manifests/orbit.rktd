(spec
  (format-version 2)
  (name orbit)
  (version "0.11.17")
  (summary "Orbit dashboard")
  (homepage "https://github.com/CogitoGITHUB/subnet")
  (source (local "/data/data/com.termux/files/home/subnet/universe/galaxy/solar-system/planets/earth/computer-science/operating-systems/linux/core/console"))
  (build (steps
   (run #:argv ("cargo" "build" "--release"
     "--target-dir" "orbit/target"
     "--manifest-path" "orbit/Cargo.toml" "--bin" "orbit"))
  ))
  (install (prefix
   (bin "orbit/target/release/orbit" "bin/orbit")
  ))
  (license mit))
