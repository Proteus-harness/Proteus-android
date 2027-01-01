#[cfg(target_os = "android")]
extern crate gpui as gpui_kit;
#[cfg(target_os = "android")]
#[path = "../../branding/colr_v1.rs"]
mod colr_v1;
#[cfg(any(test, target_os = "android"))]
mod animation;
#[cfg(any(test, target_os = "android"))]
mod attachment_tray;
#[cfg(any(test, target_os = "android"))]
#[path = "../../branding/context_map.rs"]
mod context_map;
#[cfg(any(test, target_os = "android"))]
mod context;
#[cfg(any(test, target_os = "android"))]
mod appearance;
#[cfg(any(test, target_os = "android"))]
mod indicators;
#[cfg(any(test, target_os = "android"))]
mod draft;
#[cfg(any(test, target_os = "android"))]
mod submission;
mod history;
#[cfg(any(test, target_os = "android"))]
mod catalog;
#[cfg(any(test, target_os = "android"))]
mod demo_picker;
#[cfg(any(test, target_os = "android"))]
mod watch;
#[cfg(any(test, target_os = "android"))]
mod completion;
#[cfg(any(test, target_os = "android"))]
mod progress;
#[cfg(any(test, target_os = "android"))]
mod layout;
#[cfg(any(test, target_os = "android"))]
#[cfg_attr(test, allow(dead_code))]
#[path = "../../vendor/proteus-ui/mod.rs"]
mod primitives;
#[cfg(any(test, target_os = "android"))]
use primitives::control_metrics;
#[cfg(target_os = "android")]
use primitives::spacing;
#[cfg(any(test, target_os = "android"))]
#[path = "../../branding/tool_members.rs"]
mod tool_members;
#[cfg(any(test, target_os = "android"))]
mod tool_preview;
#[cfg(any(test, target_os = "android"))]
mod shell_syntax;
#[cfg(any(test, target_os = "android"))]
mod markup;
#[cfg(any(test, target_os = "android"))]
#[cfg_attr(test, allow(dead_code))]
mod palette;
#[cfg(target_os = "android")]
mod platform;
mod remote;
#[cfg(any(test, target_os = "android"))]
mod session;
#[cfg(any(test, target_os = "android"))]
mod session_catalog;
#[cfg(any(test, target_os = "android"))]
mod scroll;
#[cfg(any(test, target_os = "android"))]
mod drawer;
#[cfg(any(test, target_os = "android"))]
mod slider;
#[cfg(any(test, target_os = "android"))]
mod transcript_actions;
#[cfg(any(test, target_os = "android"))]
#[path = "../../branding/turn_caption.rs"]
mod turn_caption;
#[cfg(target_os = "android")]
mod ui;
#[cfg(target_os = "android")]
use ui::surfaces::controls as shared;
#[path = "../../branding/wire.rs"]
mod wire;

#[cfg(target_os = "android")]
mod host;
#[cfg(target_os = "android")]
mod icons;

// Linked by gpui-mobile's transitive android-activity glue. The Java host
// never instantiates a NativeActivity; only host::start may launch GPUI.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(_: android_activity::AndroidApp) {}
