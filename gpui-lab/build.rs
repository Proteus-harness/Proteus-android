//! Keep the phone's Graphite surfaces on the same tokens as the pinned desktop.
use std::{env, fs, path::Path};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Resolve relative to this source file rather than the runtime value
    // of file!(), which Rust may rewrite for reproducible builds.
    // Rust's build-script dep-info already watches this included input.
    println!("cargo::rerun-if-changed=Cargo.toml");
    let root: serde_json::Value =
        serde_json::from_slice(include_bytes!("../branding/proteus.json"))?;
    let mut matches = root["themes"]
        .as_array()
        .ok_or("Desktop palette: expected a themes array")?
        .iter()
        .filter(|t| t["name"] == "Proteus Graphite");
    let theme = matches
        .next()
        .ok_or("Desktop palette: missing Proteus Graphite theme")?;
    if matches.next().is_some() {
        return Err("Desktop palette: more than one Proteus Graphite theme".into());
    }
    let mut out = String::new();
    for (name, key) in [
        ("BG", "background"),
        ("FIELD", "secondary.background"),
        ("SURFACE", "muted.background"),
        ("RAIL", "sidebar.background"),
        ("SELECTED", "sidebar.accent.background"),
        ("MARKED", "list.active.border"),
        ("GROUP", "group_box.background"),
        ("TRACK", "switch.background"),
        ("THUMB", "slider.thumb.background"),
        ("SLIDER", "slider.background"),
        ("INPUT", "input.background"),
        ("POPOVER", "popover.background"),
        ("HOVER", "secondary.hover.background"),
        ("LINK", "link"),
        ("INK", "foreground"),
        ("DIM", "chat.secondary.foreground"),
        ("QUIET", "muted.foreground"),
        ("EDGE", "border"),
        ("PRIMARY", "primary.background"),
        ("ON_PRIMARY", "primary.foreground"),
    ] {
        let hex = theme["colors"][key]
            .as_str()
            .and_then(|value| value.strip_prefix('#'))
            .filter(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| format!("Proteus Graphite: expected #RRGGBB for color {key:?}"))?;
        out.push_str(&format!("pub(super) const {name}:u32=0x{hex};\n"));
    }
    // The phone renders the same tree-sitter captures as the desktop.
    out.push_str("pub(super) fn syntax_color(name: &str) -> Option<u32> { match name {\n");
    for (name, style) in theme["highlight"]["syntax"]
        .as_object()
        .ok_or("Graphite syntax palette")?
    {
        if let Some(color) = style["color"].as_str() {
            let hex = color.strip_prefix('#').ok_or("expected a syntax color")?;
            let rgb = u32::from_str_radix(hex, 16)?;
            out.push_str(&format!("{name:?} => Some({rgb}),\n"));
        }
    }
    out.push_str("_ => None, } }\n");
    fs::write(
        Path::new(&env::var_os("OUT_DIR").unwrap()).join("palette.rs"),
        out,
    )?;
    Ok(())
}
