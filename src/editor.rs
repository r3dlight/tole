//! Interface: the decay of the three bands drawn against time, what goes in and what the plate
//! gives back over the last seconds, the levels, places to start from, then the controls.

use crate::i18n::Lang;
use crate::plate::{Settings, HIGH_HZ, LOW_HZ};
use crate::presets::{self, PRESETS};
use crate::{Meters, ToleParams};
use nih_plug::prelude::{Editor, Param, ParamSetter};
use nih_plug_egui::create_egui_editor;
use nih_plug_egui::egui::{self, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use std::collections::VecDeque;
use std::f32::consts::PI;
use std::sync::atomic::Ordering;
use std::sync::Arc;

pub const WIDTH: u32 = 940;
pub const HEIGHT: u32 = 636;

const HEADER: f32 = 46.0;
const MARGIN: f32 = 16.0;
const GRAPH_BOTTOM: f32 = 292.0;
const SIDE: f32 = 168.0;
const STRIP_BOTTOM: f32 = 372.0;
const PRESETS_TOP: f32 = 384.0;
const KNOBS: f32 = 522.0;
const HINTS: f32 = 26.0;

const FACE: Color32 = Color32::from_rgb(23, 25, 31);
const WELL: Color32 = Color32::from_rgb(14, 16, 21);
const CARD: Color32 = Color32::from_rgb(31, 34, 42);
const LINE: Color32 = Color32::from_rgb(44, 48, 58);
const TEXT: Color32 = Color32::from_rgb(226, 230, 238);
const TEXT_DIM: Color32 = Color32::from_rgb(134, 143, 158);
const BUTTON: Color32 = Color32::from_rgb(48, 53, 64);
const BUTTON_HOVER: Color32 = Color32::from_rgb(63, 69, 83);
/// The middle of the plate and what it gives back, its lows, its highs, what goes in, a warning.
const OUTPUT: Color32 = Color32::from_rgb(84, 198, 226);
const LOWS: Color32 = Color32::from_rgb(255, 138, 92);
const HIGHS: Color32 = Color32::from_rgb(244, 208, 104);
const INPUT: Color32 = Color32::from_rgb(92, 100, 120);
const SPACE: Color32 = Color32::from_rgb(126, 214, 140);
const THRESHOLD: Color32 = Color32::from_rgb(244, 208, 104);
const CLIP: Color32 = Color32::from_rgb(240, 84, 72);
const ACCENT_INK: Color32 = Color32::from_rgb(8, 30, 38);

/// Bottom of the pictures, in decibels, seconds the strip shows and a meter holds its highest.
const FLOOR_DB: f32 = -60.0;
const STRIP_SECONDS: f64 = 8.0;
const HOLD_SECONDS: f64 = 1.5;

struct State {
    params: Arc<ToleParams>,
    meters: Arc<Meters>,
    lang: Lang,
    /// When, and how loud what went in and what the plate gave back were, in decibels.
    history: VecDeque<(f64, f32, f32)>,
    /// The bars of the meters as drawn, and the highest each showed lately with when.
    bars: [f32; 3],
    holds: [(f32, f64); 3],
}

fn stroke(width: f32, color: Color32) -> Stroke {
    Stroke::new(width, color)
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let channel = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgb(channel(a.r(), b.r()), channel(a.g(), b.g()), channel(a.b(), b.b()))
}

fn faded(color: Color32, alpha: f32) -> Color32 {
    color.gamma_multiply(alpha)
}

fn polar(center: Pos2, radius: f32, angle: f32) -> Pos2 {
    center + radius * vec2(angle.cos(), angle.sin())
}

fn arc(center: Pos2, radius: f32, from: f32, to: f32) -> Vec<Pos2> {
    let steps = (((to - from).abs() * radius / 3.0).ceil() as usize).max(2);
    (0..=steps)
        .map(|step| polar(center, radius, from + (to - from) * step as f32 / steps as f32))
        .collect()
}

fn set<P: Param>(setter: &ParamSetter, param: &P, value: P::Plain) {
    setter.begin_set_parameter(param);
    setter.set_parameter(param, value);
    setter.end_set_parameter(param);
}

fn decibels(amplitude: f32) -> f32 {
    20.0 * amplitude.max(1e-6).log10()
}

/// A button; lit while `on` is true.
fn button(ui: &mut egui::Ui, rect: Rect, id: &str, label: &str, on: bool) -> egui::Response {
    let response = ui.interact(rect, ui.id().with(id), Sense::click());
    let fill = match (on, response.hovered()) {
        (true, false) => OUTPUT,
        (true, true) => mix(OUTPUT, Color32::WHITE, 0.15),
        (false, true) => BUTTON_HOVER,
        (false, false) => BUTTON,
    };
    ui.painter().rect_filled(rect, 6.0, fill);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.5),
        if on { ACCENT_INK } else { TEXT },
    );
    response
}

fn card(painter: &egui::Painter, rect: Rect) {
    painter.rect_filled(rect, 8.0, CARD);
}

