(spec
  (format-version 2)
  (name ssh-manager)
  (version "0.1.0")
  (summary "ssh manager")
  (homepage "https://github.com/CogitoGITHUB/subnet")
  (source (local "/root/home/shape/subnet/universe/galaxy/solar-system/planets/earth/computer-science/operating-systems/linux/core/console"))
  (build (steps
   (run #:argv ("cargo" "build" "--release"
     "--target-dir" "ssh-manager/target"
     "--manifest-path" "ssh/ssh-manager/Cargo.toml" ))
  ))
  (install (prefix
   (bin "ssh-manager/target/release/ssh-manager"
        "bin/ssh-manager")
  ))
  (license mit))
