// Stands in for clang/ar/xcrun so `cargo check` for macOS runs on Windows: writes empty outputs.
use std::{env, fs, path::Path};
fn main() {
    let args: Vec<String> = env::args().collect();
    let me = Path::new(&args[0]).file_stem().unwrap().to_string_lossy().to_lowercase();
    if me.contains("xcrun") || me.contains("xcode") { println!("{}", env::var("SDKROOT").unwrap_or_default()); return; }
    if me.contains("ar") && !me.contains("clang") {
        if let Some(a) = args.iter().skip(1).find(|a| a.ends_with(".a")) { let _ = fs::write(a, b"!<arch>\n"); }
        return;
    }
    if args.iter().any(|a| a == "--version") { println!("Apple clang version 17.0.0 (clang-1700.0.13.3)\nTarget: arm64-apple-darwin"); return; }
    if args.iter().any(|a| a == "--print-search-dirs") { println!("libraries: =/"); return; }
    if args.iter().any(|a| a == "-E") { println!("clang\n__clang__\n__apple_build_version__"); return; }
    let mut i = args.iter();
    while let Some(a) = i.next() {
        if a == "-o" { if let Some(o) = i.next() { let _ = fs::write(o, b""); } }
        else if let Some(o) = a.strip_prefix("-o") { if !o.is_empty() { let _ = fs::write(o, b""); } }
    }
}