/// Like the other buttons, but lit in the colour of a warning: the plugin does nothing while on.
fn bypass_button(ui: &mut egui::Ui, rect: Rect, label: &str, on: bool) -> egui::Response {
    let response = ui.interact(rect, ui.id().with("bypass"), Sense::click());
    let fill = match (on, response.hovered()) {
        (true, false) => THRESHOLD,
        (true, true) => mix(THRESHOLD, Color32::WHITE, 0.15),
        (false, true) => BUTTON_HOVER,
        (false, false) => BUTTON,
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 6.0, fill);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.5),
        if on { FACE } else { TEXT },
    );
    response
}

/// Wheel notches turned over a control during this frame.
fn wheel_notches(ui: &egui::Ui) -> f32 {
    ui.input(|input| {
        input
            .events
            .iter()
            .map(|event| match event {
                egui::Event::MouseWheel { unit, delta, .. } => match unit {
                    egui::MouseWheelUnit::Line => delta.y,
                    egui::MouseWheelUnit::Point => delta.y / 40.0,
                    egui::MouseWheelUnit::Page => delta.y * 4.0,
                },
                _ => 0.0,
            })
            .sum()
    })
}

/// A knob for a parameter. `shown` replaces the value written under it, for a control that
/// something else drives just now; the knob is then drawn dimmed.
#[allow(clippy::too_many_arguments)]
fn knob<P: Param>(
    ui: &mut egui::Ui,
    setter: &ParamSetter,
    param: &P,
    center: Pos2,
    radius: f32,
    color: Color32,
    label: &str,
    tip: &str,
    shown: Option<String>,
) {
    // The scale runs clockwise from the lower left to the lower right.
    const START: f32 = 0.75 * PI;
    const SWEEP: f32 = 1.5 * PI;

    let rect = Rect::from_center_size(center, Vec2::splat(2.0 * radius + 20.0));
    let response = ui.interact(rect, ui.id().with(label), Sense::click_and_drag());
    let value = param.unmodulated_normalized_value();
    let fine = ui.input(|input| input.modifiers.shift);

    // Where the drag is on the scale, kept apart from the value: a control that moves by steps
    // would otherwise swallow a slow drag, each small move being rounded back to where it was.
    let place = response.id.with("place");
    if response.drag_started() {
        setter.begin_set_parameter(param);
        ui.data_mut(|data| data.insert_temp(place, value));
    }
    if response.dragged() {
        let delta = -response.drag_delta().y / if fine { 2_000.0 } else { 220.0 };
        if delta != 0.0 {
            let position = ui.data_mut(|data| {
                let position = data.get_temp_mut_or(place, value);
                *position = (*position + delta).clamp(0.0, 1.0);
                *position
            });
            setter.set_parameter_normalized(param, position);
        }
    }
    if response.drag_stopped() {
        setter.end_set_parameter(param);
    }
    if response.double_clicked() {
        setter.begin_set_parameter(param);
        setter.set_parameter_normalized(param, param.default_normalized_value());
        setter.end_set_parameter(param);
    }
    if response.hovered() && !response.dragged() {
        let notches = wheel_notches(ui);
        if notches != 0.0 {
            // A hundredth of the travel per notch, or one step of the control where that is more.
            let plain = param.preview_plain(value);
            let mut travel = if fine { 0.001 } else { 0.01 };
            let mut target = (value + notches.signum() * travel).clamp(0.0, 1.0);
            while param.preview_plain(target) == plain && travel < 1.0 {
                travel *= 1.5;
                target = (value + notches.signum() * travel).clamp(0.0, 1.0);
            }
            setter.begin_set_parameter(param);
            setter.set_parameter_normalized(param, target);
            setter.end_set_parameter(param);
        }
    }
    let active = response.hovered() || response.dragged();
    let response = response.on_hover_text(tip);
    if response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }

    let value = param.unmodulated_normalized_value();
    let driven = shown.is_some();
    let color = if driven { mix(color, CARD, 0.55) } else { color };
    let painter = ui.painter();
    let angle = START + SWEEP * value;
    painter.add(Shape::line(
        arc(center, radius + 6.0, START, START + SWEEP),
        stroke(3.0, WELL),
    ));
    if value > 0.003 {
        painter.add(Shape::line(arc(center, radius + 6.0, START, angle), stroke(3.0, color)));
    }
    painter.circle_filled(center + vec2(0.0, 2.5), radius + 1.0, Color32::from_black_alpha(70));
    painter.circle_filled(center, radius, Color32::from_rgb(62, 67, 80));
    painter.circle_filled(center, radius - 1.5, Color32::from_rgb(40, 44, 54));
    painter.circle_filled(
        center,
        radius - 5.0,
        if active {
            Color32::from_rgb(58, 63, 76)
        } else {
            Color32::from_rgb(50, 55, 67)
        },
    );
    painter.line_segment(
        [polar(center, radius * 0.34, angle), polar(center, radius - 3.0, angle)],
        stroke(2.5, if active { color } else { TEXT }),
    );
    painter.text(
        center - vec2(0.0, radius + 22.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(if radius < 22.0 { 9.5 } else { 10.5 }),
        TEXT_DIM,
    );
    painter.text(
        center + vec2(0.0, radius + 21.0),
        Align2::CENTER_CENTER,
        shown.unwrap_or_else(|| param.normalized_value_to_string(value, true)),
        FontId::proportional(if radius < 22.0 { 11.0 } else { 12.5 }),
        if active || driven { color } else { TEXT },
    );
}

