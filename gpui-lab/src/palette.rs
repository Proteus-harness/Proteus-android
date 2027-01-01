//! Android has one GPUI window. Only its UI thread selects and paints themes;
//! workers and persisted settings retain role IDs/names, never resolved colors.
use std::cell::Cell;

pub(crate) struct Palette {
    pub name: &'static str,
    pub label: &'static str,
    pub dark: bool,
    pub bg: u32,
    pub field: u32,
    pub surface: u32,
    pub rail: u32,
    pub selected: u32,
    pub tab_active: u32,
    pub tab_ink: u32,
    pub menu_selected: u32,
    pub menu_hover: u32,
    pub marked: u32,
    pub group: u32,
    pub track: u32,
    pub thumb: u32,
    pub slider: u32,
    pub input: u32,
    pub popover: u32,
    pub hover: u32,
    pub link: u32,
    pub ink: u32,
    pub dim: u32,
    pub quiet: u32,
    pub edge: u32,
    pub primary: u32,
    pub on_primary: u32,
    pub send: u32,
    pub send_ink: u32,
    pub send_pressed: u32,
    pub send_disabled: u32,
    pub send_disabled_ink: u32,
    pub stop: u32,
    pub stop_ink: u32,
    pub stop_pressed: u32,
    pub attach_pressed: u32,
    pub success: u32,
    pub danger: u32,
    pub warning: u32,
    pub selection: u32,
    pub syntax: [Option<u32>; SYNTAX_COUNT],
}

include!(concat!(env!("OUT_DIR"), "/palette.rs"));

thread_local! {
    static CURRENT: Cell<&'static Palette> = const { Cell::new(&THEMES[0]) };
}

pub(crate) fn theme() -> &'static Palette {
    CURRENT.get()
}

pub(crate) fn find(name: &str) -> &'static Palette {
    THEMES.iter().find(|t| t.name == name).unwrap_or(&THEMES[0])
}

pub(crate) fn select(name: &str) {
    CURRENT.set(find(name));
}

#[cfg(test)]
#[test]
fn phone_uses_resolved_desktop_colors_and_stable_names() {
    let graphite = find("Proteus Graphite");
    assert_eq!((graphite.dim, graphite.ink), (0x9b9b9b, 0xdfdfdf));
    assert_eq!(find("no longer installed").name, graphite.name);
    let slate = find("Proteus Slate");
    assert_eq!((slate.dim, slate.ink), (0x929bad, 0xe9eef6));
    assert!(!find("Proteus Light").dark);
    for t in THEMES {
        assert_ne!(t.send, t.send_ink, "{}", t.name);
        assert_ne!(t.stop, t.stop_ink, "{}", t.name);
        assert_ne!(t.ink, t.bg, "{}", t.name);
        assert_ne!(t.ink, t.dim, "{}", t.name);
        assert_eq!(find(t.name).name, t.name);
    }
}
