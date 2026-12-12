//! GitHub-flavored Markdown rendered with gpui-m3 components, parsed with
//! [pulldown-cmark](https://crates.io/crates/pulldown-cmark).
//!
//! [`parse_markdown`] turns text into [`MarkdownBlock`]s (pure, tested); [`Markdown`] renders
//! them and caches the parse by text, so a message that streams in token by token is parsed once
//! per change and not on every frame.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Bounds, ElementId, Font, FontFeatures, FontStyle, FontWeight, Hsla,
    InteractiveElement, InteractiveText, IntoElement, ParentElement, Pixels, RenderOnce,
    ScrollHandle, SharedString, StatefulInteractiveElement, StrikethroughStyle, Styled, StyledText, TextLayout,
    TextRun, Window, canvas, div, point, px, relative,
};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

use super::{
    BlockTarget, CodeBlock, Icon, PaintUnder, Selection, group_for, selectable_block_under, selection_root,
};
use crate::cache::{Lru, content_key};
use crate::motion::key;
use crate::theme::{MONO_FONT_FAMILY, Scheme, Theme, alpha, font_family, text};

/* ─────────── Model ─────────── */

/// Inline formatting of a run of text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InlineStyle {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    /// `inline code`
    pub code: bool,
    /// Part of a link (see [`RichText::links`]).
    pub link: bool,
}

/// Text with inline formatting: `spans` cover the whole text in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RichText {
    pub text: String,
    pub spans: Vec<(Range<usize>, InlineStyle)>,
    /// Link ranges and their destinations (bare `https://` URLs included).
    pub links: Vec<(Range<usize>, String)>,
}

impl RichText {
    /// Byte ranges of the `inline code` runs.
    pub fn code_ranges(&self) -> impl Iterator<Item = Range<usize>> + '_ {
        self.spans
            .iter()
            .filter(|(_, s)| s.code)
            .map(|(r, _)| r.clone())
    }

    /// The text without formatting, for tests and plain-text fallbacks.
    pub fn as_str(&self) -> &str {
        &self.text
    }
}

/// An image reference (`![alt](url "title")`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkdownImage {
    pub url: String,
    pub alt: String,
    pub title: String,
}

/// Horizontal alignment of a table column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColumnAlign {
    #[default]
    None,
    Left,
    Center,
    Right,
}

/// One list item: an optional task checkbox and its blocks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkdownItem {
    /// `Some(done)` for a task list item (`- [x]`).
    pub task: Option<bool>,
    pub blocks: Vec<MarkdownBlock>,
}

/// A block of a Markdown document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MarkdownBlock {
    Paragraph(RichText),
    Heading {
        level: u8,
        text: RichText,
    },
    /// A fenced or indented code block; `language` is the fence's info string.
    Code {
        language: String,
        code: String,
    },
    Quote(Vec<MarkdownBlock>),
    /// `start` is the first number of an ordered list, `None` for bullets.
    List {
        start: Option<u64>,
        items: Vec<MarkdownItem>,
    },
    Table {
        align: Vec<ColumnAlign>,
        head: Vec<RichText>,
        rows: Vec<Vec<RichText>>,
    },
    Rule,
    /// Images become blocks of their own, after the text of their paragraph.
    Image(MarkdownImage),
}

/* ─────────── Parser ─────────── */

#[derive(Default)]
struct Inline {
    rich: RichText,
    bold: u32,
    italic: u32,
    strike: u32,
    links: Vec<(usize, String)>,
    images: Vec<MarkdownImage>,
}

impl Inline {
    fn style(&self, code: bool) -> InlineStyle {
        InlineStyle {
            bold: self.bold > 0,
            italic: self.italic > 0,
            strike: self.strike > 0,
            code,
            link: !self.links.is_empty(),
        }
    }

    fn push(&mut self, text: &str, style: InlineStyle) {
        if text.is_empty() {
            return;
        }
        let start = self.rich.text.len();
        self.rich.text.push_str(text);
        let end = self.rich.text.len();
        match self.rich.spans.last_mut() {
            Some((range, last)) if *last == style && range.end == start => range.end = end,
            _ => self.rich.spans.push((start..end, style)),
        }
    }

    /// Plain text, with bare URLs turned into links outside links and code.
    fn text(&mut self, text: &str) {
        let style = self.style(false);
        if style.link {
            self.push(text, style);
            return;
        }
        let mut at = 0;
        for url in find_urls(text) {
            self.push(&text[at..url.start], style);
            let start = self.rich.text.len();
            self.push(
                &text[url.clone()],
                InlineStyle {
                    link: true,
                    ..style
                },
            );
            self.rich
                .links
                .push((start..self.rich.text.len(), text[url.clone()].to_string()));
            at = url.end;
        }
        self.push(&text[at..], style);
    }
}

enum Frame {
    Blocks(Vec<MarkdownBlock>),
    Quote(Vec<MarkdownBlock>),
    List {
        start: Option<u64>,
        items: Vec<MarkdownItem>,
    },
    Item(MarkdownItem),
    Table {
        align: Vec<ColumnAlign>,
        head: Vec<RichText>,
        rows: Vec<Vec<RichText>>,
        row: Vec<RichText>,
    },
}

struct Builder {
    frames: Vec<Frame>,
    inline: Option<Inline>,
    heading: Option<u8>,
    code: Option<(String, String)>,
    html: Option<String>,
    image: Option<MarkdownImage>,
    in_cell: bool,
}

impl Builder {
    fn push_block(&mut self, block: MarkdownBlock) {
        match self.frames.last_mut() {
            Some(Frame::Blocks(blocks) | Frame::Quote(blocks)) => blocks.push(block),
            Some(Frame::Item(item)) => item.blocks.push(block),
            // A list only holds items and a table only cells; nothing else lands there.
            Some(Frame::List { .. } | Frame::Table { .. }) | None => {}
        }
    }

    fn inline(&mut self) -> &mut Inline {
        self.inline.get_or_insert_with(Inline::default)
    }

    /// Ends the current run of inline content as a paragraph (or heading), with its images after.
    fn flush(&mut self) {
        let Some(inline) = self.inline.take() else {
            return;
        };
        let images = inline.images;
        let mut rich = inline.rich;
        trim_rich(&mut rich);
        if !rich.text.is_empty() {
            match self.heading.take() {
                Some(level) => self.push_block(MarkdownBlock::Heading { level, text: rich }),
                None => self.push_block(MarkdownBlock::Paragraph(rich)),
            }
        }
        for image in images {
            self.push_block(MarkdownBlock::Image(image));
        }
    }

