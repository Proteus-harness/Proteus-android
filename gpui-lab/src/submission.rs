//! The queue belongs to Desktop. Keep the original input only until the RPC
//! settles, independently of any newer edits (including identical text).
use crate::{
    draft::Draft,
    remote::{SendText, Upload},
};
use std::sync::Arc;
use uuid::Uuid;

type Attachment = Option<Arc<Upload>>;
struct Original {
    input: Draft,
    // The RPC owns another handle until it settles. Leave selection and
    // revision in the original Draft while sharing just the byte buffer.
    sending: Option<Arc<String>>,
    file: Attachment,
}
impl Original {
    fn take(editor: &mut Draft, file: &mut Attachment) -> Self {
        editor.marked = None;
        Self {
            input: std::mem::take(editor),
            sending: None,
            file: file.take(),
        }
    }
    fn text(&self) -> &str {
        self.sending.as_deref().unwrap_or(&self.input.text)
    }

    fn restore(mut self, editor: &mut Draft, file: &mut Attachment) {
        if let Some(text) = self.sending.take() {
            // A connection can close while the worker is still encoding.
            // Only that overlapping recovery needs a new editable buffer.
            self.input.text = Arc::unwrap_or_clone(text);
        }
        *editor = self.input;
        *file = self.file;
    }
}

#[derive(Default)]
pub(crate) struct Submissions {
    pending: Option<Original>,
    pending_edit: Option<String>,
    retained: Vec<(Uuid, Original)>,
}
impl Submissions {
    pub fn begin(
        &mut self,
        editor: &mut Draft,
        file: &mut Attachment,
    ) -> (SendText, Attachment) {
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

    pub fn finish_edit(&mut self, show: bool, editor: &mut Draft, file: &mut Attachment) {
        let Some(text) = self.pending_edit.take() else { return; };
        let mut input = Draft::default();
        input.paste(text);
        let id = Uuid::new_v4();
        self.retained.push((id, Original { input, file: None, sending: None }));
        if show {
            self.restore(id, editor, file);
        }
    }

    pub fn interrupted(&mut self, editor: &mut Draft, file: &mut Attachment) -> bool {
        if self.pending_edit.is_some() {
            // A lost response can't prove whether Core removed the message.
            // Offer a separate recovery draft instead of overwriting the field.
            self.finish_edit(false, editor, file);
            return true;
        }
        let Some(old) = self.pending.take() else {
            return false;
        };
        if editor.text.is_empty() && file.is_none() {
            old.restore(editor, file);
        } else {
            self.retained.push((Uuid::new_v4(), old));
        }
        true
    }
    pub fn has_retained(&self) -> bool {
        !self.retained.is_empty()
    }
    /// The bounded captions painted in the unsent-draft drawer.
    pub fn drafts(&self) -> impl Iterator<Item = (Uuid, &str)> {
        self.retained.iter().map(|(id, draft)| {
            let caption = draft_caption(draft.text(), || {
                draft.file.as_ref().map_or("", |f| f.name.as_str())
            });
            (*id, caption)
        })
    }
    pub fn restore(&mut self, id: Uuid, editor: &mut Draft, file: &mut Attachment) {
        let Some(index) = self.retained.iter().position(|d| d.0 == id) else {
            return;
        };
        let (_, old) = self.retained.remove(index);
        if !editor.text.is_empty() || file.is_some() {
            self.retained
                .push((Uuid::new_v4(), Original::take(editor, file)));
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

    #[test]
    fn editing_a_queue_row_waits_for_ack_and_keeps_the_current_input_and_attachment() {
        let mut drafts = Submissions::default();
        let mut editor = Draft::default();
        let mut file = Some(Arc::new(Upload { name: "local.txt".into(), bytes: vec![42] }));
        editor.paste("мой текст".into());
        drafts.begin_edit("✦ новый\nтекст");
        assert_eq!(editor.text, "мой текст");
        drafts.finish_edit(true, &mut editor, &mut file);
        assert!(file.is_none());
        assert_eq!(editor.text, "✦ новый\nтекст");
        assert_eq!(editor.selection, editor.text.len()..editor.text.len());
        let (key, label) = drafts.drafts().next().unwrap();
        assert_eq!(label, "мой текст");
        drafts.restore(key, &mut editor, &mut file);
        assert_eq!(file.unwrap().bytes, [42]);
        assert_eq!(editor.text, "мой текст");
    }

    #[test]
    fn consumed_queue_row_is_not_restored_but_a_lost_ack_is_recoverable_once() {
        let mut drafts = Submissions::default();
        let mut editor = Draft::default();
        let mut file = None;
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
    fn immediate_clear_and_ack_never_touch_a_new_identical_draft() {
        let mut sends = Submissions::default();
        let mut editor = Draft::default();
        let mut file = None;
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
        let mut file = Some(upload.clone());
        editor.paste("А".into());
        let _ = sends.begin(&mut editor, &mut file);
        assert!(file.is_none());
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
        assert!(Arc::ptr_eq(file.as_ref().unwrap(), &upload));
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
        let mut file = Some(upload.clone());
        let (text, worker_file) = sends.begin(&mut editor, &mut file);
        assert_eq!(text.as_ptr(), ptr);
        assert!(Arc::ptr_eq(worker_file.as_ref().unwrap(), &upload));
        assert!(editor.text.is_empty() && file.is_none());

        drop(text); // The completed query is released before recovery.
        assert!(sends.interrupted(&mut editor, &mut file));
        assert_eq!(editor.text.as_ptr(), ptr);
        assert_eq!(editor.text_revision(), revision);
        assert_eq!(editor.selection, 0..2);
        assert_eq!(editor.marked, None);
        assert!(Arc::ptr_eq(file.as_ref().unwrap(), &upload));
        assert!(!sends.interrupted(&mut editor, &mut file));
    }

    #[test]
    fn early_disconnect_keeps_in_flight_text_and_restored_edits_independent() {
        let mut sends = Submissions::default();
        let mut editor = Draft::default();
        let mut file = None;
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