pub fn create(params: Arc<ToleParams>, meters: Arc<Meters>) -> Option<Box<dyn Editor>> {
    create_egui_editor(
        params.editor_state.clone(),
        State {
            params,
            meters,
            lang: Lang::system(),
            history: VecDeque::new(),
            bars: [-120.0; 3],
            holds: [(-120.0, 0.0); 3],
        },
        |ctx, _| {
            let mut visuals = egui::Visuals::dark();
            visuals.panel_fill = FACE;
            visuals.window_fill = CARD;
            visuals.window_stroke = stroke(1.0, LINE);
            visuals.override_text_color = Some(TEXT);
            ctx.set_visuals(visuals);
            ctx.style_mut(|style| {
                // A tip says what a control is for: it comes once the pointer has rested.
                style.interaction.tooltip_delay = 0.6;
                style.spacing.tooltip_width = 330.0;
            });
        },
        move |ctx, setter, state| {
            let now = ctx.input(|input| input.time);
            let dt = ctx.input(|input| input.stable_dt);
            state.lang = Lang::from_setting(&state.params.language.read());
            let peaks = [
                state.meters.input_peak.swap(0.0, Ordering::Relaxed),
                state.meters.plate_peak.swap(0.0, Ordering::Relaxed),
                state.meters.output_peak.swap(0.0, Ordering::Relaxed),
            ]
            .map(|peak| decibels(peak).max(-120.0));
            state.history.push_back((now, peaks[0], peaks[1]));
            while state
                .history
                .front()
                .is_some_and(|first| now - first.0 > STRIP_SECONDS + 0.5)
            {
                state.history.pop_front();
            }
            for ((bar, hold), level) in state.bars.iter_mut().zip(state.holds.iter_mut()).zip(peaks) {
                *bar = level.max(*bar - 40.0 * dt);
                if level >= hold.0 || now - hold.1 > HOLD_SECONDS {
                    *hold = (level, now);
                }
            }
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(FACE))
                .show(ctx, |ui| {
                    let full = ui.max_rect();
                    let (left, top) = (full.left(), full.top());
                    let settings = state.params.settings();
                    header(ui, setter, state, Rect::from_min_max(full.min, pos2(full.right(), top + HEADER)));
                    let graph = Rect::from_min_max(
                        pos2(left + MARGIN, top + HEADER + 10.0),
                        pos2(full.right() - MARGIN - SIDE - 12.0, top + GRAPH_BOTTOM),
                    );
                    let side = Rect::from_min_max(
                        pos2(graph.right() + 12.0, graph.top()),
                        pos2(full.right() - MARGIN, top + STRIP_BOTTOM),
                    );
                    let strip = Rect::from_min_max(
                        pos2(graph.left(), graph.bottom() + 10.0),
                        pos2(graph.right(), top + STRIP_BOTTOM),
                    );
                    draw_decay(ui, state, &settings, graph);
                    draw_strip(ui, state, strip, now);
                    draw_meters(ui, state, &settings, side);
                    starts(ui, setter, state, &settings, pos2(left + MARGIN, top + PRESETS_TOP), full.right() - MARGIN);
                    controls(ui, setter, state, full);
                    ui.painter().text(
                        pos2(full.center().x, full.bottom() - HINTS / 2.0 - 2.0),
                        Align2::CENTER_CENTER,
                        state.lang.pick(
                            "Glisser : régler · Maj : finement · Molette : pas à pas · Double-clic : valeur d'origine · Survol : à quoi ça sert",
                            "Drag: set · Shift: finely · Wheel: step by step · Double-click: default · Hover: what it is for",
                        ),
                        FontId::proportional(11.0),
                        mix(TEXT_DIM, FACE, 0.25),
                    );
                });
            // The strip scrolls: there is always something new to draw.
            ctx.request_repaint();
        },
    )
}

/// A sheet of steel with the waves of a knock running across it, as in `docs/logo.svg`.
fn draw_logo(painter: &egui::Painter, center: Pos2, size: f32) {
    let sheet = Rect::from_center_size(center, vec2(2.6, 2.0) * size);
    painter.rect_filled(sheet, size * 0.35, mix(CARD, OUTPUT, 0.22));
    let knock = sheet.left_bottom() + vec2(0.5, -0.45) * size;
    let clipped = painter.with_clip_rect(sheet.shrink(size * 0.12));
    for (radius, alpha) in [(0.7, 1.0), (1.35, 0.7), (2.0, 0.4)] {
        clipped.add(Shape::line(
            arc(knock, radius * size, -0.55 * PI, 0.05 * PI),
            stroke(size * 0.17, faded(OUTPUT, alpha)),
        ));
    }
    painter.circle_filled(knock, size * 0.2, HIGHS);
}

