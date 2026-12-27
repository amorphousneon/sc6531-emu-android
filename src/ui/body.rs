//! Procedural itel it2163 front shell with clickable virtual keypad and
//! optional external PNG overlay from `~/.config/sc6531e-emu/assets/`.

use super::DpadDir;
use crate::config::assets_dir;
use crate::periph::key_code;
use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Rounding, Sense, Shape, Stroke, TextureId,
    TextureOptions, Vec2,
};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

/// Synthetic key code for the PMIC EIC `PBINT` power/end key (not a matrix code).
pub const KEY_POWER: u8 = 0xFE;

pub const BODY_W: f32 = 260.0;
pub const BODY_H: f32 = 520.0;

// Logical layout of the it2163 front shell.
const SCREEN_X: f32 = 55.0;
const SCREEN_Y: f32 = 58.0;
const SCREEN_W: f32 = 150.0;
const SCREEN_H: f32 = 187.5;
const DPAD_CX: f32 = 130.0;
const DPAD_CY: f32 = 336.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum KeyStyle {
    Soft,
    Dpad,
    Center,
    Call,
    End,
    Num,
}

#[derive(Clone, Copy)]
struct KeyDef {
    id: &'static str,
    label: &'static str,
    rect: [f32; 4],
    code: u8,
    style: KeyStyle,
    font: f32,
}

const fn key(
    id: &'static str,
    label: &'static str,
    rect: [f32; 4],
    code: u8,
    style: KeyStyle,
    font: f32,
) -> KeyDef {
    KeyDef {
        id,
        label,
        rect,
        code,
        style,
        font,
    }
}

const BUTTONS: &[KeyDef] = &[
    // Soft keys
    key("lsoft", "Menu", [28.0, 266.0, 56.0, 26.0], key_code::LSOFT, KeyStyle::Soft, 12.0),
    key("rsoft", "Back", [176.0, 266.0, 56.0, 26.0], key_code::RSOFT, KeyStyle::Soft, 12.0),
    // Green Call / Red End (power)
    key("call", "CALL", [30.0, 303.0, 48.0, 30.0], key_code::DIAL, KeyStyle::Call, 10.0),
    key("end", "END", [182.0, 303.0, 48.0, 30.0], KEY_POWER, KeyStyle::End, 10.0),
    // 4-way D-pad + center OK
    key("up", "", [111.0, 294.0, 38.0, 24.0], key_code::UP, KeyStyle::Dpad, 10.0),
    key("down", "", [111.0, 354.0, 38.0, 24.0], key_code::DOWN, KeyStyle::Dpad, 10.0),
    key("left", "", [88.0, 317.0, 24.0, 38.0], key_code::LEFT, KeyStyle::Dpad, 10.0),
    key("right", "", [148.0, 317.0, 24.0, 38.0], key_code::RIGHT, KeyStyle::Dpad, 10.0),
    key("center", "OK", [113.0, 319.0, 34.0, 34.0], key_code::CENTER, KeyStyle::Center, 11.0),
    // 3x4 numeric keypad
    key("1", "1", [34.0, 382.0, 56.0, 26.0], key_code::DIGIT_1, KeyStyle::Num, 14.0),
    key("2", "2", [102.0, 382.0, 56.0, 26.0], key_code::DIGIT_2, KeyStyle::Num, 14.0),
    key("3", "3", [170.0, 382.0, 56.0, 26.0], key_code::DIGIT_3, KeyStyle::Num, 14.0),
    key("4", "4", [34.0, 413.0, 56.0, 26.0], key_code::DIGIT_4, KeyStyle::Num, 14.0),
    key("5", "5", [102.0, 413.0, 56.0, 26.0], key_code::DIGIT_5, KeyStyle::Num, 14.0),
    key("6", "6", [170.0, 413.0, 56.0, 26.0], key_code::DIGIT_6, KeyStyle::Num, 14.0),
    key("7", "7", [34.0, 444.0, 56.0, 26.0], key_code::DIGIT_7, KeyStyle::Num, 14.0),
    key("8", "8", [102.0, 444.0, 56.0, 26.0], key_code::DIGIT_8, KeyStyle::Num, 14.0),
    key("9", "9", [170.0, 444.0, 56.0, 26.0], key_code::DIGIT_9, KeyStyle::Num, 14.0),
    key("star", "*", [34.0, 475.0, 56.0, 26.0], key_code::STAR, KeyStyle::Num, 14.0),
    key("0", "0", [102.0, 475.0, 56.0, 26.0], key_code::DIGIT_0, KeyStyle::Num, 14.0),
    key("hash", "#", [170.0, 475.0, 56.0, 26.0], key_code::HASH, KeyStyle::Num, 14.0),
];

