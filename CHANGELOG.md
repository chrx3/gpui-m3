# Changelog

## 0.2.6 — 2026-11-25

Esfuerzo que se arrastra, botón de error, filas y paleta con más contexto / A draggable effort control, an error button, and richer rows and palette

### Español

- **Nuevo:** StopSlider::draggable: se presiona en cualquier punto del control y se arrastra para elegir la parada que queda bajo el puntero. Los eventos del mouse se escuchan a nivel de ventana, así que el arrastre sigue si el puntero sale del control y termina al soltar o si ya no hay botón presionado
- **Nuevo:** StopSlider::fill: las paradas se reparten el ancho y el control mide 40 px de alto, para una fila propia fácil de agarrar
- **Nuevo:** IconButton::danger: el botón tonal usa el contenedor de error y su color de contenido, para acciones que interrumpen o destruyen algo (detener, borrar). Junto con hover_morph pasa de círculo a cuadrado redondeado al pasar el mouse
- **Nuevo:** MenuItem::min_h (alto mínimo de la fila), MenuItem::tooltip (texto completo de una fila cortada con elipsis) y MenuItem::risk (medidor de cuatro bloques, el último en color de error)
- **Nuevo:** LinearProgress::danger: la barra se llena con el color de error, para un medidor que pasó su límite
- **Nuevo:** CommandPalette: Command::section (cabecera de grupo) y Command::sublabel (segunda línea), CommandPalette::clear_label (botón «Borrar filtro» en el vacío) y CommandPalette::key_hints (pie con atajos)
- **Nuevo:** Menu::pin_to_anchor: la fila «atrás», la cabecera y el pie quedan del lado del ancla (bajo la lista si el menú abre hacia arriba, sobre ella si abre hacia abajo), así que no cambian de lugar cuando la lista crece o se achica
- **Nuevo:** Popover y BottomSheet: header y footer fijos fuera del scroll, y pin_to_anchor para dejarlos del lado del ancla (como en Menu)
- **Nuevo:** IconTabs::labeled: todas las pestañas muestran su nombre junto al ícono y se reparten el ancho por igual
- **Mejorado:** LinearProgress: indicador lineal de M3 Expressive, con un espacio entre el relleno y la pista y un punto al final. Con valores muy bajos, el relleno es un círculo pequeño y no una línea cortada
- **Corregido:** DividerLabel::pending: la onda se mueve unos segundos al aparecer (y cada vez que vuelve a quedar pendiente) y después queda quieta sin pedir cuadros; antes redibujaba la vista 30 veces por segundo mientras el cambio siguiera pendiente
- **Corregido:** frame-stats: el aviso de id de elemento duplicado sale solo cuando el objetivo de un resorte vuelve al que acaba de dejar (A → B → A), no con cualquier cambio en el mismo cuadro, que al escribir daba falsos avisos

### English

- **New:** StopSlider::draggable: press anywhere on the control and drag to pick the stop under the pointer. Mouse events are listened to at window level, so the drag keeps going if the pointer leaves the control and ends on release or when no button is pressed any more
- **New:** StopSlider::fill: the stops share the width and the control is 40 px tall, for a row of its own that is easy to grab
- **New:** IconButton::danger: the tonal button uses the error container and its content color, for actions that interrupt or destroy something (stop, delete). With hover_morph it goes from a circle to a rounded square on hover
- **New:** MenuItem::min_h (minimum row height), MenuItem::tooltip (the full text of a row cut with an ellipsis) and MenuItem::risk (a four-block meter, the last level in the error color)
- **New:** LinearProgress::danger: the bar fills with the error color, for a meter that went over its limit
- **New:** CommandPalette: Command::section (group heading) and Command::sublabel (second line), CommandPalette::clear_label (a «Clear filter» button in the empty state) and CommandPalette::key_hints (a footer with shortcuts)
- **New:** Menu::pin_to_anchor: the back row, the header and the footer stay on the anchor side (under the list when the menu opens upward, above it when it opens downward), so they do not move when the list grows or shrinks
- **New:** Popover and BottomSheet: a fixed header and footer outside the scroll, and pin_to_anchor to keep them on the anchor side (as in Menu)
- **New:** IconTabs::labeled: every tab shows its name next to the icon and they share the width equally
- **Improved:** LinearProgress: the M3 Expressive linear indicator, with a gap between the fill and the track and a stop dot at the end. At very low values the fill is a small circle instead of a cut-off sliver
- **Fixed:** DividerLabel::pending: the wave flows for a few seconds when it appears (and each time it turns pending again) and then rests, asking for no frames; it used to redraw the view 30 times a second for as long as the change was pending
- **Fixed:** frame-stats: the duplicate element id warning only shows when a spring's target goes back to the one it just left (A → B → A), not on any change within the same frame, which gave false warnings while typing

