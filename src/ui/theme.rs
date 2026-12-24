//! Visual system ("Grade"). Quiet, low-contrast surfaces in the spirit of a
//! calm desktop app: a neutral near-black canvas keeps colour judgement
//! honest behind the photographs, the folder sidebar sits on a slightly
//! lighter grey, and panels are soft cards one small step above the canvas
//! with a barely-there edge. The greys carry no tint. The two colours come from
//! the app icon: blue marks where you are, what is selected and what you can
//! click, and orange only what PhotoSort suggests. Ratings and folders are gold.
//! Selection is a lifted neutral. Type is Inter (compact); icons are Phosphor.
use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle};

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}
/// The colours of one mode. Every screen reads them through [`colors`].
pub struct Colors {
    /// The main canvas. Neutral, so no tint competes with the photographs.
    pub bg: Color32,
    /// Right around a photo being judged. In light mode a step darker than
    /// the canvas: against near-white a photo looks darker than it is.
    pub stage: Color32,
    /// A segmented switch's track on the canvas: a step below it, as the
    /// canvas is below the bars where the other switches sit.
    pub sunken: Color32,
    /// The title and page bars that frame the window.
    pub chrome: Color32,
    /// Panels and cards: one quiet step above the canvas.
    pub panel: Color32,
    /// The folder sidebar: a slightly lighter grey than the bars beside it in
    /// dark mode, a slightly darker one in light mode.
    pub sidebar: Color32,
    /// Floating bars and popovers, one step above the panels.
    pub elevated: Color32,
    /// Raised controls and tiles.
    pub card: Color32,
    pub card_hover: Color32,
    /// The edge of a button. Dark mode needs none: its buttons are lighter
    /// than any surface they sit on.
    pub control_edge: Color32,
    /// Text fields and segmented switches sit inset in the bars.
    pub field: Color32,
    /// A loading thumbnail's placeholder: a shade off its tile, so a photo
    /// arriving does not flash.
    pub well: Color32,
    /// Hairlines inside menus and lists; panels are separated by tone instead.
    pub line: Color32,
    /// A barely-there edge on cards and raised surfaces.
    pub edge: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub faint: Color32,
    /// The accent as text, icons and thin marks, readable when small.
    pub accent: Color32,
    /// Translucent accent: the halo around the active photo.
    pub accent_soft: Color32,
    /// The frame around the active photo.
    pub focus: Color32,
    /// Stars, the photo score and folder icons: marks, too light for small
    /// text in light mode.
    pub gold: Color32,
    /// What PhotoSort suggests, as text.
    pub suggest: Color32,
    /// Selected toggles and rows: a neutral, never a muddy tint.
    pub selected: Color32,
    /// The raised pill of a segmented switch.
    pub pill: Color32,
    /// The rail of a slider.
    pub rail: Color32,
    /// The track of a switch that is off, and a star that is not given.
    pub track: Color32,
    pub red: Color32,
    pub green: Color32,
    /// Text and icons drawn on a red or green fill.
    pub on_mark: Color32,
    pub warn: Color32,
    /// How far a similarity group's hue is drawn towards the ink.
    pub group_ink: f32,
    /// How dark shadows are, out of 1.
    shadow: f32,
}
const DARK: Colors = Colors {
    bg: rgb(0x181818),
    stage: rgb(0x181818),
    sunken: rgb(0x121212),
    chrome: rgb(0x1B1B1B),
    panel: rgb(0x1E1E1E),
    sidebar: rgb(0x242424),
    elevated: rgb(0x282828),
    card: rgb(0x2A2A2A),
    card_hover: rgb(0x343434),
    control_edge: Color32::TRANSPARENT,
    field: rgb(0x181818),
    well: rgb(0x323232),
    line: rgb(0x2D2D2D),
    edge: Color32::from_rgba_premultiplied(13, 13, 13, 13),
    ink: rgb(0xEAEAEA),
    muted: rgb(0xA8A8A8),
    faint: rgb(0x8C8C8C),
    accent: rgb(0x69B3FF),
    accent_soft: Color32::from_rgba_premultiplied(12, 37, 62, 64),
    focus: rgb(0x2E93F5),
    gold: rgb(0xFFD047),
    suggest: SUGGEST_FILL,
    selected: rgb(0x3A3A3A),
    pill: rgb(0x3A3A3A),
    rail: rgb(0x4A4A4A),
    track: rgb(0x747474),
    red: rgb(0xE5554F),
    green: rgb(0x5DBE7E),
    on_mark: Color32::BLACK,
    warn: rgb(0xE6B450),
    group_ink: 0.0,
    shadow: 1.0,
};
const LIGHT: Colors = Colors {
    bg: rgb(0xE4E4E4),
    stage: rgb(0xCACACA),
    sunken: rgb(0xD2D2D2),
    chrome: rgb(0xEEEEEE),
    panel: rgb(0xF4F4F4),
    sidebar: rgb(0xE9E9E9),
    elevated: rgb(0xFBFBFB),
    card: rgb(0xFFFFFF),
    card_hover: rgb(0xF0F0F0),
    control_edge: Color32::from_rgba_premultiplied(0, 0, 0, 40),
    field: rgb(0xDCDCDC),
    well: rgb(0xD0D0D0),
    line: rgb(0xD4D4D4),
    edge: Color32::from_rgba_premultiplied(0, 0, 0, 30),
    ink: rgb(0x1A1A1A),
    muted: rgb(0x484848),
    faint: rgb(0x575757),
    accent: rgb(0x0059B0),
    accent_soft: Color32::from_rgba_premultiplied(4, 28, 52, 64),
    focus: ACCENT_FILL,
    gold: rgb(0xC28000),
    suggest: rgb(0x8F4600),
    selected: rgb(0xD8D8D8),
    pill: rgb(0xFFFFFF),
    rail: rgb(0xB4B4B4),
    track: rgb(0x808080),
    red: rgb(0xB81A38),
    green: rgb(0x1C6B42),
    on_mark: Color32::WHITE,
    warn: rgb(0x6B5500),
    group_ink: 0.35,
    shadow: 0.3,
};

