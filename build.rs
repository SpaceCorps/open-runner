// The page is read into the program at build time: build again when it changes.
fn main() {
    println!("cargo::rerun-if-changed=web/dist");
}
