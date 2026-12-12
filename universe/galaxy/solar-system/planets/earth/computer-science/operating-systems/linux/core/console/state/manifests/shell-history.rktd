(spec
  (format-version 2)
  (name shell-history)
  (version "0.1.0")
  (summary "shell history")
  (homepage "https://github.com/CogitoGITHUB/subnet")
  (source (local "/data/data/com.termux/files/home/subnet/universe/galaxy/solar-system/planets/earth/computer-science/operating-systems/linux/core/console"))
  (build (steps
   (run #:argv ("cargo" "build" "--release"
     "--target-dir" "shell-history/target"
     "--manifest-path" "history/crates/shell-history/Cargo.toml" ))
  ))
  (install (prefix
   (bin "shell-history/target/release/shell-history"
        "bin/shell-history")
  ))
  (license mit))
