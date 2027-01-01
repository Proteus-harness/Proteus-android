//! The queue belongs to Desktop. Keep the original input only until the RPC
//! settles, independently of any newer edits (including identical text).
use crate::{
    draft::Draft,
    remote::{Attachments, SendText},
};
use std::{cell::OnceCell, ops::Range, sync::Arc};
use uuid::Uuid;

struct Original {
    input: Draft,
    // The RPC owns another handle until it settles. Leave selection and
    // revision in the original Draft while sharing just the byte buffer.
    sending: Option<Arc<String>>,
    file: Attachments,
}
impl Original {
    fn take(editor: &mut Draft, file: &mut Attachments) -> Self {
        editor.marked = None;
        Self {
            input: std::mem::take(editor),
            sending: None,
            file: std::mem::take(file),
        }
    }
    fn text(&self) -> &str {
        self.sending.as_deref().unwrap_or(&self.input.text)
    }

    fn restore(mut self, editor: &mut Draft, file: &mut Attachments) {
        if let Some(text) = self.sending.take() {
            // A connection can close while the worker is still encoding.
            // Only that overlapping recovery needs a new editable buffer.
            self.input.text = Arc::unwrap_or_clone(text);
        }
        *editor = self.input;
        *file = self.file;
    }
}

// Recoverable input survives many composer repaints unchanged. Cache only
// the display coordinates in the existing immutable owner, not a second
// text/filename allocation or another owner of the recovery data.
enum Caption {
    Text(Range<usize>),
    File(usize),
}

struct Retained {
    id: Uuid,
    original: Original,
    caption: OnceCell<Caption>,
}

impl Retained {
    fn new(id: Uuid, original: Original) -> Self {
        Self { id, original, caption: OnceCell::new() }
    }

    fn caption(&self) -> &str {
        let source = self.original.text();
        let name = self.original.file.0.first().map_or("", |file| file.upload.name.as_str());
        match self.caption.get_or_init(|| {
            let mut file = false;
            let shown = draft_caption(source, || {
                file = true;
                name
            });
            if file {
                Caption::File(shown.len())
            } else {
                // The formatter returned a slice of the immutable text.
                let start = shown.as_ptr().addr() - source.as_ptr().addr();
                Caption::Text(start..start + shown.len())
            }
        }) {
            Caption::Text(range) => &source[range.clone()],
            Caption::File(end) => &name[..*end],
        }
    }
}

#[derive(Default)]
pub(crate) struct Submissions {
    pending: Option<Original>,
    pending_edit: Option<String>,
    retained: Vec<Retained>,
}
impl Submissions {
    pub fn begin(
        &mut self,
        editor: &mut Draft,
        file: &mut Attachments,
    ) -> (SendText, Attachments) {
        debug_assert!(self.pending.is_none());
        let mut original = Original::take(editor, file);
        // A short clone is cheaper than allocating a shared owner.
        // Keep file-only and ordinary small sends on their old path.
        const SHARE_BYTES: usize = 4 * 1024;
        let text = if original.input.text.len() >= SHARE_BYTES {
            let buffer = Arc::new(std::mem::take(&mut original.input.text));
            original.sending = Some(buffer.clone());
            SendText::Shared(buffer)
        } else {
            SendText::Owned(original.input.text.clone())
        };
        let upload = original.file.clone();
        self.pending = Some(original);
        (text, upload)
    }
    pub fn acknowledge(&mut self) {
        self.pending = None;
    }
    /// Keep the exact text across a racing snapshot or lost acknowledgement.
    /// Do not touch the field (or automatically submit anything) before ACK.
    pub fn begin_edit(&mut self, text: &str) {
        debug_assert!(self.pending_edit.is_none() && self.pending.is_none());
        self.pending_edit = Some(text.to_owned());
    }

    pub fn reject_edit(&mut self) {
        self.pending_edit = None;
    }

    pub fn finish_edit(&mut self, show: bool, editor: &mut Draft, file: &mut Attachments) {
        let Some(text) = self.pending_edit.take() else { return; };
        let mut input = Draft::default();
        input.paste(text);
        let id = Uuid::new_v4();
        self.retained.push(Retained::new(id, Original { input, file: Default::default(), sending: None }));
        if show {
            self.restore(id, editor, file);
        }
    }

