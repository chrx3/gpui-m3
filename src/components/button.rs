//! Buttons: common, toggle, icon, FAB and extended FAB.
//!
//! The M3 Expressive signature is shape: on press, the corners tighten with the
//! fast spatial spring (with bounce), and when selected a toggle button goes
//! from a pill to rounded corners.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Hsla, InteractiveElement, IntoElement,
    ParentElement, Pixels, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window,
    div, px, relative,
};

use super::{ChangeHandler, ClickHandler, Icon, RoundedExt, all};
use crate::interaction::{interactive, keyboard_focus, state_layer, use_interaction};
use crate::motion::{
    Spring, animate_color, animate_f32, animate_on_activate, cubic_bezier, element_state, key,
    replay,
};
use crate::theme::type_scale::{
    HEADLINE_LARGE, HEADLINE_SMALL, LABEL_LARGE, TITLE_LARGE, TITLE_MEDIUM, TypeStyle,
};
use crate::shapes::Tone;
use crate::theme::{Theme, alpha, corner, font_family};

/// Scale of a button while pressed (the reference design uses 0.96).
const PRESS_SCALE: f32 = 0.96;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ButtonVariant {
    /// Primary (filled with the primary color).
    Filled,
    /// Tonal (secondary container).
    #[default]
    Tonal,
    /// Outlined.
    Outlined,
    /// Text only.
    Text,
    /// Quiet action in the outline color that fills with the secondary container on hover
    /// (a message's "Copy").
    Ghost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ButtonSize {
    /// 28 px tall, 9 px padding (inline actions such as "Copy").
    Tiny,
    /// 30 px tall.
    Small,
    /// 32 px tall, 14 px padding (the composer's model button).
    Compact,
    /// 36 px tall.
    #[default]
    Medium,
    /// 40 px tall, 20 px padding (permission and question cards).
    Comfortable,
    /// 48 px tall.
    Large,
}

impl ButtonSize {
    /// Height, horizontal padding, text size, selected radius and pressed radius.
    fn metrics(self) -> (f32, f32, f32, f32, f32) {
        match self {
            ButtonSize::Tiny => (28., 9., 11.5, 8., 8.),
            ButtonSize::Small => (30., 12., 12.5, 10., 8.),
            ButtonSize::Compact => (32., 14., 12.5, 12., 8.),
            ButtonSize::Medium => (36., 18., 13.5, 12., 8.),
            ButtonSize::Comfortable => (40., 20., 14., 14., 10.),
            ButtonSize::Large => (48., 22., 14., 16., 12.),
        }
    }
}

/// M3 Expressive size scale for [`Button`] and [`IconButton`] (opt in with `m3_size`; without
/// it they keep their own sizes).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum M3ButtonSize {
    /// 32 px tall.
    Xs,
    /// 40 px tall (the M3 default).
    #[default]
    S,
    /// 56 px tall.
    M,
    /// 96 px tall.
    L,
    /// 136 px tall.
    Xl,
}

/// Measurements of one step of the [`M3ButtonSize`] scale, in pixels.
pub(super) struct M3Metrics {
    pub(super) height: f32,
    /// Side padding of a button.
    pub(super) padding: f32,
    /// Icon size of a button.
    pub(super) icon: f32,
    /// Gap between a button's icon and its label.
    pub(super) gap: f32,
    /// Corner radius of the square shape.
    pub(super) square: f32,
    /// Corner radius while pressed.
    pub(super) pressed: f32,
    /// Outline width of the outlined variants.
    pub(super) outline: f32,
    /// Label typography of a button.
    pub(super) text: TypeStyle,
}

impl M3ButtonSize {
    pub(super) fn metrics(self) -> M3Metrics {
        let (height, padding, icon, gap, square, pressed, outline, text) = match self {
            M3ButtonSize::Xs => (32., 12., 20., 4., corner::M, corner::S, 1., LABEL_LARGE),
            M3ButtonSize::S => (40., 16., 20., 8., corner::M, corner::S, 1., LABEL_LARGE),
            M3ButtonSize::M => (56., 24., 24., 8., corner::L, corner::M, 1., TITLE_MEDIUM),
            M3ButtonSize::L => (
                96.,
                48.,
                32.,
                12.,
                corner::XL,
                corner::L,
                2.,
                HEADLINE_SMALL,
            ),
            M3ButtonSize::Xl => (
                136.,
                64.,
                40.,
                16.,
                corner::XL,
                corner::L,
                3.,
                HEADLINE_LARGE,
            ),
        };
        M3Metrics {
            height,
            padding,
            icon,
            gap,
            square: f32::from(square),
            pressed: f32::from(pressed),
            outline,
            text,
        }
    }

    /// Icon size and side padding of an icon button of this size and `width`.
    pub(super) fn icon_button(self, width: IconButtonWidth) -> (f32, f32) {
        let (icon, [narrow, default, wide]) = match self {
            M3ButtonSize::Xs => (20., [4., 6., 10.]),
            M3ButtonSize::S => (24., [4., 8., 14.]),
            M3ButtonSize::M => (24., [12., 16., 24.]),
            M3ButtonSize::L => (32., [16., 32., 48.]),
            M3ButtonSize::Xl => (40., [32., 48., 72.]),
        };
        let padding = match width {
            IconButtonWidth::Narrow => narrow,
            IconButtonWidth::Default => default,
            IconButtonWidth::Wide => wide,
        };
        (icon, padding)
    }
}

/// Width of an [`IconButton`] on the [`M3ButtonSize`] scale: the side padding around the icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum IconButtonWidth {
    Narrow,
    #[default]
    Default,
    Wide,
}

