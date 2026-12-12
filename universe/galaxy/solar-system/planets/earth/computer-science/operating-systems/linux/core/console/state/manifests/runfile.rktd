(spec
  (format-version 2)
  (name runfile)
  (version "0.1.0")
  (summary "run notation parser")
  (homepage "https://github.com/CogitoGITHUB/subnet")
  (source (local "/data/data/com.termux/files/home/subnet/universe/galaxy/solar-system/planets/earth/computer-science/operating-systems/linux/core/console"))
  (build (steps
   (run #:argv ("cargo" "build" "--release"
     "--target-dir" "runfile/target" "--manifest-path"
     "runfile/Cargo.toml"))
  ))
  (install (prefix
   (bin "runfile/target/release/runfile" "bin/runfile")
  ))
  (license mit))