thread_local! {
    /// Whether the frame being drawn on this thread is in light mode.
    static LIGHT_MODE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// The colours of the mode being drawn.
pub fn colors() -> &'static Colors {
    if LIGHT_MODE.get() { &LIGHT } else { &DARK }
}
/// Draws from here on in the mode of `ui`'s own style, at the start of a frame.
pub(super) fn follow_mode(ui: &egui::Ui) {
    LIGHT_MODE.set(!ui.visuals().dark_mode);
}

/// The accent as a fill: the active page, the primary action per screen.
pub const ACCENT_FILL: Color32 = rgb(0x0F6FD1);
/// Text and icons drawn on an accent fill.
pub const ON_ACCENT: Color32 = Color32::WHITE;
/// What PhotoSort suggests, and nothing else: the button that accepts it.
pub const SUGGEST_FILL: Color32 = rgb(0xFF9D33);
/// Text and icons drawn on a suggestion fill.
pub const ON_SUGGEST: Color32 = rgb(0x1A0D00);
/// The backing of coloured marks over a photo: dark enough to read them when
/// they reach past it onto a white tile.
pub const PHOTO_BACKING: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 225);
/// Text and marks over a photo. They sit on a dark backing of their own, so
/// they are the same in both modes.
pub const PHOTO_INK: Color32 = DARK.ink;
pub const PHOTO_MUTED: Color32 = DARK.muted;
pub const PHOTO_RED: Color32 = DARK.red;
pub const PHOTO_ACCENT: Color32 = DARK.accent;
pub const PHOTO_GOLD: Color32 = DARK.gold;
pub const PHOTO_SUGGEST: Color32 = SUGGEST_FILL;
/// A shadow `alpha` dark in dark mode, and lighter on light surfaces.
pub(super) fn shadow(alpha: u8) -> Color32 {
    Color32::from_black_alpha((f32::from(alpha) * colors().shadow) as u8)
}
/// The red edge around a photo marked for Trash. The photo itself stays at
/// full brightness, so it can still be judged against the keeper.
pub const TRASH_EDGE: f32 = 3.0;

/// Spacing scale (points).
pub const S1: f32 = 4.0;
pub const S2: f32 = 8.0;
pub const S3: f32 = 12.0;
pub const S4: f32 = 16.0;
pub const S6: f32 = 24.0;
/// Corner radii by hierarchy: controls, tiles and thumbnails, floating
/// surfaces and panels.
pub const R_CONTROL: u8 = 7;
pub const R_TILE: u8 = 10;
pub const R_SURFACE: u8 = 12;

pub const MEDIUM: &str = "ui-medium";
pub const SEMIBOLD: &str = "ui-semibold";
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MEDIUM.into()))
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// Height of a one-line framed button, shared with virtualized list geometry.
/// show_rows adds item spacing itself; its row height must match the widget.
pub(super) fn button_row_height(ui: &egui::Ui) -> f32 {
    // Buttons lay out their text in the Body style (egui 0.36) and size to the
    // galley, which egui rounds to whole pixels; measure exactly that.
    let font = TextStyle::Body.resolve(ui.style());
    let text = ui
        .painter()
        .layout_no_wrap("Ag".into(), font, Color32::WHITE)
        .size()
        .y;
    (text + 2.0 * ui.spacing().button_padding.y).max(ui.spacing().interact_size.y)
}

