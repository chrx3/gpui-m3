//! Barra de desplazamiento vertical reutilizable.
//!
//! GPUI 0.2.2 no pinta barras: `scrollbar_width` solo reserva el espacio, así
//! que si no dibujas nada el usuario no se da cuenta de que hay más contenido.
//! Esta barra flota sobre el borde derecho del contenedor que se desplaza, sin
//! reservar espacio en el layout, y lee el desplazamiento al pintarse (con
//! `canvas`), así que sigue a la rueda sin pedir cuadros en reposo.
//!
//! La geometría y el arrastre salen de la barra ya probada de la app
//! (`thread_list.rs`), generalizados para los tres handles que hay: un
//! `div().overflow_y_scroll().track_scroll(&h)`, un `gpui::list` y un
//! `gpui::uniform_list`.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, AppContext, Bounds, DragMoveEvent, ElementId, Entity, Hsla, InteractiveElement,
    IntoElement, ListState, MouseButton, MouseDownEvent, ParentElement, Pixels, Render,
    RenderOnce, ScrollHandle, StatefulInteractiveElement, Styled, UniformListScrollHandle,
    Window, canvas, div, fill, point, px, size,
};

use crate::interaction::HOVER_OPACITY;
use crate::motion::{Spring, animate_f32, key};
use crate::theme::{Theme, alpha};

/// Ancho de la franja de interacción, a la derecha del contenedor.
const BAR_W: f32 = 12.;
/// Alto mínimo del pulgar, para que una lista muy larga igual se pueda agarrar.
const THUMB_MIN: f32 = 28.;
/// Ancho del pulgar en reposo y cuando pasas el cursor o lo arrastras.
const THUMB_W: f32 = 4.;
const THUMB_W_HOT: f32 = 6.;
/// Opacidades del pulgar sobre `on_surface_variant`: reposo, hover y arrastre.
const ALPHA_IDLE: f32 = 0.38;
const ALPHA_HOVER: f32 = 0.62;
const ALPHA_DRAGGING: f32 = 0.85;
/// Cuánto espera la barra transitoria antes de esconderse, sin contar que sigas
/// desplazándote: cada desplazamiento reinicia la cuenta con el mismo timer.
const HIDE_AFTER: Duration = Duration::from_millis(1400);
/// Con el pulgar a esta fracción del final ya lo anclas al final de la lista.
const END_FRACTION: f32 = 0.999;
/// Al pasarle el desplazamiento a una `list`, a esto del máximo ya estás al final.
const LIST_END_EPSILON: f32 = 1.;

/// Lo que se desplaza, con todo lo que la barra necesita de cada handle: cuánto
/// se ve (`viewport`), cuánto hay por recorrer (`max`), cuánto llevas recorrido
/// (`offset`, siempre ≥ 0) y cómo volver a un desplazamiento dado.
///
/// Pásale tu handle tal cual y móntala como último hijo de un contenedor
/// `relative()` que envuelva al que se desplaza.
#[derive(Clone, Debug)]
pub enum ScrollTarget {
    /// Un `ScrollHandle` de un `div().overflow_y_scroll().track_scroll(&h)`.
    Handle(ScrollHandle),
    /// El `ListState` de un `gpui::list(...)`.
    List(ListState),
    /// El `UniformListScrollHandle` de un `gpui::uniform_list(...)`.
    Uniform(UniformListScrollHandle),
}

impl ScrollTarget {
    /// Cuánto del contenido se ve ahora, en px de alto.
    pub fn viewport_height(&self) -> f32 {
        match self {
            ScrollTarget::Handle(handle) => f32::from(handle.bounds().size.height),
            ScrollTarget::List(state) => f32::from(state.viewport_bounds().size.height),
            ScrollTarget::Uniform(handle) => handle
                .0
                .borrow()
                .last_item_size
                .map_or(0., |s| f32::from(s.item.height)),
        }
    }