/// All virtual body key codes (for UI release/cleanup and input parity).
pub const BODY_KEY_CODES: &[u8] = &[
    key_code::LSOFT,
    key_code::RSOFT,
    key_code::DIAL,
    KEY_POWER,
    key_code::UP,
    key_code::DOWN,
    key_code::LEFT,
    key_code::RIGHT,
    key_code::CENTER,
    key_code::DIGIT_1,
    key_code::DIGIT_2,
    key_code::DIGIT_3,
    key_code::DIGIT_4,
    key_code::DIGIT_5,
    key_code::DIGIT_6,
    key_code::DIGIT_7,
    key_code::DIGIT_8,
    key_code::DIGIT_9,
    key_code::STAR,
    key_code::DIGIT_0,
    key_code::HASH,
];

/// Result of rendering + hit-testing the virtual body for one frame.
pub struct BodyOutput {
    /// Key codes whose virtual buttons are currently held by the pointer.
    pub pressed: Vec<u8>,
    /// Key codes that received a complete click within a single frame.
    pub clicked: Vec<u8>,
    pub overlay_error: Option<String>,
}

/// Optional user-supplied PNG shell (`assets/itel_it2163_shell.png` etc.).
pub struct ShellOverlay {
    current_path: Option<PathBuf>,
    texture: Option<egui::TextureHandle>,
    mtime: Option<SystemTime>,
    error: Option<String>,
    checked: bool,
    last_scan: Instant,
}

impl Default for ShellOverlay {
    fn default() -> Self {
        Self::new()
    }
}

impl ShellOverlay {
    pub fn new() -> Self {
        Self {
            current_path: None,
            texture: None,
            mtime: None,
            error: None,
            checked: false,
            last_scan: Instant::now(),
        }
    }

