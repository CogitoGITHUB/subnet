//! The `runpm` binary: the package manager's TUI and command line, delivered
//! under the name installed tools and specs call. It is a thin wrapper over
//! the same code `console pm ...` reaches.

fn main() {
    ::package_manager_tui::run(std::env::args().skip(1).collect());
}