## 0.2.5 — 2026-11-17

Estados, foco y área de clic según M3 / States, focus and click area by M3

### Español

- **Corregido:** Markdown: el código en línea va en un contenedor surface_container_highest con esquinas de 4 px y 4 px de margen a los lados (con borde outline_variant si casi no se distingue de surface); antes era un fondo surface_container_high pegado al texto que en oscuro apenas se veía. La selección se pinta encima del contenedor y bajo el texto, sin el velo que lo teñía. Nuevo selectable_block_under para pintar bajo la selección
- **Corregido:** Capa de estado: el estado más fuerte reemplaza al anterior en vez de sumarse. Presionar llega al 10 % (antes la onda al 14 % se sumaba al 8 % del hover); la onda se sigue viendo, pero la capa no pasa del 10 %. Constantes HOVER_OPACITY, FOCUS_OPACITY, PRESSED_OPACITY y DRAGGED_OPACITY en interaction
- **Nuevo:** Capa de foco del 10 % con el foco de teclado, junto al anillo, en todo componente que usa keyboard_focus y state_layer con el mismo id (botones, chips, grupos de botones, barras de herramientas, menú del FAB, filas de opciones)
- **Corregido:** Anillo de foco: 3 px de grosor, 2 px de separación y color secondary (antes 2 px, casi pegado y en primary)
- **Nuevo:** IconButton::target: un área de clic mínima (p. ej. px(40.)) centrada en el botón, que toma el hover, la presión y el clic sin cambiar lo dibujado ni su espacio en el layout. Es opcional: en barras densas el área extra taparía al vecino
- **Nuevo:** NavItem::height: alto de fila propio; px(40.) le da a una lista lateral (como Ajustes) el área de clic de 40 px de M3 con el texto y el ícono normales

### English

- **Fixed:** Markdown: inline code sits in a surface_container_highest container with 4 px corners and 4 px of room on each side (with an outline_variant border when it barely stands out from surface); it used to be a surface_container_high background tight around the text that barely showed in dark mode. The selection is painted over the container and under the text, without the wash that tinted it. New selectable_block_under to paint under the selection
- **Fixed:** State layer: the strongest state replaces the others instead of adding up. Pressing reaches 10 % (the 14 % ripple used to add to the 8 % hover); the ripple still shows, but the layer never goes past 10 %. HOVER_OPACITY, FOCUS_OPACITY, PRESSED_OPACITY and DRAGGED_OPACITY constants in interaction
- **New:** A 10 % focus layer with keyboard focus, next to the ring, in every component that uses keyboard_focus and state_layer with the same id (buttons, chips, button groups, toolbars, the FAB menu, choice rows)
- **Fixed:** Focus ring: 3 px thick, 2 px away from the component, in the secondary color (it was 2 px, almost touching, in primary)
- **New:** IconButton::target: a minimum click area (e.g. px(40.)) centered on the button that takes the hover, the press and the click without changing what is drawn or its room in the layout. It is opt-in: in dense toolbars the extra area would cover the neighbor
- **New:** NavItem::height: a row height of its own; px(40.) gives a side list (like Settings) the M3 40 px click area with the regular text and icon

## 0.2.4 — 2026-11-14

Movimiento que se asienta / Motion that settles

### Español

- **Nuevo:** Shape::ambient(false): la respiración, el giro y la deriva se quedan en su pose y no piden cuadros, como con la ventana atrás; con true siguen desde esa pose, sin salto. Para que una pantalla en reposo deje de redibujarse
- **Nuevo:** motion::entrance_since: una entrada con el reloj de quien llama (cuándo llegó un mensaje), que no se repite al volver a dibujar el elemento (una fila de una lista que vuelve a la vista) y pide cuadros solo hasta asentarse
- **Mejorado:** Con frame-stats, take_frame_requests también dice qué elemento pidió más cuadros desde cada línea (`archivo:línea [id ×n]`): una línea sirve a todas las filas de una lista y lo que hay que encontrar es la fila. motion::request_animation_frame pide un cuadro y lo cuenta ahí, para las animaciones propias de una app

### English

