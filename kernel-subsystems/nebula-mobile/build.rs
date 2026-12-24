use std::env;
fn main() {
    let dir = env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rerun-if-changed=linker-a64.ld");
    println!("cargo:rerun-if-changed=linker-a32.ld");
    println!("cargo:rerun-if-changed=src/arch");
    println!("cargo:rerun-if-env-changed=NEBULA_LOAD_ADDR");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("none") {
        let ld = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
            Ok("aarch64") => "linker-a64.ld",
            Ok("arm") => "linker-a32.ld",
            _ => panic!("nebula-mobile supports aarch64 and armv7a only"),
        };
        if let Ok(addr) = env::var("NEBULA_LOAD_ADDR") {
            println!("cargo:rustc-link-arg-bins=--defsym=LOAD_ADDR={addr}");
        }
        println!("cargo:rustc-link-arg-bins=-T{dir}/{ld}");
        println!("cargo:rustc-link-arg-bins=--gc-sections");
        println!("cargo:rustc-link-arg-bins=--build-id=none");
    }
}
