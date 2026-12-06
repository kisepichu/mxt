//! HTML message bodies (`formatted_body` in `org.matrix.custom.html`) to core
//! rich text.

use std::{cell::RefCell, rc::Rc};

use matrix_sdk::ruma::{
    html::{
        Attribute, ElementData, Html, NodeData, NodeRef,
        matrix::{AnchorUri, MatrixElement, MatrixElementData},
    },
    matrix_uri::MatrixId,
};
use mxt_core::{
    ids::UserId,
    rich::{Block, CodeRun, Inline, MentionTarget, RichText, Style},
};

use crate::matrix_to;

/// Elements nested deeper than this are dropped, as the SDK's sanitizer drops
/// them (the Matrix specification's limit). This also bounds the recursion.
const MAX_DEPTH: usize = 100;

/// Renders a `formatted_body` (`org.matrix.custom.html`) into `RichText`.
/// Malformed HTML is read the way a browser reads it, so its text is kept.
pub fn render_html(html: &str) -> RichText {
    let html = Html::parse(html);
    let mut blocks = Blocks::default();
    for node in html.children() {
        blocks.node(&node, &Inherited::default(), 0);
    }
    RichText {
        blocks: blocks.finish(),
    }
}

/// What an element passes on to its content.
#[derive(Clone, Default)]
struct Inherited {
    style: Style,
    /// The `<a>` the content is in.
    link: Option<Rc<Link>>,
}

impl Inherited {
    fn styled(&self, change: impl FnOnce(&mut Style)) -> Inherited {
        let mut inherited = self.clone();
        change(&mut inherited.style);
        inherited
    }
}

/// The target of an `<a>`: a URL, or a user or a room as a mention, which
/// keeps the `href` as written (`url`, `via` included) for `message.open`.
enum Link {
    Url(String),
    Mention { target: MentionTarget, url: String },
}

/// Blocks in the making: the finished ones and the paragraph being filled.
#[derive(Default)]
struct Blocks {
    blocks: Vec<Block>,
    line: Line,
}

impl Blocks {
    /// The blocks of `node`'s content.
    fn of(node: &NodeRef, inherited: &Inherited, depth: usize) -> Vec<Block> {
        let mut blocks = Blocks::default();
        blocks.children(node, inherited, depth);
        blocks.finish()
    }

    fn finish(mut self) -> Vec<Block> {
        self.end_paragraph();
        self.blocks
    }

    fn end_paragraph(&mut self) {
        if let Some(inlines) = std::mem::take(&mut self.line).finish() {
            self.blocks.push(Block::Paragraph(inlines));
        }
    }

    fn push_block(&mut self, block: Block) {
        self.end_paragraph();
        self.blocks.push(block);
    }

    /// `depth` is the number of elements around `node`.
    fn node(&mut self, node: &NodeRef, inherited: &Inherited, depth: usize) {
        match node.data() {
            NodeData::Text(text) => self.line.text(&text.borrow(), inherited),
            NodeData::Element(element) if depth < MAX_DEPTH => {
                self.element(node, element, inherited, depth);
            }
            _ => {}
        }
    }

    fn children(&mut self, node: &NodeRef, inherited: &Inherited, depth: usize) {
        for child in node.children() {
            self.node(&child, inherited, depth + 1);
        }
    }

    /// `node`'s content as paragraphs of their own.
    fn block(&mut self, node: &NodeRef, inherited: &Inherited, depth: usize) {
        self.end_paragraph();
        self.children(node, inherited, depth);
        self.end_paragraph();
    }