/// The screen's main action: accent fill, white text.
pub(super) fn primary(text: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(
        egui::RichText::new(text.into())
            .font(medium(12.0))
            .color(ON_ACCENT),
    )
    .fill(ACCENT_FILL)
    .stroke(Stroke::NONE)
    .corner_radius(R_CONTROL)
}
/// Grey sliders in `ui`, whose rail shows on any surface, so they read as
/// sliders rather than a lone circle.
pub(super) fn quiet_slider(ui: &mut egui::Ui) {
    let visuals = ui.visuals_mut();
    for state in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
    ] {
        state.bg_fill = colors().rail;
    }
    visuals.selection.bg_fill = colors().faint;
}
/// A small uppercase panel caption, as used over panel sections.
pub(super) fn caption(text: &str) -> egui::RichText {
    egui::RichText::new(text.to_uppercase())
        .font(semibold(10.0))
        .color(colors().muted)
}
/// A frameless icon button. Its tooltip is also its accessible name, so
/// assistive technology never reads the icon font's private-use glyph.
pub(super) fn icon_button(ui: &mut egui::Ui, icon: &str, tooltip: &str) -> egui::Response {
    let response = ui
        .add(
            egui::Button::new(egui::RichText::new(icon).size(17.0))
                .frame(false)
                .min_size(egui::vec2(30.0, 30.0)),
        )
        .on_hover_text(tooltip);
    let name = tooltip.lines().next().unwrap_or(tooltip).to_owned();
    let enabled = response.enabled();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &name));
    response
}
/// Gives an icon-only control a readable accessible name, so assistive
/// technology never reads the icon font's private-use glyph.
pub(super) fn named(response: egui::Response, kind: egui::Role, name: &str) -> egui::Response {
    let enabled = response.enabled();
    response.widget_info(|| egui::WidgetInfo::labeled(kind, enabled, name));
    response
}
/// A button with a leading icon; `text` alone is the accessible name.
pub(super) fn icon_text_button(
    ui: &mut egui::Ui,
    enabled: bool,
    selected: bool,
    icon: &str,
    text: &str,
) -> egui::Response {
    icon_text_button_min(ui, enabled, selected, icon, text, 0.0)
}
/// [`icon_text_button`] at least `min_width` wide, for a label that changes
/// on click but must keep its neighbours still.
pub(super) fn icon_text_button_min(
    ui: &mut egui::Ui,
    enabled: bool,
    selected: bool,
    icon: &str,
    text: &str,
    min_width: f32,
) -> egui::Response {
    let response = ui.add_enabled(
        enabled,
        egui::Button::new(format!("{icon}  {text}"))
            .selected(selected)
            .min_size(egui::vec2(min_width, 0.0)),
    );
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, text));
    response
}

/// A dialog over a dimmed window. Dialogs get more room than menus, which
/// share egui's popup frame.
pub(super) fn modal(id: egui::Id) -> egui::Modal {
    egui::Modal::new(id)
        .backdrop_color(Color32::from_black_alpha(140))
        .frame(
            egui::Frame::new()
                .fill(colors().panel)
                .stroke(Stroke::new(1.0, colors().edge))
                .corner_radius(R_SURFACE + 2)
                .inner_margin(egui::Margin::same(20))
                .shadow(egui::Shadow {
                    offset: [0, 12],
                    blur: 40,
                    spread: 0,
                    color: shadow(110),
                }),
        )
}

/// egui keeps a panel's size under the ui that shows it, and some panels
/// here are shown from the window on most frames but from inside the page
/// on others. Called just before showing panel `salt` in `ui`: the panel
/// opens at the size it last had, whichever ui showed it then, and
/// [`panel_state`] finds that size.
/// Shows `scroll`, moved to `offset` when the app moves the view itself. The
/// bounce past the ends is off for that frame: egui checks an offset against
/// where last frame's content ended, so one past it, for content that grew
/// this frame, would spring back and drift as if scrolled past the end.
pub(super) fn show_at<R>(
    ui: &mut egui::Ui,
    scroll: egui::ScrollArea,
    offset: Option<f32>,
    add: impl FnOnce(&mut egui::Ui, egui::Rect) -> R,
) -> egui::scroll_area::ScrollAreaOutput<R> {
    let Some(offset) = offset else {
        return scroll.show_viewport(ui, add);
    };
    let bounce = ui.spacing().scroll.kinetic.rubber_band;
    ui.spacing_mut().scroll.kinetic.rubber_band = false;
    let output = scroll.vertical_scroll_offset(offset).show_viewport(ui, add);
    ui.spacing_mut().scroll.kinetic.rubber_band = bounce;
    output
}

pub(super) fn share_panel(ui: &egui::Ui, salt: &'static str) {
    let last_shown = egui::Id::unique(("panel_shown_in", salt));
    let here = ui.scope_id().with(salt);
    ui.ctx().data_mut(|d| {
        if let Some(last) = d.get_temp::<egui::Id>(last_shown)
            && last != here
            && let Some(state) = d.get_persisted::<egui::PanelState>(last)
        {
            d.insert_persisted(here, state);
        }
        d.insert_temp(last_shown, here);
    });
}

/// Panel `salt` as it was last shown, see [`share_panel`].
pub(super) fn panel_state(ctx: &egui::Context, salt: &'static str) -> Option<egui::PanelState> {
    ctx.data_mut(|d| {
        let last = d.get_temp::<egui::Id>(egui::Id::unique(("panel_shown_in", salt)))?;
        d.get_persisted(last)
    })
}

