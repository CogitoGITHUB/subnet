(spec
  (format-version 2)
  (name brochure)
  (version "0.1.0")
  (summary "brochure")
  (homepage "https://github.com/CogitoGITHUB/subnet")
  (source (local "/root/home/shape/subnet/universe/galaxy/solar-system/planets/earth/computer-science/operating-systems/linux/core/console"))
  (build (steps
   (run #:argv ("cargo" "build" "--release"
     "--target-dir" "brochure/target" "--manifest-path"
     "brochure/Cargo.toml"))
  ))
  (install (prefix
   (bin "brochure/target/release/brochure" "bin/brochure")
  ))
  (license mit))