/// Background, content and border colors of a button.
fn palette(
    cx: &App,
    variant: ButtonVariant,
    selected: Option<bool>,
    enabled: bool,
) -> (Hsla, Hsla, Option<Hsla>) {
    let s = Theme::of(cx);
    if !enabled {
        let bg = if variant == ButtonVariant::Text {
            alpha(s.on_surface, 0.)
        } else {
            alpha(s.on_surface, 0.10)
        };
        return (bg, alpha(s.on_surface, 0.38), None);
    }
    match (variant, selected) {
        (ButtonVariant::Filled, Some(true)) | (ButtonVariant::Filled, None) => {
            (s.primary, s.on_primary, None)
        }
        (ButtonVariant::Filled, Some(false)) => {
            (s.surface_container_high, s.on_surface_variant, None)
        }
        // Tonal or text toggle: the selected background is painted by the indicator (see render).
        (ButtonVariant::Outlined, Some(true)) => (
            alpha(s.on_surface, 0.),
            s.on_secondary_container,
            Some(alpha(s.outline_variant, 0.)),
        ),
        (ButtonVariant::Outlined, Some(false)) => (
            alpha(s.on_surface, 0.),
            s.on_surface_variant,
            Some(s.outline_variant),
        ),
        (_, Some(true)) => (
            alpha(s.secondary_container, 0.),
            s.on_secondary_container,
            None,
        ),
        (_, Some(false)) => (alpha(s.on_surface, 0.), s.on_surface_variant, None),
        (ButtonVariant::Tonal, _) => (s.secondary_container, s.on_secondary_container, None),
        (ButtonVariant::Outlined, _) => (
            alpha(s.on_surface, 0.),
            s.on_surface_variant,
            Some(s.outline_variant),
        ),
        (ButtonVariant::Text, _) => (alpha(s.on_surface, 0.), s.primary, None),
        (ButtonVariant::Ghost, _) => (alpha(s.secondary_container, 0.), s.outline, None),
    }
}

