//! Overlays and feedback: dialog, toast, context menu, tooltip and linear progress.

use std::rc::Rc;

use gpui::{
    AnyElement, AnyView, App, AppContext, Bounds, ClickEvent, Context, ElementId, FontWeight, Hsla,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Point, Render, RenderOnce,
    Rgba, SharedString, StatefulInteractiveElement, Styled, Window, anchored, canvas, deferred,
    div, fill, point, px, size,
};

use gpui::prelude::FluentBuilder as _;

use super::ClickHandler;
use crate::motion::{Spring, animate_f32, entrance, key};
use crate::theme::{Scheme, Theme, alpha, font_family};

/// `color` laid over `base`: the opaque result.
pub(super) fn over(color: Hsla, base: Hsla) -> Hsla {
    let (c, b) = (Rgba::from(color), Rgba::from(base));
    let a = c.a.clamp(0., 1.);
    let mix = |x: f32, y: f32| x * a + y * (1. - a);
    Hsla::from(Rgba {
        r: mix(c.r, b.r),
        g: mix(c.g, b.g),
        b: mix(c.b, b.b),
        a: 1.,
    })
}

/// An opaque ground for translucent schemes: the container surface laid over the surface, over
/// a near-black (dark scheme) or near-white (light scheme) fallback.
pub(super) fn ground(s: &Scheme) -> Hsla {
    let fallback = if s.on_surface.l > 0.5 {
        gpui::hsla(0., 0., 0.12, 1.)
    } else {
        gpui::hsla(0., 0., 0.97, 1.)
    };
    over(s.surface_container, over(s.surface, fallback))
}

/// Modal dialog: a scrim over the whole window and a 28 px card that rises in with the
/// spatial spring. Render it anywhere while it is open: it covers the whole window.
#[derive(IntoElement)]
pub struct Dialog {
    id: ElementId,
    title: Option<SharedString>,
    icon: Option<SharedString>,
    width: Pixels,
    height: Option<Pixels>,
    padding: Pixels,
    radius: Pixels,
    children: Vec<AnyElement>,
    actions: Vec<AnyElement>,
    on_dismiss: Option<ClickHandler>,
    shown: f32,
}

impl Dialog {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            title: None,
            icon: None,
            width: px(400.),
            height: None,
            padding: px(24.),
            radius: px(28.),
            children: Vec::new(),
            actions: Vec::new(),
            on_dismiss: None,
            shown: 1.,
        }
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Icon above the title (M3 "hero icon").
    pub fn icon(mut self, icon: impl Into<SharedString>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }

    /// Fixed size with free layout (a settings window): pair it with `.padding(px(0.))` and
    /// lay out the children yourself. The dialog shrinks to fit small windows.
    pub fn sized(mut self, width: Pixels, height: Pixels) -> Self {
        self.width = width;
        self.height = Some(height);
        self
    }

    /// Inner padding (24 px by default).
    pub fn padding(mut self, padding: Pixels) -> Self {
        self.padding = padding;
        self
    }

    /// Corner radius (28 px by default).
    pub fn radius(mut self, radius: Pixels) -> Self {
        self.radius = radius;
        self
    }

    /// A button in the actions row (end-aligned).
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }

    /// Draws the dialog while it leaves: `progress` goes from 1 (shown) to 0 (gone), as
    /// [`crate::motion::presence`] returns it. The scrim and the card fade and the card sinks 8 px.
    /// A `Presence` around a dialog cannot do this: the dialog is drawn deferred, outside the
    /// opacity of its parent.
    pub fn exit(mut self, progress: f32) -> Self {
        self.shown = progress.clamp(0., 1.);
        self
    }

    /// Called when the scrim is clicked.
    pub fn on_dismiss(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(f));
        self
    }
}