/// A floating toolbar: a raised rounded panel centred in the row. It keeps
/// the widest size its content has needed under `id`, so a narrower state
/// (a video's playback hint, Keep instead of Trash) never shifts the left
/// edge and the buttons there stay under the pointer. The width is updated
/// only while no pointer button is held.
pub(super) fn floating_bar<R>(
    ui: &mut egui::Ui,
    id: egui::Id,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    const MARGIN: f32 = S2;
    let available = ui.available_width();
    let widest = ui.data(|d| d.get_temp::<f32>(id));
    let width = widest.unwrap_or(available).min(available);
    let inset = ((available - width) / 2.0).max(0.0).round();
    ui.horizontal(|ui| {
        ui.add_space(inset);
        let output = egui::Frame::new()
            .fill(colors().elevated)
            .stroke(Stroke::new(1.0, colors().edge))
            .corner_radius(R_SURFACE + 4)
            .inner_margin(egui::Margin::symmetric(MARGIN as i8, (S1 + 1.0) as i8))
            .shadow(egui::epaint::Shadow {
                offset: [0, 8],
                blur: 28,
                spread: 0,
                color: shadow(120),
            })
            .show(ui, |ui| {
                let inner = available - 2.0 * MARGIN - 2.0;
                ui.set_max_width(inner);
                if widest.is_some() {
                    ui.set_min_width((width - 2.0 * MARGIN - 2.0).clamp(0.0, inner));
                }
                ui.horizontal_wrapped(add).inner
            });
        let needed = output.response.rect.width();
        if !ui.input(|i| i.pointer.any_down()) && widest.is_none_or(|w| needed > w + 0.5) {
            ui.data_mut(|d| d.insert_temp(id, needed));
            ui.ctx().request_repaint();
        }
        output.inner
    })
    .inner
}