/// Button with text and, optionally, a leading icon.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: Option<SharedString>,
    sublabel: Option<SharedString>,
    icon: Option<SharedString>,
    variant: ButtonVariant,
    size: ButtonSize,
    m3_size: Option<M3ButtonSize>,
    square: bool,
    selected: Option<bool>,
    open: bool,
    disabled: bool,
    trailing: Option<AnyElement>,
    confirm: Option<(SharedString, Duration)>,
    label_on_hover: bool,
    icon_only: bool,
    truncate: bool,
    full_width: bool,
    autofocus: bool,
    busy: bool,
    tooltip: Option<SharedString>,
    on_click: Option<ClickHandler>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: Some(label.into()),
            sublabel: None,
            icon: None,
            variant: ButtonVariant::default(),
            size: ButtonSize::default(),
            m3_size: None,
            square: false,
            selected: None,
            open: false,
            disabled: false,
            trailing: None,
            confirm: None,
            label_on_hover: false,
            icon_only: false,
            truncate: false,
            full_width: false,
            autofocus: false,
            busy: false,
            tooltip: None,
            on_click: None,
        }
    }

    /// Working on its action: a [`LoadingIndicator`](super::LoadingIndicator) in the content
    /// color takes the icon's place (or goes before the label) and clicks are ignored; the
    /// button keeps its colors and its focus. The indicator is continuous (15 fps), so keep
    /// it short or draw the button in a view of its own.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// Fills its container's width like a [`NavItem`](super::NavItem) row: content starts on
    /// the left with the row's padding and gap (icons line up with the rows below) and the
    /// [`trailing`](Self::trailing) element goes to the right edge. For a primary action at the
    /// top of a navigation list ("New chat").
    pub fn full_width(mut self, full_width: bool) -> Self {
        self.full_width = full_width;
        self
    }

    /// Shows only the icon, in a round button as wide as it is tall, and moves the label (and
    /// sublabel) to a tooltip. For narrow containers: switch it on under a width, then back.
    /// Without an icon the button stays as it was.
    pub fn icon_only(mut self, icon_only: bool) -> Self {
        self.icon_only = icon_only;
        self
    }

    /// Lets the button shrink inside a row that runs out of room: the label (and sublabel)
    /// are cut with an ellipsis instead of pushing the button out of its container.
    pub fn truncate(mut self, truncate: bool) -> Self {
        self.truncate = truncate;
        self
    }

    /// Takes the keyboard focus the first time it appears (e.g. the primary button of a
    /// permission card), never again after that.
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.autofocus = autofocus;
        self
    }

    /// Tooltip shown on hover. An icon-only button builds its own from the label.
    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    /// After a click, shows a check, `label` and the primary container for `duration`
    /// ("Copied").
    pub fn confirm(mut self, label: impl Into<SharedString>, duration: Duration) -> Self {
        self.confirm = Some((label.into(), duration));
        self
    }

    /// The label stays folded away and slides out on hover (and while confirming).
    pub fn label_on_hover(mut self, on_hover: bool) -> Self {
        self.label_on_hover = on_hover;
        self
    }

    /// Secondary text after the label (opacity 0.75, weight 500), e.g. the effort level.
    pub fn sublabel(mut self, sublabel: impl Into<SharedString>) -> Self {
        self.sublabel = Some(sublabel.into());
        self
    }

    /// The button's menu is open: corners tighten as when selected, without the toggle look.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Element after the label, such as a [`super::Badge`] ("Changes 98").
    pub fn trailing(mut self, el: impl IntoElement) -> Self {
        self.trailing = Some(el.into_any_element());
        self
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn filled(self) -> Self {
        self.variant(ButtonVariant::Filled)
    }

    pub fn tonal(self) -> Self {
        self.variant(ButtonVariant::Tonal)
    }

    pub fn outlined(self) -> Self {
        self.variant(ButtonVariant::Outlined)
    }

    pub fn text(self) -> Self {
        self.variant(ButtonVariant::Text)
    }

    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    /// Sizes the button on the M3 Expressive scale (height, padding, icon, gap, label type,
    /// corner radii and outline width) instead of [`Button::size`].
    pub fn m3_size(mut self, size: M3ButtonSize) -> Self {
        self.m3_size = Some(size);
        self
    }

    /// Square shape (rounded corners) instead of the pill. As a toggle it swaps: square when
    /// unselected, round when selected.
    pub fn square(mut self, square: bool) -> Self {
        self.square = square;
        self
    }

    pub fn icon(mut self, icon: impl Into<SharedString>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Turns it into a toggle button: a pill when unselected, rounded corners when selected.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = Some(selected);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let m3 = self.m3_size.map(M3ButtonSize::metrics);
        let (height, pad, font, selected_radius, pressed_radius) = match &m3 {
            Some(m) => (
                m.height,
                m.padding,
                f32::from(m.text.size),
                m.square,
                m.pressed,
            ),
            None => self.size.metrics(),
        };
        let enabled = !self.disabled;
        let clickable = enabled && !self.busy;
        let state = use_interaction(&self.id, window, cx);
        let (hovered, pressed) = {
            let st = state.read(cx);
            (st.hovered && clickable, st.pressed && clickable)
        };
        let confirmed_at = self
            .confirm
            .as_ref()
            .map(|_| window.use_keyed_state(key(&self.id, "confirm"), cx, |_, _| None::<Instant>));
        let confirming = match (&confirmed_at, &self.confirm) {
            (Some(at), Some((_, duration))) => at.read(cx).is_some_and(|t| t.elapsed() < *duration),
            _ => false,
        };
        let ghost_on = self.variant == ButtonVariant::Ghost && (hovered || confirming);

        // A square toggle goes the other way: round when selected.
        let squared = (self.selected == Some(true)) != self.square || self.open;
        let radius_target = if pressed || ghost_on {
            pressed_radius
        } else if squared {
            selected_radius
        } else {
            height / 2.
        };
        let radius = px(animate_f32(
            key(&self.id, "radius"),
            Spring::SPATIAL_FAST,
            radius_target,
            window,
            cx,
        ));
        let (bg, fg, border) = if confirming {
            let s = Theme::of(cx);
            (s.primary_container, s.on_primary_container, None)
        } else if ghost_on {
            let s = Theme::of(cx);
            (s.secondary_container, s.on_secondary_container, None)
        } else {
            palette(cx, self.variant, self.selected, enabled)
        };
        let bg = animate_color(key(&self.id, "bg"), Spring::EFFECTS, bg, window, cx);
        let fg = animate_color(key(&self.id, "fg"), Spring::EFFECTS, fg, window, cx);
        let layer = state_layer(&self.id, &state, all(radius), fg, window, cx);
        let weight = if self.selected == Some(true) {
            700.
        } else {
            600.
        };
        // Selection indicator that starts at the center and stretches (as in the reference design's `.tb-btn.on::before`).
        let indicator = (self.selected.is_some()
            && self.variant != ButtonVariant::Filled
            && enabled)
            .then(|| {
                let [grow, opacity] = animate_on_activate(
                    key(&self.id, "indicator"),
                    Spring::SPATIAL_FAST,
                    self.selected == Some(true),
                    [0.35, 0.],
                    [1., 1.],
                    window,
                    cx,
                );
                div()
                    .absolute()
                    .top_0()
                    .h_full()
                    .left(relative((1. - grow) / 2.))
                    .w(relative(grow.max(0.)))
                    .corners(all(radius))
                    .bg(alpha(
                        Theme::of(cx).secondary_container,
                        opacity.clamp(0., 1.),
                    ))
            });

        let icon_only = self.icon_only && self.icon.is_some() && !self.label_on_hover;
        let tooltip = self.tooltip.clone().or_else(|| {
            icon_only.then(|| match (&self.label, &self.sublabel) {
                (Some(label), Some(sub)) => SharedString::from(format!("{label} {sub}")),
                (Some(label), None) => label.clone(),
                _ => SharedString::default(),
            })
        });
        let mut el = div()
            .id(self.id.clone())
            .relative()
            .flex()
            .items_center()
            .when(!self.truncate || icon_only, |d| d.flex_none())
            .when(self.truncate && !icon_only, |d| {
                d.flex_shrink(1.).min_w_0().overflow_hidden()
            })
            .when(icon_only, |d| d.w(px(height)))
            .justify_center()
            .gap(px(if self.label_on_hover {
                0.
            } else if let Some(m) = &m3 {
                m.gap
            } else if self.size == ButtonSize::Tiny {
                5.
            } else {
                8.
            }))
            .h(px(height))
            .when(!icon_only, |d| {
                d.px(px(if self.icon.is_some() && m3.is_none() {
                    pad - 2.
                } else {
                    pad
                }))
            })
            // As wide as the container, aligned with the `NavItem` rows (12 px padding, 10 px gap).
            .when(self.full_width && !icon_only, |d| d.w_full().flex_shrink(1.).min_w_0().justify_start().px(px(12.)).gap(px(10.)))
            .corners(all(radius))
            .bg(bg)
            .text_color(fg)
            .font_family(font_family())
            .text_size(px(font))
            .font_weight(FontWeight(weight))
            .when(self.selected == Some(true), |d| d.children(indicator))
            .child(layer);
        if let Some(border) = border {
            el = match &m3 {
                Some(m) => el.border(px(m.outline)),
                None => el.border_1(),
            }
            .border_color(border);
        }
        let icon = if confirming {
            Some(SharedString::from("check"))
        } else {
            self.icon
        };
        let icon_size = if let Some(m) = &m3 {
            m.icon
        } else if self.size == ButtonSize::Tiny {
            14.
        } else {
            font + 4.
        };
        if self.busy {
            el = el.child(super::LoadingIndicator::new().size(px(icon_size)).color(fg));
        } else if let Some(icon) = icon {
            el = el.child(Icon::new(icon).size(px(icon_size)).color(fg));
        }
        let label = match (&self.confirm, confirming) {
            (Some((label, _)), true) => Some(label.clone()),
            _ if icon_only => None,
            _ => self.label,
        };
        if let Some(label) = label {
            if self.label_on_hover {
                // Slides out by animating its maximum width.
                let shown = animate_f32(
                    key(&self.id, "label"),
                    Spring::EFFECTS,
                    if hovered || confirming { 1. } else { 0. },
                    window,
                    cx,
                )
                .clamp(0., 1.);
                el = el.child(
                    div()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .max_w(px(80. * shown))
                        .pl(px(5. * shown))
                        .opacity(shown)
                        .child(label),
                );
            } else if self.truncate {
                el = el.child(
                    // Clipped without an ellipsis: GPUI 0.2 caches the first measurement of a
                    // truncated text (often with a tiny width) and the label vanished.
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(label),
                );
            } else {
                el = el.child(label);
            }
        }
        if let Some(sub) = self.sublabel.filter(|_| !icon_only) {
            el = el.child(
                div()
                    .ml(px(-2.))
                    .font_weight(FontWeight(500.))
                    .opacity(0.75)
                    .when(self.truncate, |d| d.flex_none())
                    .child(sub),
            );
        }
        if let Some(trailing) = self.trailing.filter(|_| !icon_only) {
            el = if self.full_width { el.child(div().ml_auto().flex_none().child(trailing)) } else { el.child(trailing) };
        }
        if let Some(tooltip) = tooltip {
            el = el.tooltip(super::Tooltip::text(tooltip));
        }
        let mut el = interactive(el, &state, clickable, true);
        if enabled {
            el = keyboard_focus(el, &self.id, all(radius), self.autofocus, window, cx);
        }
        if clickable && (self.on_click.is_some() || confirmed_at.is_some()) {
            let f = self.on_click;
            let duration = self.confirm.as_ref().map(|(_, d)| *d);
            el = el.on_click(move |e, w, cx| {
                if let (Some(at), Some(duration)) = (&confirmed_at, duration) {
                    at.update(cx, |at, cx| {
                        *at = Some(Instant::now());
                        cx.notify();
                    });
                    // Redraw once more when the confirmation ends.
                    let at = at.clone();
                    let timer = cx.background_executor().timer(duration);
                    cx.spawn(async move |cx| {
                        timer.await;
                        at.update(cx, |_, cx| cx.notify());
                    })
                    .detach();
                }
                if let Some(f) = &f {
                    f(e, w, cx);
                }
            });
        }
        el
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum IconButtonVariant {
    /// No background.
    #[default]
    Standard,
    Filled,
    Tonal,
    Outlined,
}

/// Round icon button. With `hover_morph` it becomes more square on hover
/// (like the send button in the reference design).
#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    icon: SharedString,
    variant: IconButtonVariant,
    size: Pixels,
    m3_size: Option<M3ButtonSize>,
    width: IconButtonWidth,
    square: bool,
    selected: Option<bool>,
    hover_morph: bool,
    danger: bool,
    disabled: bool,
    tooltip: Option<SharedString>,
    launch: Option<u64>,
    icon_swap: bool,
    target: Option<Pixels>,
    on_click: Option<ClickHandler>,
}

impl IconButton {
    pub fn new(id: impl Into<ElementId>, icon: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon: icon.into(),
            variant: IconButtonVariant::default(),
            size: px(32.),
            m3_size: None,
            width: IconButtonWidth::default(),
            square: false,
            selected: None,
            hover_morph: false,
            danger: false,
            disabled: false,
            tooltip: None,
            launch: None,
            icon_swap: false,
            target: None,
            on_click: None,
        }
    }

    /// Minimum click area (M3: 40 px; 48 px for touch). When the button is drawn smaller, a
    /// transparent area of `size` × `size` centered on it takes the hover, the press and the
    /// click, without changing what is drawn or the space it takes in the layout. The extra
    /// area can cover a neighbor drawn before it: leave room between small buttons
    /// (`(size - drawn) / 2` on each side) or the later one wins where they overlap.
    pub fn target(mut self, size: Pixels) -> Self {
        self.target = Some(size);
        self
    }

    /// Animates a change of icon (play ↔ pause, copy → check): the old icon turns away and
    /// shrinks out while the new one turns in and grows with the fast spatial spring, once per
    /// change, then it settles. Nothing plays when the button first appears or with reduced
    /// motion.
    pub fn icon_swap(mut self, swap: bool) -> Self {
        self.icon_swap = swap;
        self
    }

    /// Plays the "launch" feedback (send) each time `generation` changes: the button squeezes
    /// into a circle and the icon flies out the top and back in from below.
    pub fn launch(mut self, generation: u64) -> Self {
        self.launch = Some(generation);
        self
    }

    pub fn variant(mut self, variant: IconButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn filled(self) -> Self {
        self.variant(IconButtonVariant::Filled)
    }

    pub fn tonal(self) -> Self {
        self.variant(IconButtonVariant::Tonal)
    }

    pub fn outlined(self) -> Self {
        self.variant(IconButtonVariant::Outlined)
    }

    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    /// Sizes the button on the M3 Expressive scale (container, icon, corner radii and outline
    /// width) instead of [`IconButton::size`]. See also [`IconButton::width`].
    pub fn m3_size(mut self, size: M3ButtonSize) -> Self {
        self.m3_size = Some(size);
        self
    }

    /// Narrow, default or wide container. Only applies together with [`IconButton::m3_size`].
    pub fn width(mut self, width: IconButtonWidth) -> Self {
        self.width = width;
        self
    }

    /// Square shape (rounded corners) instead of the circle. As a toggle it swaps: square when
    /// unselected, round when selected.
    pub fn square(mut self, square: bool) -> Self {
        self.square = square;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = Some(selected);
        self
    }

    /// Tooltip text shown on hover (icon-only buttons should have one).
    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    pub fn hover_morph(mut self, morph: bool) -> Self {
        self.hover_morph = morph;
        self
    }

    /// Error colors for an action that interrupts or destroys something (stop, delete): the
    /// error container with its content color. Only the tonal variant uses it (see
    /// [`IconButton::tonal`]); the others keep their own colors.
    pub fn danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let s = *Theme::of(cx);
        let enabled = !self.disabled;
        let state = use_interaction(&self.id, window, cx);
        let (hovered, pressed) = {
            let st = state.read(cx);
            (st.hovered && enabled, st.pressed && enabled)
        };
        // Container width and height, icon size, square and pressed radii, outline width.
        let (width, height, icon_size, square_radius, pressed_radius, outline) = match self.m3_size
        {
            Some(m3) => {
                let m = m3.metrics();
                let (icon, padding) = m3.icon_button(self.width);
                (
                    icon + 2. * padding,
                    m.height,
                    icon,
                    m.square,
                    m.pressed,
                    m.outline,
                )
            }
            None => {
                let size = f32::from(self.size);
                let icon = (size * 0.56).round().min(22.);
                (size, size, icon, (size * 0.33).round(), 8., 1.)
            }
        };
        // A square toggle goes the other way: round when selected.
        let squared = (self.selected == Some(true)) != self.square || (self.hover_morph && hovered);
        let radius_target = if pressed {
            pressed_radius
        } else if squared {
            square_radius
        } else {
            height / 2.
        };
        let radius = px(animate_f32(
            key(&self.id, "radius"),
            Spring::SPATIAL_FAST,
            radius_target,
            window,
            cx,
        ));
        // Press scale: the icon and background shrink slightly with the spring.
        let scale = animate_f32(
            key(&self.id, "scale"),
            Spring::SPATIAL_FAST,
            if pressed { PRESS_SCALE } else { 1. },
            window,
            cx,
        );

        let launch = self
            .launch
            .and_then(|generation| replay(key(&self.id, "launch"), generation, 0.6, window, cx))
            .map(launch_frame);
        let (radius, scale) = match launch {
            Some(frame) => (
                radius + (px(height / 2.) - radius) * frame.round,
                scale * frame.scale,
            ),
            None => (radius, scale),
        };

        let selected = self.selected == Some(true);
        let (bg, fg, border) = if !enabled {
            let bg = if self.variant == IconButtonVariant::Standard {
                alpha(s.on_surface, 0.)
            } else {
                alpha(s.on_surface, 0.10)
            };
            (bg, alpha(s.on_surface, 0.38), None)
        } else {
            match self.variant {
                IconButtonVariant::Standard if selected => (alpha(s.primary, 0.), s.primary, None),
                IconButtonVariant::Standard => {
                    (alpha(s.on_surface, 0.), s.on_surface_variant, None)
                }
                IconButtonVariant::Filled if self.selected == Some(false) => {
                    (s.surface_container_high, s.primary, None)
                }
                IconButtonVariant::Filled => (s.primary, s.on_primary, None),
                IconButtonVariant::Tonal if self.danger => {
                    (s.error_container, s.on_error_container, None)
                }
                IconButtonVariant::Tonal if selected => {
                    (s.secondary_container, s.on_secondary_container, None)
                }
                IconButtonVariant::Tonal if self.selected == Some(false) => {
                    (s.surface_container_high, s.on_surface_variant, None)
                }
                IconButtonVariant::Tonal => (s.secondary_container, s.on_secondary_container, None),
                IconButtonVariant::Outlined if selected => (s.on_surface, s.surface, None),
                IconButtonVariant::Outlined => (
                    alpha(s.on_surface, 0.),
                    s.on_surface_variant,
                    Some(s.outline_variant),
                ),
            }
        };
        let bg = animate_color(key(&self.id, "bg"), Spring::EFFECTS, bg, window, cx);
        let fg = animate_color(key(&self.id, "fg"), Spring::EFFECTS, fg, window, cx);

        let (inner_w, inner_h) = (width * scale, height * scale);
        let layer = state_layer(&self.id, &state, all(radius), fg, window, cx);
        let icon_px = icon_size * scale;
        let swap = self
            .icon_swap
            .then(|| {
                let icon = self.icon.clone();
                let (previous, generation) =
                    element_state(key(&self.id, "icon-swap"), window, |state, _| {
                        let state = next_icon(state, &icon);
                        ((state.1.clone(), state.2), state)
                    });
                let duration = Spring::SPATIAL_FAST.settle_time().as_secs_f32();
                let t = replay(key(&self.id, "swap"), generation, duration, window, cx)?;
                Some((previous?, swap_frame(t)))
            })
            .flatten();
        let mut glyph = Icon::new(self.icon).size(px(icon_px));
        let mut leaving = None;
        match swap {
            Some((previous, frame)) => {
                glyph = glyph
                    .color(alpha(fg, frame.enter_opacity))
                    .rotate(frame.enter_turn)
                    .scale(frame.enter_scale);
                leaving = Some(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::new(previous)
                                .size(px(icon_px))
                                .color(alpha(fg, frame.exit_opacity))
                                .rotate(frame.exit_turn)
                                .scale(frame.exit_scale),
                        ),
                );
            }
            None => glyph = glyph.color(fg),
        }
        let mut face = div()
            .absolute()
            .top(px((height - inner_h) / 2.))
            .left(px((width - inner_w) / 2.))
            .w(px(inner_w))
            .h(px(inner_h))
            .flex()
            .items_center()
            .justify_center()
            .corners(all(radius))
            .bg(bg)
            .child(layer)
            .child(
                div()
                    .relative()
                    .top(px(launch.map_or(0., |frame| frame.icon_y)))
                    .opacity(launch.map_or(1., |frame| frame.icon_opacity))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(glyph)
                    .children(leaving),
            );
        if let Some(border) = border {
            face = if outline == 1. {
                face.border_1()
            } else {
                face.border(px(outline))
            }
            .border_color(border);
        }
        // With a target larger than the button, a transparent hit area centered on it (drawn
        // over the face) takes the events; the layout box keeps the drawn size.
        let target = self.target.map(f32::from);
        let (hit_w, hit_h) = match target {
            Some(t) => (width.max(t), height.max(t)),
            None => (width, height),
        };
        let expanded = hit_w > width || hit_h > height;
        let mut face = Some(face);
        let mut el = div().id(self.id.clone());
        el = if expanded {
            el.absolute()
                .left(px((width - hit_w) / 2.))
                .top(px((height - hit_h) / 2.))
                .w(px(hit_w))
                .h(px(hit_h))
        } else {
            el.relative()
                .flex_none()
                .w(px(width))
                .h(px(height))
                .children(face.take())
        };
        if let Some(text) = self.tooltip {
            el = el.tooltip(super::Tooltip::text(text));
        }
        let mut el = interactive(el, &state, enabled, true);
        if enabled && self.on_click.is_some() {
            el = keyboard_focus(el, &self.id, all(radius), false, window, cx);
        }
        if let (Some(f), true) = (self.on_click, enabled) {
            el = el.on_click(move |e, w, cx| f(e, w, cx));
        }
        if !expanded {
            return el.into_any_element();
        }
        // Stateless wrapper with no id: the stateful element above keeps the button's id.
        div()
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .children(face)
            .child(el)
            .into_any_element()
    }
}

