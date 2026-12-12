(spec
  (format-version 2)
  (name directory-jump)
  (version "0.1.0")
  (summary "directory jump")
  (homepage "https://github.com/CogitoGITHUB/subnet")
  (source (local "/data/data/com.termux/files/home/subnet/universe/galaxy/solar-system/planets/earth/computer-science/operating-systems/linux/core/console"))
  (build (steps
   (run #:argv ("cargo" "build" "--release"
     "--target-dir" "directory-jump/target"
     "--manifest-path" "directory-jump/Cargo.toml" ))
  ))
  (install (prefix
   (bin "directory-jump/target/release/directory-jump"
        "bin/directory-jump")
  ))
  (license mit))