impl ParentElement for Dialog {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Dialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let s = *Theme::of(cx);
        // With translucent surfaces (Liquid Glass) the card would show the window behind it and
        // the scrim would barely hide it: the card is laid over an opaque ground and the scrim
        // becomes a frosted veil of that same ground. Opaque schemes keep the plain look.
        let translucent = s.surface.a < 1.;
        let fade = entrance(key(&self.id, "scrim"), Spring::EFFECTS, 0., window, cx).clamp(0., 1.)
            * self.shown;
        // M3 Expressive entrance: grows from 86 % while rising 18 px and
        // opening its corners from 56 px. GPUI cannot scale, so the width grows instead.
        let p = entrance(key(&self.id, "grow"), Spring::SPATIAL, 0., window, cx);
        let rest = 1. - p;
        let radius = self.radius + (px(56.) - self.radius) * rest.max(0.);
        let mut card = div()
            .id(key(&self.id, "card"))
            .flex()
            .flex_col()
            .gap(px(16.))
            .w(self.width * (0.86 + 0.14 * p))
            .max_w(window.viewport_size().width - px(48.))
            .when_some(self.height, |d, h| {
                d.h(h)
                    .max_h(window.viewport_size().height - px(48.))
                    .overflow_hidden()
            })
            .p(self.padding)
            .rounded(radius)
            .bg(if translucent {
                over(s.surface_container_high, ground(&s))
            } else {
                s.surface_container_high
            })
            .text_color(s.on_surface_variant)
            .text_size(px(13.5))
            .shadow(super::shadow_pop(&s))
            // Clicks inside the card must not reach the scrim.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation());
        let centered = self.icon.is_some();
        if let Some(icon) = self.icon {
            card = card.child(
                div()
                    .flex()
                    .justify_center()
                    .child(super::Icon::new(icon).size(px(24.)).color(s.primary)),
            );
        }
        if let Some(title) = self.title {
            card = card.child(
                div()
                    .when(centered, |d| d.text_center())
                    .text_size(px(22.))
                    .font_weight(FontWeight(600.))
                    .text_color(s.on_surface)
                    .child(title),
            );
        }
        card = card.children(self.children);
        if !self.actions.is_empty() {
            card = card.child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .pt(px(8.))
                    .children(self.actions),
            );
        }
        let card = div()
            .relative()
            .top(px(18. * rest + 8. * (1. - self.shown)))
            .opacity(p.clamp(0., 1.) * self.shown)
            .child(card);

        // Covers the whole window even when the dialog is drawn inside a panel.
        let viewport = window.viewport_size();
        let mut scrim = div()
            .id(self.id.clone())
            .w(viewport.width)
            .h(viewport.height)
            .flex()
            .items_center()
            .justify_center()
            .bg(if translucent {
                alpha(ground(&s), 0.7 * fade)
            } else {
                alpha(gpui::black(), 0.32 * fade)
            })
            .font_family(font_family())
            .occlude()
            .child(card);
        if let Some(f) = self.on_dismiss {
            scrim = scrim.on_click(move |e, w, cx| f(e, w, cx));
        }
        deferred(
            anchored()
                .position(gpui::point(px(0.), px(0.)))
                .child(scrim),
        )
        .with_priority(1)
    }
}

/// Snackbar-style toast on an inverse surface, with an optional text action.
/// Place it where it should appear (e.g. absolutely at the bottom of the window).
#[derive(IntoElement)]
pub struct Toast {
    id: ElementId,
    text: SharedString,
    action: Option<(SharedString, ClickHandler)>,
}

impl Toast {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            action: None,
        }
    }

    pub fn action(
        mut self,
        label: impl Into<SharedString>,
        f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.action = Some((label.into(), Rc::new(f)));
        self
    }
}