/// What an [`IconButton`] with `icon_swap` remembers: the icon it shows, the one before it and
/// how many times it changed.
type IconSwapState = (SharedString, Option<SharedString>, u64);

fn next_icon(state: Option<IconSwapState>, icon: &SharedString) -> IconSwapState {
    match state {
        Some(state) if &state.0 == icon => state,
        Some((current, _, generation)) => (icon.clone(), Some(current), generation + 1),
        None => (icon.clone(), None, 0),
    }
}

/// One frame of an icon swap, `t` seconds after the change.
#[derive(Clone, Copy, Debug, PartialEq)]
struct SwapFrame {
    exit_turn: f32,
    exit_scale: f32,
    exit_opacity: f32,
    enter_turn: f32,
    enter_scale: f32,
    enter_opacity: f32,
}

/// The old icon turns 90° away and shrinks out in the first 150 ms; the new one turns in from
/// −90° and grows from 40 % with the fast spatial spring (it may overshoot a little).
fn swap_frame(t: f32) -> SwapFrame {
    let exit = smoothstep(t / 0.15);
    let enter = Spring::SPATIAL_FAST.step(t.max(0.));
    SwapFrame {
        exit_turn: std::f32::consts::FRAC_PI_2 * exit,
        exit_scale: 1. - 0.6 * exit,
        exit_opacity: 1. - exit,
        enter_turn: -std::f32::consts::FRAC_PI_2 * (1. - enter),
        enter_scale: (0.4 + 0.6 * enter).max(0.),
        enter_opacity: enter.clamp(0., 1.),
    }
}

