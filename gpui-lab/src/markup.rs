//! A local-only projection: no HTML execution, remote images or link previews.
//! Keep the original message for copy and a separate, selectable display line.
use markdown::{ParseOptions, mdast::Node, to_mdast};
use std::ops::Range;

#[derive(Default, Debug)]
pub struct Text {
    pub value: String,
    pub spans: Vec<(Range<usize>, Style)>,
}
#[derive(Copy, Clone, Default, Debug, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub link: bool,
    pub strike: bool,
}
#[derive(Debug)]
pub enum Block {
    Paragraph {
        text: Text,
        prefix: String,
        heading: u8,
        quote: bool,
        depth: usize,
    },
    Code(String, String),
    Table(Vec<Vec<String>>),
    Rule,
}
impl Text {
    fn add(&mut self, s: &str, style: Style) {
        let at = self.value.len();
        self.value.push_str(s);
        if !s.is_empty() && style != Style::default() {
            self.spans.push((at..self.value.len(), style));
        }
    }
    fn append(&mut self, node: &Node, mut style: Style) {
        match node {
            Node::Strong(_) => style.bold = true,
            Node::Emphasis(_) => style.italic = true,
            Node::Delete(_) => style.strike = true,
            Node::InlineCode(_) => style.code = true,
            Node::Link(_) | Node::LinkReference(_) => style.link = true,
            Node::Image(img) => {
                self.add(&img.alt, style);
                return;
            }
            Node::Break(_) => {
                self.add("\n", style);
                return;
            }
            _ => {}
        }
        if let Some(children) = node.children() {
            for c in children {
                self.append(c, style)
            }
        } else {
            self.add(&node.to_string(), style)
        }
    }
}
fn collect(out: &mut Vec<Block>, node: &Node, depth: usize, prefix: &str, quote: bool) {
    match node {
        Node::List(l) => {
            for (n, elem) in l.children.iter().enumerate() {
                let Node::ListItem(item) = elem else { continue };
                let mark = match item.checked {
                    Some(true) => "☑".into(),
                    Some(false) => "☐".into(),
                    None if l.ordered => format!("{}.", l.start.unwrap_or(1) as usize + n),
                    None => "•".into(),
                };
                for (i, c) in item.children.iter().enumerate() {
                    collect(out, c, depth + 1, if i == 0 { &mark } else { "" }, quote);
                }
            }
        }
        Node::Blockquote(b) => {
            for c in &b.children {
                collect(out, c, depth, "", true);
            }
        }
        Node::Code(c) => out.push(Block::Code(
            c.lang.clone().unwrap_or_default(),
            c.value.clone(),
        )),
        Node::Table(t) => out.push(Block::Table(
            t.children
                .iter()
                .filter_map(|r| r.children())
                .map(|r| r.iter().map(Node::to_string).collect())
                .collect(),
        )),
        Node::ThematicBreak(_) => out.push(Block::Rule),
        _ => {
            let mut text = Text::default();
            text.append(node, Style::default());
            let heading = match node {
                Node::Heading(h) => h.depth,
                _ => 0,
            };
            if !text.value.is_empty() {
                out.push(Block::Paragraph {
                    text,
                    prefix: prefix.into(),
                    heading,
                    quote,
                    depth,
                });
            }
        }
    }
}
pub fn blocks(source: &str) -> Vec<Block> {
    let mut out = vec![];
    if let Ok(Node::Root(doc)) = to_mdast(source, &ParseOptions::gfm()) {
        for c in &doc.children {
            collect(&mut out, c, 0, "", false);
        }
    }
    if out.is_empty() && !source.is_empty() {
        out.push(Block::Paragraph {
            text: Text {
                value: source.to_string(),
                ..Default::default()
            },
            prefix: String::new(),
            heading: 0,
            depth: 0,
            quote: false,
        });
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_sample_and_rich_text() {
        let state: crate::wire::State = serde_json::from_str(include_str!("preview.json")).unwrap();
        let answer = state
            .messages
            .iter()
            .find(|m| matches!(m.role, crate::wire::Role::Assistant))
            .expect("the example ends with a rich-text answer");
        let layout = blocks(&answer.text);
        assert_eq!(layout.len(), 4);
        assert!(matches!(&layout[1],Block::Paragraph{prefix,..} if prefix=="•"));
        let layout = blocks(
            "**Привет** `λ`\n\n- [x] OK\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```sh\nls -l\n```",
        );
        let Block::Paragraph { text, .. } = &layout[0] else {
            panic!()
        };
        assert_eq!(&text.value[text.spans[0].0.clone()], "Привет");
        assert!(text.spans[1].1.code);
        assert!(matches!(&layout[2],Block::Table(rows) if rows[1][1]=="2"));
        assert!(matches!(&layout[3],Block::Code(lang,src) if lang=="sh" && src=="ls -l"));
    }
}