    /// Cuánto hay por recorrer, en px. Cero si el contenido cabe entero.
    pub fn max_offset(&self) -> f32 {
        match self {
            ScrollTarget::Handle(handle) => f32::from(handle.max_offset().height).max(0.),
            ScrollTarget::List(state) => {
                f32::from(state.max_offset_for_scrollbar().height).max(0.)
            }
            ScrollTarget::Uniform(handle) => {
                let state = handle.0.borrow();
                state
                    .last_item_size
                    .map_or(0., |s| f32::from(s.contents.height - s.item.height))
                    .max(0.)
            }
        }
    }

    /// Cuánto llevas recorrido, en px (≥ 0).
    pub fn offset(&self) -> f32 {
        match self {
            ScrollTarget::Handle(handle) => (-f32::from(handle.offset().y)).max(0.),
            ScrollTarget::List(state) => {
                (-f32::from(state.scroll_px_offset_for_scrollbar().y)).max(0.)
            }
            ScrollTarget::Uniform(handle) => {
                (-f32::from(handle.0.borrow().base_handle.offset().y)).max(0.)
            }
        }
    }

    /// El par `(max, offset)` con el offset recortado a lo que hay por recorrer.
    pub(crate) fn travel(&self) -> (f32, f32) {
        let max = self.max_offset();
        (max, self.offset().clamp(0., max.max(0.)))
    }

    /// Te lleva a recorrer `offset` px. El eje horizontal se conserva.
    ///
    /// En una `list`, si llegas al final te reancla a él (`scroll_by` grande),
    /// igual que la barra de la app: así la lista sigue a lo nuevo. Nunca usa
    /// `scrollbar_drag_started/ended`: su compensación por lo que se mide
    /// durante el arrastre espera el desplazamiento en negativo y le saca el
    /// valor absoluto, así que al subir por filas sin medir la lista llegaba a
    /// un tope y se devolvía. El total congelado al agarrar vive en `BarDrag`.
    pub fn set_offset(&self, offset: f32) {
        let offset = offset.max(0.);
        match self {
            ScrollTarget::Handle(handle) => {
                let at = handle.offset();
                handle.set_offset(point(at.x, px(-offset)));
            }
            ScrollTarget::List(state) => {
                let max = self.max_offset();
                if offset >= max - LIST_END_EPSILON {
                    state.scroll_by(px(1.0e7));
                } else {
                    state.set_offset_from_scrollbar(point(px(0.), px(offset)));
                }
            }
            ScrollTarget::Uniform(handle) => {
                let base = handle.0.borrow().base_handle.clone();
                let at = base.offset();
                base.set_offset(point(at.x, px(-offset)));
            }
        }
    }

    /// Si no hay que pintar nada: una lista uniforme volteada (`y_flipped`) se
    /// lee al revés y la barra mentiría, así que en ese caso no aparece.
    pub(crate) fn suppressed(&self) -> bool {
        match self {
            ScrollTarget::Uniform(handle) => handle.0.borrow().y_flipped,
            _ => false,
        }
    }
}

impl From<ScrollHandle> for ScrollTarget {
    fn from(handle: ScrollHandle) -> Self {
        ScrollTarget::Handle(handle)
    }
}

impl From<ListState> for ScrollTarget {
    fn from(state: ListState) -> Self {
        ScrollTarget::List(state)
    }
}

impl From<UniformListScrollHandle> for ScrollTarget {
    fn from(handle: UniformListScrollHandle) -> Self {
        ScrollTarget::Uniform(handle)
    }
}

/// Cuándo se ve la barra.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScrollbarMode {
    /// Visible siempre que haya desborde, tenue en reposo. Es el modo por
    /// defecto: en la app el usuario se daba cuenta de que había más solo
    /// porque la barra estaba ahí.
    #[default]
    Always,
    /// Aparece al desplazar o al pasar el cursor por la franja, y se esconde
    /// a los 1,4 s de la última actividad. Para menús y popovers del notch,
    /// donde una barra permanente estorba.
    Transient,
}

