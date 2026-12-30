//! Embedded chat chrome. Resolve glyphs through GPUI's normal sprite atlas
//! rather than copying and hashing their SVG bytes for each element.
use gpui::{AssetSource, Result, SharedString};
use std::borrow::Cow;

pub(crate) struct Icons;

use crate::primitives::icons::{PATHS, glyph, load};

pub(crate) fn path(name: &str) -> SharedString {
    SharedString::new_static(glyph(name).expect("unknown glyph").0)
}

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(load(path).map(Cow::Borrowed))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(PATHS
            .iter()
            .copied()
            .filter(|s| s.starts_with(path))
            .map(SharedString::new_static)
            .collect())
    }
}
