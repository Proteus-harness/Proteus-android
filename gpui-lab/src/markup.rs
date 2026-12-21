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
pub struct Placement {
    pub prefix: String,
    pub quote: bool,
    pub depth: usize,
}
impl Placement {
    fn new(depth: usize, prefix: &str, quote: bool) -> Self {
        Self {
            prefix: prefix.into(),
            quote,
            depth,
        }
    }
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
    Code(String, String, Placement),
    Table(Vec<Vec<String>>, Placement),
    Rule(Placement),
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
            Node::Text(text) => {
                self.add(&text.value, style);
                return;
            }
            Node::InlineCode(code) => {
                style.code = true;
                self.add(&code.value, style);
                return;
            }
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
fn collect_children(
    out: &mut Vec<Block>,
    children: Vec<Node>,
    depth: usize,
    prefix: &str,
    quote: bool,
) {
    let first = out.len();
    for child in children {
        let prefix = if out.len() == first { prefix } else { "" };
        collect(out, child, depth, prefix, quote);
    }
}

fn collect(out: &mut Vec<Block>, node: Node, depth: usize, prefix: &str, quote: bool) {
    match node {
        Node::List(l) => {
            for (n, elem) in l.children.into_iter().enumerate() {
                let Node::ListItem(item) = elem else { continue };
                let mark = match item.checked {
                    Some(true) => "☑".into(),
                    Some(false) => "☐".into(),
                    None if l.ordered => format!("{}.", l.start.unwrap_or(1) as usize + n),
                    None => "•".into(),
                };
                collect_children(out, item.children, depth + 1, &mark, quote);
            }
        }
        // A quotation inside a list still owns that item's marker.
        Node::Blockquote(b) => collect_children(out, b.children, depth, prefix, true),
        Node::Code(c) => out.push(Block::Code(
            c.lang.unwrap_or_default(),
            c.value,
            Placement::new(depth, prefix, quote),
        )),
        Node::Table(t) => out.push(Block::Table(
            t.children
                .iter()
                .filter_map(|r| r.children())
                .map(|r| r.iter().map(Node::to_string).collect())
                .collect(),
            Placement::new(depth, prefix, quote),
        )),
        Node::ThematicBreak(_) => out.push(Block::Rule(Placement::new(depth, prefix, quote))),
        _ => {
            let mut text = Text::default();
            text.append(&node, Style::default());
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
        for c in doc.children {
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
    fn code_block_takes_the_parser_owned_code_and_language() {
        let Node::Root(mut ast) = to_mdast("```text\nαβγ\n```", &ParseOptions::gfm()).unwrap()
        else {
            panic!("expected a markdown document");
        };
        let node = ast.children.pop().unwrap();
        let Node::Code(original) = &node else {
            panic!("expected a code block");
        };
        let body = original.value.as_ptr();
        let language = original.lang.as_ref().unwrap().as_ptr();
        let mut out = Vec::new();
        collect(&mut out, node, 0, "", false);
        let [Block::Code(lang, value, _)] = out.as_slice() else {
            panic!("expected a projected code block");
        };
        assert_eq!((lang.as_str(), value.as_str()), ("text", "αβγ"));
        assert_eq!(value.as_ptr(), body);
        assert_eq!(lang.as_ptr(), language);
    }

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
        assert!(matches!(&layout[2],Block::Table(rows, _) if rows[1][1]=="2"));
        assert!(matches!(&layout[3],Block::Code(lang,src,_) if lang=="sh" && src=="ls -l"));
    }
}
