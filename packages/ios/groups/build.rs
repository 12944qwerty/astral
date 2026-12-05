const INSTALL_NAME: &str = "@rpath/AstralGroups.dylib";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("ios") {
        println!("cargo:rustc-cdylib-link-arg=-Wl,-install_name,{INSTALL_NAME}");
    }
}
