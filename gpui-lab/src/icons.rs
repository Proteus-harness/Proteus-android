//! Embedded chat chrome. Resolve glyphs through GPUI's normal sprite atlas
//! rather than copying and hashing their SVG bytes for each element.
use gpui::{AssetSource, Result, SharedString};
use std::borrow::Cow;

pub(crate) struct Icons;

macro_rules! icons {
    ($prefix:literal; $($name:literal),+ $(,)?) => {
        const PREFIX: &str = $prefix;
        const PATHS: &[&str] = &[$(concat!($prefix, $name, ".svg")),+];

        fn glyph(name: &str) -> Option<(&'static str, &'static [u8])> {
            match name {
                $(
                    $name => Some((
                        concat!($prefix, $name, ".svg"),
                        include_bytes!(concat!("../assets/", $name, ".svg")).as_slice(),
                    )),
                )+
                _ => None,
            }
        }
    };
}

icons!("proteus-android/icons/";
    "archive",
    "arrow-down",
    "arrow-up",
    "chart-column",
    "check",
    "chevron-down",
    "chevron-left",
    "chevron-right",
    "circle-alert",
    "circle-stop",
    "circle-x",
    "clipboard-paste",
    "copy",
    "database",
    "ellipsis",
    "file",
    "folder-plus",
    "folder",
    "folder-open",
    "gauge",
    "loader-circle",
    "logs",
    "message-square",
    "messages-square",
    "monitor",
    "plus",
    "rotate-cw",
    "send",
    "settings-2",
    "settings",
    "smartphone",
    "square",
    "unlink",
    "wifi",
    "x",
    "pin",
    "search",
    "palette",
    "pencil",
    "blocks",
    "brain",
);

pub(crate) fn path(name: &str) -> SharedString {
    SharedString::new_static(glyph(name).expect("unknown glyph").0)
}

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let name = path.strip_prefix(PREFIX).and_then(|s| s.strip_suffix(".svg"));
        Ok(name.and_then(glyph).map(|(_, bytes)| Cow::Borrowed(bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(PATHS.iter().copied().filter(|s| s.starts_with(path)).map(SharedString::new_static).collect())
    }
}
