//! Text the reader can select and copy, like in a document: drag to select (across the
//! paragraphs of a [`Markdown`](super::Markdown), and across messages inside a
//! [`SelectionScope`]; past the edge of a scrolling list it scrolls once the group knows how, see
//! [`TextSelection::on_edge_scroll`]), double-click for a word,
//! triple-click for the paragraph, Shift+click to extend, and Cmd/Ctrl+C to copy. Cmd/Ctrl+A
//! selects everything and Escape clears it. A right click opens a menu with Copy, Copy all and
//! Select all ([`set_text_menu`] lets the app use its own, such as the native one on macOS).
//!
//! A [`TextSelection`] is the state of one group of text blocks. Each block is a
//! [`StyledText`] wrapped by [`selectable_block`]. The group's root ([`selection_root`])
//! follows the drag and takes focus once something is selected, so the copy key reaches it.
//!
//! On its own, a `Markdown`, `CodeBlock`, `CodeOutput` or [`SelectableText`] is a group of its
//! own. Inside a [`SelectionScope`] (one per message of a chat, all sharing the chat's
//! selection), its blocks join that group under the scope's `owner`: the selection then runs
//! from one message to the next, and remembers the text of messages that scrolled away.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Bounds, ClipboardItem, Context, CursorStyle, DispatchPhase,
    Div, Element, ElementId, Entity, FocusHandle, Global, GlobalElementId, HitboxBehavior, Hsla,
    InspectorElementId, InteractiveElement, IntoElement, KeyDownEvent, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, RenderOnce,
    ScrollHandle, SharedString, Styled, StyledText, TextLayout, Window, anchored, canvas, deferred,
    div, fill, point, px,
};

use super::{Menu, MenuItem};
use crate::theme::{Theme, alpha};

/// A clickable range of a selectable block: what a right click on it offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockTarget {
    /// A link destination (`[text](url)` or a bare URL).
    Link(String),
    /// Inline code that resolved to a path (see `Markdown::path_available`).
    Path(String),
}

/// A block: (owner, number within the owner), in reading order.
type Key = (u64, u32);
/// A position: (block, byte offset in its text).
type Spot = (Key, usize);
/// Scrolls the host's list by a distance, as a mouse wheel would report it.
type EdgeScroll = Rc<dyn Fn(Pixels, &mut Window, &mut App)>;

/// How often the list scrolls while a drag sits past its edge.
const EDGE_TICK: Duration = Duration::from_millis(16);

struct Block {
    layout: TextLayout,
    /// The text's own bounds (they may scroll out of view).
    bounds: Bounds<Pixels>,
    /// The part of it that shows.
    visible: Bounds<Pixels>,
    text: SharedString,
    /// What goes before this block's text when the copy also takes the one before it in the
    /// same owner (between owners, a blank line).
    joint: SharedString,
    /// What "Copy all" copies on a right click over it (its Markdown source).
    whole: Option<SharedString>,
    /// The frame it was last painted in: blocks of messages that scrolled away keep their
    /// text for a copy, but are not under the pointer.
    frame: u64,
    /// The links and paths under the pointer, for the app's own right-click menu.
    targets: Vec<(Range<usize>, BlockTarget)>,
}

/// The selection of one group of text blocks.
pub struct TextSelection {
    focus: FocusHandle,
    blocks: BTreeMap<Key, Block>,
    /// Blocks painted so far in this frame, per owner.
    counts: HashMap<u64, u32>,
    frame: u64,
    anchor: Option<Spot>,
    head: Option<Spot>,
    dragging: bool,
    /// La unidad tomada por un doble clic (una palabra) o un triple clic (el
    /// bloque entero, `true` en el tercero) y dónde fue ese press: el arrastre
    /// no la toca hasta superar el umbral, y al superarlo extiende por unidad
    /// desde ésta, como en los editores del sistema.
    drag_unit: Option<(Key, Range<usize>, bool)>,
    press_pos: Point<Pixels>,
    /// Si el arrastre tras un doble/triple clic ya superó el umbral.
    unit_armed: bool,
    /// Where the pointer is during a drag.
    pointer: Point<Pixels>,
    /// The area the group shows in (its scrolling list's), to scroll on a drag past it.
    viewport: Option<Bounds<Pixels>>,
    edge_scrolling: bool,
    /// How the host scrolls its list while a drag sits past the edge.
    edge_scroll: Option<EdgeScroll>,
    /// When the root was last painted: one that scrolled out of view stops getting the
    /// mouse, so the edge scroll must not go on for it.
    painted: Option<Instant>,
    /// Shared by the messages of a chat (made with [`TextSelection::shared`]).
    shared: bool,
    /// Where the drawn right-click menu is open, and the block it was opened on.
    menu: Option<(Point<Pixels>, Key)>,
}