    pub fn texture_id(&self) -> Option<TextureId> {
        self.texture.as_ref().map(|t| t.id())
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    fn candidate_paths() -> Vec<PathBuf> {
        let dir = assets_dir();
        vec![
            dir.join("itel_it2163_shell.png"),
            dir.join("itel_it2163.png"),
            dir.join("shell.png"),
        ]
    }

    fn ensure_loaded(&mut self, ctx: &egui::Context) {
        if self.checked && self.last_scan.elapsed() < Duration::from_millis(500) {
            return;
        }
        self.checked = true;
        self.last_scan = Instant::now();

        let found = Self::candidate_paths()
            .into_iter()
            .find_map(|p| {
                let meta = std::fs::metadata(&p).ok()?;
                if meta.is_file() {
                    Some((p, meta.modified().ok()))
                } else {
                    None
                }
            });

        let Some((path, mtime)) = found else {
            self.current_path = None;
            self.texture = None;
            self.mtime = None;
            self.error = None;
            return;
        };

        if self.current_path.as_ref() == Some(&path) && self.mtime == mtime && self.texture.is_some() {
            return;
        }

        match std::fs::read(&path)
            .map_err(|e| format!("read failed: {e}"))
            .and_then(|bytes| {
                image::load_from_memory(&bytes)
                    .map_err(|e| format!("PNG decode failed: {e}"))
            }) {
            Ok(img) => {
                let rgba = img.to_rgba8();
                let (w, h) = rgba.dimensions();
                let color = egui::ColorImage::from_rgba_unmultiplied(
                    [w as usize, h as usize],
                    rgba.as_raw(),
                );
                self.texture = Some(ctx.load_texture(
                    "itel_it2163_shell",
                    color,
                    TextureOptions::LINEAR,
                ));
                self.current_path = Some(path);
                self.mtime = mtime;
                self.error = None;
            }
            Err(err) => {
                self.current_path = Some(path.clone());
                self.mtime = mtime;
                self.texture = None;
                self.error = Some(format!("Shell overlay {}: {err}", path.display()));
            }
        }
    }
}

/// Fit a `260x520` logical phone shell centered inside `available`.
pub fn fit_body_rect(available: Rect) -> Rect {
    let pad = 8.0;
    let aw = (available.width() - pad * 2.0).max(40.0);
    let ah = (available.height() - pad * 2.0).max(80.0);
    let scale = (aw / BODY_W).min(ah / BODY_H);
    let size = Vec2::new(BODY_W * scale, BODY_H * scale);
    Rect::from_center_size(available.center(), size)
}

/// Draw the itel it2163 front shell + LCD texture and return virtual key states.
///
/// `active_codes` highlights buttons currently held via the keyboard so both
/// input paths give identical visual feedback.
pub fn show_body(
    ui: &mut egui::Ui,
    lcd_tex: TextureId,
    lcd_aspect: f32,
    overlay: &mut ShellOverlay,
    active_codes: &[u8],
) -> BodyOutput {
    overlay.ensure_loaded(ui.ctx());

    let avail = ui.available_rect_before_wrap();
    let body = fit_body_rect(avail);
    let scale = body.width() / BODY_W;

    let p = |x: f32, y: f32| -> Pos2 { body.min + Vec2::new(x * scale, y * scale) };
    let lr = |x: f32, y: f32, w: f32, h: f32| -> Rect {
        Rect::from_min_size(p(x, y), Vec2::new(w * scale, h * scale))
    };
    let map_rect = |r: [f32; 4]| lr(r[0], r[1], r[2], r[3]);

    // Hit-test every virtual key with press/release semantics. Requiring the
    // pointer button to still be down (and the window focused) guarantees a
    // drag-off or lost release always clears the key.
    let pointer_active = ui.input(|i| i.pointer.any_down() && i.focused);
    let mut states: Vec<(bool, bool)> = Vec::with_capacity(BUTTONS.len());
    let mut pressed = Vec::new();
    let mut clicked = Vec::new();
    for def in BUTTONS {
        let rect = map_rect(def.rect);
        let resp = ui.interact(
            rect,
            ui.id().with(("itel_body_key", def.id)),
            Sense::click_and_drag(),
        );
        let down = resp.is_pointer_button_down_on() && pointer_active;
        if down {
            pressed.push(def.code);
        }
        if resp.clicked() {
            clicked.push(def.code);
        }
        states.push((down, resp.hovered()));
    }

    let painter = ui.painter();
    let uv = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0));

    // Chassis drop shadow + matte-black rounded body.
    painter.rect_filled(
        lr(7.0, 5.0, 246.0, 509.0),
        Rounding::same((32.0 * scale).max(1.0)),
        Color32::from_black_alpha(80),
    );
    painter.rect_filled(
        lr(10.0, 8.0, 240.0, 504.0),
        Rounding::same((30.0 * scale).max(1.0)),
        Color32::from_rgb(25, 27, 32),
    );
    painter.rect_stroke(
        lr(10.0, 8.0, 240.0, 504.0),
        Rounding::same((30.0 * scale).max(1.0)),
        Stroke::new((1.5 * scale).max(0.6), Color32::from_rgb(62, 66, 76)),
    );
    painter.rect_stroke(
        lr(14.0, 12.0, 232.0, 496.0),
        Rounding::same((26.0 * scale).max(1.0)),
        Stroke::new((1.0 * scale).max(0.5), Color32::from_rgb(40, 43, 50)),
    );

    // Earpiece speaker slot + subtle grille lines.
    painter.rect_filled(
        lr(98.0, 23.0, 64.0, 8.0),
        Rounding::same((4.0 * scale).max(1.0)),
        Color32::from_rgb(6, 7, 9),
    );
    for i in -2..=2 {
        let x = 130.0 + i as f32 * 8.0;
        painter.line_segment(
            [p(x, 25.5), p(x, 28.5)],
            Stroke::new((0.8 * scale).max(0.4), Color32::from_rgb(30, 32, 37)),
        );
    }
    painter.text(
        p(130.0, 44.0),
        Align2::CENTER_CENTER,
        "itel",
        FontId::proportional((11.0 * scale).max(6.0)),
        Color32::from_rgb(135, 140, 152),
    );

    // Screen bezel + glass.
    painter.rect_filled(
        lr(45.0, 50.0, 170.0, 204.0),
        Rounding::same((11.0 * scale).max(1.0)),
        Color32::from_rgb(8, 9, 12),
    );
    painter.rect_stroke(
        lr(45.0, 50.0, 170.0, 204.0),
        Rounding::same((11.0 * scale).max(1.0)),
        Stroke::new((1.2 * scale).max(0.5), Color32::from_rgb(72, 77, 88)),
    );

    let screen_rect = lr(SCREEN_X, SCREEN_Y, SCREEN_W, SCREEN_H);
    painter.rect_filled(screen_rect, Rounding::ZERO, Color32::BLACK);
    let aspect = if lcd_aspect.is_finite() && lcd_aspect > 0.01 {
        lcd_aspect
    } else {
        0.8
    };
    let mut iw = screen_rect.width();
    let mut ih = iw / aspect;
    if ih > screen_rect.height() {
        ih = screen_rect.height();
        iw = ih * aspect;
    }
    let img_rect = Rect::from_center_size(screen_rect.center(), Vec2::new(iw, ih));
    painter.image(lcd_tex, img_rect, uv, Color32::WHITE);

    // D-pad base ring.
    let dpad_center = p(DPAD_CX, DPAD_CY);
    painter.circle_filled(
        dpad_center,
        44.0 * scale,
        Color32::from_rgb(34, 37, 44),
    );
    painter.circle_stroke(
        dpad_center,
        44.0 * scale,
        Stroke::new((1.2 * scale).max(0.5), Color32::from_rgb(64, 68, 79)),
    );

    for (def, &(down, hovered)) in BUTTONS.iter().zip(states.iter()) {
        let rect = map_rect(def.rect);
        let ext_active = active_codes.contains(&def.code);
        let active = down || ext_active;
        let label_size = (def.font * scale).max(7.0);
        match def.style {
            KeyStyle::Dpad => {
                let Some(dir) = dpad_dir(def.code) else {
                    continue;
                };
                if active {
                    painter.rect_filled(
                        rect,
                        Rounding::same((8.0 * scale).max(1.0)),
                        Color32::from_rgba_unmultiplied(90, 135, 235, 95),
                    );
                }
                let color = if active {
                    Color32::from_rgb(170, 205, 255)
                } else if hovered {
                    Color32::from_rgb(215, 220, 232)
                } else {
                    Color32::from_rgb(150, 156, 170)
                };
                let c = rect.center();
                let s = 6.5 * scale;
                let pts = match dir {
                    DpadDir::Up => vec![
                        c + Vec2::new(0.0, -s),
                        c + Vec2::new(s * 0.85, s * 0.65),
                        c + Vec2::new(-s * 0.85, s * 0.65),
                    ],
                    DpadDir::Down => vec![
                        c + Vec2::new(0.0, s),
                        c + Vec2::new(s * 0.85, -s * 0.65),
                        c + Vec2::new(-s * 0.85, -s * 0.65),
                    ],
                    DpadDir::Left => vec![
                        c + Vec2::new(-s, 0.0),
                        c + Vec2::new(s * 0.65, s * 0.85),
                        c + Vec2::new(s * 0.65, -s * 0.85),
                    ],
                    DpadDir::Right => vec![
                        c + Vec2::new(s, 0.0),
                        c + Vec2::new(-s * 0.65, s * 0.85),
                        c + Vec2::new(-s * 0.65, -s * 0.85),
                    ],
                };
                painter.add(Shape::convex_polygon(
                    pts,
                    color,
                    Stroke::new(0.0_f32, Color32::TRANSPARENT),
                ));
            }
            KeyStyle::Center => {
                let radius = 17.0 * scale;
                let fill = if active {
                    Color32::from_rgb(86, 122, 205)
                } else if hovered {
                    Color32::from_rgb(76, 82, 96)
                } else {
                    Color32::from_rgb(58, 63, 74)
                };
                painter.circle_filled(rect.center(), radius, fill);
                painter.circle_stroke(
                    rect.center(),
                    radius,
                    Stroke::new((1.0 * scale).max(0.5), Color32::from_rgb(96, 102, 118)),
                );
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    def.label,
                    FontId::proportional(label_size),
                    Color32::from_rgb(236, 240, 248),
                );
            }
            KeyStyle::Soft | KeyStyle::Call | KeyStyle::End | KeyStyle::Num => {
                let (fill, stroke, text_color) = match def.style {
                    KeyStyle::Soft => (
                        if active {
                            Color32::from_rgb(86, 112, 180)
                        } else if hovered {
                            Color32::from_rgb(68, 73, 86)
                        } else {
                            Color32::from_rgb(50, 54, 64)
                        },
                        Color32::from_rgb(82, 87, 100),
                        Color32::from_rgb(232, 236, 246),
                    ),
                    KeyStyle::Call => (
                        if active {
                            Color32::from_rgb(96, 214, 132)
                        } else if hovered {
                            Color32::from_rgb(68, 184, 104)
                        } else {
                            Color32::from_rgb(46, 156, 84)
                        },
                        Color32::from_rgb(34, 112, 60),
                        Color32::WHITE,
                    ),
                    KeyStyle::End => (
                        if active {
                            Color32::from_rgb(240, 96, 96)
                        } else if hovered {
                            Color32::from_rgb(214, 74, 74)
                        } else {
                            Color32::from_rgb(188, 56, 56)
                        },
                        Color32::from_rgb(130, 34, 34),
                        Color32::WHITE,
                    ),
                    KeyStyle::Num => (
                        if active {
                            Color32::from_rgb(86, 122, 205)
                        } else if hovered {
                            Color32::from_rgb(65, 70, 82)
                        } else {
                            Color32::from_rgb(48, 52, 60)
                        },
                        Color32::from_rgb(72, 77, 90),
                        Color32::from_rgb(238, 241, 248),
                    ),
                    _ => unreachable!(),
                };
                let rounding = if def.style == KeyStyle::Num {
                    (7.0 * scale).max(1.0)
                } else {
                    (9.0 * scale).max(1.0)
                };
                painter.rect_filled(rect, Rounding::same(rounding), fill);
                painter.rect_stroke(
                    rect,
                    Rounding::same(rounding),
                    Stroke::new((1.0 * scale).max(0.5), stroke),
                );
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    def.label,
                    FontId::proportional(label_size),
                    text_color,
                );
            }
        }
    }

    // External shell artwork overlays the procedural chassis; its transparent
    // screen cutout reveals the live LCD already painted above.
    if let Some(tex) = overlay.texture_id() {
        painter.image(tex, body, uv, Color32::WHITE);
        // Keep press feedback visible over custom artwork.
        for (def, &(down, hovered)) in BUTTONS.iter().zip(states.iter()) {
            let active = down || active_codes.contains(&def.code);
            if active || hovered {
                let rect = map_rect(def.rect);
                let alpha = if active { 120 } else { 45 };
                painter.rect_filled(
                    rect,
                    Rounding::same((8.0 * scale).max(1.0)),
                    Color32::from_rgba_unmultiplied(120, 170, 255, alpha),
                );
            }
        }
    }

    BodyOutput {
        pressed,
        clicked,
        overlay_error: overlay.error().map(str::to_owned),
    }
}