#[derive(Clone, Copy)]
struct LaunchFrame {
    scale: f32,
    /// 0 = current corners, 1 = full circle.
    round: f32,
    icon_y: f32,
    icon_opacity: f32,
}

/// Frame `t` seconds into the 0.6 s launch: squeeze to 0.82 and a circle by 30 %, then spring
/// back; the icon leaves upward (−22 px) by 45 % and re-enters from +18 px.
fn launch_frame(t: f32) -> LaunchFrame {
    let squeeze_end = 0.18;
    let (scale, round) = if t < squeeze_end {
        let k = smoothstep(t / squeeze_end);
        (1. - 0.18 * k, k)
    } else {
        let k = Spring::SPATIAL_FAST.step(t - squeeze_end);
        (0.82 + 0.18 * k, 1. - k)
    };
    let fly_end = 0.27;
    let (icon_y, icon_opacity) = if t < fly_end {
        let k = smoothstep(t / fly_end);
        (-22. * k, 1. - k)
    } else {
        let k = Spring::SPATIAL.step(t - fly_end);
        (18. * (1. - k), k.clamp(0., 1.))
    };
    LaunchFrame {
        scale,
        round: round.clamp(0., 1.),
        icon_y,
        icon_opacity,
    }
}

fn smoothstep(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

/// M3 Expressive FAB size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FabSize {
    /// 40 px, 12 px corners, 24 px icon.
    Small,
    /// 56 px, 16 px corners, 24 px icon.
    #[default]
    Baseline,
    /// 80 px, 20 px corners, 28 px icon.
    Medium,
    /// 96 px, 28 px corners, 36 px icon.
    Large,
}