    fn element(
        &mut self,
        node: &NodeRef,
        element: &ElementData,
        inherited: &Inherited,
        depth: usize,
    ) {
        let MatrixElementData {
            element: kind,
            attrs,
        } = to_matrix(element);
        match kind {
            // The reply fallback: the timeline shows the reply preview instead.
            MatrixElement::MatrixReply => {}
            MatrixElement::P | MatrixElement::Div(_) => self.block(node, inherited, depth),
            MatrixElement::H(_) => self.block(node, &inherited.styled(|s| s.bold = true), depth),
            MatrixElement::Blockquote => {
                self.push_block(Block::Quote(Blocks::of(node, inherited, depth)));
            }
            MatrixElement::Ul => self.list(node, false, 1, inherited, depth),
            MatrixElement::Ol(list) => {
                // A start that is not a natural number counts from 1.
                let start = list.start.and_then(|start| u64::try_from(start).ok());
                self.list(node, true, start.unwrap_or(1), inherited, depth);
            }
            MatrixElement::Pre => {
                self.push_block(code_block(node, inherited.style.spoiler, depth));
            }
            MatrixElement::Br => self.line.line_break(),
            // Rich text has no tables, rules or disclosures; their parts keep
            // their text on lines of their own, table cells separated by spaces.
            MatrixElement::Hr
            | MatrixElement::Table
            | MatrixElement::Thead
            | MatrixElement::Tbody
            | MatrixElement::Tr
            | MatrixElement::Caption
            | MatrixElement::Li
            | MatrixElement::Details
            | MatrixElement::Summary => self.block(node, inherited, depth),
            MatrixElement::Td | MatrixElement::Th => {
                self.line.space(inherited);
                self.children(node, inherited, depth);
                self.line.space(inherited);
            }
            MatrixElement::Strong | MatrixElement::B => {
                self.children(node, &inherited.styled(|s| s.bold = true), depth);
            }
            MatrixElement::Em | MatrixElement::I => {
                self.children(node, &inherited.styled(|s| s.italic = true), depth);
            }
            MatrixElement::Del | MatrixElement::S => {
                self.children(node, &inherited.styled(|s| s.strike = true), depth);
            }
            // Deprecated, so ruma does not type it.
            MatrixElement::Other(name) if &*name.local == "strike" => {
                self.children(node, &inherited.styled(|s| s.strike = true), depth);
            }
            MatrixElement::Code(_) => {
                self.children(node, &inherited.styled(|s| s.code = true), depth);
            }
            MatrixElement::Span(span) if span.spoiler.is_some() => {
                self.children(node, &inherited.styled(|s| s.spoiler = true), depth);
            }
            MatrixElement::A(anchor) => {
                let href = anchor.href.as_ref().zip(attribute(element, "href"));
                let link = href.map(|(href, raw)| {
                    Rc::new(match mention(href) {
                        Some(target) => Link::Mention { target, url: raw },
                        None => Link::Url(raw),
                    })
                });
                let inherited = Inherited {
                    link,
                    ..inherited.clone()
                };
                self.children(node, &inherited, depth);
            }
            MatrixElement::Img(image) => {
                let alt = image.alt.as_deref().unwrap_or_default();
                if attrs
                    .iter()
                    .any(|attr| &*attr.name.local == "data-mx-emoticon")
                {
                    self.line.emoticon(alt.to_owned(), inherited.style.spoiler);
                } else {
                    self.line.text(alt, inherited);
                }
            }
            // Unknown elements and the ones without a rich text form (`<u>`,
            // `<sup>`, colored spans) keep their text.
            _ => self.children(node, inherited, depth),
        }
    }

    /// Content between `<li>` items belongs to the item before it.
    fn list(
        &mut self,
        node: &NodeRef,
        ordered: bool,
        start: u64,
        inherited: &Inherited,
        depth: usize,
    ) {
        let mut items: Vec<Blocks> = Vec::new();
        for child in node.children() {
            let is_item = child
                .as_element()
                .is_some_and(|element| &*element.name.local == "li");
            if is_item {
                let mut item = Blocks::default();
                item.children(&child, inherited, depth + 1);
                items.push(item);
            } else if let Some(item) = items.last_mut() {
                item.node(&child, inherited, depth + 1);
            } else if !is_blank(&child) {
                let mut item = Blocks::default();
                item.node(&child, inherited, depth + 1);
                items.push(item);
            }
        }
        let items = items.into_iter().map(Blocks::finish).collect();
        self.push_block(Block::List {
            ordered,
            start,
            items,
        });
    }
}

/// The inline content of the paragraph being filled.
#[derive(Default)]
struct Line {
    inlines: Vec<Inline>,
    /// The `<a>` of the last inline, so the text of one `<a>` stays one inline.
    last_link: Option<Rc<Link>>,
    /// Whitespace waiting for the next word, with what it inherited: a browser
    /// collapses a run of whitespace into one space, and drops it at the start
    /// and the end of a line.
    space: Option<Inherited>,
}

