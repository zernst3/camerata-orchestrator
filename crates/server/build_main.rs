//! camerata-server's build script: the build's identity (`build.rs`, which the app crate includes
//! as its own build script too) and Camerata's dependency list (`build_parts.rs`, the server's
//! alone).

#[path = "build.rs"]
mod build_identity;
#[path = "build_parts.rs"]
mod build_parts;

fn main() {
    build_identity::main();
    build_parts::main();
}