fn header(ui: &mut egui::Ui, setter: &ParamSetter, state: &mut State, rect: Rect) {
    let lang = state.lang;
    let painter = ui.painter().clone();
    let middle = rect.center().y + 2.0;
    draw_logo(&painter, pos2(rect.left() + 31.0, middle), 9.0);
    let name = painter.text(
        pos2(rect.left() + 52.0, middle),
        Align2::LEFT_CENTER,
        "Tôle",
        FontId::proportional(19.0),
        TEXT,
    );
    painter.text(
        pos2(name.right() + 10.0, middle + 2.0),
        Align2::LEFT_CENTER,
        lang.pick("réverbe à plaque", "plate reverb"),
        FontId::proportional(12.0),
        TEXT_DIM,
    );
    let top = middle - 13.0;
    let language_rect = Rect::from_min_size(pos2(rect.right() - MARGIN - 40.0, top), vec2(40.0, 26.0));
    if button(ui, language_rect, "language", &lang.code().to_uppercase(), false)
        .on_hover_text(lang.pick("Langue de l'interface.", "Language of the interface."))
        .clicked()
    {
        *state.params.language.write() = lang.next().code().to_owned();
    }
    let bypass = &state.params.bypass;
    let bypass_rect = Rect::from_min_size(pos2(language_rect.left() - 118.0, top), vec2(108.0, 26.0));
    if bypass_button(ui, bypass_rect, lang.pick("Contourner", "Bypass"), bypass.value())
        .on_hover_text(lang.pick(
            "Le son passe sans la plaque, pour comparer. La queue en cours s'éteint.",
            "The sound goes through without the plate, to compare. The tail that is ringing dies away.",
        ))
        .clicked()
    {
        set(setter, bypass, !bypass.value());
    }
}

/// A length of time as it is said: "0,9 s", "1.25 s".
fn seconds(lang: Lang, value: f64) -> String {
    let text = format!("{value:.2} s");
    match lang {
        Lang::Fr => text.replace('.', ","),
        Lang::En => text,
    }
}

/// The decay asked for: each band as a line that falls by 60 dB over its time, after the
/// pre-delay.
fn draw_decay(ui: &mut egui::Ui, state: &mut State, settings: &Settings, rect: Rect) {
    let lang = state.lang;
    let painter = ui.painter().clone();
    card(&painter, rect);
    ui.interact(rect, ui.id().with("decay"), Sense::hover()).on_hover_text(lang.pick(
        "Le déclin demandé : le temps que chaque bande met à perdre 60 dB après le pré-délai. Une plaque garde ses graves plus longtemps que ses aigus ; c'est ce qui la rend chaude sans noyer les paroles.",
        "The decay asked for: the time each band takes to lose 60 dB after the pre-delay. A plate keeps its lows longer than its highs; that is what makes it warm without drowning the words.",
    ));
    let plot = Rect::from_min_max(rect.min + vec2(44.0, 34.0), rect.max - vec2(16.0, 26.0));
    painter.rect_filled(plot, 5.0, WELL);

    let wait = settings.predelay_ms * 0.001;
    // The span grows by whole steps, so that the picture does not slide under a knob that turns.
    let needed = wait + settings.longest() * 1.08;
    let span = [1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0]
        .into_iter()
        .find(|span| *span >= needed)
        .unwrap_or(24.0);
    let x_of = |time: f64| plot.left() + (time / span) as f32 * plot.width();
    let y_of = |db: f32| plot.top() + (db / FLOOR_DB) * plot.height();

    for db in [0.0, -20.0, -40.0, -60.0] {
        painter.line_segment(
            [pos2(plot.left(), y_of(db)), pos2(plot.right(), y_of(db))],
            stroke(1.0, faded(LINE, 0.7)),
        );
        painter.text(
            pos2(plot.left() - 7.0, y_of(db)),
            Align2::RIGHT_CENTER,
            format!("{db:.0}"),
            FontId::proportional(10.0),
            TEXT_DIM,
        );
    }
    let step = if span <= 2.0 {
        0.25
    } else if span <= 4.0 {
        0.5
    } else if span <= 8.0 {
        1.0
    } else {
        2.0
    };
    let mut mark = 0.0;
    while mark <= span + 1e-9 {
        painter.line_segment(
            [pos2(x_of(mark), plot.top()), pos2(x_of(mark), plot.bottom())],
            stroke(1.0, faded(LINE, 0.45)),
        );
        let label = if step < 1.0 {
            seconds(lang, mark)
        } else {
            format!("{mark:.0} s")
        };
        painter.text(
            pos2(x_of(mark), plot.bottom() + 11.0),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(10.0),
            TEXT_DIM,
        );
        mark += step;
    }

    // The wait before the plate.
    if wait > 0.0005 {
        let gap = Rect::from_min_max(plot.min, pos2(x_of(wait), plot.bottom()));
        painter.rect_filled(gap, 0.0, faded(INPUT, 0.16));
        painter.line_segment([gap.right_top(), gap.right_bottom()], stroke(1.0, faded(TEXT_DIM, 0.6)));
    }
    // The knock itself.
    painter.line_segment(
        [pos2(x_of(0.0) + 1.0, plot.top()), pos2(x_of(0.0) + 1.0, plot.bottom())],
        stroke(2.0, INPUT),
    );

    let clipped = painter.with_clip_rect(plot);
    let bands = [(0usize, LOWS), (2, HIGHS), (1, OUTPUT)];
    for (band, color) in bands {
        let end = wait + settings.decay_of(band);
        let (from, to) = (pos2(x_of(wait), y_of(0.0)), pos2(x_of(end), y_of(FLOOR_DB)));
        if band == 1 {
            clipped.add(Shape::convex_polygon(
                vec![from, to, pos2(from.x, to.y)],
                faded(color, 0.1),
                Stroke::NONE,
            ));
        }
        clipped.line_segment([from, to], stroke(if band == 1 { 2.5 } else { 2.0 }, color));
        clipped.circle_filled(to - vec2(0.0, 1.0), 3.5, color);
    }

    // What each line is, with its time.
    let names = [
        (LOWS, lang.pick("Graves", "Lows"), format!("< {LOW_HZ:.0} Hz"), 0usize),
        (OUTPUT, lang.pick("Médiums", "Middle"), String::new(), 1),
        (
            HIGHS,
            lang.pick("Aigus", "Highs"),
            format!("> {:.1} kHz", HIGH_HZ / 1_000.0),
            2,
        ),
    ];
    let mut x = rect.left() + 16.0;
    for (color, name, range, band) in names {
        painter.circle_filled(pos2(x + 4.0, rect.top() + 18.0), 4.0, color);
        let label = painter.text(
            pos2(x + 13.0, rect.top() + 18.0),
            Align2::LEFT_CENTER,
            name,
            FontId::proportional(12.0),
            TEXT,
        );
        let time = painter.text(
            pos2(label.right() + 6.0, rect.top() + 18.0),
            Align2::LEFT_CENTER,
            seconds(lang, settings.decay_of(band)),
            FontId::proportional(12.5),
            color,
        );
        let mut right = time.right();
        if !range.is_empty() {
            right = painter
                .text(
                    pos2(right + 5.0, rect.top() + 18.5),
                    Align2::LEFT_CENTER,
                    range,
                    FontId::proportional(10.0),
                    TEXT_DIM,
                )
                .right();
        }
        x = right + 22.0;
    }
    if wait > 0.0005 {
        painter.text(
            pos2(rect.right() - 16.0, rect.top() + 18.0),
            Align2::RIGHT_CENTER,
            format!("{} {:.0} ms", lang.pick("pré-délai", "pre-delay"), settings.predelay_ms),
            FontId::proportional(11.5),
            TEXT_DIM,
        );
    }
}