/// Barra de desplazamiento vertical. Móntala absoluta, como último hijo de un
/// contenedor `relative()` que envuelva al contenido que se desplaza; flota a
/// la derecha sin reservarle espacio al contenido.
///
/// ```ignore
/// let h = ScrollHandle::new(); // o el handle keyed de tu componente
/// div()
///     .relative()
///     .child(
///         div()
///             .id("lista")
///             .h(px(240.))
///             .overflow_y_scroll()
///             .track_scroll(&h)
///             .child(filas),
///     )
///     .child(Scrollbar::new("mi-barra", h))
/// ```
///
/// ```ignore
/// div()
///     .relative()
///     .child(list(state.clone(), render_filas).h(px(400.)))
///     .child(Scrollbar::new("mi-barra", state).mode(ScrollbarMode::Transient))
/// ```
#[derive(IntoElement)]
pub struct Scrollbar {
    id: ElementId,
    target: ScrollTarget,
    mode: ScrollbarMode,
}

impl Scrollbar {
    /// Barra para `target` con el id `id` (único en la vista): un
    /// `ScrollHandle`, un `ListState` o un `UniformListScrollHandle`.
    pub fn new(id: impl Into<ElementId>, target: impl Into<ScrollTarget>) -> Self {
        Self {
            id: id.into(),
            target: target.into(),
            mode: ScrollbarMode::Always,
        }
    }

    /// Cuándo se ve: [`ScrollbarMode::Always`] por defecto, o
    /// [`ScrollbarMode::Transient`] para que aparezca solo al desplazarte.
    pub fn mode(mut self, mode: ScrollbarMode) -> Self {
        self.mode = mode;
        self
    }
}

/// El gesto de agarrar el pulgar. No lleva datos: el agarre vive en el estado.
struct ScrollbarDrag;

/// Lo que sigue al cursor en el arrastre: nada. El pulgar ya dice dónde vas.
struct ScrollbarGhost;

impl Render for ScrollbarGhost {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
    }
}

/// Lo agarrado al tomar el pulgar. `max` queda congelado: lo que se mida al
/// pasar puede correr la cuenta, pero el pulgar se mide con el total de cuando
/// lo tomaste hasta que lo sueltes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct BarDrag {
    /// A cuántos px del borde de arriba del pulgar lo tomaste.
    grab: f32,
    /// Lo que había por recorrer al tomarlo.
    max: f32,
    /// Dónde va el pulgar en su recorrido: 0 arriba, 1 abajo.
    fraction: f32,
}

/// Estado keyed de la barra: dónde quedó la franja, el arrastre en curso y, en
/// modo transitorio, lo último que mostramos y el timer que la va a esconder.
struct ScrollbarState {
    /// Dónde quedó la franja al pintarla.
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// El arrastre del pulgar en curso.
    drag: Rc<Cell<Option<BarDrag>>>,
    hovered: bool,
    /// Modo transitorio: si la barra está mostrada ahora. En modo permanente
    /// no se usa.
    visible: bool,
    /// Generación del último «mostrar»: el timer solo esconde si nadie volvió
    /// a mostrarla mientras esperaba.
    generation: u64,
    /// Ya hay un timer esperando. Es el único que puede haber.
    timer_pending: bool,
    /// El desplazamiento visto la última vez que dibujamos.
    last_offset: Option<f32>,
}

impl Default for ScrollbarState {
    fn default() -> Self {
        Self {
            bounds: Rc::new(Cell::new(None)),
            drag: Rc::new(Cell::new(None)),
            hovered: false,
            visible: false,
            generation: 0,
            timer_pending: false,
            last_offset: None,
        }
    }
}

