#![forbid(unsafe_code)]
//! The `plumb` command-line binary. Skeleton: prints its version and exits 0.

fn main() {
    println!("plumb {}", env!("CARGO_PKG_VERSION"));
}