/// What went in and what the plate gave back over the last seconds: the tail is seen to last
/// after each sound.
fn draw_strip(ui: &mut egui::Ui, state: &mut State, rect: Rect, now: f64) {
    let lang = state.lang;
    let painter = ui.painter().clone();
    card(&painter, rect);
    ui.interact(rect, ui.id().with("strip"), Sense::hover()).on_hover_text(lang.pick(
        "Les huit dernières secondes : en gris ce qui entre, en bleu ce que rend la plaque. Si le bleu ne retombe jamais entre deux phrases, la durée est trop longue pour le morceau.",
        "The last eight seconds: in grey what goes in, in blue what the plate gives back. If the blue never falls between two phrases, the decay is too long for the song.",
    ));
    let plot = Rect::from_min_max(rect.min + vec2(44.0, 8.0), rect.max - vec2(16.0, 8.0));
    painter.rect_filled(plot, 5.0, WELL);
    painter.text(
        pos2(plot.left() - 7.0, plot.top() + 5.0),
        Align2::RIGHT_CENTER,
        "0",
        FontId::proportional(10.0),
        TEXT_DIM,
    );
    painter.text(
        pos2(plot.left() - 7.0, plot.bottom() - 5.0),
        Align2::RIGHT_CENTER,
        "-60",
        FontId::proportional(10.0),
        TEXT_DIM,
    );
    let x_of = |time: f64| plot.right() - ((now - time) / STRIP_SECONDS) as f32 * plot.width();
    let y_of = |db: f32| plot.top() + (db.clamp(FLOOR_DB, 0.0) / FLOOR_DB) * plot.height();
    let clipped = painter.with_clip_rect(plot);
    for (which, color, alpha) in [(0usize, INPUT, 0.55), (1, OUTPUT, 0.4)] {
        let mut mesh = egui::Mesh::default();
        let mut line = Vec::with_capacity(state.history.len());
        for &(time, input, plate) in &state.history {
            let top = pos2(x_of(time), y_of(if which == 0 { input } else { plate }));
            let index = mesh.vertices.len() as u32;
            mesh.colored_vertex(top, faded(color, alpha));
            mesh.colored_vertex(pos2(top.x, plot.bottom()), faded(color, alpha));
            if index >= 2 {
                mesh.add_triangle(index - 2, index - 1, index);
                mesh.add_triangle(index - 1, index, index + 1);
            }
            line.push(top);
        }
        clipped.add(Shape::mesh(mesh));
        clipped.add(Shape::line(line, stroke(1.2, color)));
    }
    for (x, color, label) in [
        (plot.left() + 8.0, INPUT, lang.pick("entrée", "in")),
        (plot.left() + 72.0, OUTPUT, lang.pick("plaque", "plate")),
    ] {
        painter.rect_filled(
            Rect::from_min_size(pos2(x - 4.0, plot.top() + 3.0), vec2(58.0, 15.0)),
            4.0,
            faded(WELL, 0.8),
        );
        painter.circle_filled(pos2(x + 3.0, plot.top() + 10.0), 3.0, mix(color, TEXT, 0.3));
        painter.text(
            pos2(x + 10.0, plot.top() + 10.0),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(10.5),
            TEXT_DIM,
        );
    }
}

