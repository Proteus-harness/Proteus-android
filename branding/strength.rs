// Shared from Proteus Desktop: src/ui/motion/shimmer.rs (scripts/sync_desktop.py)
pub(in crate::ui) fn strength(position: f32, phase: f32) -> f32 {
        let center = phase * 1.4 - 0.2;
        (1. - (position - center).abs() / 0.2).max(0.)
    }