impl TextSelection {
    fn new(shared: bool, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            blocks: BTreeMap::new(),
            counts: HashMap::new(),
            frame: 0,
            anchor: None,
            head: None,
            dragging: false,
            drag_unit: None,
            press_pos: Point::default(),
            unit_armed: false,
            pointer: Point::default(),
            viewport: None,
            edge_scrolling: false,
            edge_scroll: None,
            painted: None,
            shared,
            menu: None,
        }
    }

    /// The state of the group `id`, kept while it keeps being painted.
    pub fn of(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        window.use_keyed_state(id, cx, |_, cx| Self::new(false, cx))
    }

    /// Scrolls the host's list while a drag sits past its top or bottom edge. `scroll` gets the
    /// distance for one tick the way a mouse wheel reports it: positive moves the content down
    /// (toward the start), negative up. Without it the drag does not scroll.
    pub fn on_edge_scroll(&mut self, scroll: impl Fn(Pixels, &mut Window, &mut App) + 'static) {
        self.edge_scroll = Some(Rc::new(scroll));
    }

    /// [`TextSelection::on_edge_scroll`] for a container that tracks a [`ScrollHandle`]
    /// (`.track_scroll(&handle)`).
    pub fn edge_scroll_handle(&mut self, handle: ScrollHandle) {
        self.on_edge_scroll(move |delta, window, _| {
            let offset = handle.offset();
            let top = (offset.y + delta).clamp(-handle.max_offset().height, px(0.));
            handle.set_offset(point(offset.x, top));
            window.refresh();
        });
    }

    /// A selection for a whole chat: keep it, wrap the chat in [`selection_root`] and each
    /// message in a [`SelectionScope`].
    pub fn shared(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(true, cx))
    }

    /// Start and end, in order; `None` when nothing is selected.
    fn range(&self) -> Option<(Spot, Spot)> {
        let (a, h) = (self.anchor?, self.head?);
        (a != h).then(|| if a <= h { (a, h) } else { (h, a) })
    }

    /// The part of block `key` that is selected.
    fn block_range(&self, key: Key) -> Option<Range<usize>> {
        let ((sk, so), (ek, eo)) = self.range()?;
        let text = &self.blocks.get(&key)?.text;
        if key < sk || key > ek {
            return None;
        }
        let start = if key == sk { floor_char(text, so) } else { 0 };
        let end = if key == ek {
            floor_char(text, eo)
        } else {
            text.len()
        };
        (start < end).then_some(start..end)
    }

    /// The selected text, the blocks joined by their joints (a blank line between
    /// paragraphs and messages, a line break and the marker between list items, a tab
    /// between cells).
    pub fn selected_text(&self) -> String {
        let Some(((sk, _), (ek, _))) = self.range() else {
            return String::new();
        };
        let mut out = String::new();
        let mut last_owner = None;
        for (&key, block) in self.blocks.range(sk..=ek) {
            if let Some(range) = self.block_range(key) {
                if !out.is_empty() {
                    out.push_str(if last_owner == Some(key.0) {
                        &block.joint
                    } else {
                        "\n\n"
                    });
                }
                out.push_str(&block.text[range]);
                last_owner = Some(key.0);
            }
        }
        out
    }

    /// What "Copy all" copies for block `key`: its source, or its owner's text.
    fn whole_text(&self, key: Key) -> String {
        if let Some(whole) = self.blocks.get(&key).and_then(|b| b.whole.clone()) {
            return whole.to_string();
        }
        let mut out = String::new();
        for (k, block) in self.blocks.range((key.0, 0)..=(key.0, u32::MAX)) {
            if k.1 > 0 {
                out.push_str(&block.joint);
            }
            out.push_str(&block.text);
        }
        out
    }

    fn select_all(&mut self) -> bool {
        let (Some((&first, _)), Some((&last, block))) =
            (self.blocks.first_key_value(), self.blocks.last_key_value())
        else {
            return false;
        };
        self.anchor = Some((first, 0));
        self.head = Some((last, block.text.len()));
        true
    }

    /// The blocks under the pointer this frame.
    fn shown(&self) -> impl Iterator<Item = (&Key, &Block)> {
        let frame = self.frame;
        self.blocks.iter().filter(move |(_, b)| b.frame == frame)
    }

    /// Where the pointer at `pos` falls: inside a block, or the start of the next one.
    fn spot_at(&self, pos: Point<Pixels>) -> Option<Spot> {
        // Dentro de un bloque: en una tabla, las celdas de una fila comparten la
        // banda vertical, así que manda el bloque que contiene el punto (y si
        // varios lo contienen, el más chico), no el primero de la fila. Mirar
        // solo la Y dejaba la cabeza clavada en la primera celda de la fila.
        let mut inside: Option<(&Key, &Block)> = None;
        let mut inside_area = f32::MAX;
        for (key, block) in self.shown() {
            if block.bounds.contains(&pos) {
                let area = f32::from(block.bounds.size.width) * f32::from(block.bounds.size.height);
                if area < inside_area {
                    inside_area = area;
                    inside = Some((key, block));
                }
            }
        }
        if let Some((&key, block)) = inside {
            return Some((key, index_at(block, pos)));
        }
        // Fuera de todo bloque, pero dentro de la banda vertical de una fila:
        // entre sus celdas manda la distancia horizontal (a la derecha de todas,
        // la última; en los párrafos apilados hay una sola candidata).
        let mut band: Option<(&Key, &Block, f32)> = None;
        for (key, block) in self.shown() {
            if pos.y >= block.bounds.top() && pos.y <= block.bounds.bottom() {
                let (left, right, x) = (
                    f32::from(block.bounds.left()),
                    f32::from(block.bounds.right()),
                    f32::from(pos.x),
                );
                let dx = if x < left {
                    left - x
                } else if x > right {
                    x - right
                } else {
                    0.
                };
                if band.is_none_or(|(_, _, best)| dx < best) {
                    band = Some((key, block, dx));
                }
            }
        }
        if let Some((&key, block, _)) = band {
            return Some((key, index_at(block, pos)));
        }
        let mut last = None;
        for (&key, block) in self.shown() {
            if pos.y < block.bounds.top() {
                return Some((key, 0));
            }
            last = Some((key, block.text.len()));
        }
        last
    }

    /// La unidad bajo `pos` para extender tras un doble clic (la palabra) o un
    /// triple clic (el bloque entero).
    fn unit_at(&self, pos: Point<Pixels>, whole_block: bool) -> Option<(Key, Range<usize>)> {
        let (key, _) = self.spot_at(pos)?;
        let block = self.blocks.get(&key)?;
        let range = if whole_block {
            0..block.text.len()
        } else {
            word_at(&block.text, glyph_at(block, pos))
        };
        Some((key, range))
    }

    fn clear(&mut self) -> bool {
        let had = self.range().is_some();
        self.anchor = None;
        self.head = None;
        self.dragging = false;
        self.drag_unit = None;
        self.unit_armed = false;
        had
    }

    /// Owner `owner` is about to paint its blocks again.
    fn restart(&mut self, owner: u64) {
        self.counts.remove(&owner);
        self.blocks.retain(|k, _| k.0 != owner);
    }
}

/// El glifo bajo `pos`, sin snap a frontera: para el doble clic y para buscar
/// el enlace o path bajo el cursor, donde importa el carácter y no la frontera
/// (con snap, la mitad derecha de la última letra de una palabra caía en el
/// espacio o la coma siguientes).
fn glyph_at(block: &Block, pos: Point<Pixels>) -> usize {
    let ix = match block.layout.index_for_position(pos) {
        Ok(ix) | Err(ix) => ix,
    };
    floor_char(&block.text, ix)
}