    pub fn interrupted(&mut self, editor: &mut Draft, file: &mut Attachments) -> bool {
        if self.pending_edit.is_some() {
            // A lost response can't prove whether Core removed the message.
            // Offer a separate recovery draft instead of overwriting the field.
            self.finish_edit(false, editor, file);
            return true;
        }
        let Some(old) = self.pending.take() else {
            return false;
        };
        if editor.text.is_empty() && file.0.is_empty() {
            old.restore(editor, file);
        } else {
            self.retained.push(Retained::new(Uuid::new_v4(), old));
        }
        true
    }
    pub fn has_retained(&self) -> bool {
        !self.retained.is_empty()
    }
    /// The bounded captions painted in the unsent-draft drawer.
    pub fn drafts(&self) -> impl Iterator<Item = (Uuid, &str)> {
        self.retained.iter().map(|draft| (draft.id, draft.caption()))
    }
    pub fn restore(&mut self, id: Uuid, editor: &mut Draft, file: &mut Attachments) {
        let Some(index) = self.retained.iter().position(|d| d.id == id) else {
            return;
        };
        let old = self.retained.remove(index).original;
        if !editor.text.is_empty() || !file.0.is_empty() {
            self.retained
                .push(Retained::new(Uuid::new_v4(), Original::take(editor, file)));
        }
        old.restore(editor, file);
    }
}

const CAPTION_SCALARS: usize = 200;

fn draft_caption<'a>(text: &'a str, attachment: impl FnOnce() -> &'a str) -> &'a str {
    let text = text.trim_start();
    let mut first_line = None;
    // Four bytes per scalar cover the entire possible displayed prefix.
    if text.len() >= 4096 {
        match memchr::memchr(b'\n', &text.as_bytes()[..4 * CAPTION_SCALARS]) {
            Some(lf) if text[lf + 1..].chars().take(16).any(|c| !c.is_whitespace()) => {
                // Later content proves that trim_end cannot change this line.
                let line = &text[..lf];
                first_line = Some(line.strip_suffix('\r').unwrap_or(line));
            }
            None => {
                if let Some(prefix) = caption_prefix(text) {
                    return prefix;
                }
            }
            _ => {}
        }
    }

    let caption =
        first_line.unwrap_or_else(|| text.trim_end().lines().next().unwrap_or_else(attachment));
    let end = caption.char_indices().nth(CAPTION_SCALARS).map_or(caption.len(), |(i, _)| i);
    &caption[..end]
}