fn level_text(db: f32) -> String {
    if db <= -99.0 {
        "−∞".to_owned()
    } else {
        format!("{:+.1}", (db * 2.0).round() / 2.0 + 0.0).replace('-', "−")
    }
}

/// What goes in, what the plate gives back and what comes out, with what the ducking takes off.
fn draw_meters(ui: &mut egui::Ui, state: &mut State, settings: &Settings, rect: Rect) {
    const TOP_DB: f32 = 6.0;
    let lang = state.lang;
    let painter = ui.painter().clone();
    card(&painter, rect);
    ui.interact(rect, ui.id().with("meters"), Sense::hover()).on_hover_text(lang.pick(
        "Crêtes de ce qui entre, de la plaque seule et de ce qui sort, en dBFS. La sortie ne doit pas atteindre 0 : la plaque s'ajoute au son.",
        "Peaks of what goes in, of the plate alone and of what comes out, in dBFS. The output must not reach 0: the plate adds to the sound.",
    ));
    let labels = [
        (lang.pick("Entrée", "In"), INPUT),
        (lang.pick("Plaque", "Plate"), OUTPUT),
        (lang.pick("Sortie", "Out"), TEXT),
    ];
    let ducking = settings.duck_db > 0.0;
    let bars_bottom = rect.bottom() - if ducking { 64.0 } else { 34.0 };
    let bars_top = rect.top() + 30.0;
    let column = (rect.width() - 24.0) / 3.0;
    let y_of = |db: f32| {
        bars_bottom - ((db.clamp(FLOOR_DB, TOP_DB) - FLOOR_DB) / (TOP_DB - FLOOR_DB)) * (bars_bottom - bars_top)
    };
    for (index, (label, color)) in labels.into_iter().enumerate() {
        let x = rect.left() + 12.0 + column * (index as f32 + 0.5);
        painter.text(
            pos2(x, rect.top() + 15.0),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(10.5),
            TEXT_DIM,
        );
        let well = Rect::from_min_max(pos2(x - 9.0, bars_top), pos2(x + 9.0, bars_bottom));
        painter.rect_filled(well, 3.0, WELL);
        let level = state.bars[index];
        if level > FLOOR_DB {
            let over = level > 0.0;
            painter.rect_filled(
                Rect::from_min_max(pos2(well.left(), y_of(level)), well.max),
                3.0,
                if over { CLIP } else { mix(color, CARD, 0.15) },
            );
        }
        painter.line_segment(
            [pos2(well.left() - 2.0, y_of(0.0)), pos2(well.right() + 2.0, y_of(0.0))],
            stroke(1.0, faded(TEXT_DIM, 0.7)),
        );
        let held = state.holds[index].0;
        if held > FLOOR_DB {
            painter.line_segment(
                [pos2(well.left(), y_of(held)), pos2(well.right(), y_of(held))],
                stroke(1.5, TEXT),
            );
        }
        painter.text(
            pos2(x, bars_bottom + 14.0),
            Align2::CENTER_CENTER,
            level_text(held),
            FontId::proportional(11.0),
            if held > 0.0 { CLIP } else { TEXT },
        );
    }
    if ducking {
        let taken = state.meters.duck_db.load(Ordering::Relaxed).min(0.0);
        let well = Rect::from_min_max(
            pos2(rect.left() + 14.0, rect.bottom() - 20.0),
            pos2(rect.right() - 14.0, rect.bottom() - 13.0),
        );
        painter.text(
            pos2(well.left(), well.top() - 10.0),
            Align2::LEFT_CENTER,
            lang.pick("Retrait", "Ducking"),
            FontId::proportional(10.5),
            TEXT_DIM,
        );
        painter.text(
            pos2(well.right(), well.top() - 10.0),
            Align2::RIGHT_CENTER,
            format!("{} dB", level_text(taken)),
            FontId::proportional(11.0),
            SPACE,
        );
        painter.rect_filled(well, 3.0, WELL);
        let share = (-taken / 18.0).clamp(0.0, 1.0);
        painter.rect_filled(
            Rect::from_min_max(pos2(well.right() - share * well.width(), well.top()), well.max),
            3.0,
            SPACE,
        );
    }
}

/// Puts every control but the mix, the width and the bypass where a preset has them.
fn apply(setter: &ParamSetter, params: &ToleParams, settings: &Settings) {
    set(setter, &params.predelay, settings.predelay_ms as f32);
    set(setter, &params.decay, settings.decay_s as f32);
    set(setter, &params.low, settings.low as f32);
    set(setter, &params.high, settings.high as f32);
    set(setter, &params.low_cut, settings.low_cut_hz as f32);
    set(setter, &params.high_cut, settings.high_cut_hz as f32);
    set(setter, &params.modulation, settings.modulation as f32);
    set(setter, &params.duck, settings.duck_db as f32);
}

