(spec
  (format-version 2)
  (name editor)
  (version "0.1.0")
  (summary "console editor")
  (homepage "https://github.com/CogitoGITHUB/subnet")
  (source (local "/data/data/com.termux/files/home/subnet/universe/galaxy/solar-system/planets/earth/computer-science/operating-systems/linux/core/console"))
  (build (steps
   (run #:argv ("cargo" "build" "--target-dir"
     "target-hot-path" "--manifest-path"
     "editor/editor/editor/Cargo.toml"
     "--bin" "hot-path"))
  ))
  (install (prefix
   (copy-tree "editor/editor" "editor")
   (bin "target-hot-path/debug/hot-path" "bin/hot-path")
   (bin "editor/console-install/runtd-launcher.sh"
        "bin/runtd")
  ))
  (license mit))