fn index_at(block: &Block, pos: Point<Pixels>) -> usize {
    let start = glyph_at(block, pos);
    // `index_for_position` da el glifo bajo el cursor (su borde izquierdo), pero
    // la selección trabaja con fronteras entre caracteres: si el punto está más
    // cerca de la frontera siguiente (la mitad derecha del glifo), va después de
    // él. Sin esto, soltar sobre la mitad derecha de la última letra de un
    // tramo —en cursiva su tinta sobresale del advance— dejaba la cabeza en su
    // inicio y esa letra nunca entraba en la selección.
    let Some(cur) = block.layout.position_for_index(start) else {
        return start;
    };
    // La frontera siguiente es el próximo glifo de la línea (no se parten
    // clusters); sin glifo siguiente, el fin de la línea lógica (el `\n` o el
    // fin del texto). Los índices de glifo son relativos al inicio de su línea
    // lógica, no al texto entero.
    let line_start = block.text[..start].rfind('\n').map_or(0, |i| i + 1);
    let next_ix = block
        .layout
        .line_layout_for_index(start)
        .map(|line| {
            line.runs()
                .iter()
                .flat_map(|run| run.glyphs.iter())
                .map(|glyph| line_start + glyph.index)
                .find(|&glyph_ix| glyph_ix > start)
                .unwrap_or(line_start + line.len())
        })
        .unwrap_or(block.text.len());
    if next_ix <= start {
        return start;
    }
    let Some(next) = block.layout.position_for_index(next_ix) else {
        return start;
    };
    // En otra línea (wrap) no se comparan distancias horizontales.
    if next.y == cur.y && (next.x - pos.x).abs() < (pos.x - cur.x).abs() {
        next_ix
    } else {
        start
    }
}

fn floor_char(text: &str, mut ix: usize) -> usize {
    ix = ix.min(text.len());
    while !text.is_char_boundary(ix) {
        ix -= 1;
    }
    ix
}

/// The word around `ix` (letters, digits and `_`); off a word, the single character.
pub fn word_at(text: &str, ix: usize) -> Range<usize> {
    let ix = floor_char(text, ix);
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let at = text[ix..].chars().next();
    let on_word = at.is_some_and(is_word)
        || (at.is_none() && text[..ix].chars().next_back().is_some_and(is_word));
    if !on_word {
        return ix..at.map_or(ix, |c| ix + c.len_utf8());
    }
    let start = text[..ix]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map_or(ix, |(i, _)| i);
    let end = text[ix..]
        .char_indices()
        .find(|(_, c)| !is_word(*c))
        .map_or(text.len(), |(i, _)| ix + i);
    start..end
}

/* ─────────── Scope ─────────── */

/// Where the selectable text being built goes: the group and its owner.
#[derive(Clone)]
pub struct Selection {
    pub state: Entity<TextSelection>,
    pub owner: u64,
}

thread_local! {
    static SCOPE: RefCell<Vec<Selection>> = const { RefCell::new(Vec::new()) };
}

/// The scope the element being laid out is in, if any.
pub fn current_selection() -> Option<Selection> {
    SCOPE.with(|s| s.borrow().last().cloned())
}

/// One message of a chat whose selection is shared: the selectable text inside joins
/// `state` as `owner` (the message's place in the chat, so the order is the reading order).
pub struct SelectionScope {
    scope: Selection,
    child: Option<AnyElement>,
}

impl SelectionScope {
    pub fn new(state: Entity<TextSelection>, owner: u64, child: impl IntoElement) -> Self {
        Self {
            scope: Selection { state, owner },
            child: Some(child.into_any_element()),
        }
    }
}

impl IntoElement for SelectionScope {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for SelectionScope {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, AnyElement) {
        let mut child = self.child.take().expect("laid out once");
        SCOPE.with(|s| s.borrow_mut().push(self.scope.clone()));
        let id = child.request_layout(window, cx);
        SCOPE.with(|s| s.borrow_mut().pop());
        (id, child)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        child: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        child: &mut AnyElement,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let owner = self.scope.owner;
        self.scope.state.update(cx, |s, _| s.restart(owner));
        child.paint(window, cx);
    }
}

/* ─────────── Right-click menu ─────────── */

/// What a right click on selectable text offers.
pub struct TextMenuRequest {
    /// Where the click was, in window coordinates.
    pub at: Point<Pixels>,
    /// The selection, if there is one.
    pub selected: Option<String>,
    /// The whole text under the click ("Copy all").
    pub all: String,
    /// Selects everything in the group.
    pub select_all: Rc<dyn Fn(&mut App)>,
}

type TextMenuHandler = Rc<dyn Fn(TextMenuRequest, &mut Window, &mut App)>;

struct TextMenu {
    labels: Rc<dyn Fn() -> [SharedString; 3]>,
    native: Option<TextMenuHandler>,
}

impl Global for TextMenu {}

/// The labels of the drawn right-click menu (Copy, Copy all, Select all; asked each time,
/// so they follow the app's language), and optionally a handler that shows the app's own
/// menu instead.
pub fn set_text_menu(
    cx: &mut App,
    labels: impl Fn() -> [SharedString; 3] + 'static,
    native: Option<impl Fn(TextMenuRequest, &mut Window, &mut App) + 'static>,
) {
    cx.set_global(TextMenu {
        labels: Rc::new(labels),
        native: native.map(|f| Rc::new(f) as TextMenuHandler),
    });
}

fn menu_labels(cx: &App) -> [SharedString; 3] {
    cx.try_global::<TextMenu>()
        .map(|m| (m.labels)())
        .unwrap_or_else(|| ["Copy".into(), "Copy all".into(), "Select all".into()])
}

/// What a right click on a link or path of selectable text offers.
pub struct TargetMenuRequest {
    /// Where the click was, in window coordinates (to anchor the menu).
    pub at: Point<Pixels>,
    /// The link or path under the pointer.
    pub target: BlockTarget,
}

type TargetMenuHandler = Rc<dyn Fn(TargetMenuRequest, &mut Window, &mut App) -> bool>;

struct TargetMenu {
    handler: TargetMenuHandler,
}

impl Global for TargetMenu {}

/// Lets the app show its own menu on a right click over a link or a path of
/// selectable text (a [`Markdown`](super::Markdown)'s): the handler returns whether it
/// took the click, and the generic Copy menu shows when it does not.
pub fn set_target_menu(handler: impl Fn(TargetMenuRequest, &mut Window, &mut App) -> bool + 'static, cx: &mut App) {
    cx.set_global(TargetMenu { handler: Rc::new(handler) });
}

/// The app's menu for the link or path under `pos`, if any: `true` when the app
/// took the click and the generic Copy menu must not show.
fn link_menu(state: &Entity<TextSelection>, key: Key, pos: Point<Pixels>, window: &mut Window, cx: &mut App) -> bool {
    let hit = state.read(cx).blocks.get(&key).and_then(|block| {
        let ix = glyph_at(block, pos);
        block.targets.iter().find(|(range, _)| range.contains(&ix)).map(|(_, target)| target.clone())
    });
    let Some(target) = hit else {
        return false;
    };
    let Some(handler) = cx.try_global::<TargetMenu>().map(|menu| menu.handler.clone()) else {
        return false;
    };
    handler(TargetMenuRequest { at: pos, target }, window, cx)
}