/// Places to start from, by what the plate is put on.
fn starts(ui: &mut egui::Ui, setter: &ParamSetter, state: &mut State, settings: &Settings, origin: Pos2, right: f32) {
    let lang = state.lang;
    let names: [(&str, &str); presets::COUNT] = [
        (
            lang.pick("Voix proche", "Close vocal"),
            lang.pick(
                "Courte, avec 40 ms de pré-délai pour laisser passer les consonnes et un léger retrait pendant le chant : la voix reste devant, la plaque remplit les fins de phrase.",
                "Short, with 40 ms of pre-delay to let the consonants through and a light ducking while singing: the vocal stays in front, the plate fills the ends of the phrases.",
            ),
        ),
        (
            lang.pick("Voix, ballade", "Ballad vocal"),
            lang.pick(
                "Longue et sombre, pour un tempo lent. Le retrait la garde hors du chemin des paroles ; elle s'ouvre dans les silences.",
                "Long and dark, for a slow tempo. The ducking keeps it out of the way of the words; it opens in the gaps.",
            ),
        ),
        (
            lang.pick("Caisse claire", "Snare"),
            lang.pick(
                "Brillante et courte, graves raccourcis : le claquement classique de la plaque sur la caisse claire, sans traîner sur le temps suivant.",
                "Bright and short, lows shortened: the classic crack of a plate on a snare, without hanging over the next beat.",
            ),
        ),
        (
            lang.pick("Guitare", "Guitar"),
            lang.pick(
                "Moyenne, aigus adoucis : de l'air autour d'une guitare acoustique ou d'un son clair sans durcir les attaques.",
                "Medium, highs softened: air around an acoustic or a clean guitar without hardening the attacks.",
            ),
        ),
        (
            lang.pick("Piano, claviers", "Piano, keys"),
            lang.pick(
                "Ample et douce, graves un peu plus longs : prolonge les accords sans brouiller les notes.",
                "Wide and soft, lows a little longer: carries the chords on without blurring the notes.",
            ),
        ),
        (
            lang.pick("Épaisseur", "Thickness"),
            lang.pick(
                "Très courte et sombre, sans pré-délai : ne s'entend pas comme une réverbe, donne du corps à une prise sèche.",
                "Very short and dark, with no pre-delay: not heard as a reverb, gives body to a dry take.",
            ),
        ),
    ];
    let label = ui.painter().text(
        origin + vec2(2.0, 13.0),
        Align2::LEFT_CENTER,
        lang.pick("POINT DE DÉPART", "START FROM"),
        FontId::proportional(9.5),
        TEXT_DIM,
    );
    let left = label.right() + 12.0;
    let gap = 6.0;
    let width = (right - left - gap * (presets::COUNT - 1) as f32) / presets::COUNT as f32;
    for (index, ((name, tip), preset)) in names.into_iter().zip(&PRESETS).enumerate() {
        let rect = Rect::from_min_size(pos2(left + index as f32 * (width + gap), origin.y), vec2(width, 26.0));
        let on = preset.matches(settings);
        if button(ui, rect, name, name, on).on_hover_text(tip).clicked() && !on {
            apply(setter, &state.params, &preset.settings);
        }
    }
}