#[cold]
#[inline(never)]
fn caption_prefix(text: &str) -> Option<&str> {
    let (end, next) = text.char_indices().nth(CAPTION_SCALARS)?;
    let prefix = &text[..end];
    // At least one non-whitespace scalar at or beyond the last displayed
    // scalar proves trim_end would leave those bytes alone. A CR at the
    // edge of a CRLF fails this proof, so lines() still strips it.
    (!next.is_whitespace() || prefix.chars().next_back().is_some_and(|c| !c.is_whitespace()))
        .then_some(prefix)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::{Attachment, Upload};

    fn document(upload: Arc<Upload>) -> Attachments {
        Attachments(vec![Attachment::document(upload)])
    }

    #[test]
    fn attachment_only_drafts_swap_without_losing_a_later_selection() {
        let mut drafts = Submissions::default();
        let mut editor = Draft::default();
        let item = |n| {
            let mut part = Attachment::document(Arc::new(Upload {
                name: "same.gif".into(), bytes: vec![b'G', b'I', b'F', b'8', b'9', b'a', n],
            }));
            part.image = true;
            part
        };
        let mut files = Attachments(vec![item(1), item(2)]);
        let (_, sent) = drafts.begin(&mut editor, &mut files);
        files.append(vec![item(3)]).unwrap();
        assert!(drafts.interrupted(&mut editor, &mut files));
        assert_eq!(files.0.len(), 1);
        let id = drafts.drafts().next().unwrap().0;
        drafts.restore(id, &mut editor, &mut files);
        assert_eq!(files.0.len(), 2);
        for (restored, original) in files.0.iter().zip(&sent.0) {
            assert!(restored.image && Arc::ptr_eq(&restored.upload, &original.upload));
        }
        let newer = drafts.drafts().next().unwrap().0;
        drafts.restore(newer, &mut editor, &mut files);
        assert_eq!(files.0[0].upload.bytes.last(), Some(&3));
    }

    #[test]
    fn editing_a_queue_row_waits_for_ack_and_keeps_the_current_input_and_attachment() {
        let mut drafts = Submissions::default();
        let mut editor = Draft::default();
        let mut file = document(Arc::new(Upload { name: "local.txt".into(), bytes: vec![42] }));
        editor.paste("мой текст".into());
        drafts.begin_edit("✦ новый\nтекст");
        assert_eq!(editor.text, "мой текст");
        drafts.finish_edit(true, &mut editor, &mut file);
        assert!(file.0.is_empty());
        assert_eq!(editor.text, "✦ новый\nтекст");
        assert_eq!(editor.selection, editor.text.len()..editor.text.len());
        let (key, label) = drafts.drafts().next().unwrap();
        assert_eq!(label, "мой текст");
        drafts.restore(key, &mut editor, &mut file);
        assert_eq!(file.0[0].upload.bytes, [42]);
        assert_eq!(editor.text, "мой текст");
    }

    #[test]
    fn consumed_queue_row_is_not_restored_but_a_lost_ack_is_recoverable_once() {
        let mut drafts = Submissions::default();
        let mut editor = Draft::default();
        let mut file = Attachments::default();
        editor.paste("draft".into());
        drafts.begin_edit("already sent");
        drafts.reject_edit();
        assert!(!drafts.interrupted(&mut editor, &mut file));
        assert!(!drafts.has_retained());
        drafts.begin_edit("check first");
        assert!(drafts.interrupted(&mut editor, &mut file));
        assert!(!drafts.interrupted(&mut editor, &mut file));
        assert_eq!(drafts.drafts().map(|d| d.1).collect::<Vec<_>>(), ["check first"]);
        assert_eq!(editor.text, "draft");
    }

    #[test]
    fn draft_caption_keeps_the_trim_line_and_scalar_order() {
        for text in [
            String::new(),
            "e\u{301}".repeat(3100),
            "界🪶".repeat(1030),
            "я\r\n".repeat(711),
            format!("{}\r\n{}", "x".repeat(199), "y".repeat(5000)),
            format!("{}{}", "x".repeat(199), "\u{3000}".repeat(1100)),
            format!("{}{}", "x".repeat(200), "\u{3000}".repeat(1100)),
            format!("{} {}z", "я".repeat(199), " ".repeat(5000)),
            format!("{}x", "\r\n\u{3000}".repeat(1100)),
        ] {
            let attachment = "Пример 🪶.txt";
            let expected = text.trim().lines().next().unwrap_or(attachment)
                .chars().take(200).collect::<String>();
            assert_eq!(draft_caption(&text, || attachment), expected);
        }
    }

    #[test]
    fn immutable_recovery_caption_reuses_exact_source_or_attachment_after_restore() {
        for text in [
            "\u{3000}".repeat(50_000),
            "\r\n\u{3000}".repeat(20_000) + "Начало 🦀\r\nПродолжение",
            format!("{}{}", "界🪶".repeat(300), " ".repeat(64 * 1024)),
            "short".into(),
        ] {
            let mut drafts = Submissions::default();
            let mut editor = Draft::default();
            let mut file = document(Arc::new(Upload {name: "Пример 🪶.txt".repeat(100),bytes:vec![1]}));
            drafts.begin_edit("earlier queue input");
            drafts.finish_edit(false, &mut editor, &mut file);
            let first = drafts.drafts().next().unwrap().0;
            editor.paste(text.clone());
            let expected = text.trim().lines().next().unwrap_or(&file.0[0].upload.name)
                .chars().take(200).collect::<String>();
            let ptr = editor.text.as_ptr();
            drafts.restore(first, &mut editor, &mut file);
            assert_eq!(editor.text, "earlier queue input");
            let (saved, shown) = drafts.drafts().next().unwrap();
            assert_eq!(shown, expected);
            assert_eq!(drafts.drafts().next().unwrap().1, expected);
            assert!(drafts.retained[0].caption.get().is_some());
            drafts.restore(saved, &mut editor, &mut file);
            assert_eq!(editor.text, text);
            assert_eq!(editor.text.as_ptr(), ptr);
        }
    }

    #[test]
    fn immediate_clear_and_ack_never_touch_a_new_identical_draft() {
        let mut sends = Submissions::default();
        let mut editor = Draft::default();
        let mut file = Attachments::default();
        editor.paste("текст".into());
        let (text, _) = sends.begin(&mut editor, &mut file);
        assert!(matches!(text, SendText::Owned(_)));
        assert!(editor.text.is_empty());
        editor.paste("текст".into());
        sends.acknowledge();
        assert!(!sends.interrupted(&mut editor, &mut file));
        assert_eq!(editor.text, "текст");
    }
    #[test]
    fn an_interruption_restores_once_and_preserves_later_text_and_the_upload() {
        let mut sends = Submissions::default();
        let mut editor = Draft::default();
        let upload = Arc::new(Upload {
            name: "файл".into(),
            bytes: vec![1, 2, 3],
        });
        let mut file = document(upload.clone());
        editor.paste("А".into());
        let _ = sends.begin(&mut editor, &mut file);
        assert!(file.0.is_empty());
        assert!(sends.interrupted(&mut editor, &mut file));
        assert!(!sends.interrupted(&mut editor, &mut file));
        assert_eq!(editor.text, "А");
        let _ = sends.begin(&mut editor, &mut file);
        editor.paste("Б".into());
        sends.interrupted(&mut editor, &mut file);
        assert_eq!(editor.text, "Б");
        let id = sends.drafts().next().unwrap().0;
        sends.restore(id, &mut editor, &mut file);
        assert_eq!(editor.text, "А");
        assert!(Arc::ptr_eq(&file.0[0].upload, &upload));
        assert_eq!(sends.drafts().next().unwrap().1, "Б");
    }

    #[test]
    fn sending_and_recovery_move_the_original_utf8_buffer_when_the_worker_is_done() {
        let mut sends = Submissions::default();
        let mut editor = Draft::default();
        editor.paste("данные 🦀
".repeat(1000));
        editor.selection = 0..2;
        editor.marked = Some(0..2);
        let revision = editor.text_revision();
        let ptr = editor.text.as_ptr();
        let upload = Arc::new(Upload {
            name: "файл".into(),
            bytes: vec![1, 10, 3],
        });
        let mut file = document(upload.clone());
        let (text, worker_file) = sends.begin(&mut editor, &mut file);
        assert_eq!(text.as_ptr(), ptr);
        assert!(Arc::ptr_eq(&worker_file.0[0].upload, &upload));
        assert!(editor.text.is_empty() && file.0.is_empty());

        drop(text); // The completed query is released before recovery.
        assert!(sends.interrupted(&mut editor, &mut file));
        assert_eq!(editor.text.as_ptr(), ptr);
        assert_eq!(editor.text_revision(), revision);
        assert_eq!(editor.selection, 0..2);
        assert_eq!(editor.marked, None);
        assert!(Arc::ptr_eq(&file.0[0].upload, &upload));
        assert!(!sends.interrupted(&mut editor, &mut file));
    }

    #[test]
    fn early_disconnect_keeps_in_flight_text_and_restored_edits_independent() {
        let mut sends = Submissions::default();
        let mut editor = Draft::default();
        let mut file = Attachments::default();
        let prefix = format!("Первое {} ", "x".repeat(4096));
        let original = format!("{prefix}🦀");
        editor.paste(original.clone());
        let (first, _) = sends.begin(&mut editor, &mut file);
        assert!(sends.interrupted(&mut editor, &mut file));
        assert_eq!(editor.text, original);
        assert_eq!(first.as_str(), editor.text);
        assert_ne!(editor.text.as_ptr(), first.as_ptr());
        editor.backspace();
        assert_eq!(editor.text, prefix);
        assert_eq!(first.as_str(), original);

        let (second, _) = sends.begin(&mut editor, &mut file);
        let ptr = second.as_ptr();
        editor.paste("Текст с нового ввода".into());
        assert!(sends.interrupted(&mut editor, &mut file));
        let (id, caption) = sends.drafts().next().unwrap();
        assert_eq!(caption, prefix.trim().chars().take(CAPTION_SCALARS).collect::<String>());
        assert_eq!(editor.text, "Текст с нового ввода");
        drop(second);
        sends.restore(id, &mut editor, &mut file);
        assert_eq!(editor.text.as_ptr(), ptr);
        assert_eq!(editor.text, prefix);
        assert_eq!(sends.drafts().next().unwrap().1, "Текст с нового ввода");
    }
}