fn open_menu(
    state: &Entity<TextSelection>,
    key: Key,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let native = cx.try_global::<TextMenu>().and_then(|m| m.native.clone());
    let Some(native) = native else {
        state.update(cx, |s, cx| {
            s.menu = Some((at, key));
            cx.notify();
        });
        return;
    };
    let sel = state.read(cx);
    let selected = Some(sel.selected_text()).filter(|t| !t.is_empty());
    let all = sel.whole_text(key);
    let target = state.clone();
    let select_all: Rc<dyn Fn(&mut App)> = Rc::new(move |cx: &mut App| {
        target.update(cx, |s, cx| {
            if s.select_all() {
                cx.notify();
            }
        })
    });
    native(
        TextMenuRequest {
            at,
            selected,
            all,
            select_all,
        },
        window,
        cx,
    );
}

fn drawn_menu(state: &Entity<TextSelection>, at: Point<Pixels>, key: Key, cx: &App) -> AnyElement {
    let [copy, copy_all, select_all] = menu_labels(cx);
    let sel = state.read(cx);
    let selected = sel.selected_text();
    let all = sel.whole_text(key);
    let close = |state: &Entity<TextSelection>| {
        let state = state.clone();
        move |cx: &mut App| {
            state.update(cx, |s, cx| {
                s.menu = None;
                cx.notify();
            })
        }
    };
    let mut menu = Menu::new("text-menu").width(200.).stagger(false);
    if !selected.is_empty() {
        let done = close(state);
        menu = menu.item(MenuItem::new("text-copy", copy).icon("copy").on_click(
            move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(selected.clone()));
                done(cx);
            },
        ));
    }
    let done = close(state);
    menu = menu.item(
        MenuItem::new("text-copy-all", copy_all)
            .icon("copy")
            .on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(all.clone()));
                done(cx);
            }),
    );
    let target = state.clone();
    menu = menu.item(
        MenuItem::new("text-select-all", select_all).on_click(move |_, _, cx| {
            target.update(cx, |s, cx| {
                s.select_all();
                s.menu = None;
                cx.notify();
            })
        }),
    );
    let done = close(state);
    deferred(
        anchored()
            .position(at)
            .snap_to_window_with_margin(px(8.))
            .child(
                div()
                    .occlude()
                    .on_mouse_down_out(move |_, _, cx| done(cx))
                    .child(menu),
            ),
    )
    .with_priority(1)
    .into_any_element()
}

/* ─────────── Root and blocks ─────────── */

/// The root of a group: follows the drag across its blocks, takes the copy and select-all
/// keys once it has focus, and shows the drawn right-click menu. It adds an absolutely
/// placed layer, so it makes `root` `relative()`.
pub fn selection_root(state: &Entity<TextSelection>, root: Div, cx: &App) -> Div {
    let focus = state.read(cx).focus.clone();
    let menu = state.read(cx).menu;
    let keys_state = state.clone();
    let paint_state = state.clone();
    root.relative()
        .track_focus(&focus)
        .on_key_down(move |event: &KeyDownEvent, _, cx| on_key(&keys_state, event, cx))
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, cx| {
                    let mask = window.content_mask().bounds;
                    paint_state.update(cx, |s, _| {
                        s.frame += 1;
                        // A chat's root is its list: scroll at its edges. A message on its
                        // own scrolls the list it is in, at the clip around it.
                        s.viewport = Some(if s.shared {
                            bounds.intersect(&mask)
                        } else {
                            mask
                        });
                        s.painted = Some(Instant::now());
                        if !s.shared {
                            s.restart(0);
                        }
                    });
                    follow(&paint_state, window);
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .when_some(menu, |root, (at, key)| {
            root.child(drawn_menu(state, at, key, cx))
        })
}

fn on_key(state: &Entity<TextSelection>, event: &KeyDownEvent, cx: &mut App) {
    let keys = &event.keystroke;
    let key = keys.key.as_str();
    if keys.modifiers.secondary() && key == "c" {
        let text = state.read(cx).selected_text();
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            cx.stop_propagation();
        }
    } else if keys.modifiers.secondary() && key == "a" {
        state.update(cx, |s, cx| {
            if s.select_all() {
                cx.notify();
            }
        });
        cx.stop_propagation();
    } else if key == "escape" {
        let had = state.update(cx, |s, cx| {
            let had = s.clear() || s.menu.take().is_some();
            if had {
                cx.notify();
            }
            had
        });
        if had {
            cx.stop_propagation();
        }
    }
}

/// The drag over the whole group: moves the end of the selection, scrolls the list when
/// the pointer goes past its edge, and clears the selection on a press outside the group.
/// All in the capture phase: an element painted above the text (the list, the composer) may
/// stop these events on their way up.
fn follow(state: &Entity<TextSelection>, window: &mut Window) {
    let s = state.clone();
    window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
        if phase != DispatchPhase::Capture {
            return;
        }
        let inside = s
            .read(cx)
            .shown()
            .any(|(_, b)| b.visible.contains(&event.position));
        if !inside {
            s.update(cx, |sel, cx| {
                if sel.clear() {
                    cx.notify();
                }
            });
        }
    });
    let s = state.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if phase != DispatchPhase::Capture || !s.read(cx).dragging {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            s.update(cx, |sel, _| {
                sel.dragging = false;
                sel.drag_unit = None;
                sel.unit_armed = false;
            });
            return;
        }
        s.update(cx, |sel, cx| {
            sel.pointer = event.position;
            // Tras un doble o triple clic, el temblor de unos pocos píxeles no
            // toca la selección; al superarlo, se extiende por unidad desde la
            // original (la palabra o el bloque bajo el cursor marca el nuevo
            // borde, entero), como en los editores del sistema.
            if let Some((unit_key, unit_range, whole_block)) = sel.drag_unit.clone() {
                if !sel.unit_armed {
                    let dx = f32::from(event.position.x - sel.press_pos.x);
                    let dy = f32::from(event.position.y - sel.press_pos.y);
                    if dx * dx + dy * dy <= 9. {
                        return;
                    }
                    sel.unit_armed = true;
                }
                if let Some((dest_key, dest_range)) = sel.unit_at(event.position, whole_block) {
                    let (anchor, head) = if (dest_key, dest_range.end) >= (unit_key, unit_range.start) {
                        ((unit_key, unit_range.start), (dest_key, dest_range.end))
                    } else {
                        ((unit_key, unit_range.end), (dest_key, dest_range.start))
                    };
                    if sel.anchor != Some(anchor) || sel.head != Some(head) {
                        sel.anchor = Some(anchor);
                        sel.head = Some(head);
                        cx.notify();
                    }
                }
                return;
            }
            let head = sel.spot_at(event.position);
            if head.is_some() && head != sel.head {
                sel.head = head;
                cx.notify();
            }
        });
        if s.read(cx).edge_scroll.is_some()
            && edge_step(&s, cx).is_some()
            && !s.read(cx).edge_scrolling
        {
            edge_scroll(&s, window, cx);
        }
    });
    let s = state.clone();
    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
        if phase != DispatchPhase::Capture
            || event.button != MouseButton::Left
            || !s.read(cx).dragging
        {
            return;
        }
        s.update(cx, |sel, _| {
            sel.dragging = false;
            sel.drag_unit = None;
            sel.unit_armed = false;
        });
        if s.read(cx).range().is_some() {
            let focus = s.read(cx).focus.clone();
            window.focus(&focus);
        }
    });
}

