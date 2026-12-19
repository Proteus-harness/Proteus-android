//! Keep the phone's Graphite surfaces on the same tokens as the pinned desktop.
use std::{env, fs, path::Path};
fn main() {
    let path = Path::new(file!())
        .parent()
        .unwrap()
        .join("../branding/proteus.json");
    println!("cargo::rerun-if-changed={}", path.display());
    let root: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let theme = root["themes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "Proteus Graphite")
        .unwrap();
    let mut out = String::new();
    for (name, key) in [
        ("BG", "background"),
        ("FIELD", "secondary.background"),
        ("SURFACE", "muted.background"),
        ("RAIL", "sidebar.background"),
        ("GROUP", "group_box.background"),
        ("TRACK", "switch.background"),
        ("THUMB", "slider.thumb.background"),
        ("SLIDER", "slider.background"),
        ("INPUT", "input.background"),
        ("TAB_TEXT", "tab.foreground"),
        ("POPOVER", "popover.background"),
        ("HOVER", "secondary.hover.background"),
        ("LINK", "link"),
        ("INK", "foreground"),
        ("DIM", "chat.secondary.foreground"),
        ("QUIET", "muted.foreground"),
        ("EDGE", "border"),
        ("TAB", "tab.active.background"),
        ("PRIMARY", "primary.background"),
        ("ON_PRIMARY", "primary.foreground"),
    ] {
        let hex = theme["colors"][key]
            .as_str()
            .unwrap()
            .strip_prefix('#')
            .unwrap();
        assert!(hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()));
        out.push_str(&format!("pub(super) const {name}:u32=0x{hex};\n"));
    }
    fs::write(
        Path::new(&env::var_os("OUT_DIR").unwrap()).join("palette.rs"),
        out,
    )
    .unwrap();
}
