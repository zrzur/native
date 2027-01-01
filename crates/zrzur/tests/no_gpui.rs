//! The core crates never depend on GPUI (or any UI toolkit), so they can sit
//! under any app: a phone UI, a CLI, a service. Checked on their manifests.

const CORE_CRATES: &[&str] = &[
    "zrzur",
    "zrzur-core",
    "zrzur-types",
    "zrzur-logic",
    "zrzur-voice",
    "zrzur-cache",
    "zrzur-media",
    "zrzur-i18n",
    "zrzur-markdown",
    "zrzur-bidi",
    "zrzur-ffi",
];

#[test]
fn core_crates_have_no_ui_toolkit() {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for name in CORE_CRATES {
        let manifest = std::fs::read_to_string(crates.join(name).join("Cargo.toml")).unwrap();
        for line in manifest
            .lines()
            .map(str::trim)
            .filter(|l| !l.starts_with('#'))
        {
            let dep = line.split(['=', ' ', '.']).next().unwrap_or("");
            assert!(
                !dep.starts_with("gpui") && dep != "gpui_platform",
                "{name} must not depend on a UI toolkit: {line}"
            );
        }
    }
}