/// How far to scroll this tick while the drag is past the edge of the viewport (positive:
/// toward the start).
fn edge_step(state: &Entity<TextSelection>, cx: &App) -> Option<Pixels> {
    let s = state.read(cx);
    let view = s.viewport?;
    // Sin arrastre real todavía (el temblor tras un doble/triple clic) no hay
    // auto-scroll de borde.
    if !s.dragging || (s.drag_unit.is_some() && !s.unit_armed) {
        return None;
    }
    // A message on its own scrolls only while it has text past that edge: scrolled out of
    // view, it would no longer hear the release. A chat's root is always there.
    let (mut top, mut bottom) = (view.top(), view.bottom());
    if !s.shared {
        for (_, b) in s.shown() {
            top = if b.bounds.top() < top {
                b.bounds.top()
            } else {
                top
            };
            bottom = if b.bounds.bottom() > bottom {
                b.bounds.bottom()
            } else {
                bottom
            };
        }
    }
    let pos = s.pointer;
    let speed = |past: Pixels| (past / px(4.)).clamp(2., 40.);
    if pos.y < view.top() && (s.shared || top < view.top()) {
        Some(px(speed(view.top() - pos.y)))
    } else if pos.y > view.bottom() && (s.shared || bottom > view.bottom()) {
        Some(px(-speed(pos.y - view.bottom())))
    } else {
        None
    }
}

/// Scrolls the host's list while the drag stays past its edge.
fn edge_scroll(state: &Entity<TextSelection>, window: &mut Window, cx: &mut App) {
    state.update(cx, |s, _| s.edge_scrolling = true);
    let handle = window.window_handle();
    let state = state.clone();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(EDGE_TICK).await;
            let more = handle.update(cx, |_, window, cx| {
                // Not painted lately: it left the view and no longer hears the release.
                if state
                    .read(cx)
                    .painted
                    .is_none_or(|t| t.elapsed() > EDGE_TICK * 8)
                {
                    state.update(cx, |s, _| s.dragging = false);
                    return false;
                }
                let (Some(dy), Some(scroll)) =
                    (edge_step(&state, cx), state.read(cx).edge_scroll.clone())
                else {
                    return false;
                };
                scroll(dy, window, cx);
                state.update(cx, |s, cx| {
                    let head = s.spot_at(s.pointer);
                    if head.is_some() && head != s.head {
                        s.head = head;
                        cx.notify();
                    }
                });
                true
            });
            if !more.unwrap_or(false) {
                break;
            }
        }
        let _ = state.update(cx, |s, _| s.edge_scrolling = false);
    })
    .detach();
}

/// Paints under the selection of a block, given its text layout and bounds (inline code
/// containers, see [`selectable_block_under`]).
pub type PaintUnder = Box<dyn FnOnce(&TextLayout, Bounds<Pixels>, &mut Window)>;

/// A selectable block in `group` (numbered in paint order within its owner): the text of
/// `layout` (a `StyledText`'s) drawn by `inner` (that `StyledText`, or an `InteractiveText`
/// around it), with the selection painted behind. `joint` goes before its text when a copy
/// also takes the block before it; `whole` is what "Copy all" copies over it.
pub fn selectable_block(
    group: &Selection,
    layout: TextLayout,
    source: SharedString,
    joint: SharedString,
    whole: Option<SharedString>,
    inner: AnyElement,
    color: Hsla,
) -> AnyElement {
    selectable_block_under(group, layout, source, joint, whole, inner, color, None, Vec::new())
}