impl FabSize {
    /// Container size, corner radius and icon size.
    fn metrics(self) -> (f32, f32, f32) {
        match self {
            FabSize::Small => (40., f32::from(corner::M), 24.),
            FabSize::Baseline => (56., f32::from(corner::L), 24.),
            FabSize::Medium => (80., f32::from(corner::LI), 28.),
            FabSize::Large => (96., f32::from(corner::XL), 36.),
        }
    }
}

/// Floating action button (56 px; see [`Fab::small`], [`Fab::medium`] and [`Fab::large`]).
/// It rounds out on hover and shrinks on press.
#[derive(IntoElement)]
pub struct Fab {
    id: ElementId,
    icon: SharedString,
    label: Option<SharedString>,
    size: FabSize,
    hover_radius: Option<f32>,
    /// Container and content colors of a FAB inside a toolbar, which also drops the shadow.
    in_toolbar: Option<(Hsla, Hsla)>,
    /// What a [`FabMenu`](super::FabMenu) changes while it opens: colors (the shadow stays),
    /// whether it rests as a circle and the icon's turn in radians.
    menu_look: Option<(Hsla, Hsla, bool, f32)>,
    colors: Option<(Hsla, Hsla)>,
    tone: Option<Tone>,
    busy: bool,
    disabled: bool,
    on_click: Option<ClickHandler>,
}