/// An on/off switch with a sliding knob, followed by its label. Assistive
/// technology sees a checkbox with the same label and state.
pub(super) struct Switch<'a> {
    on: &'a mut bool,
    label: String,
    show_label: bool,
}
impl<'a> Switch<'a> {
    pub fn new(on: &'a mut bool, label: impl Into<String>) -> Self {
        Self {
            on,
            label: label.into(),
            show_label: true,
        }
    }
    /// Only the track is drawn; the label stays the accessible name, for a
    /// switch whose label sits elsewhere in its row.
    pub fn hide_label(mut self) -> Self {
        self.show_label = false;
        self
    }
}
impl egui::Widget for Switch<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let track = egui::vec2(26.0, 15.0);
        let font = TextStyle::Body.resolve(ui.style());
        let shown = if self.show_label {
            self.label.clone()
        } else {
            String::new()
        };
        let galley = ui.painter().layout_no_wrap(shown, font, colors().ink);
        let gap = if self.show_label { S2 } else { 0.0 };
        let height = track
            .y
            .max(galley.size().y)
            .max(ui.spacing().interact_size.y);
        let size = egui::vec2(track.x + gap + galley.size().x, height);
        let (rect, mut response) = ui.allocate_exact_size(size, egui::Sense::click());
        if response.clicked() {
            *self.on = !*self.on;
            response.mark_changed();
        }
        let on = *self.on;
        let enabled = ui.is_enabled();
        let label = self.label.clone();
        response
            .widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, on, &label));
        if ui.is_rect_visible(rect) {
            let t = ui.ctx().animate_bool_responsive(response.id, on);
            let track_rect = egui::Rect::from_min_size(
                egui::pos2(rect.left(), rect.center().y - track.y / 2.0),
                track,
            );
            let off_fill = if response.hovered() {
                colors().faint
            } else {
                colors().track
            };
            let fill = lerp_color(off_fill, ACCENT_FILL, t);
            let fill = if enabled {
                fill
            } else {
                fill.gamma_multiply(0.45)
            };
            let painter = ui.painter();
            painter.rect_filled(track_rect, CornerRadius::same((track.y / 2.0) as u8), fill);
            let radius = track.y / 2.0 - 2.0;
            let x = egui::lerp(
                (track_rect.left() + radius + 2.0)..=(track_rect.right() - radius - 2.0),
                t,
            );
            painter.circle_filled(
                egui::pos2(x, track_rect.center().y),
                radius,
                if enabled {
                    Color32::WHITE
                } else {
                    colors().muted
                },
            );
            let text = if enabled {
                colors().ink
            } else {
                colors().faint
            };
            painter.galley(
                egui::pos2(
                    track_rect.right() + gap,
                    rect.center().y - galley.size().y / 2.0,
                ),
                galley,
                text,
            );
        }
        response
    }
}
pub(super) fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}
/// One option of a segmented control: what is shown, and its accessible name.
pub(super) struct Segment {
    pub shown: String,
    pub name: String,
    pub hover: Option<String>,
}
/// The track's edge around its segments.
const SEGMENT_PAD: f32 = 2.0;
fn segment_widths(ui: &egui::Ui, segments: &[Segment]) -> Vec<f32> {
    let size = ui.style().text_styles[&TextStyle::Button].size;
    segments
        .iter()
        .map(|s| {
            ui.painter()
                .layout_no_wrap(s.shown.clone(), medium(size), colors().ink)
                .size()
                .x
                + 2.0 * S3
        })
        .collect()
}
/// How wide `segmented` draws these.
pub(super) fn segmented_width(ui: &egui::Ui, segments: &[Segment]) -> f32 {
    segment_widths(ui, segments).iter().sum::<f32>() + 2.0 * SEGMENT_PAD
}
/// A row of options on a recessed track. The selected one sits on a lifted
/// pill that slides to the new option when the selection changes. Returns the
/// clicked index.
pub(super) fn segmented(
    ui: &mut egui::Ui,
    id: egui::Id,
    segments: &[Segment],
    selected: Option<usize>,
    height: f32,
) -> Option<usize> {
    segmented_on(ui, id, segments, selected, height, colors().field)
}
/// `segmented` with its track in `track`, a step below what it sits on: the
/// canvas on a bar, `SUNKEN` on the canvas.
pub(super) fn segmented_on(
    ui: &mut egui::Ui,
    id: egui::Id,
    segments: &[Segment],
    selected: Option<usize>,
    height: f32,
    track_fill: Color32,
) -> Option<usize> {
    let font = egui::FontId::proportional(ui.style().text_styles[&TextStyle::Button].size);
    let pad = SEGMENT_PAD;
    let widths = segment_widths(ui, segments);
    let total = widths.iter().sum::<f32>() + 2.0 * pad;
    let (track, _) = ui.allocate_exact_size(egui::vec2(total, height), egui::Sense::hover());
    let painter = ui.painter_at(track.expand(4.0));
    let track_radius = CornerRadius::same((height / 2.0).min(255.0) as u8);
    painter.rect_filled(track, track_radius, track_fill);
    let mut x = track.left() + pad;
    let mut rects = Vec::with_capacity(segments.len());
    for width in &widths {
        rects.push(egui::Rect::from_min_size(
            egui::pos2(x, track.top() + pad),
            egui::vec2(*width, height - 2.0 * pad),
        ));
        x += width;
    }
    if let Some(index) = selected.filter(|i| *i < rects.len()) {
        let target = rects[index];
        let time = ui.style().animation_time;
        let left = ui
            .ctx()
            .animate_value_with_time(id.with("left"), target.left(), time);
        let right = ui
            .ctx()
            .animate_value_with_time(id.with("right"), target.right(), time);
        let pill = egui::Rect::from_x_y_ranges(left..=right, target.y_range());
        let radius = CornerRadius::same((pill.height() / 2.0) as u8);
        // A one-pixel drop shadow lifts the pill off its track.
        painter.rect_filled(pill.translate(egui::vec2(0.0, 1.0)), radius, shadow(60));
        painter.rect_filled(pill, radius, colors().pill);
    }
    let mut clicked = None;
    for (index, (segment, rect)) in segments.iter().zip(&rects).enumerate() {
        let response = ui.interact(*rect, id.with(index), egui::Sense::click());
        let is_selected = selected == Some(index);
        let name = segment.name.clone();
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, true, is_selected, &name)
        });
        let response = match &segment.hover {
            Some(hover) => response.on_hover_text(hover),
            None => response,
        };
        let color = if is_selected || response.hovered() {
            colors().ink
        } else {
            colors().muted
        };
        let galley = painter.layout_no_wrap(
            segment.shown.clone(),
            if is_selected {
                medium(font.size)
            } else {
                font.clone()
            },
            color,
        );
        painter.galley(rect.center() - galley.size() / 2.0, galley, color);
        if response.clicked() {
            clicked = Some(index);
        }
    }
    clicked
}
/// In a wrapping row, start a new line unless `width` still fits. Combo boxes
/// and text fields do not take part in the row's own wrapping decision.
pub(super) fn wrap_before(ui: &mut egui::Ui, width: f32) {
    // A row that never wraps (the top bar) makes room by its fit instead.
    if !ui.layout().main_wrap() {
        return;
    }
    // In a wrapping layout available_width() is the whole row; measure what is
    // left before the row's right edge instead.
    let left = ui.max_rect().right() - ui.cursor().left();
    if left < width && ui.cursor().left() > ui.max_rect().left() + 1.0 {
        ui.end_row();
    }
}
/// Rounds the corners of an image already painted in `rect` by covering
/// them with `behind`, the colour around it. One anti-aliased stroke whose
/// inner edge is the rounded outline: cheap enough for every grid tile.
pub(super) fn round_corners(
    painter: &egui::Painter,
    rect: egui::Rect,
    radius: f32,
    behind: Color32,
) {
    if radius < 1.0 || rect.width() < 2.0 * radius || rect.height() < 2.0 * radius {
        return;
    }
    // The band must reach past each corner: wider than (√2 − 1) × radius.
    let band = (radius * 0.6).max(2.0);
    painter.rect_stroke(
        rect.expand(band / 2.0),
        CornerRadius::same((radius + band / 2.0).round() as u8),
        Stroke::new(band, behind),
        egui::StrokeKind::Middle,
    );
}
/// A thin vertical rule between groups of controls in one toolbar row.
pub(super) fn divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(11.0, 16.0), egui::Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range(),
        Stroke::new(1.0, colors().line),
    );
}