impl Line {
    /// The paragraph's inlines; `None` when there is no paragraph.
    fn finish(mut self) -> Option<Vec<Inline>> {
        // A `<br>` at the end of a paragraph adds no empty line in a browser,
        // but a paragraph of only a `<br>` is a blank line: rich text
        // composers separate paragraphs with `<p><br></p>`.
        if matches!(self.inlines.last(), Some(Inline::LineBreak)) {
            self.inlines.pop();
            if self.inlines.is_empty() {
                return Some(self.inlines);
            }
        }
        (!self.inlines.is_empty()).then_some(self.inlines)
    }

    fn text(&mut self, text: &str, inherited: &Inherited) {
        for (index, word) in text.split(is_space).enumerate() {
            if index > 0 {
                self.space(inherited);
            }
            if !word.is_empty() {
                self.word(word, inherited);
            }
        }
    }

    fn space(&mut self, inherited: &Inherited) {
        let line_start = matches!(self.inlines.last(), None | Some(Inline::LineBreak));
        if self.space.is_none() && !line_start {
            self.space = Some(inherited.clone());
        }
    }

    fn word(&mut self, word: &str, inherited: &Inherited) {
        self.flush_space(inherited.link.as_ref());
        self.push(word, inherited.style, inherited.link.clone());
    }

    fn emoticon(&mut self, alt: String, spoiler: bool) {
        self.flush_space(None);
        self.inlines.push(Inline::Emoticon { alt, spoiler });
        self.last_link = None;
    }

    fn line_break(&mut self) {
        self.space = None;
        self.inlines.push(Inline::LineBreak);
        self.last_link = None;
    }

    /// Writes the waiting space before content in `next_link`. A space in an
    /// `<a>` belongs to it only between two of its words, so a mention's text
    /// neither starts nor ends with a space.
    fn flush_space(&mut self, next_link: Option<&Rc<Link>>) {
        if let Some(space) = self.space.take() {
            let same = |link: &Rc<Link>, other: Option<&Rc<Link>>| {
                other.is_some_and(|other| Rc::ptr_eq(link, other))
            };
            let link = space
                .link
                .filter(|link| same(link, next_link) && same(link, self.last_link.as_ref()));
            self.push(" ", space.style, link);
        }
    }

    /// Appends to the last inline when it has the same style and `<a>`.
    fn push(&mut self, text: &str, style: Style, link: Option<Rc<Link>>) {
        let same_link = match (&self.last_link, &link) {
            (None, None) => true,
            (Some(last), Some(link)) => Rc::ptr_eq(last, link),
            _ => false,
        };
        if same_link {
            match self.inlines.last_mut() {
                Some(
                    Inline::Text {
                        text: last,
                        style: last_style,
                    }
                    | Inline::Link {
                        text: last,
                        style: last_style,
                        ..
                    },
                ) if *last_style == style => {
                    last.push_str(text);
                    return;
                }
                // All of the `<a>`'s text is the mention, which has no style
                // but is hidden when a spoiler covers any of it.
                Some(Inline::Mention {
                    text: last,
                    spoiler,
                    ..
                }) => {
                    last.push_str(text);
                    *spoiler |= style.spoiler;
                    return;
                }
                _ => {}
            }
        }
        let text = text.to_owned();
        self.inlines.push(match link.as_deref() {
            None => Inline::Text { text, style },
            Some(Link::Url(url)) => Inline::Link {
                text,
                url: url.clone(),
                style,
            },
            Some(Link::Mention { target, url }) => Inline::Mention {
                text,
                target: target.clone(),
                url: url.clone(),
                spoiler: style.spoiler,
            },
        });
        self.last_link = link;
    }
}

/// A `<pre>` as a code block: its text as written, with the language of the
/// `<code>` inside it, and the spoilers in it; all of it is spoiler text
/// when the `<pre>` is in a spoiler (`spoiler`).
fn code_block(pre: &NodeRef, spoiler: bool, depth: usize) -> Block {
    let language = pre
        .children()
        .find_map(|child| match to_matrix(child.as_element()?).element {
            MatrixElement::Code(code) => code.language.map(|language| language.to_string()),
            _ => None,
        });
    let mut runs = Vec::new();
    code_runs(pre, spoiler, depth, &mut runs);
    // The newline before `</code></pre>` ends the last line; it is not an
    // empty line.
    if let Some(last) = runs.last_mut()
        && last.text.ends_with('\n')
    {
        last.text.pop();
        if last.text.is_empty() {
            runs.pop();
        }
    }
    Block::Code { language, runs }
}