impl Fab {
    pub fn new(id: impl Into<ElementId>, icon: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon: icon.into(),
            label: None,
            size: FabSize::default(),
            hover_radius: None,
            in_toolbar: None,
            menu_look: None,
            colors: None,
            tone: None,
            busy: false,
            disabled: false,
            on_click: None,
        }
    }

    /// Container color family: the tone's container with its content color (primary by
    /// default).
    pub fn color(mut self, tone: Tone) -> Self {
        self.tone = Some(tone);
        self
    }

    /// Custom container and content colors.
    pub fn colors(mut self, container: Hsla, content: Hsla) -> Self {
        self.colors = Some((container, content));
        self
    }

    /// Working on its action: the icon becomes a [`LoadingIndicator`](super::LoadingIndicator)
    /// in the content color and clicks are ignored. The indicator is continuous (15 fps), so
    /// keep it short or draw the FAB in a view of its own.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// Disabled: on-surface colors at low opacity, no shadow and no clicks.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn size(mut self, size: FabSize) -> Self {
        self.size = size;
        self
    }

    /// 40 px FAB.
    pub fn small(self) -> Self {
        self.size(FabSize::Small)
    }

    /// 80 px FAB.
    pub fn medium(self) -> Self {
        self.size(FabSize::Medium)
    }

    /// 96 px FAB.
    pub fn large(self) -> Self {
        self.size(FabSize::Large)
    }

    /// Corner radius on hover (28 for the regular FAB; the extended one keeps 16 by default).
    pub fn hover_radius(mut self, radius: f32) -> Self {
        self.hover_radius = Some(radius);
        self
    }

    /// Colors it for a toolbar's container and removes its shadow.
    pub(super) fn in_toolbar(mut self, container: Hsla, content: Hsla) -> Self {
        self.in_toolbar = Some((container, content));
        self
    }

    /// The look of a FAB menu's button: colors, circle or rounded square, and icon turn.
    pub(super) fn menu_look(
        mut self,
        container: Hsla,
        content: Hsla,
        circle: bool,
        turn: f32,
    ) -> Self {
        self.menu_look = Some((container, content, circle, turn));
        self
    }

    /// Extended FAB (with text), like a "New conversation" button.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Fab {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let s = *Theme::of(cx);
        let state = use_interaction(&self.id, window, cx);
        let enabled = !self.disabled && !self.busy;
        let (hovered, pressed) = {
            let st = state.read(cx);
            (st.hovered && enabled, st.pressed && enabled)
        };
        let extended = self.label.is_some();
        let (size, mut rest_radius, icon_size) = self.size.metrics();
        if let Some((_, _, true, _)) = self.menu_look {
            rest_radius = size / 2.;
        }
        // The baseline extended FAB keeps its compact 42 px; the small extended FAB is 56 px
        // tall, not 40.
        let compact = extended && self.size == FabSize::Baseline;
        let height = match (extended, self.size) {
            _ if compact => 42.,
            (true, FabSize::Small) => 56.,
            _ => size,
        };
        let target = match (pressed, hovered, extended) {
            (true, _, _) => rest_radius * 0.75,
            (false, true, _) => {
                self.hover_radius
                    .unwrap_or(if extended { rest_radius } else { size / 2. })
            }
            _ => rest_radius,
        };
        let radius = px(animate_f32(
            key(&self.id, "radius"),
            Spring::SPATIAL_FAST,
            target,
            window,
            cx,
        ));
        let scale = animate_f32(
            key(&self.id, "scale"),
            Spring::SPATIAL_FAST,
            if pressed { PRESS_SCALE } else { 1. },
            window,
            cx,
        );
        let (container, content) = match self.menu_look {
            Some((container, content, _, _)) => (container, content),
            None => self.in_toolbar.or(self.colors).unwrap_or_else(|| {
                self.tone
                    .unwrap_or(Tone::Primary)
                    .colors(&s)
            }),
        };
        let (container, content) = if self.disabled {
            (alpha(s.on_surface, 0.12), alpha(s.on_surface, 0.38))
        } else {
            (container, content)
        };
        // A FAB menu animates its own colors; the rest change with the effects spring (when
        // disabled or recolored).
        let (container, content) = if self.menu_look.is_some() {
            (container, content)
        } else {
            (
                animate_color(key(&self.id, "bg"), Spring::EFFECTS, container, window, cx),
                animate_color(key(&self.id, "fg"), Spring::EFFECTS, content, window, cx),
            )
        };
        let icon_turn = self.menu_look.map_or(0., |look| look.3);
        let layer = state_layer(&self.id, &state, all(radius), content, window, cx);
        let shadow = gpui::BoxShadow {
            color: s.shadow,
            offset: gpui::point(px(0.), px(2.)),
            blur_radius: px(6.),
            spread_radius: px(0.),
            inset: false,
        };
        let shadow_far = gpui::BoxShadow {
            color: alpha(s.shadow, 0.8),
            offset: gpui::point(px(0.), px(8.)),
            blur_radius: px(24.),
            spread_radius: px(0.),
            inset: false,
        };

        let mut face = div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(match self.size {
                FabSize::Small | FabSize::Baseline => 10.,
                FabSize::Medium => 12.,
                FabSize::Large => 16.,
            }))
            .h(px(height * scale))
            .corners(all(radius))
            .bg(container)
            .text_color(content)
            .when(self.in_toolbar.is_none() && !self.disabled, |d| {
                d.shadow(vec![shadow, shadow_far])
            })
            .child(layer);
        let glyph_size = px(if compact { 19. } else { icon_size });
        face = if self.busy {
            face.child(super::LoadingIndicator::new().size(glyph_size).color(content))
        } else {
            face.child(
                Icon::new(self.icon)
                    .size(glyph_size)
                    .color(content)
                    .rotate(icon_turn),
            )
        };
        face = if let Some(label) = self.label {
            // Side padding and label size of the extended FAB.
            let (pad, text) = match self.size {
                FabSize::Baseline => (0., px(13.5)),
                FabSize::Small => (16., TITLE_MEDIUM.size),
                FabSize::Medium => (26., TITLE_LARGE.size),
                FabSize::Large => (28., HEADLINE_SMALL.size),
            };
            let face = if compact {
                face.pl(px(13.)).pr(px(16.))
            } else {
                face.px(px(pad))
            };
            face.font_family(font_family())
                .text_size(text)
                .font_weight(FontWeight(600.))
                .child(label)
        } else {
            face.w(px(height * scale))
        };
        let el = div()
            .id(self.id.clone())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(height))
            .when(!extended, |d| d.w(px(height)))
            .child(face);
        let mut el = interactive(el, &state, enabled, true);
        if let (Some(f), true) = (self.on_click, enabled) {
            el = el.on_click(move |e, w, cx| f(e, w, cx));
        }
        el
    }
}

