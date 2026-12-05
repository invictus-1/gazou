fn main() {
    // The app being installed is embedded at compile time: build Gazou first.
    println!("cargo:rerun-if-changed=../../src-tauri/target/release/gazou.exe");
    // Load the DLLs this exe depends on from System32 only, never from the folder it runs in
    // (a setup in Downloads or Temp could otherwise pick up a planted DLL).
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg=/DEPENDENTLOADFLAG:0x800");
    }
    tauri_build::build()
}