    fn start(&mut self, tag: Tag) {
        match tag {
            Tag::Paragraph => self.flush(),
            Tag::Heading { level, .. } => {
                self.flush();
                self.heading = Some(level as u8);
            }
            Tag::BlockQuote(_) => {
                self.flush();
                self.frames.push(Frame::Quote(Vec::new()));
            }
            Tag::CodeBlock(kind) => {
                self.flush();
                let language = match kind {
                    CodeBlockKind::Fenced(info) => info.trim().to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                self.code = Some((language, String::new()));
            }
            Tag::HtmlBlock => {
                self.flush();
                self.html = Some(String::new());
            }
            Tag::List(start) => {
                self.flush();
                self.frames.push(Frame::List {
                    start,
                    items: Vec::new(),
                });
            }
            Tag::Item => {
                self.flush();
                self.frames.push(Frame::Item(MarkdownItem::default()));
            }
            Tag::Table(align) => {
                self.flush();
                self.frames.push(Frame::Table {
                    align: align
                        .into_iter()
                        .map(|a| match a {
                            Alignment::None => ColumnAlign::None,
                            Alignment::Left => ColumnAlign::Left,
                            Alignment::Center => ColumnAlign::Center,
                            Alignment::Right => ColumnAlign::Right,
                        })
                        .collect(),
                    head: Vec::new(),
                    rows: Vec::new(),
                    row: Vec::new(),
                });
            }
            Tag::TableCell => {
                self.in_cell = true;
                self.inline = Some(Inline::default());
            }
            Tag::Emphasis => self.inline().italic += 1,
            Tag::Strong => self.inline().bold += 1,
            Tag::Strikethrough => self.inline().strike += 1,
            Tag::Link { dest_url, .. } => {
                let inline = self.inline();
                let at = inline.rich.text.len();
                inline.links.push((at, dest_url.to_string()));
            }
            Tag::Image {
                dest_url, title, ..
            } => {
                self.image = Some(MarkdownImage {
                    url: dest_url.to_string(),
                    alt: String::new(),
                    title: title.to_string(),
                });
            }
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph | TagEnd::Heading(_) => self.flush(),
            TagEnd::BlockQuote(_) => {
                self.flush();
                if let Some(Frame::Quote(blocks)) = self.frames.pop() {
                    self.push_block(MarkdownBlock::Quote(blocks));
                }
            }
            TagEnd::CodeBlock => {
                if let Some((language, mut code)) = self.code.take() {
                    if code.ends_with('\n') {
                        code.pop();
                    }
                    self.push_block(MarkdownBlock::Code { language, code });
                }
            }
            TagEnd::HtmlBlock => {
                if let Some(html) = self.html.take() {
                    let plain = strip_tags(&html);
                    let plain = plain.trim();
                    if !plain.is_empty() {
                        let mut inline = Inline::default();
                        inline.text(plain);
                        self.push_block(MarkdownBlock::Paragraph(inline.rich));
                    }
                }
            }
            TagEnd::Item => {
                self.flush();
                if let Some(Frame::Item(item)) = self.frames.pop()
                    && let Some(Frame::List { items, .. }) = self.frames.last_mut()
                {
                    items.push(item);
                }
            }
            TagEnd::List(_) => {
                self.flush();
                if let Some(Frame::List { start, items }) = self.frames.pop() {
                    self.push_block(MarkdownBlock::List { start, items });
                }
            }
            TagEnd::TableCell => {
                self.in_cell = false;
                let mut rich = self.inline.take().unwrap_or_default().rich;
                trim_rich(&mut rich);
                if let Some(Frame::Table { row, .. }) = self.frames.last_mut() {
                    row.push(rich);
                }
            }
            TagEnd::TableHead => {
                if let Some(Frame::Table { head, row, .. }) = self.frames.last_mut() {
                    *head = std::mem::take(row);
                }
            }
            TagEnd::TableRow => {
                if let Some(Frame::Table { rows, row, .. }) = self.frames.last_mut() {
                    rows.push(std::mem::take(row));
                }
            }
            TagEnd::Table => {
                if let Some(Frame::Table {
                    align, head, rows, ..
                }) = self.frames.pop()
                {
                    self.push_block(MarkdownBlock::Table { align, head, rows });
                }
            }
            TagEnd::Emphasis => self.inline().italic = self.inline().italic.saturating_sub(1),
            TagEnd::Strong => self.inline().bold = self.inline().bold.saturating_sub(1),
            TagEnd::Strikethrough => self.inline().strike = self.inline().strike.saturating_sub(1),
            TagEnd::Link => {
                let inline = self.inline();
                if let Some((start, url)) = inline.links.pop() {
                    let end = inline.rich.text.len();
                    if end > start {
                        inline.rich.links.push((start..end, url));
                    }
                }
            }
            TagEnd::Image => {
                if let Some(image) = self.image.take() {
                    if self.in_cell || self.heading.is_some() {
                        // No room for a picture: keep its description in the text.
                        let alt = image.alt.clone();
                        self.inline().text(&alt);
                    } else {
                        self.inline().images.push(image);
                    }
                }
            }
            _ => {}
        }
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) => {
                if let Some((_, code)) = &mut self.code {
                    code.push_str(&text);
                } else if let Some(image) = &mut self.image {
                    image.alt.push_str(&text);
                } else {
                    self.inline().text(&text);
                }
            }
            Event::Code(code) => {
                if let Some(image) = &mut self.image {
                    image.alt.push_str(&code);
                } else {
                    let inline = self.inline();
                    let style = inline.style(true);
                    inline.push(&code, style);
                }
            }
            Event::Html(html) => {
                if let Some(buffer) = &mut self.html {
                    buffer.push_str(&html);
                }
            }
            Event::InlineHtml(html) => {
                let tag = html.trim().to_ascii_lowercase();
                if matches!(tag.as_str(), "<br>" | "<br/>" | "<br />") {
                    let inline = self.inline();
                    let style = inline.style(false);
                    inline.push("\n", style);
                }
            }
            Event::SoftBreak => {
                if self.image.is_none() {
                    let inline = self.inline();
                    let style = inline.style(false);
                    inline.push(" ", style);
                }
            }
            Event::HardBreak => {
                let inline = self.inline();
                let style = inline.style(false);
                inline.push("\n", style);
            }
            Event::Rule => {
                self.flush();
                self.push_block(MarkdownBlock::Rule);
            }
            Event::TaskListMarker(done) => {
                if let Some(Frame::Item(item)) = self
                    .frames
                    .iter_mut()
                    .rev()
                    .find(|f| matches!(f, Frame::Item(_)))
                {
                    item.task = Some(done);
                }
            }
            _ => {}
        }
    }
}

/// Removes leading and trailing whitespace, keeping the spans and links in place.
fn trim_rich(rich: &mut RichText) {
    let start = rich.text.len() - rich.text.trim_start().len();
    let end = rich.text.trim_end().len();
    if start == 0 && end == rich.text.len() {
        return;
    }
    let end = end.max(start);
    let clip =
        |r: &Range<usize>| r.start.clamp(start, end) - start..r.end.clamp(start, end) - start;
    rich.text = rich.text[start..end].to_string();
    rich.spans = rich
        .spans
        .iter()
        .map(|(r, s)| (clip(r), *s))
        .filter(|(r, _)| !r.is_empty())
        .collect();
    rich.links = rich
        .links
        .iter()
        .map(|(r, u)| (clip(r), u.clone()))
        .filter(|(r, _)| !r.is_empty())
        .collect();
}

/// Removes `<…>` tags from raw HTML (an HTML block is shown as its text).
fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

/// Bare `http(s)://` URLs in plain text (GFM autolinks), without trailing punctuation.
fn find_urls(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(found) = text[from..].find("http") {
        let start = from + found;
        let rest = &text[start..];
        let scheme = if rest.starts_with("https://") {
            8
        } else if rest.starts_with("http://") {
            7
        } else {
            from = start + 4;
            continue;
        };
        let boundary = text[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let len = rest
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '`'))
            .unwrap_or(rest.len());
        let mut url = &rest[..len];
        loop {
            let trimmed = url.trim_end_matches(['.', ',', ';', ':', '!', '?', '\'', '*', '_']);
            let trimmed = if trimmed.ends_with(')')
                && trimmed.matches(')').count() > trimmed.matches('(').count()
            {
                &trimmed[..trimmed.len() - 1]
            } else {
                trimmed
            };
            if trimmed.len() == url.len() {
                break;
            }
            url = trimmed;
        }
        if boundary && url.len() > scheme {
            out.push(start..start + url.len());
        }
        from = start + len.max(1);
    }
    out
}

/// Whether inline code looks like a file path (`src/x.ts`, `x.ts:42`, `x.rs:3-9`), like the
/// reference design's clickable paths.
pub fn looks_like_path(text: &str) -> bool {
    let (path, _) = split_path_line(text.trim());
    let path = match path.as_bytes() {
        [drive, b':', b'\\' | b'/', ..] if drive.is_ascii_alphabetic() => &path[2..],
        _ => path,
    };
    let Some((stem, ext)) = path.rsplit_once('.') else {
        return false;
    };
    !stem.is_empty()
        && stem
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.-/\\@~".contains(c))
        && (1..=8).contains(&ext.len())
        && ext.chars().all(|c| c.is_ascii_alphanumeric())
        && ext.chars().any(|c| c.is_ascii_alphabetic())
}

/// Splits a `path:line` or `path:start-end` reference into the path and its lines.
pub fn split_path_line(text: &str) -> (&str, Option<(u32, Option<u32>)>) {
    if let Some((path, lines)) = text.rsplit_once(':') {
        let (start, end) = match lines.split_once('-') {
            Some((a, b)) => (a, Some(b)),
            None => (lines, None),
        };
        if let Ok(start) = start.parse::<u32>() {
            match end.map(str::parse::<u32>) {
                None => return (path, Some((start, None))),
                Some(Ok(end)) => return (path, Some((start, Some(end)))),
                Some(Err(_)) => {}
            }
        }
    }
    (text, None)
}

