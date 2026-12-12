(spec
  (format-version 2)
  (name zellij)
  (version "0.46.1")
  (summary "zellij terminal multiplexer")
  (homepage "https://github.com/zellij-org/zellij")
  (source (local "/data/data/com.termux/files/home/subnet/universe/galaxy/solar-system/planets/earth/computer-science/operating-systems/linux/core/console"))
  (build (steps
   (run #:argv ("cargo" "build" "--release" "--no-default-features"
     "--target-dir" "target-zellij" "--manifest-path"
     "screen/zellij/Cargo.toml" "--bin" "zellij"))
  ))
  (install (prefix
   (bin "target-zellij/release/zellij" "bin/zellij")
  ))
  (license mit))
