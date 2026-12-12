(spec
  (format-version 2)
  (name git-tui)
  (version "0.1.0")
  (summary "git tui")
  (homepage "https://github.com/CogitoGITHUB/subnet")
  (source (local "/data/data/com.termux/files/home/subnet/universe/galaxy/solar-system/planets/earth/computer-science/operating-systems/linux/core/console"))
  (build (steps
   (run #:argv ("cargo" "build" "--release"
     "--target-dir" "git-tui/target"
     "--manifest-path" "git/git-tui/Cargo.toml" ))
  ))
  (install (prefix
   (bin "git-tui/target/release/git-tui"
        "bin/git-tui")
  ))
  (license mit))