impl RenderOnce for Toast {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let s = *Theme::of(cx);
        // M3 Expressive entrance: rises 28 px from 80 % with 8 px corners,
        // growing and rounding with the fast spatial spring. GPUI cannot scale, so the height and
        // padding grow instead.
        let p = entrance(key(&self.id, "grow"), Spring::SPATIAL_FAST, 0., window, cx);
        let rest = 1. - p;
        let grow = 0.8 + 0.2 * p;
        // Inverse surface: the content color of the scheme used as background.
        let mut el = div()
            .relative()
            .top(px(28. * rest))
            .opacity(p.clamp(0., 1.))
            .flex()
            .items_center()
            .gap(px(12.))
            .min_h(px(48. * grow))
            .pl(px(16. * grow))
            .pr(px(if self.action.is_some() { 8. } else { 16. } * grow))
            .rounded(px(14. - 6. * rest))
            .bg(inverse(&s).0)
            .text_color(inverse(&s).1)
            .font_family(font_family())
            .text_size(px(13.5))
            .shadow(super::shadow_pop(&s))
            .child(div().flex_1().child(self.text));
        if let Some((label, f)) = self.action {
            el = el.child(
                div()
                    .id(key(&self.id, "action"))
                    .px(px(12.))
                    .h(px(36.))
                    .flex()
                    .items_center()
                    .rounded(px(18.))
                    .cursor_pointer()
                    .font_weight(FontWeight(600.))
                    .text_color(s.primary_container)
                    .hover(|d| d.bg(alpha(s.surface, 0.1)))
                    .on_click(move |e, w, cx| f(e, w, cx))
                    .child(label),
            );
        }
        el
    }
}

/// Places `content` (usually a [`super::Menu`]) at a window position, on top of everything
/// and kept inside the window. Use it for right-click menus.
pub fn context_menu(position: Point<Pixels>, content: impl IntoElement) -> impl IntoElement {
    deferred(
        anchored()
            .position(position)
            .snap_to_window_with_margin(px(8.))
            .child(content),
    )
    .with_priority(1)
}

/// Inverse surface colors (background, content) for tooltips and toasts: `on_surface`
/// as the background and `surface` as the text. A scheme painted over a blurred window
/// (glass) has a translucent `surface`, and the text vanished on the light background (an
/// empty white box): then the text takes near black or near white, whichever reads.
fn inverse(s: &Scheme) -> (gpui::Hsla, gpui::Hsla) {
    let bg = gpui::Hsla {
        a: 1.,
        ..s.on_surface
    };
    let fg = if s.surface.a >= 0.95 {
        s.surface
    } else if bg.l > 0.5 {
        gpui::hsla(0., 0., 0.1, 1.)
    } else {
        gpui::hsla(0., 0., 0.96, 1.)
    };
    (bg, fg)
}

/// Plain tooltip (M3): inverse surface, small corners. Use with GPUI's `.tooltip(...)`:
///
/// ```ignore
/// div().id("copy").tooltip(Tooltip::text("Copy"))
/// ```
pub struct Tooltip {
    text: SharedString,
}

impl Tooltip {
    pub fn text(
        text: impl Into<SharedString>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        let text = text.into();
        move |_, cx| cx.new(|_| Tooltip { text: text.clone() }).into()
    }
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = *Theme::of(cx);
        let (bg, fg) = inverse(&s);
        div()
            .px(px(8.))
            .py(px(4.))
            .rounded(px(4.))
            .bg(bg)
            .text_color(fg)
            .font_family(font_family())
            .text_size(px(12.))
            .child(self.text.clone())
    }
}

/// Linear progress meter (a usage meter): a spring-animated fill, a gap, the track that is left and
/// a stop dot at its end.
#[derive(IntoElement)]
pub struct LinearProgress {
    id: ElementId,
    value: f32,
    height: Pixels,
    danger: bool,
}

impl LinearProgress {
    pub fn new(id: impl Into<ElementId>, value: f32) -> Self {
        Self {
            id: id.into(),
            value,
            height: px(8.),
            danger: false,
        }
    }

    pub fn height(mut self, height: Pixels) -> Self {
        self.height = height;
        self
    }

    /// Fills with the error color instead of the primary one, stop dot included: a meter that went
    /// over its limit (the context is almost full).
    pub fn danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }
}

