//! The queue belongs to Desktop. Keep the original input only until the RPC
//! settles, independently of any newer edits (including identical text).
use crate::{draft::Draft, remote::Upload};
use std::sync::Arc;
use uuid::Uuid;

type Attachment = Option<Arc<Upload>>;
struct Original {
    input: Draft,
    file: Attachment,
}
impl Original {
    fn take(editor: &mut Draft, file: &mut Attachment) -> Self {
        editor.marked = None;
        Self {
            input: std::mem::take(editor),
            file: file.take(),
        }
    }
}

#[derive(Default)]
pub(crate) struct Submissions {
    pending: Option<Original>,
    retained: Vec<(Uuid, Original)>,
}
impl Submissions {
    pub fn begin(&mut self, editor: &mut Draft, file: &mut Attachment) {
        debug_assert!(self.pending.is_none());
        self.pending = Some(Original::take(editor, file));
    }
    pub fn acknowledge(&mut self) {
        self.pending = None;
    }
    pub fn interrupted(&mut self, editor: &mut Draft, file: &mut Attachment) -> bool {
        let Some(old) = self.pending.take() else {
            return false;
        };
        if editor.text.is_empty() && file.is_none() {
            *editor = old.input;
            *file = old.file;
        } else {
            self.retained.push((Uuid::new_v4(), old));
        }
        true
    }
    pub fn has_retained(&self) -> bool {
        !self.retained.is_empty()
    }
    pub fn drafts(&self) -> impl Iterator<Item = (Uuid, &str)> {
        self.retained.iter().map(|(id, draft)| {
            let caption = draft
                .input
                .text
                .trim()
                .lines()
                .next()
                .unwrap_or_else(|| draft.file.as_ref().map_or("", |f| f.name.as_str()));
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
        *editor = old.input;
        *file = old.file;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn immediate_clear_and_ack_never_touch_a_new_identical_draft() {
        let mut sends = Submissions::default();
        let mut editor = Draft::default();
        let mut file = None;
        editor.paste("текст".into());
        sends.begin(&mut editor, &mut file);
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
        sends.begin(&mut editor, &mut file);
        assert!(file.is_none());
        assert!(sends.interrupted(&mut editor, &mut file));
        assert!(!sends.interrupted(&mut editor, &mut file));
        assert_eq!(editor.text, "А");
        sends.begin(&mut editor, &mut file);
        editor.paste("Б".into());
        sends.interrupted(&mut editor, &mut file);
        assert_eq!(editor.text, "Б");
        let id = sends.drafts().next().unwrap().0;
        sends.restore(id, &mut editor, &mut file);
        assert_eq!(editor.text, "А");
        assert!(Arc::ptr_eq(file.as_ref().unwrap(), &upload));
        assert_eq!(sends.drafts().next().unwrap().1, "Б");
    }
}
