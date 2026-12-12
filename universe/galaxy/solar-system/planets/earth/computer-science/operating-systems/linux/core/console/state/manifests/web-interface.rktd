(spec
  (format-version 2)
  (name web-interface)
  (version "0.1.0")
  (summary "web interface wasm bridge")
  (homepage "https://github.com/CogitoGITHUB/subnet")
  (source (local "/data/data/com.termux/files/home/subnet/universe/galaxy/solar-system/planets/earth/computer-science/operating-systems/linux/core/console"))
  (build (steps
   (run #:argv ("cargo" "build" "--release"
     "--target" "wasm32-unknown-unknown" "--target-dir"
     "web-interface/target" "--manifest-path"
     "web-interface/Cargo.toml"))
  ))
  (install (prefix
   (bin "web-interface/target/wasm32-unknown-unknown/release/bridge.wasm"
        "bin/bridge.wasm")
  ))
  (license mit))