/// Parses GitHub-flavored Markdown (tables, task lists, strikethrough, autolinks) into blocks.
pub fn parse_markdown(text: &str) -> Vec<MarkdownBlock> {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_GFM;
    let mut builder = Builder {
        frames: vec![Frame::Blocks(Vec::new())],
        inline: None,
        heading: None,
        code: None,
        html: None,
        image: None,
        in_cell: false,
    };
    for event in Parser::new_ext(text, options) {
        builder.event(event);
    }
    builder.flush();
    // An unclosed container (cut off mid-stream) is closed in order.
    while builder.frames.len() > 1 {
        let end = match builder.frames.last() {
            Some(Frame::Quote(_)) => TagEnd::BlockQuote(None),
            Some(Frame::List { start, .. }) => TagEnd::List(start.is_some()),
            Some(Frame::Item(_)) => TagEnd::Item,
            Some(Frame::Table { .. }) => TagEnd::Table,
            _ => break,
        };
        builder.end(end);
    }
    match builder.frames.pop() {
        Some(Frame::Blocks(blocks)) => blocks,
        _ => Vec::new(),
    }
}

thread_local! {
    static PARSED: RefCell<Lru<Rc<Vec<MarkdownBlock>>>> = const { RefCell::new(Lru::new(4096)) };
}

/// [`parse_markdown`] with a per-thread cache keyed by the text.
pub fn parse_markdown_cached(text: &str) -> Rc<Vec<MarkdownBlock>> {
    let key = content_key(&[text]);
    PARSED.with(|c| {
        c.borrow_mut()
            .get_or_insert_with(key, || Rc::new(parse_markdown(text)))
    })
}

/* ─────────── Streaming ─────────── */

/// Whether a line opens or closes a fenced code block, and with which fence.
fn fence_of(line: &str) -> Option<(char, usize)> {
    let t = line.trim_start();
    let c = t.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let n = t.chars().take_while(|x| *x == c).count();
    (n >= 3).then_some((c, n))
}

/// Whether a line continues the block before it even after a blank line (list items, indented
/// text, quotes), so splitting there would cut one list into two.
fn continues_block(line: &str) -> bool {
    let t = line.trim_start();
    if t.len() != line.len() || t.starts_with('>') {
        return true;
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    matches!(t.as_bytes(), [b'-' | b'*' | b'+', b' ', ..])
        || (digits > 0 && matches!(t.as_bytes().get(digits..), Some([b'.' | b')', b' ', ..])))
}

/// Byte offset where the block still being written starts: everything before it is made of
/// finished blocks (a blank line follows them, outside code fences) and interprets the same
/// whether or not more text arrives. Lists and quotes are not cut in the middle.
fn stream_split(text: &str) -> usize {
    let mut starts: Vec<usize> = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    let mut blank_before = false;
    let mut in_list = false;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        if let Some((c, n)) = fence {
            // A closing fence has no info string and is at least as long as the opening one.
            if fence_of(body).is_some_and(|(c2, n2)| c2 == c && n2 >= n)
                && body.trim().chars().all(|x| x == c)
            {
                fence = None;
            }
        } else if body.trim().is_empty() {
            blank_before = true;
            at += line.len();
            continue;
        } else {
            let continues = continues_block(body);
            // A list (or quote) is one block however many blank lines it has: a new chunk
            // that continues a list chunk is not a place to split.
            if blank_before {
                if !continues || !in_list {
                    starts.push(at);
                    in_list = continues;
                }
            } else if at == 0 {
                in_list = continues;
            }
            fence = fence_of(body);
        }
        blank_before = false;
        at += line.len();
    }
    starts.last().copied().unwrap_or(0)
}

/// Whether the text ends inside a code fence that is still open.
fn fence_open(text: &str) -> bool {
    text.lines().filter(|l| fence_of(l).is_some()).count() % 2 == 1
}

/// The block being written, made stable: unfinished inline marks are closed or hidden
/// (`**bol` -> bold "bol", `[tex](ht` -> "tex") and a lone list or quote marker on the last line
/// is dropped, so the text does not change shape when the rest of it arrives.
fn stream_tail(tail: &str) -> String {
    // Inside an unclosed code fence the text is code: nothing to repair.
    if fence_open(tail) {
        return tail.to_string();
    }
    let fences = tail.lines().filter(|l| fence_of(l).is_some()).count();
    let mut region_at = 0;
    if fences > 0 {
        let mut at = 0;
        for line in tail.split_inclusive('\n') {
            at += line.len();
            if fence_of(line).is_some() {
                region_at = at;
            }
        }
    }
    let (head, region) = tail.split_at(region_at);
    let mut region = region.to_string();
    // A lone marker on the last line (`-`, `>`, `1.`, `##`) would read as something else
    // (`text\n-` is a heading) until its text arrives.
    let last_start = region.trim_end().rfind('\n').map_or(0, |i| i + 1);
    let last = region[last_start..].trim();
    let digits = last.chars().take_while(char::is_ascii_digit).count();
    if matches!(last, "-" | "*" | "+" | ">")
        || (!last.is_empty() && last.chars().all(|c| c == '#'))
        || (digits > 0 && matches!(&last[digits..], "." | ")"))
    {
        region.truncate(last_start);
    }
    format!("{head}{}", close_inline(&region))
}

/// Closes the inline marks left open at the end of `text` (code, `**`, `~~`, links).
fn close_inline(text: &str) -> String {
    let mut out = text.trim_end_matches([' ', '\t']).to_string();
    // `[text](partial-url` -> `text`; `[unclosed` -> `unclosed`.
    if let Some(i) = out.rfind("](")
        && !out[i..].contains(')')
        && let Some(open) = out[..i].rfind('[')
    {
        let bang = open > 0 && out.as_bytes()[open - 1] == b'!';
        let label = out[open + 1..i].to_string();
        out.truncate(open - usize::from(bang));
        out.push_str(&label);
    } else if let Some(open) = out.rfind('[')
        && !out[open..].contains(']')
    {
        out.remove(open);
    }
    let bytes = out.as_bytes();
    let mut code: Option<usize> = None;
    let mut open: Vec<(&'static str, usize)> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'`' => code = if code.is_some() { None } else { Some(i) },
            _ if code.is_some() => {}
            b'*' | b'~' if bytes.get(i + 1) == Some(&bytes[i]) => {
                let mark = if bytes[i] == b'*' { "**" } else { "~~" };
                match open.iter().rposition(|(m, _)| *m == mark) {
                    Some(at) => open.truncate(at),
                    None => open.push((mark, i)),
                }
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    // A mark with nothing after it yet is hidden instead of closed.
    if let Some(at) = code.filter(|at| at + 1 == out.len()) {
        out.truncate(at);
        out.truncate(out.trim_end().len());
    } else if code.is_some() {
        out.push('`');
    }
    while let Some((mark, at)) = open.pop() {
        if at + 2 == out.len() {
            out.truncate(at);
            out.truncate(out.trim_end().len());
        } else {
            out.truncate(out.trim_end().len());
            out.push_str(mark);
        }
    }
    out
}

/* ─────────── View ─────────── */

type LinkHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type ImageRenderer = Rc<dyn Fn(&MarkdownImage, &mut Window, &mut App) -> AnyElement>;
/// Decides which inline code counts as a path and which of those stays clickable.
type PathFilter = Rc<dyn Fn(&str) -> bool>;

/// Rendered Markdown with the reference design's look: 1.6 line height, headings by level,
/// nested and numbered lists, task boxes, quotes with a side rule, tables, [`CodeBlock`]s and
/// links in the primary color.
///
/// Its text can be selected and copied like a document's (see [`super::TextSelection`]); code
/// blocks keep their own Copy button.
#[derive(IntoElement)]
pub struct Markdown {
    id: ElementId,
    text: SharedString,
    size: Pixels,
    on_link: Option<LinkHandler>,
    on_path: Option<LinkHandler>,
    on_image: Option<ImageRenderer>,
    #[cfg(feature = "mermaid")]
    on_diagram: Option<super::mermaid::DiagramHandler>,
    streaming: bool,
    fade_tail: Vec<(usize, f32)>,
    path_matcher: Option<PathFilter>,
    path_available: Option<PathFilter>,
}