/// The text in `node` as written, with `<br>` as a newline, as runs of
/// spoiler text and other text; `spoiler` when `node` is in a spoiler.
/// Other elements keep only their text.
fn code_runs(node: &NodeRef, spoiler: bool, depth: usize, runs: &mut Vec<CodeRun>) {
    for child in node.children() {
        match child.data() {
            NodeData::Text(text) => push_run(runs, &text.borrow(), spoiler),
            NodeData::Element(element) if depth + 1 < MAX_DEPTH => {
                match to_matrix(element).element {
                    MatrixElement::Br => push_run(runs, "\n", spoiler),
                    MatrixElement::Span(span) if span.spoiler.is_some() => {
                        code_runs(&child, true, depth + 1, runs);
                    }
                    _ => code_runs(&child, spoiler, depth + 1, runs),
                }
            }
            _ => {}
        }
    }
}

/// Appends `text` to the last run when it is the same kind of text.
fn push_run(runs: &mut Vec<CodeRun>, text: &str, spoiler: bool) {
    match runs.last_mut() {
        Some(last) if last.spoiler == spoiler => last.text.push_str(text),
        _ if text.is_empty() => {}
        _ => runs.push(CodeRun {
            text: text.to_owned(),
            spoiler,
        }),
    }
}

/// The user or room a `matrix.to` or `matrix:` link points to, for a
/// mention, which keeps the link (see `Link::Mention`); event links are
/// plain links.
fn mention(href: &AnchorUri) -> Option<MentionTarget> {
    let id = match href {
        AnchorUri::Matrix(uri) => uri.id(),
        AnchorUri::MatrixTo(uri) => uri.id(),
        _ => return None,
    };
    match id {
        MatrixId::User(user) => Some(MentionTarget::User(UserId::new(user.as_str()))),
        MatrixId::Room(room) => Some(MentionTarget::Room(room.to_string())),
        MatrixId::RoomAlias(alias) => Some(MentionTarget::Room(alias.to_string())),
        _ => None,
    }
}

/// `element.to_matrix()` without an `href` that would make ruma panic
/// (`matrix_to::is_safe`), so such an `<a>` renders as its text. Every
/// element is read through this, never through `ElementData::to_matrix`,
/// which `clippy.toml` refuses everywhere else.
#[expect(
    clippy::disallowed_methods,
    reason = "the one reader of elements, behind `matrix_to::is_safe`"
)]
fn to_matrix(element: &ElementData) -> MatrixElementData {
    let is_unsafe_href =
        |attr: &Attribute| &*attr.name.local == "href" && !matrix_to::is_safe(&attr.value);
    let attrs = element.attrs.borrow();
    if !attrs.iter().any(is_unsafe_href) {
        return element.to_matrix();
    }
    let safe = attrs.iter().filter(|attr| !is_unsafe_href(attr)).cloned();
    ElementData {
        name: element.name.clone(),
        attrs: RefCell::new(safe.collect()),
    }
    .to_matrix()
}

fn attribute(element: &ElementData, name: &str) -> Option<String> {
    element
        .attrs
        .borrow()
        .iter()
        .find(|attr| &*attr.name.local == name)
        .map(|attr| attr.value.to_string())
}

/// Whitespace text, or a comment.
fn is_blank(node: &NodeRef) -> bool {
    match node.data() {
        NodeData::Text(text) => text.borrow().chars().all(is_space),
        NodeData::Element(_) => false,
        _ => true,
    }
}