/// Switches the app, and its window's own frame, to `theme`.
pub(super) fn set_theme(ctx: &egui::Context, theme: crate::core::preferences::Theme) {
    use crate::core::preferences::Theme;
    ctx.set_theme(match theme {
        Theme::System => egui::ThemePreference::System,
        Theme::Light => egui::ThemePreference::Light,
        Theme::Dark => egui::ThemePreference::Dark,
    });
}

/// Seconds for interface animations; zero when motion is reduced.
pub const MOTION: f32 = 0.16;
pub(super) fn set_reduce_motion(ctx: &egui::Context, reduce: bool) {
    ctx.all_styles_mut(|style| style.animation_time = if reduce { 0.0 } else { MOTION });
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let faces: [&'static [u8]; 3] = [
        include_bytes!("../../resources/fonts/Inter-Regular.ttf"),
        include_bytes!("../../resources/fonts/Inter-Medium.ttf"),
        include_bytes!("../../resources/fonts/Inter-SemiBold.ttf"),
    ];
    for (name, bytes) in ["ui", MEDIUM, SEMIBOLD].into_iter().zip(faces) {
        fonts
            .font_data
            .insert(name.into(), egui::FontData::from_static(bytes).into());
    }
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    // Inter first; egui's bundled fonts and the icon font remain as fallbacks for
    // symbols Inter lacks (★, ↶, ↷), so no platform font scan is needed.
    let mut fallbacks = fonts.families[&FontFamily::Proportional].clone();
    for name in fonts.families[&FontFamily::Monospace].clone() {
        if !fallbacks.contains(&name) {
            fallbacks.push(name);
        }
    }
    for (family, primary) in [
        (FontFamily::Proportional, "ui"),
        (FontFamily::Name(MEDIUM.into()), MEDIUM),
        (FontFamily::Name(SEMIBOLD.into()), SEMIBOLD),
    ] {
        // The bundled Inter has its private-use glyphs removed, so icon
        // codepoints fall through to the icon font.
        let mut chain = vec![primary.to_string()];
        chain.extend(fallbacks.iter().filter(|n| n.as_str() != primary).cloned());
        fonts.families.insert(family, chain);
    }
    ctx.set_fonts(fonts);
    install_style(ctx);
}