fn controls(ui: &mut egui::Ui, setter: &ParamSetter, state: &mut State, full: Rect) {
    let lang = state.lang;
    let params = state.params.clone();
    let y = full.top() + KNOBS;
    let painter = ui.painter().clone();
    let inner = Rect::from_min_max(
        pos2(full.left() + MARGIN, y - 86.0),
        pos2(full.right() - MARGIN, y + 62.0),
    );
    card(&painter, inner);
    // Four groups, by what they decide.
    let step = inner.width() / 10.0;
    let x_of = |index: usize| inner.left() + step * (index as f32 + 0.5);
    for (first, count, name) in [
        (0usize, 2usize, lang.pick("TEMPS", "TIME")),
        (2, 4, lang.pick("TIMBRE", "TONE")),
        (6, 3, lang.pick("ESPACE", "SPACE")),
        (9, 1, lang.pick("DOSAGE", "AMOUNT")),
    ] {
        let (from, to) = (
            inner.left() + step * first as f32,
            inner.left() + step * (first + count) as f32,
        );
        painter.text(
            pos2(from + 14.0, inner.top() + 13.0),
            Align2::LEFT_CENTER,
            name,
            FontId::proportional(9.5),
            mix(TEXT_DIM, CARD, 0.2),
        );
        if first > 0 {
            painter.line_segment(
                [pos2(from, inner.top() + 10.0), pos2(from, inner.bottom() - 10.0)],
                stroke(1.0, LINE),
            );
        }
        let _ = to;
    }
    let y = y + 6.0;
    knob(
        ui, setter, &params.predelay, pos2(x_of(0), y), 22.0, OUTPUT,
        lang.pick("Pré-délai", "Pre-delay"),
        lang.pick(
            "Temps entre le son et le début de la plaque. De 20 à 80 ms, il détache la voix de sa réverbe : les consonnes passent nettes, la plaque arrive après. À 0, le son et la plaque ne font qu'un.",
            "Time between the sound and the start of the plate. From 20 to 80 ms it sets the vocal apart from its reverb: the consonants come through clean, the plate arrives after. At 0, the sound and the plate are one.",
        ),
        None,
    );
    knob(
        ui, setter, &params.decay, pos2(x_of(1), y), 30.0, OUTPUT,
        lang.pick("Durée", "Decay"),
        lang.pick(
            "Temps que la plaque met à s'éteindre (−60 dB) dans les médiums. À régler sur le tempo : la queue doit être retombée avant la phrase suivante. 1 à 1,5 s pour un morceau rapide, 2 à 3 s pour une ballade.",
            "Time the plate takes to die away (−60 dB) in the middle. Set it to the tempo: the tail must have fallen before the next phrase. 1 to 1.5 s for a fast song, 2 to 3 s for a ballad.",
        ),
        None,
    );
    knob(
        ui, setter, &params.low, pos2(x_of(2), y), 22.0, LOWS,
        lang.pick("Graves", "Lows"),
        lang.pick(
            "Durée des graves par rapport aux médiums. Au-dessus de 1, la plaque est chaude et ample ; en dessous, elle reste légère et ne brouille pas la basse.",
            "Decay of the lows against the middle. Above 1 the plate is warm and wide; under 1 it stays light and does not blur the bass.",
        ),
        None,
    );
    knob(
        ui, setter, &params.high, pos2(x_of(3), y), 22.0, HIGHS,
        lang.pick("Aigus", "Highs"),
        lang.pick(
            "Durée des aigus par rapport aux médiums : c'est l'amortisseur de la plaque. Bas, la queue s'assombrit vite et se fond dans le mix ; haut, elle brille et s'entend, au risque de souligner les sifflantes.",
            "Decay of the highs against the middle: this is the damper of the plate. Low, the tail darkens fast and blends into the mix; high, it shines and is heard, and may underline the sibilants.",
        ),
        None,
    );
    knob(
        ui, setter, &params.low_cut, pos2(x_of(4), y), 22.0, mix(LOWS, TEXT, 0.35),
        lang.pick("Coupe-bas", "Low cut"),
        lang.pick(
            "Enlève les graves de ce qui part vers la plaque. Autour de 150 à 250 Hz, la réverbe ne s'empile pas sur la basse et la grosse caisse : le mix reste net.",
            "Takes the lows off what goes to the plate. Around 150 to 250 Hz the reverb does not pile up on the bass and the kick: the mix stays clear.",
        ),
        None,
    );
    knob(
        ui, setter, &params.high_cut, pos2(x_of(5), y), 22.0, mix(HIGHS, TEXT, 0.35),
        lang.pick("Coupe-haut", "High cut"),
        lang.pick(
            "Enlève les aigus de ce qui part vers la plaque. Baissez-le si la réverbe siffle sur les « s » ou attire trop l'oreille ; une plaque sombre recule dans le mix.",
            "Takes the highs off what goes to the plate. Lower it if the reverb hisses on the “s” or draws the ear too much; a dark plate sits further back in the mix.",
        ),
        None,
    );
    knob(
        ui, setter, &params.modulation, pos2(x_of(6), y), 22.0, SPACE,
        lang.pick("Mouvement", "Movement"),
        lang.pick(
            "Fait bouger très légèrement la plaque. Un peu empêche une longue queue de sonner métallique ; trop fait flotter la justesse d'un piano ou d'une note tenue.",
            "Moves the plate very slightly. A little keeps a long tail from ringing; too much makes the pitch of a piano or of a held note waver.",
        ),
        None,
    );
    knob(
        ui, setter, &params.width, pos2(x_of(7), y), 22.0, SPACE,
        lang.pick("Largeur", "Width"),
        lang.pick(
            "Largeur stéréo de la plaque. 100 % : telle que captée. 0 % : au centre, pour une réverbe qui reste derrière la voix. Au-delà de 100 %, plus large, mais elle s'affaiblit en mono.",
            "Stereo width of the plate. 100 %: as picked up. 0 %: in the middle, for a reverb that stays behind the vocal. Above 100 %, wider, but it weakens in mono.",
        ),
        None,
    );
    knob(
        ui, setter, &params.duck, pos2(x_of(8), y), 22.0, SPACE,
        lang.pick("Retrait", "Ducking"),
        lang.pick(
            "Baisse la plaque pendant que le son joue, et la laisse remonter dans les silences. Permet une réverbe longue et présente sans qu'elle couvre les paroles. 3 à 6 dB suffisent souvent.",
            "Brings the plate down while the sound plays, and lets it come back in the gaps. Allows a long, present reverb that does not cover the words. 3 to 6 dB is often enough.",
        ),
        None,
    );
    knob(
        ui, setter, &params.mix, pos2(x_of(9), y), 30.0, TEXT,
        lang.pick("Dosage", "Mix"),
        lang.pick(
            "Part de la plaque dans ce qui sort. Sur la piste elle-même : 10 à 30 %. Sur une piste d'effet alimentée par des départs : 100 %, et c'est le départ qui dose.",
            "Share of the plate in what comes out. On the track itself: 10 to 30 %. On an effect track fed by sends: 100 %, and the send sets the amount.",
        ),
        None,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_and_times_are_written_plainly() {
        assert_eq!(level_text(-120.0), "−∞");
        assert_eq!(level_text(-6.2), "−6.0");
        assert_eq!(level_text(-0.1), "+0.0");
        assert_eq!(seconds(Lang::Fr, 0.9), "0,90 s");
        assert_eq!(seconds(Lang::En, 1.25), "1.25 s");
    }
}
