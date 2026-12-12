(spec
  (format-version 2)
  (name git-secrets)
  (version "0.1.0")
  (summary "git secrets")
  (homepage "https://github.com/CogitoGITHUB/subnet")
  (source (local "/data/data/com.termux/files/home/subnet/universe/galaxy/solar-system/planets/earth/computer-science/operating-systems/linux/core/console"))
  (build (steps
   (run #:argv ("cargo" "build" "--release"
     "--target-dir" "git-secrets/target"
     "--manifest-path" "git/git-secrets/Cargo.toml" "--bin" "aiusec"))
  ))
  (install (prefix
   (bin "git-secrets/target/release/aiusec"
        "bin/git-secrets")
  ))
  (license mit))