/// [`selectable_block`] with `under` painted first, below the selection and the text: a
/// background that runs would otherwise paint over the selection (inline code) goes here,
/// so the selection shows on it and the selected text keeps its own color. `targets` are
/// the links and paths under the pointer, for the app's own right-click menu
/// ([`set_target_menu`]).
#[allow(clippy::too_many_arguments)]
pub fn selectable_block_under(
    group: &Selection,
    layout: TextLayout,
    source: SharedString,
    joint: SharedString,
    whole: Option<SharedString>,
    inner: AnyElement,
    color: Hsla,
    under: Option<PaintUnder>,
    targets: Vec<(Range<usize>, BlockTarget)>,
) -> AnyElement {
    let state = group.state.clone();
    let owner = group.owner;
    div()
        .relative()
        .child(
            canvas(
                |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                move |bounds, hitbox, window, cx| {
                    window.set_cursor_style(CursorStyle::IBeam, &hitbox);
                    let visible = window.content_mask().bounds.intersect(&bounds);
                    let (key, selected) = state.update(cx, |s, _| {
                        let n = s.counts.entry(owner).or_default();
                        let key = (owner, *n);
                        *n += 1;
                        let frame = s.frame;
                        s.blocks.insert(
                            key,
                            Block {
                                layout: layout.clone(),
                                bounds,
                                visible,
                                text: source.clone(),
                                joint: joint.clone(),
                                whole: whole.clone(),
                                frame,
                                targets: targets.clone(),
                            },
                        );
                        (key, s.block_range(key))
                    });
                    if let Some(under) = under {
                        under(&layout, bounds, window);
                    }
                    if let Some(range) = selected {
                        paint_range(&layout, bounds, range, color, window);
                    }
                    press(&state, key, hitbox, window);
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .child(inner)
        .into_any_element()
}

/// The group for a selectable component: the scope it is in, or its own (`own` is then
/// true and the component wraps itself in [`selection_root`]).
pub fn group_for(id: ElementId, window: &mut Window, cx: &mut App) -> (Selection, bool) {
    match current_selection() {
        Some(scope) => (scope, false),
        None => (
            Selection {
                state: TextSelection::of(id, window, cx),
                owner: 0,
            },
            true,
        ),
    }
}

fn paint_range(
    layout: &TextLayout,
    bounds: Bounds<Pixels>,
    range: Range<usize>,
    color: Hsla,
    window: &mut Window,
) {
    let (Some(a), Some(b)) = (
        layout.position_for_index(range.start),
        layout.position_for_index(range.end),
    ) else {
        return;
    };
    let lh = layout.line_height();
    let rect = |x0: Pixels, y0: Pixels, x1: Pixels, y1: Pixels| {
        fill(Bounds::from_corners(point(x0, y0), point(x1, y1)), color)
    };
    if a.y == b.y {
        window.paint_quad(rect(a.x, a.y, b.x, a.y + lh));
        return;
    }
    window.paint_quad(rect(a.x, a.y, bounds.right(), a.y + lh));
    if b.y > a.y + lh {
        window.paint_quad(rect(bounds.left(), a.y + lh, bounds.right(), b.y));
    }
    window.paint_quad(rect(bounds.left(), b.y, b.x, b.y + lh));
}

/// A press on block `key`: starts a selection there (a word on a double click, the block
/// on a triple click, up to there with Shift); a right click opens the menu. In the capture
/// phase too, like the drag.
fn press(state: &Entity<TextSelection>, key: Key, hitbox: gpui::Hitbox, window: &mut Window) {
    let s = state.clone();
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if phase != DispatchPhase::Capture || !hitbox.is_hovered(window) {
            return;
        }
        if event.button == MouseButton::Right {
            if link_menu(&s, key, event.position, window, cx) {
                return;
            }
            open_menu(&s, key, event.position, window, cx);
            return;
        }
        if event.button != MouseButton::Left {
            return;
        }
        s.update(cx, |sel, cx| {
            let Some(block) = sel.blocks.get(&key) else {
                return;
            };
            let ix = index_at(block, event.position);
            let len = block.text.len();
            sel.pointer = event.position;
            if event.modifiers.shift && sel.anchor.is_some() {
                sel.head = Some((key, ix));
                sel.dragging = true;
                sel.drag_unit = None;
                sel.unit_armed = false;
            } else {
                // El doble clic busca la palabra por el glifo bajo el cursor,
                // sin snap a frontera (ver `glyph_at`).
                let range = match event.click_count {
                    0 | 1 => ix..ix,
                    2 => word_at(&block.text, glyph_at(block, event.position)),
                    _ => 0..len,
                };
                sel.anchor = Some((key, range.start));
                sel.head = Some((key, range.end));
                // Tras un doble o triple clic el arrastre no toca la selección
                // hasta superar un temblor de ~3 px, y al superarlo extiende
                // por unidad (ver `follow`): un clic rápido repetido para
                // reintentar no deja el arrastre sordo, pero 1 px de temblor
                // tampoco colapsa la palabra o el bloque recién tomados.
                sel.dragging = true;
                sel.press_pos = event.position;
                sel.unit_armed = false;
                sel.drag_unit = match event.click_count {
                    2 => Some((key, range, false)),
                    0 | 1 => None,
                    _ => Some((key, range, true)),
                };
            }
            sel.menu = None;
            cx.notify();
        });
        if s.read(cx).range().is_some() {
            let focus = s.read(cx).focus.clone();
            window.focus(&focus);
        }
    });
}

/// Plain text that can be selected and copied, in the style around it.
#[derive(IntoElement)]
pub struct SelectableText {
    id: ElementId,
    text: SharedString,
}

impl SelectableText {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
        }
    }
}

impl RenderOnce for SelectableText {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = alpha(Theme::of(cx).primary, 0.3);
        let (group, own) = group_for(self.id, window, cx);
        let styled = StyledText::new(self.text.clone());
        let layout = styled.layout().clone();
        let block = selectable_block(
            &group,
            layout,
            self.text,
            SharedString::default(),
            None,
            styled.into_any_element(),
            color,
        );
        let root = if own {
            selection_root(&group.state, div(), cx)
        } else {
            div()
        };
        root.child(block)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{Modifiers, MouseButton, MouseDownEvent, Render, TestAppContext};

    use super::*;

    #[test]
    fn double_click_takes_the_word() {
        let text = "hola, señor_x mundo";
        assert_eq!(&text[word_at(text, 1)], "hola");
        assert_eq!(&text[word_at(text, 8)], "señor_x");
        assert_eq!(&text[word_at(text, 4)], ",");
        assert_eq!(&text[word_at(text, text.len())], "mundo");
    }

    /// Una tabla como la del reporte: texto, un enlace y código en línea.
    const TABLE_MD: &str = "Párrafo inicial seleccionable.\n\n\
        | Qué | Dirección | Acceso |\n\
        | --- | --- | --- |\n\
        | Panel de empresa | http://127.0.0.1:8000 | `propietario@demo.local` |\n\n\
        Párrafo final.";

    struct TableView {
        state: Entity<TextSelection>,
        opened: Rc<RefCell<Vec<String>>>,
        md: &'static str,
    }