fn dpad_dir(code: u8) -> Option<DpadDir> {
    if code == key_code::UP {
        Some(DpadDir::Up)
    } else if code == key_code::DOWN {
        Some(DpadDir::Down)
    } else if code == key_code::LEFT {
        Some(DpadDir::Left)
    } else if code == key_code::RIGHT {
        Some(DpadDir::Right)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect};

    fn pointer_button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        }
    }

    fn button_screen_pos(avail: Rect, logical_x: f32, logical_y: f32) -> Pos2 {
        let body = fit_body_rect(avail);
        let scale = body.width() / BODY_W;
        body.min + Vec2::new(logical_x * scale, logical_y * scale)
    }

    #[test]
    fn virtual_keys_hold_and_release_even_after_dragging_off() {
        let ctx = egui::Context::default();
        let mut overlay = ShellOverlay::new();
        // Avoid scanning the real user config/assets folder in a unit test.
        overlay.checked = true;
        overlay.last_scan = Instant::now();

        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(560.0, 780.0));
        let avail_slot = std::rc::Rc::new(std::cell::Cell::new(Rect::NOTHING));
        let pressed_slot = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let clicked_slot = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));

        let mut run_frame = |events: Vec<Event>| {
            let avail_slot = avail_slot.clone();
            let pressed_slot = pressed_slot.clone();
            let clicked_slot = clicked_slot.clone();
            let input = RawInput {
                screen_rect: Some(screen),
                events,
                focused: true,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    avail_slot.set(ui.available_rect_before_wrap());
                    let out = show_body(
                        ui,
                        egui::TextureId::Managed(0),
                        0.8,
                        &mut overlay,
                        &[],
                    );
                    *pressed_slot.borrow_mut() = out.pressed;
                    *clicked_slot.borrow_mut() = out.clicked;
                });
            });
        };

        // Frame 1 registers the virtual button rects for hit-testing.
        run_frame(Vec::new());
        let avail = avail_slot.get();
        let digit5 = button_screen_pos(avail, 130.0, 426.0); // center of "5" key
        let outside = Pos2::new(5.0, 5.0);
        assert!(avail.contains(digit5), "expected key inside panel: {avail:?}");
        assert!(pressed_slot.borrow().is_empty());

        // Hover then press: key is reported held.
        run_frame(vec![Event::PointerMoved(digit5)]);
        run_frame(vec![pointer_button(digit5, true)]);
        assert_eq!(*pressed_slot.borrow(), vec![key_code::DIGIT_5]);

        // Drag off while still holding: key remains down until release.
        run_frame(vec![Event::PointerMoved(outside)]);
        assert_eq!(*pressed_slot.borrow(), vec![key_code::DIGIT_5]);

        // Releasing outside the body must always release the key.
        run_frame(vec![pointer_button(outside, false)]);
        assert!(pressed_slot.borrow().is_empty());

        // Subsequent frames stay released.
        run_frame(vec![Event::PointerMoved(digit5)]);
        assert!(pressed_slot.borrow().is_empty());

        // A synthetic same-frame press+release reports `clicked` without a
        // held frame, which the UI bridges into a one-frame key tap.
        run_frame(vec![pointer_button(digit5, true), pointer_button(digit5, false)]);
        assert!(pressed_slot.borrow().is_empty());
        assert_eq!(*clicked_slot.borrow(), vec![key_code::DIGIT_5]);
    }
}