/// The fonts Windows ships for Chinese and Japanese (Microsoft YaHei) and Korean
/// (Malgun Gothic), so file and folder names Inter cannot draw stop showing as
/// boxes. They are read on a background thread after the window opens, about
/// 30 MB, and join every family as the last fallback: Inter and the icon font
/// still draw everything they can.
pub fn load_system_fallbacks(ctx: &egui::Context) {
    #[cfg(target_os = "windows")]
    {
        let ctx = ctx.clone();
        let started = std::thread::Builder::new()
            .name("photosort-fonts".into())
            .spawn(move || {
                let fonts = system_fallbacks();
                let added = !fonts.is_empty();
                for font in fonts {
                    ctx.add_font(font);
                }
                if added {
                    ctx.request_repaint();
                }
            });
        if let Err(error) = started {
            tracing::warn!(%error, "system fallback fonts are not loaded");
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = ctx;
}

/// The installed Windows CJK fonts, each as the last fallback of every family.
#[cfg(target_os = "windows")]
fn system_fallbacks() -> Vec<egui::epaint::text::FontInsert> {
    use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
    let folder = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| r"C:\Windows".into())
        .join("Fonts");
    [("system-cjk", "msyh.ttc"), ("system-hangul", "malgun.ttf")]
        .into_iter()
        .filter_map(|(name, file)| {
            let bytes = std::fs::read(folder.join(file)).ok()?;
            let families = [
                FontFamily::Proportional,
                FontFamily::Monospace,
                FontFamily::Name(MEDIUM.into()),
                FontFamily::Name(SEMIBOLD.into()),
            ]
            .into_iter()
            .map(|family| InsertFontFamily {
                family,
                priority: FontPriority::Lowest,
            })
            .collect();
            Some(FontInsert::new(
                name,
                egui::FontData::from_owned(bytes),
                families,
            ))
        })
        .collect()
}

#[cfg(all(test, target_os = "windows"))]
mod system_font_tests {
    use super::*;
    use crate::ui::test_frame::TestFrame;
    fn draws(ctx: &egui::Context, family: FontFamily, c: char) -> bool {
        // Fonts apply at the start of a frame.
        let _ = ctx.run_test(egui::RawInput::default(), |_| {});
        ctx.fonts_mut(|fonts| fonts.has_glyph(&FontId::new(14.0, family.clone()), c))
    }
    #[test]
    fn cjk_and_korean_names_draw_once_the_windows_fallbacks_are_added() {
        let ctx = egui::Context::default();
        install(&ctx);
        assert!(
            !draws(&ctx, FontFamily::Proportional, '夕'),
            "Inter has no CJK"
        );
        let fonts = system_fallbacks();
        if fonts.is_empty() {
            return; // A Windows install without the CJK fonts.
        }
        for font in fonts {
            ctx.add_font(font);
        }
        for family in [
            FontFamily::Proportional,
            FontFamily::Name(MEDIUM.into()),
            FontFamily::Name(SEMIBOLD.into()),
        ] {
            for c in ['夕', '食', '照', 'あ', 'カ', '한', 'ç', 'ã'] {
                assert!(draws(&ctx, family.clone(), c), "{family:?} {c}");
            }
        }
        // Inter stays first: Latin text still uses it, not the fallback.
        let a = |ctx: &egui::Context| {
            ctx.fonts_mut(|f| f.glyph_width(&FontId::new(14.0, FontFamily::Proportional), 'a'))
        };
        let with_fallbacks = a(&ctx);
        let plain = egui::Context::default();
        install(&plain);
        let _ = plain.run_test(egui::RawInput::default(), |_| {});
        assert_eq!(with_fallbacks, a(&plain));
    }
}

/// Both modes' styles; egui shows the one for the theme it follows.
fn install_style(ctx: &egui::Context) {
    for (theme, colors) in [(egui::Theme::Dark, &DARK), (egui::Theme::Light, &LIGHT)] {
        ctx.set_style_of(theme, mode_style((*ctx.style_of(theme)).clone(), colors));
    }
}

fn mode_style(mut style: egui::Style, c: &Colors) -> egui::Style {
    let shadow = |alpha: u8| Color32::from_black_alpha((f32::from(alpha) * c.shadow) as u8);
    let mut visuals = style.visuals;
    visuals.panel_fill = c.panel;
    visuals.window_stroke = Stroke::new(1.0, c.edge);
    visuals.window_fill = c.elevated;
    visuals.window_corner_radius = CornerRadius::same(R_SURFACE + 2);
    visuals.menu_corner_radius = CornerRadius::same(R_SURFACE);
    visuals.window_shadow = egui::Shadow {
        offset: [0, 8],
        blur: 28,
        spread: 0,
        color: shadow(150),
    };
    visuals.popup_shadow = egui::Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: shadow(130),
    };
    // Text fields sit inset: darker than the controls around them.
    visuals.extreme_bg_color = c.field;
    visuals.faint_bg_color = c.card;
    visuals.code.bg_color = c.card;
    visuals.override_text_color = Some(c.ink);
    visuals.hyperlink_color = c.accent;
    visuals.selection.bg_fill = c.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0, c.accent);
    visuals.warn_fg_color = c.warn;
    visuals.error_fg_color = c.red;
    visuals.handle_shape = egui::style::HandleShape::Circle;
    visuals.slider_trailing_fill = true;
    visuals.grid.striped = false;
    let radius = CornerRadius::same(R_CONTROL);
    let w = &mut visuals.widgets;
    w.noninteractive.bg_stroke = Stroke::new(1.0, c.line);
    w.noninteractive.fg_stroke = Stroke::new(1.0, c.ink);
    w.noninteractive.corner_radius = radius;
    for (state, fill) in [
        (&mut w.inactive, c.card),
        (&mut w.hovered, c.card_hover),
        (&mut w.active, c.selected),
        (&mut w.open, c.card_hover),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, c.control_edge);
        state.corner_radius = radius;
        state.expansion = 0.0;
    }
    w.inactive.fg_stroke = Stroke::new(1.0, c.ink);
    w.hovered.fg_stroke = Stroke::new(1.0, c.ink);
    w.active.fg_stroke = Stroke::new(1.0, c.ink);
    w.open.fg_stroke = Stroke::new(1.0, c.ink);
    // Selected toggles reuse the selection colours: a lifted neutral.
    visuals.selection.bg_fill = c.selected;
    visuals.selection.stroke = Stroke::new(1.0, c.ink);
    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(6.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 4.0);
    style.spacing.interact_size.y = 24.0;
    style.spacing.menu_margin = egui::Margin::same(6);
    style.spacing.window_margin = egui::Margin::same(16);
    style.spacing.combo_width = 120.0;
    style.spacing.slider_rail_height = 4.0;
    style.spacing.scroll = egui::style::ScrollStyle::floating();
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.icon_width = 14.0;
    style.spacing.icon_width_inner = 8.0;
    style.animation_time = MOTION;
    let (body, button, small) = (12.0, 12.0, 10.5);
    for (text, font) in [
        (TextStyle::Heading, semibold(16.0)),
        (TextStyle::Body, FontId::proportional(body)),
        (TextStyle::Button, FontId::proportional(button)),
        (TextStyle::Small, FontId::proportional(small)),
        (TextStyle::Monospace, FontId::monospace(12.0)),
    ] {
        style.text_styles.insert(text, font);
    }
    style
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::test_frame::TestFrame;

    #[test]
    fn text_reads_on_every_surface_in_both_modes() {
        let light = |c: Color32| {
            let linear = |v: u8| egui::ecolor::linear_f32_from_gamma_u8(v);
            0.2126 * linear(c.r()) + 0.7152 * linear(c.g()) + 0.0722 * linear(c.b())
        };
        let contrast = |a: Color32, b: Color32| {
            let (a, b) = (light(a) + 0.05, light(b) + 0.05);
            a.max(b) / a.min(b)
        };
        for c in [&DARK, &LIGHT] {
            let surfaces = [c.bg, c.chrome, c.panel, c.sidebar, c.elevated, c.card];
            for surface in surfaces {
                for text in [c.ink, c.muted, c.accent, c.suggest, c.green, c.warn] {
                    assert!(contrast(text, surface) >= 4.5, "{text:?} on {surface:?}");
                }
            }
            for mark in [c.red, c.green] {
                assert!(contrast(c.on_mark, mark) >= 4.5, "{mark:?}");
            }
        }
        assert!(contrast(ON_ACCENT, ACCENT_FILL) >= 4.5);
        assert!(contrast(ON_SUGGEST, SUGGEST_FILL) >= 4.5);
    }
    #[test]
    fn virtual_button_rows_match_themed_widgets_and_reach_last_item() {
        for padding in [2.0, 9.0] {
            for font_size in [13.0, 18.0] {
                let ctx = egui::Context::default();
                install(&ctx);
                install(&ctx);
                ctx.global_style_mut(|s| {
                    s.spacing.button_padding.y = padding;
                    s.text_styles
                        .insert(TextStyle::Body, FontId::proportional(font_size));
                });
                for position in [0, 50_000, 99_999] {
                    for _ in 0..3 {
                        let _ = ctx.run_test(Default::default(), |ui| {
                            egui::CentralPanel::default().show(ui, |ui| {
                                let height = button_row_height(ui);
                                let pitch = height + ui.spacing().item_spacing.y;
                                let mut painted = Vec::new();
                                let output = egui::ScrollArea::vertical()
                                    .id_salt("button_geometry")
                                    .max_height(180.0)
                                    .vertical_scroll_offset(position as f32 * pitch)
                                    .show_rows(ui, height, 100_000, |ui, rows| {
                                        for i in rows {
                                            let response = ui.add(
                                                egui::Button::selectable(
                                                    false,
                                                    format!(
                                                        "Folder {i:05} {}",
                                                        "a long name ".repeat(20)
                                                    ),
                                                )
                                                .truncate(),
                                            );
                                            painted.push((i, response.rect));
                                        }
                                    });
                                assert!(painted.len() <= 12, "Only viewport rows should render");
                                for pair in painted.windows(2) {
                                    assert!(
                                        (pair[1].1.top() - pair[0].1.top() - pitch).abs() < 0.6
                                    );
                                }
                                assert!(
                                    painted
                                        .iter()
                                        .all(|(_, r)| (r.height() - height).abs() < 0.6)
                                );
                                assert!(
                                    (output.content_size.y
                                        - (100_000.0 * pitch - ui.spacing().item_spacing.y))
                                        .abs()
                                        <= pitch,
                                    "content {:?}, pitch {pitch}, position {position}, padding {padding}, font {font_size}", output.content_size
                                );
                                if position == 99_999 {
                                    assert!(
                                        painted.iter().any(|(i, r)| *i == 99_999
                                            && r.intersects(output.inner_rect))
                                    );
                                }
                            });
                        });
                    }
                }
            }
        }
    }
    #[test]
    fn shared_ui_fonts_cover_workflow_controls_without_replacement_glyphs() {
        let ctx = egui::Context::default();
        install(&ctx);
        install(&ctx);
        let styles = ctx.global_style().text_styles.clone();
        let _ = ctx.run_test(Default::default(), |ui| {
            let ctx = &ui.ctx().clone();
            {
                ctx.fonts_mut(|fonts| {
                    // Navigation, confirmation, rotation, comparison, disclosure,
                    // ratings and measurement labels used throughout the app.
                    let controls =
                        "Confirm →  ↶ Left (Q)  Right (E) ↷  ←  ↔  ⌄  ★  −  ×  °  ·  –  ’  …";
                    for style in [
                        TextStyle::Body,
                        TextStyle::Button,
                        TextStyle::Small,
                        TextStyle::Heading,
                    ] {
                        let font = styles[&style].clone();
                        for ch in controls.chars() {
                            assert!(
                                fonts.has_glyph(&font, ch),
                                "Missing proportional glyph {ch:?} in {style:?}"
                            );
                        }
                    }
                });
            }
        });
    }

    #[test]
    fn floating_bar_keeps_its_left_edge_when_content_narrows() {
        let ctx = egui::Context::default();
        install(&ctx);
        let id = egui::Id::unique("bar");
        let first = |labels: &[&str]| {
            let mut rect = egui::Rect::NOTHING;
            let _ = ctx.run_test(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900., 200.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    floating_bar(ui, id, |ui| {
                        rect = ui.button(labels[0]).rect;
                        for label in &labels[1..] {
                            let _ = ui.button(*label);
                        }
                    });
                },
            );
            rect
        };
        let wide = ["Previous", "Marked for Trash", "Clear rating", "Fit", "1:1"];
        first(&wide);
        let settled = first(&wide);
        // Narrower content (a video, Keep instead of Trash) keeps the edge.
        assert_eq!(first(&["Previous", "Keep"]), settled);
        assert_eq!(first(&["Previous", "Keep"]), settled);
        assert_eq!(first(&wide), settled);
        // It still sits centred rather than at the window edge.
        assert!(settled.left() > 100.0, "{settled:?}");
    }
}