/// HTML's whitespace; other spaces, such as U+00A0, are kept.
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0C' | '\r')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styled(text: &str, change: impl FnOnce(&mut Style)) -> Inline {
        let mut style = Style::default();
        change(&mut style);
        Inline::Text {
            text: text.into(),
            style,
        }
    }
    fn text(text: &str) -> Inline {
        styled(text, |_| {})
    }
    fn bold(text: &str) -> Inline {
        styled(text, |s| s.bold = true)
    }
    fn italic(text: &str) -> Inline {
        styled(text, |s| s.italic = true)
    }
    fn paragraph(inlines: Vec<Inline>) -> Block {
        Block::Paragraph(inlines)
    }
    fn plain(s: &str) -> Block {
        paragraph(vec![text(s)])
    }
    /// A mention from an `<a>` whose `href` is `url`.
    fn mention(text: &str, target: MentionTarget, url: &str) -> Inline {
        Inline::Mention {
            text: text.into(),
            target,
            url: url.into(),
            spoiler: false,
        }
    }
    fn user(id: &str) -> MentionTarget {
        MentionTarget::User(UserId::new(id))
    }
    fn link(text: &str, url: &str, style: Style) -> Inline {
        Inline::Link {
            text: text.into(),
            url: url.into(),
            style,
        }
    }
    fn blocks(html: &str) -> Vec<Block> {
        render_html(html).blocks
    }

    #[test]
    fn p_and_div_are_paragraphs() {
        assert_eq!(
            blocks("<p>one</p><div>two</div>three"),
            vec![plain("one"), plain("two"), plain("three")]
        );
    }

    #[test]
    fn br_is_a_line_break() {
        assert_eq!(
            blocks("one<br>two<br/>three<br>"),
            vec![paragraph(vec![
                text("one"),
                Inline::LineBreak,
                text("two"),
                Inline::LineBreak,
                text("three"),
            ])]
        );
    }

    #[test]
    fn a_paragraph_of_only_a_br_is_a_blank_line() {
        assert_eq!(
            blocks("<p>one</p><p><br></p><p>two<br></p>"),
            vec![plain("one"), paragraph(Vec::new()), plain("two")]
        );
    }

    #[test]
    fn strong_and_b_are_bold_em_and_i_italic() {
        let both = styled("both", |s| {
            s.bold = true;
            s.italic = true;
        });
        assert_eq!(
            blocks("<strong>a</strong> <b>b <i>both</i></b> <em>c</em> <i>d</i>"),
            vec![paragraph(vec![
                bold("a"),
                text(" "),
                bold("b "),
                both,
                text(" "),
                italic("c"),
                text(" "),
                italic("d"),
            ])]
        );
    }

    #[test]
    fn del_s_and_strike_are_strikethrough() {
        assert_eq!(
            blocks("<del>a</del><s>b</s><strike>c</strike>"),
            vec![paragraph(vec![styled("abc", |s| s.strike = true)])]
        );
    }

    #[test]
    fn code_is_inline_code() {
        assert_eq!(
            blocks("run <code>cargo test</code>"),
            vec![paragraph(vec![
                text("run "),
                styled("cargo test", |s| s.code = true),
            ])]
        );
    }

    #[test]
    fn spans_with_data_mx_spoiler_are_spoilers() {
        let spoiler = |t| styled(t, |s| s.spoiler = true);
        assert_eq!(
            blocks(
                "<span data-mx-spoiler>secret</span> and \
                 <span data-mx-spoiler=\"plot\">twist</span><span data-mx-color=\"#ff0000\">red</span>"
            ),
            vec![paragraph(vec![
                spoiler("secret"),
                text(" and "),
                spoiler("twist"),
                text("red"),
            ])]
        );
    }

    #[test]
    fn mentions_and_emoticons_in_spoilers_are_spoilers() {
        let spoiler = |t| styled(t, |s| s.spoiler = true);
        let alice = "<a href=\"https://matrix.to/#/@alice:example.org\">Alice</a>";
        let cat = "<img data-mx-emoticon src=\"mxc://example.org/abc\" alt=\":cat:\">";
        let pill = |spoiler| Inline::Mention {
            text: "Alice".into(),
            target: user("@alice:example.org"),
            url: "https://matrix.to/#/@alice:example.org".into(),
            spoiler,
        };
        assert_eq!(
            blocks(&format!(
                "<span data-mx-spoiler>{alice} {cat}</span> {alice} {cat} \
                 <a href=\"https://matrix.to/#/@alice:example.org\">Al<span data-mx-spoiler>ice</span></a>"
            )),
            vec![paragraph(vec![
                pill(true),
                spoiler(" "),
                Inline::Emoticon {
                    alt: ":cat:".into(),
                    spoiler: true,
                },
                text(" "),
                pill(false),
                text(" "),
                Inline::Emoticon {
                    alt: ":cat:".into(),
                    spoiler: false,
                },
                text(" "),
                // A spoiler over part of a mention hides all of it.
                pill(true),
            ])]
        );
    }

    fn code(language: Option<&str>, runs: &[(&str, bool)]) -> Block {
        Block::Code {
            language: language.map(str::to_owned),
            runs: runs
                .iter()
                .map(|&(text, spoiler)| CodeRun {
                    text: text.into(),
                    spoiler,
                })
                .collect(),
        }
    }

    #[test]
    fn pre_code_is_a_code_block_with_its_language() {
        assert_eq!(
            blocks(
                "<pre><code class=\"language-rust\">fn main() {\n    println!(\"hi\");\n}\n</code></pre>\
                 <pre><code>a  b\n\nc\n</code></pre>"
            ),
            vec![
                code(
                    Some("rust"),
                    &[("fn main() {\n    println!(\"hi\");\n}", false)]
                ),
                code(None, &[("a  b\n\nc", false)]),
            ]
        );
    }

    #[test]
    fn code_blocks_in_spoilers_are_spoilers() {
        let rich = render_html(
            "<span data-mx-spoiler>the answer: <pre><code class=\"language-py\">\
             print(42)\n</code></pre></span><blockquote><span data-mx-spoiler>\
             <pre>quo<span data-mx-spoiler>ted</span></pre></span></blockquote><pre>shown</pre>",
        );
        assert_eq!(
            rich.blocks,
            vec![
                paragraph(vec![styled("the answer:", |s| s.spoiler = true)]),
                code(Some("py"), &[("print(42)", true)]),
                Block::Quote(vec![code(None, &[("quoted", true)])]),
                code(None, &[("shown", false)]),
            ]
        );
        // A reply preview shows none of their text.
        assert_eq!(
            rich.to_plain_hiding_spoilers(),
            "[spoiler]\n[spoiler]\n> [spoiler]\nshown"
        );
    }

    #[test]
    fn spoilers_in_code_blocks_are_spoiler_runs() {
        let rich = render_html(
            "<pre><code>x = <span data-mx-spoiler>secret</span>\n\
             <b>y</b> = <span data-mx-spoiler>two<br>lines</span>\n</code></pre>",
        );
        assert_eq!(
            rich.blocks,
            vec![code(
                None,
                &[
                    ("x = ", false),
                    ("secret", true),
                    ("\ny = ", false),
                    ("two\nlines", true),
                ]
            )]
        );
        assert_eq!(rich.to_plain(), "x = secret\ny = two\nlines");
        // A reply preview hides them.
        assert_eq!(
            rich.to_plain_hiding_spoilers(),
            "x = [spoiler]\ny = [spoiler]"
        );
    }

    #[test]
    fn blockquote_is_a_quote() {
        assert_eq!(
            blocks("<blockquote><p>quoted <b>text</b></p></blockquote><p>reply</p>"),
            vec![
                Block::Quote(vec![paragraph(vec![text("quoted "), bold("text")])]),
                plain("reply"),
            ]
        );
    }

    #[test]
    fn ul_and_ol_are_lists_and_ol_starts_at_its_start() {
        assert_eq!(
            blocks(
                "<ul>\n<li>a</li>\n<li>b<ul><li>c</li></ul></li>\n</ul>\
                 <ol start=\"3\">\n<li>x</li>\n<li><p>y</p></li>\n</ol><ol><li>z</li></ol>"
            ),
            vec![
                Block::List {
                    ordered: false,
                    start: 1,
                    items: vec![
                        vec![plain("a")],
                        vec![
                            plain("b"),
                            Block::List {
                                ordered: false,
                                start: 1,
                                items: vec![vec![plain("c")]],
                            },
                        ],
                    ],
                },
                Block::List {
                    ordered: true,
                    start: 3,
                    items: vec![vec![plain("x")], vec![plain("y")]],
                },
                Block::List {
                    ordered: true,
                    start: 1,
                    items: vec![vec![plain("z")]],
                },
            ]
        );
    }

    #[test]
    fn matrix_to_links_to_users_and_rooms_are_mentions() {
        assert_eq!(
            blocks(
                "<a href=\"https://matrix.to/#/@alice:example.org\">Alice  Smith</a> in \
                 <a href=\"https://matrix.to/#/#room:example.org\">#room:example.org</a> and \
                 <a href=\"https://matrix.to/#/%21abc%3Aexample.org\">a <b>room</b></a>, cc\
                 <a href=\"https://matrix.to/#/@bob:example.org\"> Bob</a>"
            ),
            vec![paragraph(vec![
                mention(
                    "Alice Smith",
                    user("@alice:example.org"),
                    "https://matrix.to/#/@alice:example.org"
                ),
                text(" in "),
                mention(
                    "#room:example.org",
                    MentionTarget::Room("#room:example.org".into()),
                    "https://matrix.to/#/#room:example.org"
                ),
                text(" and "),
                mention(
                    "a room",
                    MentionTarget::Room("!abc:example.org".into()),
                    "https://matrix.to/#/%21abc%3Aexample.org"
                ),
                // A space at the start of an `<a>` is not part of its text.
                text(", cc "),
                mention(
                    "Bob",
                    user("@bob:example.org"),
                    "https://matrix.to/#/@bob:example.org"
                ),
            ])]
        );
    }

    /// A mention keeps its `href` as written, `via` included, for `gx`
    /// (design, "HTML bodies"); a link to an event stays a link.
    #[test]
    fn a_mention_keeps_its_href_as_written() {
        let room = "https://matrix.to/#/#mxt:example.org?via=other.org";
        let event = "https://matrix.to/#/#mxt:example.org/$event:example.org?via=other.org";
        assert_eq!(
            blocks(&format!(
                "<a href=\"{room}\">#mxt</a> \
                 <a href=\"matrix:u/alice:example.org\">Alice</a> \
                 <a href=\"{event}\">this</a>"
            )),
            vec![paragraph(vec![
                mention("#mxt", MentionTarget::Room("#mxt:example.org".into()), room),
                text(" "),
                mention(
                    "Alice",
                    user("@alice:example.org"),
                    "matrix:u/alice:example.org"
                ),
                text(" "),
                link("this", event, Style::default()),
            ])]
        );
    }

    #[test]
    fn other_links_are_links() {
        let event = "https://matrix.to/#/!abc:example.org/$event?via=example.org";
        let bold = Style {
            bold: true,
            ..Style::default()
        };
        assert_eq!(
            blocks(&format!(
                "see <a href=\"https://example.org/docs\">the <b>docs</b> </a>or \
                 <a href=\"{event}\">this message</a>"
            )),
            vec![paragraph(vec![
                text("see "),
                link("the ", "https://example.org/docs", Style::default()),
                link("docs", "https://example.org/docs", bold),
                text(" or "),
                link("this message", event, Style::default()),
            ])]
        );
    }

    #[test]
    fn matrix_uris_to_users_and_rooms_are_mentions() {
        let event = "matrix:roomid/abc:example.org/e/event?via=example.org";
        assert_eq!(
            blocks(&format!(
                "<a href=\"matrix:u/alice:example.org?action=chat\">Alice</a> in \
                 <a href=\"matrix:r/room:example.org\">a room</a> and \
                 <a href=\"matrix:roomid/abc:example.org?via=example.org\">another</a>: \
                 <a href=\"{event}\">this message</a>"
            )),
            vec![paragraph(vec![
                mention(
                    "Alice",
                    user("@alice:example.org"),
                    "matrix:u/alice:example.org?action=chat"
                ),
                text(" in "),
                mention(
                    "a room",
                    MentionTarget::Room("#room:example.org".into()),
                    "matrix:r/room:example.org"
                ),
                text(" and "),
                mention(
                    "another",
                    MentionTarget::Room("!abc:example.org".into()),
                    "matrix:roomid/abc:example.org?via=example.org"
                ),
                text(": "),
                link("this message", event, Style::default()),
            ])]
        );
    }

    #[test]
    fn malformed_matrix_to_links_are_their_text() {
        // All but `#/x//` and `#///` make ruma-common 0.20.2 panic.
        for href in [
            "https://matrix.to/#///x",
            "https://matrix.to/#/x//",
            "https://matrix.to/#/!room:example.org//?via=example.org",
            "https://matrix.to/#///",
            "https://matrix.to/#/!room:example.org///",
            "https://matrix.to/#/$event:example.org///",
            "https://matrix.to/#/////",
        ] {
            // At the top level, as a child of a `<pre>` and deeper in one.
            assert_eq!(
                blocks(&format!(
                    "<a href=\"{href}\">x</a><pre><a href=\"{href}\">y</a></pre>\
                     <pre><code><a href=\"{href}\">z</a></code></pre>"
                )),
                vec![
                    plain("x"),
                    code(None, &[("y", false)]),
                    code(None, &[("z", false)]),
                ],
                "{href}"
            );
        }
    }

    /// ruma's `MatrixUri::parse` puts a sigil before each identifier, so
    /// empty ones do not make it panic.
    #[test]
    fn matrix_uris_with_empty_parts_keep_their_text() {
        for href in [
            "matrix:u//",
            "matrix:///",
            "matrix:roomid//e//",
            "matrix:r/room:example.org/e/",
        ] {
            assert_eq!(
                render_html(&format!("<a href=\"{href}\">x</a>")).to_plain(),
                "x",
                "{href}"
            );
        }
    }

    #[test]
    fn emoticon_images_are_their_alt_text() {
        assert_eq!(
            blocks(
                "hi <img data-mx-emoticon src=\"mxc://example.org/abc\" alt=\":wave:\" height=\"32\"> \
                 <img src=\"mxc://example.org/def\" alt=\"a cat\">"
            ),
            vec![paragraph(vec![
                text("hi "),
                Inline::Emoticon {
                    alt: ":wave:".into(),
                    spoiler: false,
                },
                text(" a cat"),
            ])]
        );
    }

    #[test]
    fn headings_are_bold_paragraphs() {
        let bold_italic = styled("x", |s| {
            s.bold = true;
            s.italic = true;
        });
        assert_eq!(
            blocks("<h1>Title</h1><h3>Sub <i>x</i></h3>text"),
            vec![
                paragraph(vec![bold("Title")]),
                paragraph(vec![bold("Sub "), bold_italic]),
                plain("text"),
            ]
        );
    }

    #[test]
    fn unknown_tags_keep_their_text() {
        assert_eq!(
            blocks(
                "<u>under</u> x<sup>2</sup> <custom-tag>kept</custom-tag>\
                 <table><tr><td>a</td><td>b</td></tr></table>"
            ),
            vec![plain("under x2 kept"), plain("a b")]
        );
    }

    #[test]
    fn whitespace_collapses_outside_pre() {
        assert_eq!(
            blocks("<p>  a \n\t b  </p>\n\n<p>c <b> d</b>\u{a0}e</p>"),
            vec![
                plain("a b"),
                paragraph(vec![text("c "), bold("d"), text("\u{a0}e")]),
            ]
        );
    }

    #[test]
    fn discord_bridge_body() {
        assert_eq!(
            blocks("<p>hello <a href=\"https://matrix.to/#/@discord_1:example.org\">Alice</a></p>"),
            vec![paragraph(vec![
                text("hello "),
                mention(
                    "Alice",
                    user("@discord_1:example.org"),
                    "https://matrix.to/#/@discord_1:example.org"
                ),
            ])]
        );
    }

    #[test]
    fn reply_fallback_is_dropped() {
        assert_eq!(
            blocks(
                "<mx-reply><blockquote>\
                 <a href=\"https://matrix.to/#/!room:example.org/$event\">In reply to</a> \
                 <a href=\"https://matrix.to/#/@bob:example.org\">@bob:example.org</a>\
                 <br>original</blockquote></mx-reply>answer"
            ),
            vec![plain("answer")]
        );
    }

    #[test]
    fn malformed_html_still_yields_its_text() {
        let rich =
            render_html("<p>unclosed <b>bold<div>block</p> tail &amp; <i>more</b><ul><li>item");
        let plain = rich.to_plain();
        assert_eq!(
            plain.split_whitespace().collect::<Vec<_>>(),
            [
                "unclosed", "bold", "block", "tail", "&", "more", "-", "item"
            ]
        );
    }

    #[test]
    fn elements_nested_deeper_than_max_depth_are_dropped() {
        // Far deeper than the limit, so the recursion would follow without it.
        let html = format!(
            "<b>top {}kept{}dropped",
            "<b>".repeat(MAX_DEPTH - 1),
            "<b>".repeat(1_000)
        );
        assert_eq!(blocks(&html), vec![paragraph(vec![bold("top kept")])]);
    }
}