    impl Render for TableView {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let opened = self.opened.clone();
            let md = crate::components::Markdown::new("tabla", self.md).on_link(
                move |url, _, _| opened.borrow_mut().push(url.to_string()),
            );
            selection_root(&self.state, div(), cx)
                .child(SelectionScope::new(self.state.clone(), 0, md))
                .w(px(640.))
        }
    }

    /// Arma la vista con el Markdown `md` y corre `f` con su contexto, su
    /// estado de selección y la lista de enlaces abiertos.
    fn with_markdown_view<R>(
        cx: &mut TestAppContext,
        md: &'static str,
        f: impl FnOnce(&mut gpui::VisualTestContext, &Entity<TextSelection>, &Rc<RefCell<Vec<String>>>) -> R,
    ) -> R {
        cx.update(|cx| cx.set_global(Theme::new(false, None)));
        let opened = Rc::new(RefCell::new(Vec::new()));
        let opened_view = opened.clone();
        let (view, cx) = cx.add_window_view(move |_, cx| TableView {
            state: TextSelection::shared(cx),
            opened: opened_view,
            md,
        });
        let state = view.read_with(cx, |view, _| view.state.clone());
        cx.run_until_parked();
        cx.run_until_parked();
        f(cx, &state, &opened)
    }

    /// El punto de ventana sobre el carácter `ix` del bloque de texto `text`.
    fn pos_of(
        state: &Entity<TextSelection>,
        cx: &mut gpui::VisualTestContext,
        text: &str,
        ix: usize,
    ) -> Point<Pixels> {
        // A 0.4 del carácter: en el punto medio exacto, la frontera más
        // cercana queda al azar de un epsilon de redondeo.
        pos_in_char(state, cx, text, ix, 0.4)
    }

    /// El punto a la fracción `frac` (0 = borde izquierdo, 1 = borde derecho)
    /// dentro del carácter `ix`. `position_for_index` ya da coordenadas de
    /// ventana; en el borde exacto el hit test redondea al glifo anterior.
    fn pos_in_char(
        state: &Entity<TextSelection>,
        cx: &mut gpui::VisualTestContext,
        text: &str,
        ix: usize,
        frac: f32,
    ) -> Point<Pixels> {
        cx.update(|_, app| {
            let block = state
                .read(app)
                .blocks
                .values()
                .find(|b| b.text == text)
                .unwrap_or_else(|| panic!("sin bloque {text:?}"));
            let pos = block
                .layout
                .position_for_index(ix)
                .unwrap_or_else(|| panic!("sin posición {ix} en {text:?}"));
            // Al centro vertical de la línea: `position_for_index` da el tope
            // y GPUI atribuye el borde exacto a la línea anterior.
            let y = pos.y + block.layout.line_height() / 2.;
            match block.layout.position_for_index(ix + 1) {
                Some(next) if next.y == pos.y => {
                    point(pos.x + (next.x - pos.x) * frac, y)
                }
                _ => point(pos.x, y),
            }
        })
    }

    fn drag(
        cx: &mut gpui::VisualTestContext,
        from: Point<Pixels>,
        to: Point<Pixels>,
    ) {
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::default());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    }

    fn selected(state: &Entity<TextSelection>, cx: &mut gpui::VisualTestContext) -> String {
        cx.update(|_, app| state.read(app).selected_text())
    }

    /// Regresión: arrastrar dentro de una celda (la del código, tercera
    /// columna) selecciona justo el trozo arrastrado, y arrastrar de una
    /// celda a la siguiente cruza la fila con tab entre celdas.
    #[gpui::test]
    async fn table_drag_follows_the_cursor(cx: &mut TestAppContext) {
        with_markdown_view(cx, TABLE_MD, |cx, state, _opened| {
            // Los párrafos de siempre siguen igual.
            let from = pos_of(state, cx, "Párrafo inicial seleccionable.", 9);
            let to = pos_of(state, cx, "Párrafo inicial seleccionable.", 16);
            drag(cx, from, to);
            assert_eq!(selected(state, cx), "inicial");

            // Dentro del código en línea de la columna Acceso.
            let code = "propietario@demo.local";
            let from = pos_of(state, cx, code, 3);
            let to = pos_of(state, cx, code, 8);
            drag(cx, from, to);
            assert_eq!(selected(state, cx), &code[3..8]);

            // De la primera celda a la del enlace, arrastrando hacia la derecha.
            let from = pos_of(state, cx, "Panel de empresa", 6);
            let to = pos_of(state, cx, "http://127.0.0.1:8000", 5);
            drag(cx, from, to);
            assert_eq!(selected(state, cx), "de empresa\thttp:");

            // Copiar con Cmd/Ctrl+C deja ese texto en el portapapeles.
            cx.simulate_keystrokes("cmd-c");
            let copied = cx
                .read_from_clipboard()
                .and_then(|item| item.text())
                .unwrap_or_default();
            assert_eq!(copied, "de empresa\thttp:");
        });
    }

    /// Un clic sin arrastre sobre el enlace lo abre sin seleccionar nada, y
    /// un doble clic sigue tomando la palabra.
    #[gpui::test]
    async fn table_link_click_and_double_click(cx: &mut TestAppContext) {
        with_markdown_view(cx, TABLE_MD, |cx, state, opened| {
            let link = pos_of(state, cx, "http://127.0.0.1:8000", 3);
            cx.simulate_mouse_down(link, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
            cx.simulate_mouse_up(link, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
            assert_eq!(*opened.borrow(), ["http://127.0.0.1:8000"]);
            assert!(selected(state, cx).is_empty());

            // Doble clic (conteo 2) en «empresa»: toma la palabra, y al arrastrar
            // desde ahí la selección sigue al cursor.
            let cell = "Panel de empresa";
            let word = pos_of(state, cx, cell, 11);
            cx.simulate_event(MouseDownEvent {
                button: MouseButton::Left,
                position: word,
                modifiers: Modifiers::default(),
                click_count: 2,
                first_mouse: false,
            });
            cx.simulate_mouse_up(word, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
            assert_eq!(selected(state, cx), "empresa");

            // Al arrastrar tras el doble clic se extiende por unidad: el
            // cursor sigue dentro de «empresa», así que queda entera.
            let end = pos_of(state, cx, cell, 13);
            cx.simulate_event(MouseDownEvent {
                button: MouseButton::Left,
                position: word,
                modifiers: Modifiers::default(),
                click_count: 2,
                first_mouse: false,
            });
            cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::default());
            cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
            assert_eq!(selected(state, cx), "empresa");
        });
    }

    /// Texto con cursiva, negrita y código en línea: cada tramo es un run del
    /// mismo bloque, no un bloque aparte.
    const STYLED_MD: &str = "texto normal *cursiva aqui* más texto.\n\n\
        texto **negrita** y `codigo` fin.";

    /// Regresión: apretar en la mitad derecha de la última letra de un tramo
    /// con estilo y arrastrar hasta la mitad izquierda de su primera letra
    /// selecciona el tramo entero, y al revés también. En la plataforma de
    /// test la fuente es ficticia (advance fijo, sin cursiva real): lo que se
    /// reproduce es el mecanismo de índices —la frontera más cercana—, que es
    /// donde el glifo bajo el cursor dejaba fuera la última letra.
    #[gpui::test]
    async fn styled_run_edges_are_grabbed(cx: &mut TestAppContext) {
        with_markdown_view(cx, STYLED_MD, |cx, state, _opened| {
            // «cursiva aqui» son los bytes 13..25 del primer párrafo.
            let text = "texto normal cursiva aqui más texto.";
            let first = pos_in_char(state, cx, text, 13, 0.25);
            let last = pos_in_char(state, cx, text, 24, 0.75);
            drag(cx, last, first);
            assert_eq!(selected(state, cx), "cursiva aqui");
            drag(cx, first, last);
            assert_eq!(selected(state, cx), "cursiva aqui");

            // «negrita» son los bytes 6..13 y «codigo» los 16..22 del segundo.
            let text = "texto negrita y codigo fin.";
            let from = pos_in_char(state, cx, text, 12, 0.75);
            let to = pos_in_char(state, cx, text, 6, 0.25);
            drag(cx, from, to);
            assert_eq!(selected(state, cx), "negrita");
            let from = pos_in_char(state, cx, text, 21, 0.75);
            let to = pos_in_char(state, cx, text, 16, 0.25);
            drag(cx, from, to);
            assert_eq!(selected(state, cx), "codigo");
        });
    }

    /// Un press con conteo de clics dado en `pos`.
    fn click_count_at(cx: &mut gpui::VisualTestContext, pos: Point<Pixels>, click_count: usize) {
        cx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: pos,
            modifiers: Modifiers::default(),
            click_count,
            first_mouse: false,
        });
    }

    /// Regresión: tras un doble o triple clic, 1 px de temblor con el botón
    /// apretado no colapsa la unidad recién tomada; al arrastrar de verdad se
    /// extiende por unidad desde la original.
    #[gpui::test]
    async fn multi_click_drag_threshold_and_units(cx: &mut TestAppContext) {
        with_markdown_view(cx, TABLE_MD, |cx, state, _opened| {
            let cell = "Panel de empresa";
            let word = pos_of(state, cx, cell, 11);
            let tremble = point(word.x + px(1.), word.y);

            // Doble clic + temblor de 1 px: la palabra queda intacta.
            click_count_at(cx, word, 2);
            cx.simulate_mouse_move(tremble, Some(MouseButton::Left), Modifiers::default());
            cx.simulate_mouse_up(tremble, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
            assert_eq!(selected(state, cx), "empresa");

            // Doble clic + arrastre a la derecha: por palabras, hasta el fin
            // de la palabra bajo el cursor («http» de la celda del enlace).
            let link_word = pos_of(state, cx, "http://127.0.0.1:8000", 2);
            click_count_at(cx, word, 2);
            cx.simulate_mouse_move(link_word, Some(MouseButton::Left), Modifiers::default());
            cx.simulate_mouse_up(link_word, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
            assert_eq!(selected(state, cx), "empresa\thttp");

            // Doble clic + arrastre a la izquierda: hasta el inicio de la
            // palabra bajo el cursor («Panel»).
            let panel = pos_of(state, cx, cell, 1);
            click_count_at(cx, word, 2);
            cx.simulate_mouse_move(panel, Some(MouseButton::Left), Modifiers::default());
            cx.simulate_mouse_up(panel, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
            assert_eq!(selected(state, cx), "Panel de empresa");

            // Triple clic + temblor de 1 px: el bloque queda intacto; al
            // arrastrar a otra celda se extiende por bloque entero.
            let block = pos_of(state, cx, cell, 3);
            let tremble = point(block.x + px(1.), block.y);
            click_count_at(cx, block, 3);
            cx.simulate_mouse_move(tremble, Some(MouseButton::Left), Modifiers::default());
            cx.simulate_mouse_up(tremble, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
            assert_eq!(selected(state, cx), "Panel de empresa");

            let header = pos_of(state, cx, "Qué", 1);
            click_count_at(cx, block, 3);
            cx.simulate_mouse_move(header, Some(MouseButton::Left), Modifiers::default());
            cx.simulate_mouse_up(header, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
            assert_eq!(selected(state, cx), "Qué\tDirección\tAcceso\nPanel de empresa");
        });
    }

    /// Regresión: el doble clic y el hit test de enlaces usan el glifo bajo el
    /// cursor, sin snap: en la mitad derecha de la última letra de una palabra
    /// (seguida de un espacio) el doble clic toma la palabra, no el espacio; y
    /// el clic derecho ahí sobre un enlace encuentra el target.
    #[gpui::test]
    async fn multi_click_and_link_menu_use_glyph(cx: &mut TestAppContext) {
        with_markdown_view(cx, STYLED_MD, |cx, state, _opened| {
            // «cursiva» termina en el byte 19 y sigue un espacio (byte 20).
            let text = "texto normal cursiva aqui más texto.";
            let last = pos_in_char(state, cx, text, 19, 0.75);
            click_count_at(cx, last, 2);
            cx.simulate_mouse_up(last, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
            assert_eq!(selected(state, cx), "cursiva");
        });

        let targets: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let recorded = targets.clone();
        cx.update(|cx| {
            set_target_menu(
                move |req: TargetMenuRequest, _, _| {
                    if let BlockTarget::Link(url) = req.target {
                        recorded.borrow_mut().push(url);
                    }
                    true
                },
                cx,
            )
        });
        with_markdown_view(cx, TABLE_MD, |cx, state, _opened| {
            let link = "http://127.0.0.1:8000";
            let last = pos_in_char(state, cx, link, link.len() - 1, 0.75);
            cx.simulate_mouse_down(last, MouseButton::Right, Modifiers::default());
            cx.run_until_parked();
            assert_eq!(*targets.borrow(), [link]);
        });
    }

    struct PlainView {
        state: Entity<TextSelection>,
        text: &'static str,
    }

    impl Render for PlainView {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            selection_root(&self.state, div(), cx)
                .child(SelectionScope::new(
                    self.state.clone(),
                    0,
                    SelectableText::new("plano", self.text),
                ))
                .w(px(640.))
        }
    }

    /// Regresión: el snap a frontera suma el inicio de la línea lógica; sin
    /// eso, desde la segunda línea con `\n` la cabeza quedaba corridad o
    /// saltaba al final del texto.
    #[gpui::test]
    async fn multiline_snap_stays_in_its_line(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_global(Theme::new(false, None)));
        let text = "aaaa\nbbbbbbbb\ncccc";
        let (view, cx) = cx.add_window_view(|_, cx| PlainView {
            state: TextSelection::shared(cx),
            text,
        });
        let state = view.read_with(cx, |view, _| view.state.clone());
        cx.run_until_parked();
        cx.run_until_parked();

        // De la primera a la última letra de la línea 2: entran las 8.
        let from = pos_in_char(&state, cx, text, 5, 0.25);
        let to = pos_in_char(&state, cx, text, 12, 0.75);
        drag(cx, from, to);
        assert_eq!(selected(&state, cx), "bbbbbbbb");

        // De la primera «c» (14) a la mitad derecha de la segunda (15): la
        // cabeza queda justo después de esa letra.
        let from = pos_in_char(&state, cx, text, 15, 0.75);
        let to = pos_in_char(&state, cx, text, 14, 0.25);
        drag(cx, from, to);
        assert_eq!(selected(&state, cx), "cc");
    }
}