impl RenderOnce for LinearProgress {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let s = *Theme::of(cx);
        let value = animate_f32(
            key(&self.id, "value"),
            Spring::SPATIAL,
            self.value.clamp(0., 1.),
            window,
            cx,
        );
        let active = if self.danger { s.error } else { s.primary };
        let track = s.secondary_container;
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                // Quads snap to whole pixels edge by edge. Snapping the end of the fill first
                // keeps the gap from changing width while the bar moves.
                let end = bounds.left() + bounds.size.width * value.clamp(0., 1.);
                let parts = LinearParts::new(bounds, window.pixel_snap(end));
                for (part, color) in [
                    (parts.fill, active),
                    (parts.track, track),
                    (parts.stop, active),
                ] {
                    if !part.is_empty() {
                        window.paint_quad(fill(part, color).corner_radii(part.size.height / 2.));
                    }
                }
            },
        )
        .w_full()
        .h(self.height)
    }
}

/// Space between the fill and the track of a [`LinearProgress`].
const LINEAR_GAP: Pixels = px(4.);
/// Diameter of its stop dot, on tracks at least this tall.
const LINEAR_STOP: Pixels = px(4.);

/// Where a [`LinearProgress`] paints each of its parts.
#[derive(Debug, PartialEq)]
struct LinearParts {
    fill: Bounds<Pixels>,
    track: Bounds<Pixels>,
    stop: Bounds<Pixels>,
}

impl LinearParts {
    /// `end` is the right edge of the fill.
    fn new(bounds: Bounds<Pixels>, end: Pixels) -> Self {
        // The gap opens along with the fill, so an empty bar is all track.
        let gap = LINEAR_GAP.min(end - bounds.left());
        let track = pill(bounds, end + gap, bounds.right());
        // The dot shrinks with a track too short to be a pill.
        let height = bounds.size.height;
        let diameter = if track.is_empty() {
            px(0.)
        } else {
            LINEAR_STOP.min(height) * (track.size.height / height)
        };
        let inset = (track.size.height - diameter) / 2.;
        Self {
            fill: pill(bounds, bounds.left(), end),
            track,
            stop: Bounds::new(
                point(track.right() - inset - diameter, track.top() + inset),
                size(diameter, diameter),
            ),
        }
    }
}

/// The part of `bounds` between `left` and `right`. When it is too short for round ends, it is a
/// smaller circle instead of a sliver.
fn pill(bounds: Bounds<Pixels>, left: Pixels, right: Pixels) -> Bounds<Pixels> {
    let left = left.min(right);
    let width = right - left;
    let height = bounds.size.height.min(width);
    Bounds::new(
        point(left, bounds.center().y - height / 2.),
        size(width, height),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    fn parts(height: f32, end: f32) -> LinearParts {
        LinearParts::new(rect(10., 20., 200., height), px(10. + end))
    }

    #[test]
    fn linear_progress_leaves_a_gap_before_the_track() {
        let parts = parts(8., 50.);
        assert_eq!(parts.fill, rect(10., 20., 50., 8.));
        assert_eq!(parts.track, rect(64., 20., 146., 8.));
        assert_eq!(parts.stop, rect(204., 22., 4., 4.));
    }

    #[test]
    fn linear_progress_stop_dot_fits_any_height() {
        assert_eq!(parts(4., 50.).stop, rect(206., 20., 4., 4.));
        assert_eq!(parts(2., 50.).stop, rect(208., 20., 2., 2.));
        assert_eq!(parts(16., 50.).stop, rect(200., 26., 4., 4.));
        let flat = parts(0., 50.);
        assert!(flat.fill.is_empty() && flat.track.is_empty() && flat.stop.is_empty());
    }

    #[test]
    fn linear_progress_ends_are_whole() {
        let empty = parts(8., 0.);
        assert!(empty.fill.is_empty());
        assert_eq!(empty.track, rect(10., 20., 200., 8.));
        for end in [196., 198., 200.] {
            let full = parts(8., end);
            assert_eq!(full.fill.size.width, px(end));
            assert!(full.track.is_empty() && full.stop.is_empty());
        }
    }

    #[test]
    fn linear_progress_short_parts_shrink_to_circles() {
        assert_eq!(parts(8., 2.).fill, rect(10., 23., 2., 2.));
        let nearly_full = parts(8., 192.);
        assert_eq!(nearly_full.track, rect(206., 22., 4., 4.));
        assert_eq!(nearly_full.stop, rect(207., 23., 2., 2.));
    }
}