/// Muestra la barra transitoria y deja (si no hay) un único timer para
/// esconderla a los 1,4 s. Si al despertar el timer la generación cambió —
/// hubo desplazamiento nuevo mientras esperaba —, no lo esconde y vuelve a
/// esperar otros 1,4 s: nunca hay dos timers, y nunca un loop de animación.
///
/// No notifica: quien llama ya está en un handler que notifica o en el mismo
/// dibujo que va a leer `visible` enseguida.
fn show_transient(state: Entity<ScrollbarState>, cx: &mut App) {
    let (generation, spawn_it) = state.update(cx, |s, _| {
        s.generation = s.generation.wrapping_add(1);
        s.visible = true;
        let spawn_it = !s.timer_pending;
        s.timer_pending = true;
        (s.generation, spawn_it)
    });
    if !spawn_it {
        return;
    }
    cx.spawn(async move |cx| {
        let mut expected = generation;
        loop {
            let timer = cx.background_executor().timer(HIDE_AFTER);
            timer.await;
            let hidden = state.update(cx, |s, cx| {
                if s.generation == expected {
                    s.visible = false;
                    s.timer_pending = false;
                    cx.notify();
                    true
                } else {
                    expected = s.generation;
                    false
                }
            });
            match hidden {
                Ok(false) => continue,
                _ => break,
            }
        }
    })
    .detach();
}

/// El pulgar de la barra en una franja de `track` px: dónde empieza y cuánto
/// mide, para ver `viewport` px, con `max` px por recorrer y `offset` ya
/// recorridos. `None` si no hay nada que recorrer.
fn thumb(track: f32, viewport: f32, max: f32, offset: f32) -> Option<(f32, f32)> {
    if max <= 1. || track <= 0. || viewport <= 0. {
        return None;
    }
    let height = (track * viewport / (max + viewport)).max(THUMB_MIN).min(track);
    Some(((track - height) * (offset.clamp(0., max) / max), height))
}

/// La fracción del recorrido del pulgar (0 arriba, 1 abajo) con el cursor a
/// `at` px del borde de arriba de una franja de `track` px, tomado a `grab`
/// px del borde de su pulgar de `height` px.
fn drag_fraction(at: f32, grab: f32, track: f32, height: f32) -> f32 {
    ((at - grab) / (track - height).max(1.)).clamp(0., 1.)
}

/// ¿Pasar de `before` a `after` (desplazamientos en px) va al revés del cursor,
/// que sube (`up`) o baja?
fn against_drag(before: f32, after: f32, up: bool) -> bool {
    if up {
        after > before + 1e-3
    } else {
        after < before - 1e-3
    }
}

/// Arrastrando el pulgar a `y`: el pulgar va donde el cursor y el contenido, a
/// la misma fracción del total congelado al tomarlo. Lo que se mide al pasar
/// puede correr esa cuenta; entonces el contenido espera, pero nunca va al
/// revés del cursor.
fn drag_to(
    target: &ScrollTarget,
    bounds: &Cell<Option<Bounds<Pixels>>>,
    drag_cell: &Cell<Option<BarDrag>>,
    y: f32,
    window: &mut Window,
) {
    let (Some(track), Some(mut drag)) = (bounds.get(), drag_cell.get()) else {
        return;
    };
    let track_h = f32::from(track.size.height);
    let viewport = target.viewport_height();
    let Some((_, height)) = thumb(track_h, viewport, drag.max, 0.) else {
        return;
    };
    let fraction = drag_fraction(y - f32::from(track.top()), drag.grab, track_h, height);
    if fraction == drag.fraction {
        return;
    }
    let up = fraction < drag.fraction;
    drag.fraction = fraction;
    drag_cell.set(Some(drag));
    let before = target.offset();
    // Al final del recorrido se le pide el máximo de ahora, no el congelado:
    // así una `list` se reancla al final en vez de quedarse cerca.
    let wanted = if fraction >= END_FRACTION {
        target.max_offset()
    } else {
        fraction * drag.max
    };
    target.set_offset(wanted);
    let after = target.offset();
    if against_drag(before, after, up) {
        target.set_offset(before);
    }
    window.refresh();
}