/// Favorite toggle: a 22 px star that, when turned on, spins in with the slow spatial spring
/// and throws a burst of five particles.
#[derive(IntoElement)]
pub struct FavStar {
    id: ElementId,
    on: bool,
    hover_group: Option<SharedString>,
    on_toggle: Option<ChangeHandler<bool>>,
}

impl FavStar {
    pub fn new(id: impl Into<ElementId>, on: bool) -> Self {
        Self {
            id: id.into(),
            on,
            hover_group: None,
            on_toggle: None,
        }
    }

    /// While off, the star only shows when the GPUI hover group `name` is hovered (the row
    /// it belongs to, see `group(..)` on the row).
    pub fn hover_group(mut self, name: impl Into<SharedString>) -> Self {
        self.hover_group = Some(name.into());
        self
    }

    /// Receives the new state.
    pub fn on_toggle(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(f));
        self
    }
}

/// Where the five burst particles end, relative to the star's center.
const STAR_BURST: [(f32, f32); 5] = [(0., -13.), (12., -4.), (8., 11.), (-8., 11.), (-12., -4.)];

impl RenderOnce for FavStar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let s = *Theme::of(cx);
        let state = use_interaction(&self.id, window, cx);
        let hovered = state.read(cx).hovered;
        let radius = px(animate_f32(
            key(&self.id, "radius"),
            Spring::SPATIAL_FAST,
            if hovered { 8. } else { 11. },
            window,
            cx,
        ));
        // Plays only when the state changes, never when the star first appears.
        let flip = replay(key(&self.id, "flip"), self.on as u64, 0.62, window, cx);
        let (scale, turn) = match (flip, self.on) {
            (Some(t), true) => {
                let p = Spring::SPATIAL_SLOW.step(t);
                (0.4 + 0.6 * p, -144f32.to_radians() * (1. - p))
            }
            (Some(t), false) if t < 0.3 => {
                let phase = t / 0.3;
                let w = if phase < 0.4 {
                    phase / 0.4
                } else {
                    (1. - phase) / 0.6
                };
                (1. - 0.25 * w, 36f32.to_radians() * w)
            }
            _ => (1., 0.),
        };
        let color = if self.on {
            s.primary
        } else if hovered {
            s.on_surface
        } else {
            s.outline
        };
        let color = animate_color(key(&self.id, "color"), Spring::EFFECTS, color, window, cx);
        let burst = flip
            .filter(|t| self.on && *t < 0.52)
            .map(|t| cubic_bezier(0.2, 0., 0., 1.)(t / 0.52));

        let mut el = div()
            .id(self.id.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(22.))
            .corners(all(radius))
            .when(hovered, |d| d.bg(s.surface_container_high))
            .child(
                Icon::new(if self.on { "star-fill" } else { "star" })
                    .size(px(15.))
                    .color(color)
                    .scale(scale)
                    .rotate(turn),
            );
        if let Some(p) = burst {
            for (x, y) in STAR_BURST {
                el = el.child(
                    div()
                        .absolute()
                        .left(px(11. - 1.5 + x * p))
                        .top(px(11. - 1.5 + y * p))
                        .size(px(3.))
                        .rounded(px(1.5))
                        .bg(alpha(s.primary, 1. - p)),
                );
            }
        }
        if let (Some(group), false) = (self.hover_group, self.on) {
            el = el.invisible().group_hover(group, |style| style.visible());
        }
        let mut el = interactive(el, &state, true, false);
        if let Some(f) = self.on_toggle {
            let on = self.on;
            el = el.on_click(move |_, w, cx| {
                cx.stop_propagation();
                f(!on, w, cx)
            });
        }
        el
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_icon_change_counts_a_new_generation_once() {
        let play = SharedString::from("play");
        let pause = SharedString::from("pause");
        let state = next_icon(None, &play);
        assert_eq!(state, (play.clone(), None, 0));
        let state = next_icon(Some(state), &pause);
        assert_eq!(state, (pause.clone(), Some(play.clone()), 1));
        // Drawing the same icon again changes nothing.
        assert_eq!(next_icon(Some(state.clone()), &pause), state);
    }

    #[test]
    fn a_swap_starts_on_the_old_icon_and_settles_on_the_new_one() {
        let start = swap_frame(0.);
        assert_eq!((start.exit_opacity, start.exit_scale), (1., 1.));
        assert_eq!(start.enter_opacity, 0.);
        let end = swap_frame(Spring::SPATIAL_FAST.settle_time().as_secs_f32());
        assert_eq!(end.exit_opacity, 0.);
        assert!((end.enter_scale - 1.).abs() < 0.01);
        assert!(end.enter_turn.abs() < 0.01);
        assert!((end.enter_opacity - 1.).abs() < 0.01);
    }
}
