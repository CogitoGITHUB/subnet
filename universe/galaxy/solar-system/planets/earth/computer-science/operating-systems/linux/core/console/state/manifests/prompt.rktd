(spec
  (format-version 2)
  (name prompt)
  (version "0.1.0")
  (summary "prompt")
  (homepage "https://github.com/CogitoGITHUB/subnet")
  (source (local "/data/data/com.termux/files/home/subnet/universe/galaxy/solar-system/planets/earth/computer-science/operating-systems/linux/core/console"))
  (build (steps
   (run #:argv ("cargo" "build" "--release"
     "--target-dir" "prompt/target"
     "--manifest-path" "prompt/Cargo.toml" ))
  ))
  (install (prefix
   (bin "prompt/target/release/prompt"
        "bin/prompt")
  ))
  (license mit))