impl RenderOnce for Scrollbar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state: Entity<ScrollbarState> =
            window.use_keyed_state(key(&self.id, "state"), cx, |_, _| ScrollbarState::default());
        let bounds_cell = state.read(cx).bounds.clone();
        let drag_cell = state.read(cx).drag.clone();
        let hovered = state.read(cx).hovered;
        let dragging = drag_cell.get().is_some();
        let target = self.target.clone();
        let mode = self.mode;
        let id = self.id.clone();

        // Modo transitorio: compara el desplazamiento con el último visto y,
        // si cambió, muestra la barra y reinicia — con el único timer — la
        // cuenta para esconderla. En reposo esto no pide ningún cuadro: solo
        // se entera cuando algo más ya redibujó la ventana.
        if mode == ScrollbarMode::Transient {
            let current = target.offset();
            let last = state.read(cx).last_offset;
            let changed = last.is_some_and(|last| (current - last).abs() > 0.5);
            if last.is_none() || changed {
                state.update(cx, |s, _| s.last_offset = Some(current));
            }
            if changed {
                show_transient(state.clone(), cx);
            }
        }

        let visible_now = state.read(cx).visible;
        // Sin desborde conocido no hay nada que ensanchar ni que mostrar.
        let has_overflow = target.travel().0 > 1.;
        let hot = has_overflow && (hovered || dragging);
        let opacity_target = match mode {
            ScrollbarMode::Always => 1.,
            ScrollbarMode::Transient if visible_now || hot => 1.,
            ScrollbarMode::Transient => 0.,
        };
        // Ancho y opacidad con resorte: asentados no piden cuadros, así que en
        // reposo la barra no mantiene despierta a la ventana.
        let width = animate_f32(
            key(&id, "width"),
            Spring::EFFECTS_FAST,
            if hot { THUMB_W_HOT } else { THUMB_W },
            window,
            cx,
        )
        .clamp(THUMB_W, THUMB_W_HOT + 1.);
        let opacity = animate_f32(
            key(&id, "opacity"),
            Spring::EFFECTS_FAST,
            opacity_target,
            window,
            cx,
        )
        .clamp(0., 1.);
        let thumb_alpha = if dragging {
            ALPHA_DRAGGING
        } else if hovered {
            ALPHA_HOVER
        } else {
            ALPHA_IDLE
        };
        let on_variant: Hsla = Theme::of(cx).on_surface_variant;
        let track_color = alpha(on_variant, HOVER_OPACITY);

        let press_bounds = bounds_cell.clone();
        let press_drag = drag_cell.clone();
        let press_target = target.clone();
        let press_state = state.clone();
        let move_bounds = bounds_cell.clone();
        let move_drag = drag_cell.clone();
        let move_target = target.clone();
        let up_drag = drag_cell.clone();
        let up_state = state.clone();
        let up_out_drag = drag_cell.clone();
        let up_out_state = state.clone();
        let hover_state = state.clone();
        let paint_bounds = bounds_cell.clone();
        let paint_drag = drag_cell.clone();
        let paint_target = target;

        div()
            .id(id.clone())
            .absolute()
            .right(px(2.))
            .top(px(8.))
            .bottom(px(8.))
            .w(px(BAR_W))
            .rounded_full()
            .child(
                canvas(
                    move |bounds, _, _| {
                        paint_bounds.set(Some(bounds));
                    },
                    move |rect, _, window, _cx| {
                        if paint_target.suppressed() || opacity <= 0.001 {
                            return;
                        }
                        let viewport = paint_target.viewport_height();
                        let track = f32::from(rect.size.height);
                        let Some((top, height)) = (match paint_drag.get() {
                            Some(drag) => {
                                thumb(track, viewport, drag.max, drag.fraction * drag.max)
                            }
                            None => {
                                let (max, offset) = paint_target.travel();
                                thumb(track, viewport, max, offset)
                            }
                        }) else {
                            return;
                        };
                        // La pista solo se ve con el cursor en la franja o al
                        // arrastrar; en reposo no hay fondo.
                        if hot {
                            window
                                .paint_quad(fill(rect, track_color).corner_radii(px(BAR_W / 2.)));
                        }
                        // El pulgar va anclado al borde derecho de la franja:
                        // al ensancharse crece hacia la izquierda.
                        let w = width.clamp(0., f32::from(rect.size.width));
                        let thumb_bounds = Bounds::new(
                            point(rect.right() - px(w), rect.top() + px(top)),
                            size(px(w), px(height)),
                        );
                        window.paint_quad(
                            fill(thumb_bounds, alpha(on_variant, thumb_alpha * opacity))
                                .corner_radii(px(w / 2.)),
                        );
                    },
                )
                .size_full(),
            )
            .on_hover(move |hovered, _window, cx| {
                let entered = *hovered;
                hover_state.update(cx, |s, cx| {
                    s.hovered = entered;
                    cx.notify();
                });
                // En transitorio, entrar la muestra y salir reinicia la
                // cuenta: se queda 1,4 s después de que te fuiste.
                if mode == ScrollbarMode::Transient {
                    show_transient(hover_state.clone(), cx);
                }
            })
            .on_mouse_down(
                MouseButton::Left,
                move |event: &MouseDownEvent, window, cx| {
                    if press_target.suppressed() {
                        return;
                    }
                    let Some(track) = press_bounds.get() else {
                        return;
                    };
                    let viewport = press_target.viewport_height();
                    let track_h = f32::from(track.size.height);
                    let (max, offset) = press_target.travel();
                    let Some((top, height)) = thumb(track_h, viewport, max, offset) else {
                        return;
                    };
                    cx.stop_propagation();
                    // Sobre el pulgar se toma de ahí; fuera de él, el pulgar
                    // salta a quedar centrado en el cursor.
                    let at = f32::from(event.position.y) - f32::from(track.top());
                    let on_thumb = (top..=top + height).contains(&at);
                    let grab = if on_thumb { at - top } else { height / 2. };
                    press_drag.set(Some(BarDrag {
                        grab,
                        max,
                        fraction: offset / max,
                    }));
                    press_state.update(cx, |_, cx| cx.notify());
                    drag_to(
                        &press_target,
                        &press_bounds,
                        &press_drag,
                        f32::from(event.position.y),
                        window,
                    );
                    if mode == ScrollbarMode::Transient {
                        show_transient(press_state.clone(), cx);
                    }
                },
            )
            .on_drag(ScrollbarDrag, |_, _, _, cx| cx.new(|_| ScrollbarGhost))
            .on_drag_move::<ScrollbarDrag>(
                move |event: &DragMoveEvent<ScrollbarDrag>, window, _cx| {
                    drag_to(
                        &move_target,
                        &move_bounds,
                        &move_drag,
                        f32::from(event.event.position.y),
                        window,
                    );
                },
            )
            .on_mouse_up(MouseButton::Left, move |_, window, cx| {
                let released = up_drag.take().is_some();
                if released {
                    up_state.update(cx, |_, cx| cx.notify());
                    window.refresh();
                    if mode == ScrollbarMode::Transient {
                        show_transient(up_state.clone(), cx);
                    }
                }
            })
            .on_mouse_up_out(MouseButton::Left, move |_, window, cx| {
                let released = up_out_drag.take().is_some();
                if released {
                    up_out_state.update(cx, |_, cx| cx.notify());
                    window.refresh();
                    if mode == ScrollbarMode::Transient {
                        show_transient(up_out_state.clone(), cx);
                    }
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_pulgar_mide_segun_lo_visible_y_respeta_el_minimo() {
        // Sin nada que recorrer no hay pulgar (un menú corto no muestra barra).
        assert_eq!(thumb(400., 400., 0., 0.), None);
        assert_eq!(thumb(400., 400., 1., 0.), None);
        // La mitad a la vista: el pulgar mide la mitad y baja con lo recorrido.
        assert_eq!(thumb(400., 400., 400., 0.), Some((0., 200.)));
        assert_eq!(thumb(400., 400., 400., 400.), Some((200., 200.)));
        assert_eq!(thumb(400., 400., 400., 900.), Some((200., 200.)));
        // Una lista muy larga no deja el pulgar más chico que el mínimo.
        assert_eq!(thumb(400., 400., 1.0e6, 0.).map(|(_, h)| h), Some(THUMB_MIN));
        // Y nunca más grande que la franja.
        assert_eq!(thumb(20., 400., 400., 0.), Some((0., 20.)));
    }

    #[test]
    fn el_pulgar_arrastrado_sigue_al_cursor_sin_devolverse() {
        // Una franja de 600 px, 500 a la vista y el total congelado al tomarlo.
        let (track, viewport, max) = (600., 500., 4000.);
        let (_, height) = thumb(track, viewport, max, 0.).unwrap();
        let grab = height / 2.;
        let mut last_top = f32::MAX;
        // El cursor sube desde abajo hasta pasarse del borde de arriba.
        for step in 0..=70 {
            let at = 620. - step as f32 * 10.;
            let fraction = drag_fraction(at, grab, track, height);
            let (top, h) = thumb(track, viewport, max, fraction * max).unwrap();
            assert_eq!(h, height, "el alto no cambia durante el arrastre");
            assert!(top <= last_top, "el pulgar se devolvió en {at}");
            // Mientras cabe, el agarre queda bajo el cursor.
            if (grab..=track - height + grab).contains(&at) {
                assert!((top + grab - at).abs() < 0.01);
            }
            last_top = top;
        }
        assert_eq!(last_top, 0.);
        assert_eq!(drag_fraction(10_000., grab, track, height), 1.);
    }

    #[test]
    fn la_guardia_no_deja_que_el_contenido_vaya_al_reves() {
        // Subiendo el cursor: que el desplazamiento crezca es ir al revés.
        assert!(against_drag(100., 120., true));
        assert!(!against_drag(100., 80., true));
        assert!(!against_drag(100., 100., true));
        // Bajando, al contrario.
        assert!(against_drag(100., 80., false));
        assert!(!against_drag(100., 120., false));
        assert!(!against_drag(100., 100., false));
    }

    #[test]
    fn una_lista_sin_medir_no_tiene_recorrido() {
        // Recién creada, una `list` todavía no midió nada: sin viewport ni
        // máximo, la barra no aparece hasta que la lista se dibuja.
        let target = ScrollTarget::List(ListState::new(10, gpui::ListAlignment::Top, px(0.)));
        assert_eq!(target.travel(), (0., 0.));
    }

    #[test]
    fn el_target_de_handle_conserva_el_eje_x() {
        let handle = ScrollHandle::new();
        handle.set_offset(point(px(-30.), px(-120.)));
        let target = ScrollTarget::Handle(handle.clone());
        assert_eq!(target.offset(), 120.);
        target.set_offset(45.);
        let at = handle.offset();
        assert_eq!(f32::from(at.x), -30.);
        assert_eq!(f32::from(at.y), -45.);
        // El desplazamiento nunca es negativo.
        target.set_offset(-10.);
        assert_eq!(target.offset(), 0.);
    }

    #[test]
    fn el_target_uniforme_lee_el_tamano_medido() {
        let handle = UniformListScrollHandle::new();
        {
            let mut state = handle.0.borrow_mut();
            state.last_item_size = Some(gpui::ItemSize {
                item: size(px(300.), px(200.)),
                contents: size(px(300.), px(1000.)),
            });
            state.base_handle.set_offset(point(px(0.), px(-250.)));
        }
        let target: ScrollTarget = handle.clone().into();
        // `item` es el viewport y `contents`, el contenido.
        assert_eq!(target.viewport_height(), 200.);
        assert_eq!(target.max_offset(), 800.);
        assert_eq!(target.offset(), 250.);
        assert_eq!(target.travel(), (800., 250.));
        target.set_offset(400.);
        assert_eq!(f32::from(handle.0.borrow().base_handle.offset().y), -400.);
        // Volteada no se pinta.
        handle.0.borrow_mut().y_flipped = true;
        assert!(target.suppressed());
    }

    #[test]
    fn sin_desborde_no_hay_pulgar() {
        // Contenido que cabe entero: `contents` igual a `item`.
        let handle = UniformListScrollHandle::new();
        handle.0.borrow_mut().last_item_size = Some(gpui::ItemSize {
            item: size(px(300.), px(200.)),
            contents: size(px(300.), px(200.)),
        });
        let target = ScrollTarget::Uniform(handle);
        assert_eq!(target.max_offset(), 0.);
        let (max, offset) = target.travel();
        assert_eq!(thumb(184., target.viewport_height(), max, offset), None);
    }

    /// Vista mínima para el test visual: un div que se desplaza con su barra.
    #[cfg(feature = "frame-stats")]
    struct TestView {
        handle: ScrollHandle,
    }

    #[cfg(feature = "frame-stats")]
    impl Render for TestView {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            let mut rows = div().flex().flex_col();
            for i in 0..40 {
                rows = rows.child(div().h(px(36.)).child(format!("Fila {i}")));
            }
            div()
                .relative()
                .size_full()
                .child(
                    div()
                        .id("test-scroll")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.handle)
                        .child(rows),
                )
                .child(Scrollbar::new("test-scrollbar", self.handle.clone()))
                .child(
                    Scrollbar::new("test-scrollbar-transient", self.handle.clone())
                        .mode(ScrollbarMode::Transient),
                )
        }
    }

    /// En reposo la barra no pide cuadros: dibuja, deja pasar el hover por la
    /// franja (que anima el ancho con resorte), espera a que el resorte se
    /// asiente y comprueba que `take_frame_requests` ya no trae sitios de este
    /// archivo. Corre solo con la feature `frame-stats`, que es la que cuenta.
    #[cfg(feature = "frame-stats")]
    #[gpui::test]
    fn asentada_la_barra_no_pide_cuadros(cx: &mut gpui::TestAppContext) {
        use gpui::{AppContext as _, Modifiers, Point, Size};

        cx.update(|cx| crate::init(cx));
        let mut window = cx.add_empty_window();
        let handle = ScrollHandle::new();
        let drawn_handle = handle.clone();
        let draw = |window: &mut gpui::VisualTestContext| {
            window.draw(
                Point::new(px(0.), px(0.)),
                Size::new(px(300.), px(200.)),
                |_window, cx| cx.new(|_| TestView { handle: drawn_handle.clone() }),
            );
        };
        draw(&mut window);
        // Rueda un poco dentro del área que se desplaza.
        window.simulate_event(gpui::ScrollWheelEvent {
            position: point(px(100.), px(100.)),
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-240.))),
            ..Default::default()
        });
        draw(&mut window);
        // El cursor pasa por la franja: anima el ancho y enseña la transitoria.
        window.simulate_mouse_move(point(px(292.), px(100.)), None, Modifiers::none());
        draw(&mut window);
        // Y la rueda sobre la franja misma también desplaza: la franja no se
        // queda con el evento (su hitbox no oculta a la del contenedor).
        window.simulate_event(gpui::ScrollWheelEvent {
            position: point(px(292.), px(100.)),
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-120.))),
            ..Default::default()
        });
        draw(&mut window);
        // El resorte del ancho se asienta en ~0,15 s; espera de más y redibuja.
        std::thread::sleep(Duration::from_millis(400));
        draw(&mut window);
        let _ = crate::motion::take_frame_requests();
        // Ya asentada, más dibujos seguidos no deben pedir ningún cuadro.
        draw(&mut window);
        draw(&mut window);
        window.run_until_parked();
        let sites: Vec<String> = crate::motion::take_frame_requests()
            .into_iter()
            .filter(|(site, _)| site.contains("scrollbar.rs"))
            .map(|(site, n)| format!("{site} ×{n}"))
            .collect();
        assert!(
            sites.is_empty(),
            "la barra siguió pidiendo cuadros en reposo: {sites:?}"
        );
        // Y el handle quedó donde la rueda lo dejó (240 + 120 sobre la
        // franja), sin que la barra lo mueva.
        assert_eq!(f32::from(handle.offset().y), -360.);
    }
}
