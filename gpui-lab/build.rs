//! Compile Desktop's resolved phone snapshot into immutable native tables.
//! No runtime JSON parser, host theme registry, or Android-specific color rules.
use serde_json::Value;
use std::{collections::BTreeSet, env, fmt::Write as _, fs, path::Path};

fn rgb(value: &Value) -> u32 {
    let hex = value.as_str().unwrap().strip_prefix('#').unwrap();
    assert_eq!(hex.len(), 6, "expected #RRGGBB");
    u32::from_str_radix(hex, 16).unwrap()
}

fn main() {
    println!("cargo::rerun-if-changed=Cargo.toml");
    let themes: Vec<Value> =
        serde_json::from_slice(include_bytes!("../branding/phone.json")).unwrap();
    let mut names = BTreeSet::new();
    let roles = themes
        .iter()
        .flat_map(|t| t["syntax"].as_object().unwrap().keys())
        .collect::<BTreeSet<_>>();
    let mut out = format!("const SYNTAX_COUNT: usize = {};\n", roles.len());
    out += "pub(crate) fn syntax_id(name: &str) -> Option<u32> { match name {\n";
    for (i, name) in roles.iter().enumerate() {
        writeln!(out, "{name:?} => Some({i}),").unwrap();
    }
    out += "_ => None, } }\npub(crate) static THEMES: &[Palette] = &[\n";
    for theme in &themes {
        let name = theme["name"].as_str().unwrap();
        let label = theme["label"].as_str().unwrap();
        let dark = theme["dark"].as_bool().unwrap();
        assert!(names.insert(name) && !name.trim().is_empty() && !label.trim().is_empty());
        writeln!(
            out,
            "Palette {{ name: {name:?}, label: {label:?}, dark: {dark},"
        )
        .unwrap();
        for (key, value) in theme["colors"].as_object().unwrap() {
            assert!(key.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
            writeln!(out, "{key}: 0x{:06x},", rgb(value)).unwrap();
        }
        out += "syntax: [";
        for role in &roles {
            let value = theme["syntax"].get(*role).map(rgb);
            write!(out, "{value:?},").unwrap();
        }
        out += "] },\n";
    }
    assert_eq!(themes[0]["name"], "Proteus Graphite");
    out += "];\n";
    fs::write(
        Path::new(&env::var_os("OUT_DIR").unwrap()).join("palette.rs"),
        out,
    )
    .unwrap();
}
