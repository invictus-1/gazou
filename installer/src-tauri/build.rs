fn main() {
    // The app being installed is embedded at compile time: build Gazou first.
    println!("cargo:rerun-if-changed=../../src-tauri/target/release/gazou.exe");
    tauri_build::build()
}
