//! The build systems the package manager can drive.

#[path = "cargo.rs"]
pub mod cargo;
#[path = "cmake.rs"]
pub mod cmake;
#[path = "configure.rs"]
pub mod configure;
#[path = "make.rs"]
pub mod make;
#[path = "run.rs"]
pub mod run;
