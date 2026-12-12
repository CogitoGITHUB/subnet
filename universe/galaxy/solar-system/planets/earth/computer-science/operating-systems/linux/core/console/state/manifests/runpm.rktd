(spec
  (format-version 2)
  (name runpm)
  (version "0.1.0")
  (summary "package manager view")
  (homepage "https://github.com/CogitoGITHUB/subnet")
  (source (local "/data/data/com.termux/files/home/subnet/universe/galaxy/solar-system/planets/earth/computer-science/operating-systems/linux/core/console"))
  (build (steps
   (run #:argv ("cargo" "build" "--release"
     "--target-dir" "runpm/target"
     "--manifest-path" "runpm/Cargo.toml" "--bin" "runpm"))
  ))
  (install (prefix
   (bin "runpm/target/release/runpm" "bin/runpm")
  ))
  (license mit))