impl Markdown {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            size: text::BODY,
            on_link: None,
            on_path: None,
            on_image: None,
            #[cfg(feature = "mermaid")]
            on_diagram: None,
            streaming: false,
            fade_tail: Vec::new(),
            path_matcher: None,
            path_available: None,
        }
    }

    /// Lets a drawn ```` ```mermaid ```` diagram be opened bigger: a click on it, or its
    /// "Ampliar" button, calls `f` with the image (show it in a zoomable viewer). Without it
    /// the diagram only offers "Copiar imagen".
    #[cfg(feature = "mermaid")]
    pub fn on_diagram(
        mut self,
        f: impl Fn(&super::mermaid::MermaidDiagram, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_diagram = Some(Rc::new(f));
        self
    }

    /// Body text size (13.5 px by default); headings scale from it.
    pub fn text_size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    /// The text is still arriving (a model's reply): finished blocks (up to the last blank line
    /// outside a code fence) are parsed once and kept, and only the block being written is
    /// parsed again per change, with its unfinished marks (`**`, a backtick, `[text](ur`, a
    /// lone `-`) closed or hidden so the layout does not jump on every token. Turn it off, with
    /// the same text, when the reply ends. Off by default.
    pub fn streaming(mut self, streaming: bool) -> Self {
        self.streaming = streaming;
        self
    }

    /// While [`Markdown::streaming`], fades in the text that just arrived: each entry is a
    /// chunk, as how many bytes of the source it spans counted from the end and the opacity
    /// it should have now (0 when it just arrived, 1 once in). It applies to the last block
    /// when it is a paragraph or a heading (where streamed prose lands), mapped from the end of
    /// its text, so hidden marks can shift it by a few characters. The caller derives the
    /// opacities from each chunk's arrival time and redraws on its own streaming ticks:
    /// nothing here requests frames. Ignored when not streaming.
    pub fn fade_tail(mut self, chunks: Vec<(usize, f32)>) -> Self {
        self.fade_tail = chunks;
        self
    }

    /// Called with a link's destination when it is clicked (open it in the browser, say).
    pub fn on_link(mut self, f: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_link = Some(Rc::new(f));
        self
    }

    /// Makes `inline code` that looks like a path (`src/x.ts:42`) clickable and calls `f` with
    /// it; see [`split_path_line`] to separate the line number.
    pub fn on_path(mut self, f: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_path = Some(Rc::new(f));
        self
    }

    /// Decides which inline code counts as a path (default [`looks_like_path`]): the app
    /// can also take folders without an extension (`~/dev/x`, `./y`). Only what it accepts
    /// and [`path_available`](Self::path_available) allows stays clickable.
    pub fn path_matcher(mut self, f: impl Fn(&str) -> bool + 'static) -> Self {
        self.path_matcher = Some(Rc::new(f));
        self
    }

    /// Which of the paths [`path_matcher`](Self::path_matcher) accepts stays clickable
    /// (default all of them): the app only allows the ones that exist on disk, so the rest
    /// keeps looking like plain code (no accent, no pointing hand). It runs while drawing,
    /// so it must answer from a cache, not from disk on every frame.
    pub fn path_available(mut self, f: impl Fn(&str) -> bool + 'static) -> Self {
        self.path_available = Some(Rc::new(f));
        self
    }

    /// Renders images yourself (load the URL, a thumbnail…). Without it, an image shows as a
    /// placeholder row with its description that opens through `on_link`.
    pub fn on_image(
        mut self,
        f: impl Fn(&MarkdownImage, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        self.on_image = Some(Rc::new(f));
        self
    }
}

/// What a click on a range of rich text does.
enum Target {
    Link(String),
    Path(String),
}

struct Render<'a> {
    id: &'a ElementId,
    /// Elements made so far per kind, so a new link does not renumber the code blocks.
    counts: Vec<(&'static str, usize)>,
    size: f32,
    s: Scheme,
    on_link: Option<LinkHandler>,
    on_path: Option<LinkHandler>,
    on_image: Option<ImageRenderer>,
    #[cfg(feature = "mermaid")]
    on_diagram: Option<super::mermaid::DiagramHandler>,
    path_matcher: Option<PathFilter>,
    path_available: Option<PathFilter>,
    group: Selection,
    /// Draw ```mermaid blocks as diagrams (not while their fence is still open).
    diagrams: bool,
    /// The Markdown source, for "Copy all".
    whole: SharedString,
    /// What goes before the next text block in a copy (see [`super::TextSelection::selected_text`]);
    /// a blank line when `None`.
    joint: Option<String>,
    /// Chunks to fade in on the next rich text drawn (see [`Markdown::fade_tail`]).
    fade: Vec<(usize, f32)>,
}

impl Render<'_> {
    fn next_id(&mut self, part: &'static str) -> ElementId {
        let n = match self.counts.iter_mut().find(|(p, _)| *p == part) {
            Some((_, n)) => {
                *n += 1;
                *n
            }
            None => {
                self.counts.push((part, 0));
                0
            }
        };
        ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), format!("{part}{n}").into())
    }

    fn rich(&mut self, rich: &RichText, weight: FontWeight) -> AnyElement {
        let s = self.s;
        let mut targets: Vec<(Range<usize>, Target)> = Vec::new();
        if self.on_link.is_some() {
            targets.extend(
                rich.links
                    .iter()
                    .map(|(r, url)| (r.clone(), Target::Link(url.clone()))),
            );
        }
        if self.on_path.is_some() {
            let matches_path = |text: &str| match &self.path_matcher {
                Some(f) => f(text),
                None => looks_like_path(text),
            };
            let path_open = |text: &str| match &self.path_available {
                Some(f) => f(text),
                None => true,
            };
            targets.extend(rich.code_ranges().filter_map(|r| {
                let text = rich.text[r.clone()].trim().to_string();
                (matches_path(&text) && path_open(&text)).then(|| (r.clone(), Target::Path(text)))
            }));
        }
        // The clickable paths read as links (accent instead of body text).
        let is_path = |range: &Range<usize>| {
            targets.iter().any(|(r, t)| {
                matches!(t, Target::Path(_)) && r.start <= range.start && range.end <= r.end
            })
        };
        let runs: Vec<TextRun> = rich
            .spans
            .iter()
            .map(|(range, style)| {
                let color = if style.link || (style.code && is_path(range)) {
                    s.primary
                } else {
                    s.on_surface
                };
                TextRun {
                    len: range.len(),
                    font: Font {
                        family: if style.code {
                            MONO_FONT_FAMILY.into()
                        } else {
                            font_family().into()
                        },
                        features: FontFeatures::default(),
                        fallbacks: None,
                        weight: if style.bold {
                            FontWeight(weight.0.max(FontWeight::SEMIBOLD.0))
                        } else {
                            weight
                        },
                        style: if style.italic {
                            FontStyle::Italic
                        } else {
                            FontStyle::Normal
                        },
                    },
                    color,
                    // Inline code gets a rounded container under the selection (`code_chips`).
                    background_color: None,
                    underline: None,
                    strikethrough: style.strike.then_some(StrikethroughStyle {
                        thickness: px(1.),
                        color: Some(color),
                    }),
                }
            })
            .collect();
        let fades = std::mem::take(&mut self.fade);
        let runs = if fades.is_empty() {
            runs
        } else {
            fade_runs(runs, &rich.text, &fades)
        };
        let styled = StyledText::new(rich.text.clone()).with_runs(runs);
        let layout = styled.layout().clone();
        let joint: SharedString = self.joint.take().unwrap_or_else(|| "\n\n".into()).into();
        let chips = code_chips(rich, &s, &fades);
        let links: Vec<(Range<usize>, BlockTarget)> = targets
            .iter()
            .map(|(r, t)| {
                let target = match t {
                    Target::Link(url) => BlockTarget::Link(url.clone()),
                    Target::Path(path) => BlockTarget::Path(path.clone()),
                };
                (r.clone(), target)
            })
            .collect();
        let select = |inner: AnyElement, this: &Self| {
            selectable_block_under(
                &this.group,
                layout,
                rich.text.clone().into(),
                joint,
                Some(this.whole.clone()),
                inner,
                alpha(s.primary, 0.3),
                chips,
                links,
            )
        };

        if targets.is_empty() {
            return select(styled.into_any_element(), self);
        }
        targets.sort_by_key(|(r, _)| r.start);
        let ranges = targets.iter().map(|(r, _)| r.clone()).collect();
        let (on_link, on_path) = (self.on_link.clone(), self.on_path.clone());
        let text = InteractiveText::new(self.next_id("text"), styled)
            .on_click(ranges, move |ix, window, cx| match &targets[ix].1 {
                Target::Link(url) => {
                    if let Some(f) = &on_link {
                        f(url, window, cx)
                    }
                }
                Target::Path(path) => {
                    if let Some(f) = &on_path {
                        f(path, window, cx)
                    }
                }
            })
            .into_any_element();
        select(text, self)
    }

    /// Adds `mark` after the joint of the next text block (a heading's `## `).
    fn lead(&mut self, mark: &str) {
        let base = self.joint.take().unwrap_or_else(|| "\n\n".into());
        self.joint = Some(base + mark);
    }

    fn blocks(
        &mut self,
        blocks: &[MarkdownBlock],
        depth: usize,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        blocks
            .iter()
            .enumerate()
            .map(|(i, block)| self.block(block, i == 0, depth, window, cx))
            .collect()
    }

    fn block(
        &mut self,
        block: &MarkdownBlock,
        first: bool,
        depth: usize,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let s = self.s;
        let size = self.size;
        match block {
            MarkdownBlock::Paragraph(rich) => div()
                .child(self.rich(rich, FontWeight::NORMAL))
                .into_any_element(),
            MarkdownBlock::Heading { level, text } => {
                let scale = match level {
                    1 => 1.3,
                    2 => 1.18,
                    3 => 1.06,
                    _ => 1.,
                };
                let muted = *level >= 4;
                self.lead(&format!("{} ", "#".repeat(*level as usize)));
                let rich = self.rich(text, FontWeight::SEMIBOLD);
                div()
                    .when(!first, |d| d.pt(px(size * 0.5)))
                    .text_size(px(size * scale))
                    .line_height(relative(1.3))
                    .when(muted, |d| d.text_color(s.on_surface_variant))
                    .child(rich)
                    .into_any_element()
            }
            MarkdownBlock::Code { language, code } => {
                #[cfg(feature = "mermaid")]
                if self.diagrams
                    && language.trim().eq_ignore_ascii_case("mermaid")
                    && let Some(diagram) = super::mermaid::diagram(
                        self.next_id("diagram"),
                        code,
                        &s,
                        self.on_diagram.clone(),
                        window,
                        cx,
                    )
                {
                    self.joint = None;
                    return diagram;
                }
                let joint = self.joint.take().unwrap_or_else(|| "\n\n".into());
                CodeBlock::new(self.next_id("code"), code.clone())
                    .language(language.clone())
                    .selection(self.group.clone(), joint.into(), Some(self.whole.clone()))
                    .into_any_element()
            }
            MarkdownBlock::Quote(blocks) => {
                let children = self.blocks(blocks, depth, window, cx);
                div()
                    .flex()
                    .gap(px(size * 0.9 - 3.))
                    .text_color(s.on_surface_variant)
                    .child(
                        div()
                            .flex_none()
                            .w(px(3.))
                            .rounded(px(1.5))
                            .bg(s.outline_variant),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(size * 0.75))
                            .flex_1()
                            .min_w_0()
                            .children(children),
                    )
                    .into_any_element()
            }
            MarkdownBlock::List { start, items } => {
                let mut list = div().flex().flex_col().gap(px(size * 0.2));
                for (i, item) in items.iter().enumerate() {
                    let marker = match (item.task, start) {
                        (Some(done), _) => task_box(done, size, &s).into_any_element(),
                        (None, Some(n)) => div()
                            .text_color(s.on_surface_variant)
                            .child(format!("{}.", n + i as u64))
                            .into_any_element(),
                        (None, None) => div()
                            .text_color(s.on_surface_variant)
                            .child(["•", "◦", "▪"][depth % 3])
                            .into_any_element(),
                    };
                    // A copy keeps the list as Markdown: a line per item, with its marker.
                    let mark = match (item.task, start) {
                        (Some(true), _) => "- [x] ".to_string(),
                        (Some(false), _) => "- [ ] ".to_string(),
                        (None, Some(n)) => format!("{}. ", n + i as u64),
                        (None, None) => "- ".to_string(),
                    };
                    self.joint = Some(format!("\n{}{mark}", "  ".repeat(depth)));
                    let children = self.blocks(&item.blocks, depth + 1, window, cx);
                    list = list.child(
                        div()
                            .flex()
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(size * 1.5))
                                    .pr(px(size * 0.4))
                                    .flex()
                                    .justify_end()
                                    .child(marker),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(size * 0.2))
                                    .flex_1()
                                    .min_w_0()
                                    .when(item.task == Some(true), |d| {
                                        d.text_color(s.on_surface_variant)
                                    })
                                    .children(children),
                            ),
                    );
                }
                list.into_any_element()
            }
            MarkdownBlock::Table { align, head, rows } => {
                self.table(align, head, rows, window, cx)
            }
            MarkdownBlock::Rule => div()
                .my(px(size * 0.35))
                .h(px(1.))
                .bg(s.outline_variant)
                .into_any_element(),
            MarkdownBlock::Image(image) => match self.on_image.clone() {
                Some(f) => f(image, window, cx),
                None => self.image_placeholder(image),
            },
        }
    }

    fn table(
        &mut self,
        align: &[ColumnAlign],
        head: &[RichText],
        rows: &[Vec<RichText>],
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let s = self.s;
        let columns = head.len().max(rows.iter().map(Vec::len).max().unwrap_or(0));
        if columns == 0 {
            return div().into_any_element();
        }
        // Column widths follow their longest cell (clamped), like an auto table layout.
        let mut weights = vec![3f32; columns];
        for row in std::iter::once(head).chain(rows.iter().map(Vec::as_slice)) {
            for (c, cell) in row.iter().enumerate() {
                weights[c] = weights[c].max(cell.text.chars().count().min(40) as f32);
            }
        }
        let total: f32 = weights.iter().sum();
        // Lo menos que mide cada columna: su palabra más larga (no se parte una
        // palabra) más el relleno. Repartir solo por peso dejaba las columnas de
        // números más angostas que su `min_w`; se salían del ancho de la tabla y su
        // `overflow_hidden` las cortaba sin dejar nada que desplazar.
        let char_w = self.size * 0.95 * 0.6;
        let mut mins = vec![56f32; columns];
        for row in std::iter::once(head).chain(rows.iter().map(Vec::as_slice)) {
            for (c, cell) in row.iter().enumerate() {
                let word = cell.text.split_whitespace().map(|w| w.chars().count()).max().unwrap_or(0).min(24);
                mins[c] = mins[c].max(word as f32 * char_w + 22.);
            }
        }
        let min_sum: f32 = mins.iter().sum();
        // El ancho de cada columna: su mínimo más una parte del sobrante según su peso.
        let col_widths = |inner: f32| -> Vec<f32> {
            let extra = (inner - min_sum).max(0.);
            mins.iter().zip(&weights).map(|(m, w)| m + extra * (w / total)).collect()
        };
        // El texto de GPUI, medido sin un ancho definido, devuelve el tamaño de su medición
        // anterior: con columnas en porcentaje cada fila salía de otro ancho y el texto se
        // montaba sobre la siguiente. Las columnas se reparten en píxeles a partir del ancho
        // visible del cuadro anterior; solo el primer cuadro usa porcentajes.
        let id = self.next_id("table");
        let measured = window.use_keyed_state(key(&id, "width"), cx, |_, _| px(0.));
        let min_width = px(min_sum + 2.);
        let last = *measured.read(cx);
        let width = (last > px(0.)).then(|| last.max(min_width));
        // Sin el borde de la tabla, que es de 1 px por lado.
        let cols = width.map(|w| col_widths(f32::from(w - px(2.))));
        let row_el = |cells: &[RichText], header: bool, last: bool, this: &mut Self| {
            let mut row = div()
                .flex()
                .w_full()
                .when(!last, |d| d.border_b_1().border_color(s.outline_variant));
            if header {
                // Rounded with the table's inner radius (8 minus its border): GPUI clips to a
                // rectangle, so a square fill would show past the table's curved corners.
                row = row.bg(s.surface_container).rounded_tl(px(7.)).rounded_tr(px(7.));
                if last {
                    row = row.rounded_bl(px(7.)).rounded_br(px(7.));
                }
            }
            for (c, weight) in weights.iter().enumerate() {
                let content = cells.get(c).map(|cell| {
                    // A copy keeps the table as text: a tab between cells, a line per row.
                    if c > 0 {
                        this.joint = Some("\t".into());
                    } else if !header {
                        this.joint = Some("\n".into());
                    }
                    this.rich(
                        cell,
                        if header {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        },
                    )
                });
                let cell = div()
                    .map(|d| match &cols {
                        Some(cols) => d.flex_none().w(px(cols[c])),
                        None => d.w(relative(weight / total)).min_w(px(mins[c])),
                    })
                    .px(px(10.))
                    .py(px(4.))
                    .when(c + 1 < columns, |d| {
                        d.border_r_1().border_color(s.outline_variant)
                    })
                    .map(|d| match align.get(c).copied().unwrap_or_default() {
                        ColumnAlign::Center => d.text_center(),
                        ColumnAlign::Right => d.text_right(),
                        _ => d,
                    })
                    .children(content);
                row = row.child(cell);
            }
            row
        };
        let mut table = div()
            .flex()
            .flex_col()
            .map(|d| match width {
                Some(width) => d.flex_none().w(width),
                None => d.w_full(),
            })
            .min_w(min_width)
            .border_1()
            .border_color(s.outline_variant)
            .rounded(px(8.))
            .overflow_hidden()
            .text_size(px(self.size * 0.95));
        if !head.is_empty() {
            table = table.child(row_el(head, true, rows.is_empty(), self));
        }
        for (i, row) in rows.iter().enumerate() {
            table = table.child(row_el(row, false, i + 1 == rows.len(), self));
        }
        let measure = canvas(
            move |bounds, window, cx| {
                let changed = measured.update(cx, |w, _| {
                    let changed = (*w - bounds.size.width).abs() > px(0.5);
                    if changed {
                        *w = bounds.size.width;
                    }
                    changed
                });
                if changed {
                    window.refresh();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        // A table wider than the message scrolls on its own, with a thin bar
        // under it that shows how much is out of sight. `min_w_0` + `w_full`: as a
        // flex child it would otherwise grow to the table's width and the
        // ancestors would clip the columns instead of this box scrolling.
        let scroll = window
            .use_keyed_state(key(&id, "scroll"), cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        let (offset, max) = (-scroll.offset().x, scroll.max_offset().x);
        let visible = scroll.bounds().size.width;
        let bar = (max > px(1.) && visible > px(0.)).then(|| {
            let thumb = (visible * (f32::from(visible) / f32::from(visible + max))).max(px(24.));
            let left = (visible - thumb) * (f32::from(offset) / f32::from(max)).clamp(0., 1.);
            div()
                .h(px(8.))
                .w_full()
                .relative()
                .child(
                    div()
                        .absolute()
                        .top(px(3.))
                        .left(left)
                        .w(thumb)
                        .h(px(3.))
                        .rounded_full()
                        .bg(s.on_surface_variant.opacity(0.4)),
                )
        });
        div()
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .child(
                div()
                    .id(id)
                    .relative()
                    .w_full()
                    .min_w_0()
                    .overflow_x_scroll()
                    .track_scroll(&scroll)
                    .child(table)
                    .child(measure),
            )
            .children(bar)
            .into_any_element()
    }

    fn image_placeholder(&mut self, image: &MarkdownImage) -> AnyElement {
        let s = self.s;
        let label = if !image.alt.is_empty() {
            image.alt.clone()
        } else if !image.title.is_empty() {
            image.title.clone()
        } else {
            image.url.clone()
        };
        let url = image.url.clone();
        let on_link = self.on_link.clone();
        div()
            .id(self.next_id("image"))
            .flex()
            .items_center()
            .gap(px(8.))
            .max_w_full()
            .px(px(12.))
            .py(px(8.))
            .rounded(px(12.))
            .bg(s.surface_container_high)
            .text_color(s.on_surface_variant)
            .child(Icon::new("file").size(px(16.)).color(s.on_surface_variant))
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(label),
            )
            .when_some(on_link, |d, f| {
                d.cursor_pointer()
                    .hover(|d| d.bg(s.surface_container_highest))
                    .on_click(move |_, window, cx| f(&url, window, cx))
            })
            .into_any_element()
    }
}

/// A static task checkbox (done: filled with a check).
fn task_box(done: bool, size: f32, s: &Scheme) -> impl IntoElement {
    let side = (size * 1.05).round();
    let color: Hsla = if done { s.primary } else { s.outline };
    div()
        .mt(px((size * 1.6 - side) / 2.))
        .size(px(side))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .when(done, |d| d.bg(color))
        .when(!done, |d| d.border_2().border_color(color))
        .when(done, |d| {
            d.child(Icon::new("check").size(px(side - 3.)).color(s.on_primary))
        })
}

/// Inline code containers: `surface_container_highest` (the text stays `on_surface`), corner
/// XS, a few pixels wider than the code. Where that fill barely stands out from `surface`
/// (light schemes), an `outline_variant` border marks it. `None` without inline code.
fn code_chips(rich: &RichText, s: &Scheme, fades: &[(usize, f32)]) -> Option<PaintUnder> {
    let chips: Vec<(Range<usize>, f32)> = rich
        .code_ranges()
        .filter(|r| !rich.text[r.clone()].trim().is_empty())
        .map(|r| {
            let opacity = fade_at(&rich.text, fades, r.start);
            (r, opacity)
        })
        .collect();
    if chips.is_empty() {
        return None;
    }
    let text = rich.text.clone();
    let fill = s.surface_container_highest;
    let border = (contrast(fill, s.surface) < CHIP_MIN_CONTRAST).then_some(s.outline_variant);
    Some(Box::new(move |layout, _bounds, window| {
        let line_height = layout.line_height();
        // Line height is 1.3: the container leaves a little air above and below.
        let inset = px((f32::from(line_height) * 0.1).max(1.));
        for (range, opacity) in &chips {
            for (x0, x1, y) in line_spans(layout, &text, range.clone()) {
                let bounds = Bounds::from_corners(
                    point(x0 - CHIP_PAD_X, y + inset),
                    point(x1 + CHIP_PAD_X, y + line_height - inset),
                );
                let mut quad = gpui::fill(bounds, fill.opacity(*opacity)).corner_radii(px(CHIP_RADIUS));
                if let Some(border) = border {
                    quad = quad.border_widths(px(1.)).border_color(border.opacity(*opacity));
                }
                window.paint_quad(quad);
            }
        }
    }))
}

/// Inline code container: horizontal padding and corner (M3 extra small).
const CHIP_PAD_X: Pixels = px(4.);
const CHIP_RADIUS: f32 = 4.;
/// Below this contrast against `surface` the container also gets a border.
const CHIP_MIN_CONTRAST: f32 = 1.3;

/// `(x0, x1, top)` of each visual line `range` covers in `layout`. A line ends where the
/// next character wraps; the width of its last character is estimated from the line's
/// average (inline code is monospaced).
fn line_spans(layout: &TextLayout, text: &str, range: Range<usize>) -> Vec<(Pixels, Pixels, Pixels)> {
    let mut spans: Vec<(Pixels, Pixels, Pixels, usize)> = Vec::new();
    let indices = text[range.clone()]
        .char_indices()
        .map(|(i, _)| range.start + i)
        .chain(std::iter::once(range.end));
    for index in indices {
        let Some(p) = layout.position_for_index(index) else {
            continue;
        };
        match spans.last_mut() {
            Some((_, x1, y, n)) if *y == p.y => {
                *x1 = p.x;
                *n += 1;
            }
            _ => spans.push((p.x, p.x, p.y, 0)),
        }
    }
    let count = spans.len();
    spans
        .into_iter()
        .enumerate()
        .map(|(i, (x0, x1, y, n))| {
            // Every line but the last ends at a wrap: add its last character.
            let x1 = if i + 1 < count && n > 0 { x1 + (x1 - x0) / n as f32 } else { x1 };
            (x0, x1, y)
        })
        .filter(|(x0, x1, _)| x1 > x0)
        .collect()
}

/// WCAG contrast ratio between two colors (alpha ignored).
fn contrast(a: Hsla, b: Hsla) -> f32 {
    fn luminance(c: Hsla) -> f32 {
        let c = c.to_rgb();
        let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
    }
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// The opacity of byte `at` under `fades` (see [`fade_runs`]).
fn fade_at(text: &str, fades: &[(usize, f32)], at: usize) -> f32 {
    fades
        .iter()
        .filter(|(back, _)| text.len().saturating_sub(*back) <= at)
        .map(|(_, opacity)| opacity.clamp(0., 1.))
        .fold(1., f32::min)
}

/// `runs` with the end of `text` faded: each of `fades` is (bytes from the end, opacity), and
/// a byte takes the lowest opacity of the chunks that cover it. Runs are split at the chunk
/// edges (on character boundaries) so only the new text changes color.
fn fade_runs(runs: Vec<TextRun>, text: &str, fades: &[(usize, f32)]) -> Vec<TextRun> {
    let len = text.len();
    let mut cuts: Vec<(usize, f32)> = fades
        .iter()
        .filter(|(_, opacity)| *opacity < 1.)
        .map(|&(back, opacity)| {
            let mut at = len.saturating_sub(back);
            while at < len && !text.is_char_boundary(at) {
                at += 1;
            }
            (at, opacity.clamp(0., 1.))
        })
        .filter(|(at, _)| *at < len)
        .collect();
    if cuts.is_empty() {
        return runs;
    }
    cuts.sort_by_key(|(at, _)| *at);
    let opacity_at = |byte: usize| {
        cuts.iter()
            .filter(|(at, _)| *at <= byte)
            .map(|(_, o)| *o)
            .fold(1f32, f32::min)
    };
    let mut out = Vec::with_capacity(runs.len() + cuts.len());
    let mut start = 0;
    for run in runs {
        let end = start + run.len;
        let mut from = start;
        let edges = cuts
            .iter()
            .map(|(at, _)| *at)
            .filter(|at| *at > start && *at < end)
            .chain(std::iter::once(end));
        for to in edges {
            if to <= from {
                continue;
            }
            let mut piece = run.clone();
            piece.len = to - from;
            let opacity = opacity_at(from);
            if opacity < 1. {
                piece.color = piece.color.opacity(opacity);
                if let Some(bg) = piece.background_color.as_mut() {
                    *bg = bg.opacity(opacity);
                }
            }
            out.push(piece);
            from = to;
        }
        start = end;
    }
    out
}

impl RenderOnce for Markdown {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let s = *Theme::of(cx);
        let mut tail_fence_open = false;
        let (blocks, tail) = if self.streaming {
            let at = stream_split(&self.text);
            tail_fence_open = fence_open(&self.text[at..]);
            let tail =
                (at < self.text.len()).then(|| parse_markdown(&stream_tail(&self.text[at..])));
            (parse_markdown_cached(&self.text[..at]), tail)
        } else {
            (parse_markdown_cached(&self.text), None)
        };
        let size = f32::from(self.size);
        let (group, own) = group_for(self.id.clone(), window, cx);
        let mut r = Render {
            id: &self.id,
            counts: Vec::new(),
            size,
            s,
            on_link: self.on_link,
            on_path: self.on_path,
            on_image: self.on_image,
            #[cfg(feature = "mermaid")]
            on_diagram: self.on_diagram,
            path_matcher: self.path_matcher,
            path_available: self.path_available,
            group: group.clone(),
            diagrams: true,
            whole: self.text.clone(),
            joint: None,
            fade: Vec::new(),
        };
        let mut children = r.blocks(&blocks, 0, window, cx);
        if let Some(tail) = &tail {
            let first = blocks.is_empty();
            for (i, block) in tail.iter().enumerate() {
                // The last block is code whose fence is still open: it stays code until it closes.
                r.diagrams = !(tail_fence_open && i + 1 == tail.len());
                let fades = i + 1 == tail.len()
                    && matches!(block, MarkdownBlock::Paragraph(_) | MarkdownBlock::Heading { .. });
                if fades && !self.fade_tail.is_empty() {
                    r.fade = std::mem::take(&mut self.fade_tail);
                }
                children.push(r.block(block, first && i == 0, 0, window, cx));
                r.fade.clear();
            }
        }
        let root = if own {
            selection_root(&group.state, div(), cx)
        } else {
            div()
        };
        root.flex()
            .flex_col()
            .gap(px(size * 0.75))
            .min_w_0()
            .font_family(font_family())
            .text_size(self.size)
            .line_height(relative(1.6))
            .text_color(s.on_surface)
            .children(children)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `top` at opacity `a` over `bottom`, as the GPU blends it.
    fn over(bottom: Hsla, top: Hsla, a: f32) -> Hsla {
        let (b, t) = (bottom.to_rgb(), top.to_rgb());
        let mix = |x: f32, y: f32| x + (y - x) * a;
        gpui::Rgba {
            r: mix(b.r, t.r),
            g: mix(b.g, t.g),
            b: mix(b.b, t.b),
            a: 1.,
        }
        .into()
    }

    #[test]
    fn inline_code_and_its_selection_read_in_light_and_dark() {
        let seed: Hsla = gpui::rgb(0x3e8bff).into();
        let schemes = [
            Scheme::baseline_light(),
            Scheme::baseline_dark(),
            Scheme::from_seed(seed, false),
            Scheme::from_seed(seed, true),
        ];
        for s in schemes {
            let chip = s.surface_container_highest;
            assert!(contrast(s.on_surface, chip) >= 4.5, "code text on its container");
            // The container stands out from the message, by itself or with its border.
            let edge = if contrast(chip, s.surface) >= CHIP_MIN_CONTRAST {
                chip
            } else {
                s.outline_variant
            };
            assert!(contrast(edge, s.surface) >= CHIP_MIN_CONTRAST);
            // The selection shows on the text and on the code, which stay readable.
            for bg in [s.surface, chip] {
                let selected = over(bg, s.primary, 0.3);
                assert!(contrast(selected, bg) >= 1.4, "selection visible");
                assert!(contrast(s.on_surface, selected) >= 4.5, "selected text readable");
            }
        }
    }

    #[test]
    fn a_chip_fades_with_the_chunk_it_arrived_in() {
        let text = "uno `dos`";
        assert_eq!(fade_at(text, &[], 4), 1.);
        assert_eq!(fade_at(text, &[(5, 0.4)], 4), 0.4);
        assert_eq!(fade_at(text, &[(2, 0.4)], 4), 1., "the chunk starts after it");
    }

    fn para(blocks: &[MarkdownBlock], i: usize) -> &RichText {
        match &blocks[i] {
            MarkdownBlock::Paragraph(rich) => rich,
            other => panic!("not a paragraph: {other:?}"),
        }
    }

    fn styled(rich: &RichText, f: impl Fn(&InlineStyle) -> bool) -> Vec<&str> {
        rich.spans
            .iter()
            .filter(|(_, s)| f(s))
            .map(|(r, _)| &rich.text[r.clone()])
            .collect()
    }

    fn run(len: usize) -> TextRun {
        TextRun {
            len,
            font: gpui::font("Inter"),
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        }
    }

    #[test]
    fn fade_tail_splits_runs_at_the_chunks() {
        let text = "hello brave world";
        // One run; the last 11 bytes arrived in two chunks (" brave" older, " world" newest).
        let out = fade_runs(vec![run(text.len())], text, &[(12, 0.6), (6, 0.2)]);
        let lens: Vec<usize> = out.iter().map(|r| r.len).collect();
        assert_eq!(lens, vec![5, 6, 6]);
        assert_eq!(out[0].color.a, 1.);
        assert!((out[1].color.a - 0.6).abs() < 1e-6);
        assert!((out[2].color.a - 0.2).abs() < 1e-6);
        // Settled chunks (opacity 1) change nothing.
        assert_eq!(fade_runs(vec![run(text.len())], text, &[(6, 1.)]).len(), 1);
        // Cuts land on char boundaries (the cut inside «ñ» moves past it).
        let accented = "añá";
        let out = fade_runs(vec![run(accented.len())], accented, &[(3, 0.5)]);
        let lens: Vec<usize> = out.iter().map(|r| r.len).collect();
        assert_eq!(lens, vec![3, 2]);
    }

    #[test]
    fn streaming_splits_at_the_last_finished_block() {
        let text = "One.\n\nTwo **bo";
        assert_eq!(&text[stream_split(text)..], "Two **bo");
        // Lists are not cut between items, code fences not at their blank lines.
        let list = "Intro\n\n- a\n\n- b\n\n- c";
        assert_eq!(&list[stream_split(list)..], "- a\n\n- b\n\n- c");
        let code = "Intro\n\n```rust\nlet a;\n\nlet b;";
        assert_eq!(&code[stream_split(code)..], "```rust\nlet a;\n\nlet b;");
        assert!(fence_open(&code[stream_split(code)..]));
        assert_eq!(stream_split("only one block"), 0);
    }

    #[test]
    fn streaming_tail_closes_or_hides_unfinished_marks() {
        assert_eq!(stream_tail("a **bol"), "a **bol**");
        assert_eq!(stream_tail("a **bold** and **"), "a **bold** and");
        assert_eq!(stream_tail("use `cod"), "use `cod`");
        assert_eq!(stream_tail("use `"), "use");
        assert_eq!(stream_tail("see [the do"), "see the do");
        assert_eq!(stream_tail("see [the doc](http://exa"), "see the doc");
        assert_eq!(
            stream_tail("see [the doc](http://x.y) ok"),
            "see [the doc](http://x.y) ok"
        );
        assert_eq!(stream_tail("text\n-"), "text\n");
        assert_eq!(stream_tail("```rs\nlet a = **;"), "```rs\nlet a = **;");
        // A stable tail parses to the same blocks as the finished text.
        let done = "Hello **world** and `code`";
        assert_eq!(
            parse_markdown(&stream_tail(&done[..done.len() - 1])),
            parse_markdown(done)
        );
        assert_eq!(
            parse_markdown(&stream_tail("Hello **wor")),
            parse_markdown("Hello **wor**")
        );
    }

    #[test]
    fn paragraphs_and_inline_styles() {
        let blocks = parse_markdown(
            "Some **bold**, *italic*, ~~gone~~ and `code`.\nSame paragraph.\n\nSecond.",
        );
        assert_eq!(blocks.len(), 2);
        let p = para(&blocks, 0);
        assert_eq!(p.text, "Some bold, italic, gone and code. Same paragraph.");
        assert_eq!(styled(p, |s| s.bold), ["bold"]);
        assert_eq!(styled(p, |s| s.italic), ["italic"]);
        assert_eq!(styled(p, |s| s.strike), ["gone"]);
        assert_eq!(styled(p, |s| s.code), ["code"]);
        // Spans cover the whole text.
        assert_eq!(
            p.spans.iter().map(|(r, _)| r.len()).sum::<usize>(),
            p.text.len()
        );
        assert_eq!(para(&blocks, 1).text, "Second.");
    }

    #[test]
    fn headings_keep_their_level() {
        let blocks = parse_markdown("# One\n### Three *x*\n###### Six");
        let levels: Vec<(u8, &str)> = blocks
            .iter()
            .map(|b| match b {
                MarkdownBlock::Heading { level, text } => (*level, text.as_str()),
                _ => panic!(),
            })
            .collect();
        assert_eq!(levels, [(1, "One"), (3, "Three x"), (6, "Six")]);
    }

    #[test]
    fn nested_numbered_and_task_lists() {
        let blocks = parse_markdown(
            "3. three\n4. four\n   - nested\n     - deeper\n\n- [x] done\n- [ ] todo",
        );
        let MarkdownBlock::List { start, items } = &blocks[0] else {
            panic!("{blocks:?}")
        };
        assert_eq!(*start, Some(3));
        assert_eq!(items.len(), 2);
        assert_eq!(para(&items[0].blocks, 0).text, "three");
        let MarkdownBlock::List {
            start: None,
            items: nested,
        } = &items[1].blocks[1]
        else {
            panic!("{:?}", items[1].blocks)
        };
        assert!(matches!(&nested[0].blocks[1], MarkdownBlock::List { .. }));
        let MarkdownBlock::List { items: tasks, .. } = &blocks[1] else {
            panic!()
        };
        assert_eq!(tasks[0].task, Some(true));
        assert_eq!(tasks[1].task, Some(false));
        assert_eq!(para(&tasks[1].blocks, 0).text, "todo");
    }

    #[test]
    fn quotes_rules_and_code() {
        let blocks =
            parse_markdown("> quoted\n> > inner\n\n---\n\n```rust title=x\nfn x() {}\n```\n");
        let MarkdownBlock::Quote(inner) = &blocks[0] else {
            panic!()
        };
        assert_eq!(para(inner, 0).text, "quoted");
        assert!(matches!(inner[1], MarkdownBlock::Quote(_)));
        assert_eq!(blocks[1], MarkdownBlock::Rule);
        assert_eq!(
            blocks[2],
            MarkdownBlock::Code {
                language: "rust title=x".into(),
                code: "fn x() {}".into()
            }
        );
    }

    #[test]
    fn an_unclosed_fence_streams_as_code() {
        let blocks = parse_markdown("Look:\n\n```ts\nconst a = 1;\nconst b");
        assert_eq!(
            blocks[1],
            MarkdownBlock::Code {
                language: "ts".into(),
                code: "const a = 1;\nconst b".into()
            }
        );
    }

    #[test]
    fn tables_with_alignment() {
        let blocks = parse_markdown("| A | B |\n|:--|--:|\n| `x` | **2** |\n| y | 3 |");
        let MarkdownBlock::Table { align, head, rows } = &blocks[0] else {
            panic!("{blocks:?}")
        };
        assert_eq!(align, &[ColumnAlign::Left, ColumnAlign::Right]);
        assert_eq!(
            head.iter().map(RichText::as_str).collect::<Vec<_>>(),
            ["A", "B"]
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(styled(&rows[0][0], |s| s.code), ["x"]);
        assert_eq!(styled(&rows[0][1], |s| s.bold), ["2"]);
    }

    #[test]
    fn links_and_bare_urls() {
        let blocks = parse_markdown(
            "See [the docs](https://a.dev/x) or https://b.dev/y. (Also https://c.dev/(z)).",
        );
        let p = para(&blocks, 0);
        let links: Vec<(&str, &str)> = p
            .links
            .iter()
            .map(|(r, url)| (&p.text[r.clone()], url.as_str()))
            .collect();
        assert_eq!(
            links,
            [
                ("the docs", "https://a.dev/x"),
                ("https://b.dev/y", "https://b.dev/y"),
                ("https://c.dev/(z)", "https://c.dev/(z)"),
            ]
        );
        assert_eq!(
            styled(p, |s| s.link),
            ["the docs", "https://b.dev/y", "https://c.dev/(z)"]
        );
    }

    #[test]
    fn images_become_blocks_after_their_text() {
        let blocks = parse_markdown("Before ![a cat](cat.png \"Cat\") after\n\n![only](x.png)");
        assert_eq!(para(&blocks, 0).text, "Before  after");
        assert_eq!(
            blocks[1],
            MarkdownBlock::Image(MarkdownImage {
                url: "cat.png".into(),
                alt: "a cat".into(),
                title: "Cat".into()
            })
        );
        assert!(matches!(&blocks[2], MarkdownBlock::Image(i) if i.alt == "only"));
        assert_eq!(blocks.len(), 3);
    }

    #[test]
    fn hard_breaks_and_html() {
        let blocks = parse_markdown("one  \ntwo<br>three\n\n<div>\nraw <b>html</b>\n</div>");
        assert_eq!(para(&blocks, 0).text, "one\ntwo\nthree");
        assert_eq!(para(&blocks, 1).text, "raw html");
    }

    #[test]
    fn path_detection() {
        for yes in [
            "src/x.ts",
            "x.ts:42",
            "a/b-c.rs:3-9",
            "C:\\x\\y.rs",
            "Cargo.toml",
            "./m.mjs",
        ] {
            assert!(looks_like_path(yes), "{yes}");
        }
        for no in ["hello", "1.5", "e.g.", "a b.rs", "x.toolongext", "fn()"] {
            assert!(!looks_like_path(no), "{no}");
        }
        assert_eq!(split_path_line("x.ts:42"), ("x.ts", Some((42, None))));
        assert_eq!(split_path_line("x.ts:3-9"), ("x.ts", Some((3, Some(9)))));
        assert_eq!(split_path_line("x.ts"), ("x.ts", None));
    }

    #[test]
    fn cached_parse_is_shared() {
        let a = parse_markdown_cached("# same");
        let b = parse_markdown_cached("# same");
        assert!(Rc::ptr_eq(&a, &b));
    }
}