- **New:** Shape::ambient(false): breathing, spin and drift hold their pose and request no frames, as with the window in the background; with true they resume from that pose without a jump. Lets a screen at rest stop redrawing
- **New:** motion::entrance_since: an entrance on the caller's clock (when a message arrived) that does not replay when the element is drawn again (a list row scrolled back into view) and requests frames only until it settles
- **Improved:** With frame-stats, take_frame_requests also names the element that requested the most frames from each call site (`file:line [id ×n]`): one call site serves every row of a list, and the row is what you need to find. motion::request_animation_frame requests a frame and counts it there, for an app's own animations

## 0.2.3 — 2026-11-14

Menús que crecen desde su origen / Menus that grow from where they open

### Español

- **Mejorado:** Menu y Popover entran creciendo desde lo que los abrió: un recorte que se abre con el resorte espacial rápido desde el borde o la esquina del ancla, con fundido; el contenido no se reacomoda y se asienta en ~0,25 s. Los ítems escalonados ahora solo se funden
- **Nuevo:** Menu::origin y Popover::origin (la esquina junto al ancla), y reveal / reveal_at con RevealOrigin para revelar cualquier superficie, también al cerrarse (encoge hacia el ancla con la salida de motion::presence)

### English

- **Improved:** Menu and Popover now enter growing out of what opened them: a clip that springs open from the anchor's edge or corner with the fast spatial spring, with a fade; the content never reflows and it settles in ~0.25 s. Staggered items now only fade in
- **New:** Menu::origin and Popover::origin (the corner next to the anchor), and reveal / reveal_at with RevealOrigin to reveal any surface, also when it closes (it shrinks back toward the anchor with motion::presence's exit)

## 0.2.2 — 2026-11-14

Indicador que se desliza, texto que entra y esquinas limpias / A sliding indicator, fading-in text and clean corners

### Español

- **Nuevo:** NavItem::indicator(false): la fila no dibuja su propio indicador de elegida, para que el contenedor pinte uno compartido que se desliza entre filas (como el del riel de navegación)
- **Nuevo:** Markdown::fade_tail: mientras llega en vivo, los trozos recién llegados del último párrafo entran con un fundido; la opacidad la calcula quien llama con la hora de llegada de cada trozo, sin pedir cuadros propios
- **Corregido:** DiffView: el fondo rojo o verde de la primera y la última fila ya no sobresale por las esquinas redondeadas (GPUI recorta en rectángulo); lo mismo con «Mostrar todo» de DiffView y CodeOutput y con el encabezado de las tablas de Markdown

### English

- **New:** NavItem::indicator(false): the row draws no selected indicator of its own, so the container can paint a shared one that slides between rows (like a navigation rail's)
- **New:** Markdown::fade_tail: while streaming, the chunks that just arrived in the last paragraph fade in; the caller computes the opacity from each chunk's arrival time, with no frames of its own
- **Fixed:** DiffView: the red or green background of the first and last rows no longer shows past the rounded corners (GPUI clips to a rectangle); the same for DiffView's and CodeOutput's "Show all" and Markdown tables' header

## 0.2.1 — 2026-11-14

Estados, marcas y salida de herramientas / States, marks and tool output

### Español

- **Nuevo:** StatusMark: una marca de estado (pendiente, corriendo, hecho, fallido, esperando) que cambia de forma una sola vez con el resorte espacial rápido y se queda quieta; mientras corre deja el hueco para el indicador de carga o lo dibuja con spinner(true)
- **Nuevo:** EmptyState: estado vacío con una forma héroe quieta (o que cambia al pasar el mouse con breathe_on_hover), ícono, título, texto y acciones
- **Nuevo:** WavyProgress::still y WavyCircularProgress::still: onda quieta que no pide cuadros continuos, más color y track_color; Ring::color, track_color y warn_at, y LoadingIndicator::color
- **Nuevo:** ShimmerText (texto con brillo a 15 fps, quieto con movimiento reducido), PageIndicator y motion::Enter con shared_axis y stagger
- **Nuevo:** CodeOutput::json (ordena e indenta un JSON), max_chars y show_all_label (también en DiffView) para traducir «Show all»; JsonView, un árbol plegable de un serde_json::Value con la feature json
- **Nuevo:** Botones: Button::busy, Fab::busy, disabled, color y colors, IconButton::icon_swap (el ícono viejo sale girando y el nuevo entra con resorte), ButtonGroupItem::variant y autofocus, y SplitButton::filled, outlined, icon, autofocus y menu
- **Nuevo:** ListItem::selected (contenedor secundario y esquinas con resorte), overline, supporting y hover_actions; Toolbar::dense y ToolbarItem::custom; ExpandableCard::error y container; Chip::danger
- **Nuevo:** Theme::scoped (otro esquema solo para una ventana mientras se dibuja) y MotionSettings::sync (sigue el movimiento reducido del sistema y redibuja solo si cambió)
- **Corregido:** Un botón con autofocus ya no le quita el foco a un campo de texto en el que estás escribiendo, y la selección se ve sobre el código en línea
- **Mejorado:** LoadingIndicator a 15 fps y las animaciones continuas a 4 fps con la ventana atrás: se ven igual y gastan mucha menos batería
- **Nuevo:** Button::full_width: un botón del ancho de su contenedor, alineado con las filas de NavItem (para «Nuevo chat» arriba de una lista)
- **Corregido:** Una onda (ripple) cuyo soltar se perdía (el clic abrió otra ventana o movió el foco) pedía cuadros para siempre y la ventana se redibujaba sin parar (~58 % de un núcleo en reposo). Ahora solo se piden cuadros mientras la onda crece o se desvanece, y pasar el mouse sin botón apretado la suelta
- **Nuevo:** Menu::footer: contenido fijo bajo los ítems. En un menú que abre hacia arriba, un buscador o pestañas ahí no se mueven mientras la lista crece o se achica
- **Corregido:** El carrusel multi-browse terminaba con el último ítem en el puesto chico, donde no se lee; ahora llega hasta dejarlo en el puesto mediano
- **Nuevo:** Ícono `smartphone`
- **Nuevo:** `IconButton`, `ListItem` y `RailItem` reciben foco con Tab, muestran el anillo de foco y se activan con Enter o Espacio cuando son clickeables
- **Nuevo:** `BottomSheet::spring` elige el resorte de entrada de la hoja; por defecto sigue siendo `Spring::SPATIAL`
- **Nuevo:** `WavyProgress::amplitude` anima la amplitud de la onda entre 0 (barra recta) y los 3 px normales (`WavyProgress::DEFAULT_AMPLITUDE`), para pasar de onda a recta al pausar sin salto
- **Mejorado:** El botón de ícono se encoge a 0.96 al presionar (antes 0.94); `IconButton` y `Fab` comparten `PRESS_SCALE`

### English

- **New:** StatusMark: a status mark (pending, running, done, failed, waiting) that morphs once with the fast spatial spring and then holds still; while running it leaves room for a loading indicator, or draws one with spinner(true)
- **New:** EmptyState: an empty state with a still hero shape (or one that morphs on hover with breathe_on_hover), an icon, a title, text and actions
- **New:** WavyProgress::still and WavyCircularProgress::still: a still wave that requests no continuous frames, plus color and track_color; Ring::color, track_color and warn_at, and LoadingIndicator::color
- **New:** ShimmerText (shimmering text at 15 fps, still with reduced motion), PageIndicator, and motion::Enter with shared_axis and stagger
- **New:** CodeOutput::json (pretty prints JSON), max_chars and show_all_label (also on DiffView) to translate "Show all"; JsonView, a foldable tree of a serde_json::Value with the json feature
- **New:** Buttons: Button::busy, Fab::busy, disabled, color and colors, IconButton::icon_swap (the old icon spins out and the new one springs in), ButtonGroupItem::variant and autofocus, and SplitButton::filled, outlined, icon, autofocus and menu
- **New:** ListItem::selected (secondary container and corners with springs), overline, supporting and hover_actions; Toolbar::dense and ToolbarItem::custom; ExpandableCard::error and container; Chip::danger
- **New:** Theme::scoped (another scheme for one window while it draws) and MotionSettings::sync (follows the system's reduced motion and redraws only when it changed)
- **Fixed:** A button with autofocus no longer steals the focus from a text field you are typing in, and the selection shows over inline code
- **Improved:** LoadingIndicator at 15 fps and continuous animations at 4 fps with the window in the background: they look the same and cost far less battery
- **New:** Button::full_width: a button as wide as its container, aligned with the NavItem rows (for "New chat" above a list)
- **Fixed:** A ripple whose release got lost (the press opened another window or moved focus) requested frames forever and the window kept redrawing (~58 % of a core at rest). Frames are now requested only while the ripple grows or fades, and moving the pointer over the component with no button held releases it
- **New:** Menu::footer: fixed content below the items. In a menu that opens upward, a filter field or tabs there stay put while the list grows or shrinks
- **Fixed:** The multi-browse carousel ended with the last item in the small slot, where it cannot be read; it now scrolls until the last item sits in the medium slot
- **New:** `smartphone` icon
- **New:** `IconButton`, `ListItem` and `RailItem` take keyboard focus with Tab, show the focus ring and activate with Enter or Space when they are clickable
- **New:** `BottomSheet::spring` picks the sheet's entrance spring; it stays `Spring::SPATIAL` by default
- **New:** `WavyProgress::amplitude` animates the wave amplitude between 0 (straight bar) and the normal 3 px (`WavyProgress::DEFAULT_AMPLITUDE`), so pausing flattens the wave without a jump
- **Improved:** The icon button shrinks to 0.96 while pressed (was 0.94); `IconButton` and `Fab` share `PRESS_SCALE`

## 0.2.0 — 2026-11-06

Más componentes, color y elevación / More components, color and elevation

### Español

- **Nuevo:** Ejemplo showcase_music: un reproductor de música Material 3 Expressive hecho con la librería (cargo run --example showcase_music; con SHOWCASE_DEMO=1 corre un recorrido guiado)
- **Nuevo:** Carousel::scroll_to y ReorderList::moved y held mueven un carrusel o una lista por código con la misma animación, y theme_reveal_at inicia el cambio de tema circular desde cualquier punto
- **Corregido:** El carrusel ya no recibe clics en la parte recortada por un contenedor con scroll
- **Nuevo:** Shape::drift: la forma deambula en un lazo lento alrededor de su sitio, pensada para fondos, sin recalcular el layout
- **Mejorado:** Las formas animadas ya no saltan a su pose inicial al perder el foco la ventana: se congelan y siguen desde donde estaban (motion::ambient_clock), y no piden cuadros mientras tanto
- **Nuevo:** Slider con tamaños Expressive (XS a XL, con ícono opcional), versión vertical, modo centrado, marcas de graduación y burbuja con el valor al arrastrar, más RangeSlider con dos manijas; ahora también se manejan con el teclado
- **Nuevo:** StopSlider vertical y con control por flechas, Inicio y Fin
- **Nuevo:** Casillas con estado indeterminado y de error, interruptores con íconos en el pulgar, y botones segmentados de selección múltiple y densos
- **Nuevo:** Campos de texto con estados de Material 3: error con mensaje, texto de apoyo, contador de caracteres con límite opcional, prefijo y sufijo, deshabilitado y solo lectura
- **Nuevo:** El área de texto ahora muestra error, texto de apoyo y contador de caracteres
- **Nuevo:** Selectores de fecha (día o rango) y de hora (reloj de 12 h o 24 h, o dos campos numéricos), en línea o en un diálogo modal, con teclado y nombres traducibles
- **Nuevo:** Carousel Expressive (multi-browse, sin contención, héroe, héroe centrado y pantalla completa) con arrastre, rueda, teclado y ajuste al elemento más cercano, y FabMenu, el FAB que se abre en un menú de acciones con animación escalonada
- **Nuevo:** ButtonGroup: grupos de botones estándar (el botón presionado se ensancha) y conectados (el seleccionado se vuelve píldora), de selección simple o múltiple, en cinco tamaños
- **Nuevo:** Toolbar flotante (horizontal o vertical, estándar o vibrant, con FAB) y Toolbar anclada
- **Nuevo:** TopAppBar pequeña, centrada, mediana y grande, que se colapsa con TopAppBar::collapse y collapse_progress
- **Nuevo:** SearchBar y SearchView: la barra de búsqueda y su vista expandida con resultados
- **Nuevo:** BottomSheet y SideSheet, modales (con scrim, Escape y entrada con resorte) y estándar
- **Nuevo:** Divider con sus márgenes y RichTooltip con título, texto y acciones
- **Nuevo:** Roles de color completos en Scheme: secondary, on_tertiary, on_error, surface_dim, surface_bright, surface_container_lowest y low, inverse_surface, inverse_on_surface, inverse_primary y scrim. Si armas un Scheme a mano, completa con ..Scheme::baseline_dark() y derive_roles()
- **Nuevo:** Las nueve variantes de color dinámico (Expressive, Vibrant, Neutral, Monochrome, Fidelity, Content, Rainbow, Fruit salad) y tres niveles de contraste con Scheme::from_seed_variant
- **Nuevo:** Elevación de M3: seis niveles de sombra con Elevation::shadow
- **Nuevo:** Sección «What's new» en el gallery con las novedades de cada versión, en español e inglés
- **Corregido:** Compila de nuevo con el gpui publicado en crates.io: al arrastrar una selección de texto más allá del borde, la lista rueda con TextSelection::on_edge_scroll o edge_scroll_handle

### English

- **New:** The showcase_music example: a Material 3 Expressive music player built from the library (cargo run --example showcase_music; SHOWCASE_DEMO=1 runs a scripted tour)
- **New:** Carousel::scroll_to and ReorderList::moved and held move a carousel or a list from code with the same animation, and theme_reveal_at starts the circular theme change from any point
- **Fixed:** The carousel no longer takes presses on the part clipped by a scrolling parent
- **New:** Shape::drift: the shape wanders in a slow loop around its place, meant for backdrops, without recalculating the layout
- **Improved:** Animated shapes no longer jump back to their first pose when the window loses focus: they freeze and resume where they were (motion::ambient_clock), and request no frames meanwhile
- **New:** Slider with Expressive sizes (XS to XL, with an optional icon), vertical orientation, a centered mode, tick marks and a value bubble while dragging, plus a two-handle RangeSlider; they now also work with the keyboard
- **New:** StopSlider in a vertical orientation and with arrow, Home and End keys
- **New:** Checkboxes with indeterminate and error states, switches with thumb icons, and multi-select and dense segmented buttons
- **New:** Text fields with Material 3 states: error with message, supporting text, character counter with optional hard limit, prefix and suffix, disabled and read-only
- **New:** The text area now shows error, supporting text and a character counter
- **New:** Date pickers (single day or range) and time pickers (12 h or 24 h dial, or two number fields), docked or modal, with keyboard support and translatable names
- **New:** Expressive Carousel (multi-browse, uncontained, hero, center-aligned hero and full-screen) with drag, wheel, keyboard and snapping, and FabMenu, the FAB that opens into a staggered stack of actions
- **New:** ButtonGroup: standard button groups (the pressed button widens) and connected ones (the selected one turns into a pill), single or multiple selection, in five sizes
- **New:** Floating Toolbar (horizontal or vertical, standard or vibrant, with a FAB) and docked Toolbar
- **New:** TopAppBar small, centered, medium and large, collapsing with TopAppBar::collapse and collapse_progress
- **New:** SearchBar and SearchView: the search bar and its expanded view with results
- **New:** BottomSheet and SideSheet, modal (with scrim, Escape and a spring entrance) and standard
- **New:** Divider with its insets, and RichTooltip with a title, text and actions
- **New:** The full set of color roles in Scheme: secondary, on_tertiary, on_error, surface_dim, surface_bright, surface_container_lowest and low, inverse_surface, inverse_on_surface, inverse_primary and scrim. If you build a Scheme by hand, fill the rest with ..Scheme::baseline_dark() and derive_roles()
- **New:** The nine dynamic color variants (Expressive, Vibrant, Neutral, Monochrome, Fidelity, Content, Rainbow, Fruit salad) and three contrast levels with Scheme::from_seed_variant
- **New:** M3 elevation: six shadow levels with Elevation::shadow
- **New:** A "What's new" section in the gallery with the notes of every version, in Spanish and English
- **Fixed:** Builds again against the gpui published on crates.io: dragging a text selection past the edge scrolls the list through TextSelection::on_edge_scroll or edge_scroll_handle

## 0.1.0 — 2026-10-10

Primera versión / First release

### Español

- **Nuevo:** Botones, botones de ícono, FAB, chips y segmented buttons con el movimiento de Material 3 Expressive
- **Nuevo:** Controles de selección: Switch, Radio, Checkbox, Slider y chips de filtro
- **Nuevo:** Menús, popovers y tarjetas con entrada animada
- **Nuevo:** Las formas de M3 Expressive con morphing, y avatares con foto recortada a la forma
- **Nuevo:** Progreso ondulado, circular y lineal, más el LoadingIndicator
- **Nuevo:** Campos de texto, diálogos, toasts y tooltips
- **Nuevo:** Color dinámico desde cualquier color semilla, o tus propios colores con Theme::set_scheme

### English

- **New:** Buttons, icon buttons, FABs, chips and segmented buttons with Material 3 Expressive motion
- **New:** Selection controls: Switch, Radio, Checkbox, Slider and filter chips
- **New:** Menus, popovers and cards with animated entrances
- **New:** The M3 Expressive shapes with morphing, and avatars with a photo clipped to the shape
- **New:** Wavy, circular and linear progress, plus the LoadingIndicator
- **New:** Text fields, dialogs, toasts and tooltips
- **New:** Dynamic color from any seed color, or your own colors with Theme::set_scheme

### Details

- Theme: M3 color roles with the baseline scheme, dynamic color from a seed (tonal spot) and
  custom schemes via `Theme::set_scheme`.
- Motion: analytic springs with the official M3 Expressive values, retargetable mid-flight;
  `animate*`, `animate_on_activate`, `entrance`, `continuous` / `continuous_at`, reduced motion.
- Shapes: the 14 M3 Expressive shapes with morphing, plus three soft organic ones (`Blob`,
  `Blob2`, `Pebble`) for decorations without corners or lobes; avatars with a stable shape and tone.
- Components: `Button`, `IconButton`, `Fab`, `Switch`, `SegmentedButtons`, `StopSlider`, `Chip`,
  `SplitButton`, `Badge`, `NavItem`, `RailItem`, `IconTabs`, `Menu`, `MenuItem`, `Card`,
  `ListGroup`, `Bubble`, `Shape`, `Avatar`, `LoadingIndicator`, `WavyProgress`, `Ring`,
  `LinearProgress`, `TextField`, `Dialog`, `Toast`, `Tooltip`, `context_menu`.
- Icons are served as `m3/icons/<name>.svg` (`ICON_PREFIX`) so they never clash with the host
  app's own `icons/`.
- Added while porting a full app (Atic Code):
  - Text: multi-line `TextArea`, `CommandPalette`, `TextField` styles, labels, trailing content
    and `restore_on_cancel`.
  - Menus and surfaces: dense, radio, highlighted, static and danger (two-step) `MenuItem`s;
    `Menu` header, back row, direction and content transitions; anchored `Popover`;
    `ExpandableCard`; configurable `Card` with a shape entrance; adjustable `Bubble`.
  - Selection: `Radio`, `Checkbox`, `ChoiceRow`, continuous `Slider`, `MorphDot`; tonal, muted,
    small, mono and input `Chip`s; tonal, strong and popping `Badge`s.
  - Buttons: sublabel, `open`, `Tiny`/`Compact`/`Comfortable` sizes, `Ghost` with confirmation,
    `IconButton::launch`, `FavStar`.
  - Panels: `TreeRow`, `ListItem`, `TabStrip`, `NavItem` emphasis, meta and large rows.
  - Appearance: `SelectCard`, `ColorSwatches`, `HsvPicker`.
- Narrow containers: `SelectCard` clips its title and wraps its hint instead of overflowing a
  shared row (give each card's wrapper `flex_1().min_w_0()`); `SegmentedButtons` shrink and clip
  their labels; `Popover` and `Menu` never exceed the space they sit in; a `Banner` with actions
  drops them to a second line; `ListGroup` rows and `MenuItem` trailing content no longer push
  past the group.
  - `Scheme::error_container` / `on_error_container`; `motion::replay` and `motion::pulse`.
- Added while porting a chat IDE to GPUI, batch 1:
  - `DividerLabel`: a labeled separator (compaction; model switch with wavy lines and a tonal
    pill, outlined and flowing while pending); its lines grow out from the label.
  - `Banner`: tonal offer card with a shape mark and pill actions, or a subtle/warning notice,
    with a close button and spring entrance.
  - `Presence` / `Exit` and `motion::presence`: keep content on screen while it animates out;
    `motion::play_on_rise` for one-shot effects on a state edge.
  - `DropZone`: a "Drop to attach" layer over an area that accepts `ExternalPaths`.
  - `ImageThumb`: rounded image thumbnail with a remove button on hover.
  - `Avatar::image` / `Avatar::photo` and `Shape::image`: photos clipped to an M3 shape with
    anti-aliased edges (masked in the background and cached); `Shape::breathe_on_hover` and
    `Avatar::breathe_on_hover` morph toward another shape once per hover.
  - `SuggestionList` with `SuggestionNav`, `match_ranges`, `rank_mentions` and the
    `Suggestion*` actions; `TextArea::set_suggesting` / `TextField::set_suggesting` route
    ↑ ↓ Enter Tab Esc to an open list.
  - `ExpandableCard`: the header is a Tab stop, toggles with Enter or Space and shows a focus
    ring (`interaction::use_focus`, `focusable`, `focus_ring`).
  - `CommandPalette`: the pointer moves the selection, the list scrolls to it and the matching
    text is highlighted; `MenuItem::hover_fill` and `MenuItem::label_highlights`.
- Added while porting a chat IDE to GPUI, batch 2 (code):
  - `Diff` (a real line diff with `similar`: old/new numbers, `hunks`, `rows` with folding,
    `from_unified` for `git diff` output), `diff_stats`, `DiffView` (folded runs as
    "⋯ N unchanged lines", "Show all" past 400 rows, header with `+N −M`, new-file style) and
    `DiffBar`.
  - `CodeOutput`: clipped monospace output with "Show all (N more lines)", a prompt and an
    error style.
  - `syntax`: `SyntaxHighlighter` (syntect, line by line, cloneable state), `highlight`,
    `highlight_cached` (resumes a growing block), `language` labels and `SyntaxPalette`.
  - `CodeBlock`: language name, Copy → "Copied" for 1.4 s, highlighting, scrolling both ways.
  - `Markdown`: GFM via `pulldown-cmark` (headings, nested and numbered lists, tasks, quotes,
    rules, emphasis, strikethrough, inline code, tables, links and bare URLs, images, code
    blocks), cached by text for streaming; `on_link`, `on_path` (`looks_like_path`,
    `split_path_line`) and `on_image`; `parse_markdown` for tests and custom renderers.
- Added while porting a chat IDE to GPUI, batch 3 (editor, layout and motion):
  - `CodeEditor` over a `CodeBuffer`: line numbers, a virtualized list, selection with mouse
    and keys, clipboard, undo/redo, Tab / Shift+Tab, auto-indent, bracket pairs, `Save` on
    Ctrl+S, `dirty` and the selection as context. Colors come from a `LineHighlighter`;
    `SyntaxLines` plugs `SyntaxHighlighter` in, keeping parser checkpoints every 16 lines.
  - `ResizeHandle` and `Splitter`: draggable dividers with limits.
  - `ReorderList` with `ReorderEvent` / `apply_reorder`: drag to reorder, with groups and an
    insertion line.
  - `ImageCropper`: drag, wheel or slider zoom, a shaped mask, Enter / Esc, and the cropped image.
  - `theme_reveal` (circular reveal from the click), `animate_theme` / `animate_scheme`
    (`Scheme::lerp` over about 0.45 s).
  - `ExpandableCard` animates its height with a spring; `Icon::pop`, `Avatar::hover_spin`,
    menu items staggered one by one, and `Dialog` / `Toast` entrances with scale and radius.
  - Two-line `MenuItem` with actions under the text.
  - `Dialog::exit(progress)`: fades and sinks a dialog while it leaves (`motion::presence`),
    because a dialog is drawn deferred and a `Presence` around it cannot fade it.
- Added for the Atic Code settings:
  - `Kbd`, `KeyCombo`, `KeyNames` and `parse_keys`: key caps in a tonal container; a text such as
    `ctrl-shift-k` becomes one aligned row in a fixed modifier order, with configurable words
    (`KeyNames::spanish()`: Mayús, Supr, Av Pág…), muted keys, a hover layer when clickable and a
    pulsing "capturing" pill with its own prompt.
  - `SettingRow`: icon, title, description and a trailing control (switch, key combo, button),
    optionally clickable as a whole; meant for `ListGroup::custom_row`.
- Added for Atic Code's split panes: `Button::icon_only` (icon in a round button with the label
  as a tooltip, for narrow containers) and `Button::truncate` (the button shrinks and cuts its
  label with an ellipsis instead of overflowing its row).
- Interaction: hover state layer and ripples clipped to each component's rounded shape.
- `ImageThumb` keeps the image's aspect ratio: `size` caps the longest side and `aspect(w, h)`
  shapes the box from the image's real size, so an attached screenshot shows whole (a wide one
  comes out landscape) instead of being cropped into a square or stretched. Used by the
  composer's attachments and the images of a user message.
- Added for Atic Code's permission cards: `interaction::keyboard_focus` wires the Tab stop and
  the M3 focus ring in one step; `Button` and `ChoiceRow` are keyboard-focusable (Enter / Space
  click them), `Button::autofocus` / `ChoiceRow::autofocus` take the focus the first time the
  element appears, and `Button::tooltip` shows a hover tip (icon-only buttons keep building
  theirs from the label).
- Gallery example to try every component in light and dark, with any seed color and slow motion.
