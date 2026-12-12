(spec
  (format-version 2)
  (name tree-file-manager)
  (version "0.1.0")
  (summary "tree file manager")
  (homepage "https://github.com/CogitoGITHUB/subnet")
  (source (local "/data/data/com.termux/files/home/subnet/universe/galaxy/solar-system/planets/earth/computer-science/operating-systems/linux/core/console"))
  (build (steps
   (run #:argv ("cargo" "build" "--release"
     "--target-dir" "tree-file-manager/target"
     "--manifest-path" "tree-file-manager/Cargo.toml" ))
  ))
  (install (prefix
   (bin "tree-file-manager/target/release/tree-file-manager"
        "bin/tree-file-manager")
  ))
  (license mit))
