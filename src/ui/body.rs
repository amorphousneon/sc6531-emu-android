//! Procedural itel it2163 front shell with clickable virtual keypad and
//! optional external PNG overlay from `~/.config/sc6531e-emu/assets/`.

use super::theme;
use super::{DpadDir, Orientation};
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
const SCREEN_BEZEL: [f32; 4] = [44.0, 49.0, 172.0, 206.0];
const KEYPAD_TOP: f32 = 382.0;

// Shared navigation-cluster geometry: the cluster spans exactly between the
// bottom of the screen bezel and the top of the keypad with equal vertical
// padding above and below. The D-pad is centered on `NAV_RECT.center()` and
// sized so its top/bottom edges align with the outer edges of the soft-key
// and Call/End rows respectively.
const NAV_TOP: f32 = SCREEN_BEZEL[1] + SCREEN_BEZEL[3];
const NAV_BOTTOM: f32 = KEYPAD_TOP;
const NAV_RECT: [f32; 4] = [18.0, NAV_TOP, 224.0, NAV_BOTTOM - NAV_TOP];
const DPAD_CX: f32 = NAV_RECT[0] + NAV_RECT[2] * 0.5;
const DPAD_CY: f32 = NAV_TOP + (NAV_BOTTOM - NAV_TOP) * 0.5;
const DPAD_OUTER_R: f32 = 34.0;
const DPAD_RING_R: f32 = 31.5;
const DPAD_HOLE_R: f32 = 19.5;
const DPAD_CENTER_R: f32 = 15.0;
const DPAD_CHEVRON_R: f32 = 25.0;
const NAV_VPAD: f32 = (NAV_BOTTOM - NAV_TOP - DPAD_OUTER_R * 2.0) * 0.5;
const SOFT_Y: f32 = NAV_TOP + NAV_VPAD;
const SOFT_W: f32 = 56.0;
const SOFT_H: f32 = 26.0;
const CALL_W: f32 = 46.0;
const CALL_H: f32 = 30.0;
const CALL_Y: f32 = NAV_BOTTOM - NAV_VPAD - CALL_H;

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
    // Soft keys tucked beside the upper arc of the D-pad.
    key("lsoft", "Menu", [34.0, SOFT_Y, SOFT_W, SOFT_H], key_code::LSOFT, KeyStyle::Soft, 12.0),
    key("rsoft", "Back", [170.0, SOFT_Y, SOFT_W, SOFT_H], key_code::RSOFT, KeyStyle::Soft, 12.0),
    // Call / End beside the lower arc of the D-pad.
    key("call", "CALL", [44.0, CALL_Y, CALL_W, CALL_H], key_code::DIAL, KeyStyle::Call, 10.0),
    key("end", "END", [170.0, CALL_Y, CALL_W, CALL_H], KEY_POWER, KeyStyle::End, 10.0),
    // 4-way D-pad + center OK.
    key("up", "", [110.0, 286.0, 40.0, 16.0], key_code::UP, KeyStyle::Dpad, 10.0),
    key("down", "", [110.0, 335.0, 40.0, 16.0], key_code::DOWN, KeyStyle::Dpad, 10.0),
    key("left", "", [97.0, 299.0, 16.0, 39.0], key_code::LEFT, KeyStyle::Dpad, 10.0),
    key("right", "", [147.0, 299.0, 16.0, 39.0], key_code::RIGHT, KeyStyle::Dpad, 10.0),
    key(
        "center",
        "OK",
        [114.0, DPAD_CY - 16.0, 32.0, 32.0],
        key_code::CENTER,
        KeyStyle::Center,
        10.0,
    ),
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

/// Rotate a screen-space vector clockwise by an exact quarter-turn orientation.
fn rotate_screen_vec(v: Vec2, orientation: Orientation) -> Vec2 {
    match orientation {
        Orientation::Deg0 => v,
        Orientation::Deg90Cw => Vec2::new(-v.y, v.x),
        Orientation::Deg180 => Vec2::new(-v.x, -v.y),
        Orientation::Deg270Cw => Vec2::new(v.y, -v.x),
    }
}

/// Single logical-to-screen transform shared by all body geometry, labels,
/// hitboxes, and overlays. Exact 90-degree rotations keep every transformed
/// rectangle axis-aligned while the rotated phone is scaled and centered in
/// the available panel.
#[derive(Clone, Copy)]
struct BodyTransform {
    center: Pos2,
    scale: f32,
    orientation: Orientation,
}

impl BodyTransform {
    fn new(available: Rect, orientation: Orientation) -> Self {
        let pad = 8.0;
        let (rot_w, rot_h) = orientation.dims_for(BODY_W as usize, BODY_H as usize);
        let aw = (available.width() - pad * 2.0).max(40.0);
        let ah = (available.height() - pad * 2.0).max(80.0);
        let scale = (aw / rot_w as f32).min(ah / rot_h as f32);
        Self {
            center: available.center(),
            scale,
            orientation,
        }
    }

    fn point(&self, x: f32, y: f32) -> Pos2 {
        let logical = Vec2::new(x - BODY_W * 0.5, y - BODY_H * 0.5);
        self.center + rotate_screen_vec(logical, self.orientation) * self.scale
    }

    fn vec(&self, v: Vec2) -> Vec2 {
        rotate_screen_vec(v, self.orientation) * self.scale
    }

    fn rect(&self, rect: [f32; 4]) -> Rect {
        let [x, y, w, h] = rect;
        let a = self.point(x, y);
        let b = self.point(x + w, y + h);
        Rect::from_min_max(
            Pos2::new(a.x.min(b.x), a.y.min(b.y)),
            Pos2::new(a.x.max(b.x), a.y.max(b.y)),
        )
    }

    fn down_unit(&self) -> Vec2 {
        rotate_screen_vec(Vec2::new(0.0, 1.0), self.orientation)
    }
}

/// Fit a `260x520` logical phone shell centered inside `available`.
pub fn fit_body_rect(available: Rect) -> Rect {
    BodyTransform::new(available, Orientation::Deg0).rect([0.0, 0.0, BODY_W, BODY_H])
}

/// Map a normalized point on the upright LCD source image (`x` right, `y`
/// down, both `0..=1`) into the UV space of the texture uploaded by
/// `EmulatorApp::refresh_texture`.
///
/// The UI pre-rotates that texture by `orientation` for body-off display.
/// Sampling it through this inverse mapping while drawing the physically
/// rotated body cancels the pre-rotation, keeping the LCD image upright with
/// the original (source) aspect ratio inside the rotated screen cutout.
fn lcd_uv_for_source_point(orientation: Orientation, x: f32, y: f32) -> Pos2 {
    let (u, v) = match orientation {
        Orientation::Deg0 => (x, y),
        Orientation::Deg90Cw => (1.0 - y, x),
        Orientation::Deg180 => (1.0 - x, 1.0 - y),
        Orientation::Deg270Cw => (y, 1.0 - x),
    };
    Pos2::new(u, v)
}

/// Build the LCD quad mesh: world/screen-space corners are always the upright
/// `img_rect`, while UVs counter-rotate the pre-rotated LCD texture.
fn lcd_texture_mesh(
    texture: TextureId,
    img_rect: Rect,
    orientation: Orientation,
    tint: Color32,
) -> egui::epaint::Mesh {
    let mut mesh = egui::epaint::Mesh::with_texture(texture);
    let corners = [
        (img_rect.left_top(), 0.0, 0.0),
        (img_rect.right_top(), 1.0, 0.0),
        (img_rect.right_bottom(), 1.0, 1.0),
        (img_rect.left_bottom(), 0.0, 1.0),
    ];
    for (pos, x, y) in corners {
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv: lcd_uv_for_source_point(orientation, x, y),
            color: tint,
        });
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    mesh
}

/// Draw the itel it2163 front shell + LCD texture and return virtual key states.
///
/// `orientation` physically rotates the complete body around its center. The
/// UI uploads `lcd_tex` pre-rotated by that orientation for body-off mode;
/// `lcd_aspect` here is the original source aspect ratio, and the mesh UVs
/// cancel the texture pre-rotation so the LCD stays upright in screen space
/// and fills the rotated cutout cleanly.
/// `active_codes` highlights buttons currently held via the keyboard so both
/// input paths give identical visual feedback.
pub fn show_body(
    ui: &mut egui::Ui,
    lcd_tex: TextureId,
    lcd_aspect: f32,
    overlay: &mut ShellOverlay,
    active_codes: &[u8],
    orientation: Orientation,
) -> BodyOutput {
    overlay.ensure_loaded(ui.ctx());

    let avail = ui.available_rect_before_wrap();
    let transform = BodyTransform::new(avail, orientation);
    let scale = transform.scale;
    let down_unit = transform.down_unit();
    let rot_deg = f32::from(orientation.quarters()) * 90.0;

    let p = |x: f32, y: f32| -> Pos2 { transform.point(x, y) };
    let lr = |x: f32, y: f32, w: f32, h: f32| -> Rect { transform.rect([x, y, w, h]) };
    let map_rect = |r: [f32; 4]| transform.rect(r);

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
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        states.push((down, resp.hovered()));
    }

    let painter = ui.painter();

    // ------------------------------------------------------------------
    // Layered candybar shell: soft drop shadow -> gunmetal chamfer rim ->
    // uniform matte polycarbonate chassis. Rim highlights are continuous
    // full-perimeter strokes (never half-height slabs or clipped arcs).
    // ------------------------------------------------------------------
    let shell = lr(10.0, 8.0, 240.0, 504.0);
    let shell_round = Rounding::same((30.0 * scale).max(2.0));
    painter.rect_filled(
        lr(7.5, 13.0, 245.0, 506.0),
        shell_round,
        Color32::from_black_alpha(38),
    );
    painter.rect_filled(
        lr(8.5, 11.0, 243.0, 505.0),
        shell_round,
        Color32::from_black_alpha(64),
    );
    painter.rect_filled(shell, shell_round, Color32::from_rgb(0x3D, 0x44, 0x4F));
    painter.rect_stroke(
        shell,
        shell_round,
        Stroke::new((1.2 * scale).max(0.6), Color32::from_rgb(0x6B, 0x74, 0x82)),
    );
    let inner_round = Rounding::same((27.5 * scale).max(2.0));
    let inner_shell = shell.shrink((2.2 * scale).max(1.0));
    painter.rect_filled(inner_shell, inner_round, Color32::from_rgb(0x1C, 0x20, 0x27));
    painter.rect_stroke(
        inner_shell,
        inner_round,
        Stroke::new((1.0 * scale).max(0.5), Color32::from_rgb(0x10, 0x12, 0x16)),
    );

    // Recessed earpiece slot with inner cavity + micro-grille dots.
    let slot_outer = lr(96.0, 22.0, 68.0, 10.0);
    let slot_round = Rounding::same((5.0 * scale).max(1.0));
    painter.rect_filled(slot_outer, slot_round, Color32::from_rgb(0x0A, 0x0C, 0x10));
    painter.rect_stroke(
        slot_outer,
        slot_round,
        Stroke::new((0.9 * scale).max(0.4), Color32::from_rgb(0x38, 0x3F, 0x4B)),
    );
    painter.rect_filled(
        lr(99.0, 24.0, 62.0, 6.0),
        Rounding::same((3.0 * scale).max(1.0)),
        Color32::from_rgb(0x03, 0x04, 0x06),
    );
    for i in 0..17 {
        let x = 101.5 + i as f32 * 3.55;
        painter.circle_filled(
            p(x, 27.0),
            (0.55 * scale).max(0.3),
            Color32::from_rgb(0x4A, 0x51, 0x5E),
        );
    }

    // Dark smoked-glass bezel with one continuous full-perimeter rim
    // highlight and tight screen recess.
    let bezel = transform.rect(SCREEN_BEZEL);
    let bezel_round = Rounding::same((11.0 * scale).max(1.5));
    painter.rect_filled(bezel, bezel_round, Color32::from_rgb(0x0C, 0x0E, 0x12));
    painter.rect_stroke(
        bezel,
        bezel_round,
        Stroke::new((1.0 * scale).max(0.5), Color32::from_rgb(0x2C, 0x32, 0x3D)),
    );

    let screen_rect = lr(SCREEN_X, SCREEN_Y, SCREEN_W, SCREEN_H);
    let recess = screen_rect.expand((1.7 * scale).max(0.8));
    let recess_round = Rounding::same((2.0 * scale).max(0.5));
    painter.rect_filled(recess, recess_round, Color32::from_rgb(0x03, 0x04, 0x06));
    painter.rect_stroke(
        recess,
        recess_round,
        Stroke::new((0.9 * scale).max(0.4), Color32::from_rgb(0x1B, 0x1F, 0x27)),
    );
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
    let lcd_mesh = lcd_texture_mesh(lcd_tex, img_rect, orientation, Color32::WHITE);
    painter.add(Shape::mesh(lcd_mesh));

    // ------------------------------------------------------------------
    // Sculpted navigation cluster: recessed well, brushed D-pad ring with
    // bevel segments, raised accented OK dome. Every element is anchored to
    // the exact same transformed `dpad_center`.
    // ------------------------------------------------------------------
    let dpad_center = p(DPAD_CX, DPAD_CY);
    let outer_r = DPAD_OUTER_R * scale;
    let ring_r = DPAD_RING_R * scale;
    let hole_r = DPAD_HOLE_R * scale;
    painter.circle_filled(dpad_center, outer_r, Color32::from_rgb(0x0C, 0x0F, 0x14));
    painter.circle_stroke(
        dpad_center,
        outer_r,
        Stroke::new((1.1 * scale).max(0.5), Color32::from_rgb(0x08, 0x0A, 0x0E)),
    );
    painter.circle_filled(dpad_center, ring_r, Color32::from_rgb(0x2B, 0x31, 0x3B));
    painter.circle_stroke(
        dpad_center,
        ring_r,
        Stroke::new((1.1 * scale).max(0.5), Color32::from_rgb(0x13, 0x16, 0x1C)),
    );
    painter.circle_filled(dpad_center, hole_r, Color32::from_rgb(0x1E, 0x22, 0x29));
    painter.circle_stroke(
        dpad_center,
        hole_r,
        Stroke::new((1.0 * scale).max(0.5), Color32::from_rgb(0x0F, 0x12, 0x17)),
    );
    // Soft top specular arcs and lower recess shadow mirror the glass keycaps.
    for (start_deg, end_deg, radius, color, width) in [
        (
            -165.0_f32,
            -25.0_f32,
            DPAD_RING_R - 2.0,
            Color32::from_white_alpha(42),
            1.5,
        ),
        (
            -145.0_f32,
            -55.0_f32,
            DPAD_RING_R - 5.1,
            Color32::from_white_alpha(20),
            1.1,
        ),
        (
            35.0_f32,
            145.0_f32,
            DPAD_RING_R - 2.2,
            Color32::from_black_alpha(92),
            2.0,
        ),
        (
            48.0_f32,
            132.0_f32,
            DPAD_RING_R - 4.8,
            Color32::from_black_alpha(58),
            1.4,
        ),
    ] {
        paint_arc(
            painter,
            dpad_center,
            radius * scale,
            start_deg + rot_deg,
            end_deg + rot_deg,
            Stroke::new((width * scale).max(0.5), color),
        );
    }
    // Diagonal bevel dividers separating the four D-pad directions.
    for deg in [45.0_f32, 135.0, 225.0, 315.0] {
        let a = (deg + rot_deg).to_radians();
        let dir = Vec2::new(a.cos(), a.sin());
        painter.line_segment(
            [
                dpad_center + dir * ((DPAD_HOLE_R - 0.2) * scale),
                dpad_center + dir * ((DPAD_RING_R - 0.6) * scale),
            ],
            Stroke::new((1.4 * scale).max(0.6), Color32::from_rgb(0x17, 0x1B, 0x22)),
        );
    }

    // ------------------------------------------------------------------
    // Buttons
    // ------------------------------------------------------------------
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
                let base_angle = match dir {
                    DpadDir::Up => -90.0_f32,
                    DpadDir::Right => 0.0_f32,
                    DpadDir::Down => 90.0_f32,
                    DpadDir::Left => 180.0_f32,
                };
                if active || hovered {
                    let alpha = if active { 118 } else { 26 };
                    let pts = dpad_sector_points(
                        dpad_center,
                        (DPAD_HOLE_R + 0.5) * scale,
                        (DPAD_RING_R - 0.8) * scale,
                        base_angle + rot_deg,
                    );
                    painter.add(Shape::convex_polygon(
                        pts,
                        Color32::from_rgba_unmultiplied(0x3B, 0x82, 0xF6, alpha),
                        Stroke::new(0.0_f32, Color32::TRANSPARENT),
                    ));
                }
                let color = if active {
                    Color32::from_rgb(0xE4, 0xEF, 0xFF)
                } else if hovered {
                    Color32::from_rgb(0xF2, 0xF5, 0xFA)
                } else {
                    Color32::from_rgb(0xC2, 0xCA, 0xD8)
                };
                let logical_dir = match dir {
                    DpadDir::Up => Vec2::new(0.0, -1.0),
                    DpadDir::Down => Vec2::new(0.0, 1.0),
                    DpadDir::Left => Vec2::new(-1.0, 0.0),
                    DpadDir::Right => Vec2::new(1.0, 0.0),
                };
                let press = if active {
                    transform.vec(Vec2::new(0.0, 1.0))
                } else {
                    Vec2::ZERO
                };
                let c = dpad_center + transform.vec(logical_dir) * DPAD_CHEVRON_R + press;
                let local: [(f32, f32); 3] = match dir {
                    DpadDir::Up => [(-5.4, 3.3), (0.0, -3.3), (5.4, 3.3)],
                    DpadDir::Down => [(-5.4, -3.3), (0.0, 3.3), (5.4, -3.3)],
                    DpadDir::Left => [(3.3, -5.4), (-3.3, 0.0), (3.3, 5.4)],
                    DpadDir::Right => [(-3.3, -5.4), (3.3, 0.0), (-3.3, 5.4)],
                };
                let pts: Vec<Pos2> = local
                    .iter()
                    .map(|&(x, y)| c + transform.vec(Vec2::new(x, y)))
                    .collect();
                painter.add(Shape::line(
                    pts,
                    Stroke::new((1.9 * scale).max(0.9), color),
                ));
            }
            KeyStyle::Center => {
                let center = dpad_center + if active { down_unit * scale } else { Vec2::ZERO };
                let radius = DPAD_CENTER_R * scale;
                painter.circle_filled(
                    center + transform.vec(Vec2::new(0.0, 1.8)),
                    radius,
                    Color32::from_black_alpha(150),
                );
                let (fill, stroke, text_color) = if active {
                    (
                        Color32::from_rgb(0x3B, 0x82, 0xF6),
                        Color32::from_rgb(0xA8, 0xCB, 0xFF),
                        Color32::WHITE,
                    )
                } else if hovered {
                    (
                        Color32::from_rgb(0x38, 0x65, 0xAD),
                        Color32::from_rgb(0x7E, 0xB4, 0xFF),
                        Color32::WHITE,
                    )
                } else {
                    (
                        Color32::from_rgb(0x2C, 0x4E, 0x86),
                        Color32::from_rgb(0x4C, 0x8D, 0xEF),
                        Color32::from_rgb(0xF4, 0xF8, 0xFF),
                    )
                };
                if active {
                    painter.circle_filled(
                        center,
                        radius + 2.6 * scale,
                        Color32::from_rgba_unmultiplied(0x3B, 0x82, 0xF6, 54),
                    );
                }
                painter.circle_filled(center, radius, fill);
                painter.circle_stroke(
                    center,
                    radius,
                    Stroke::new((1.2 * scale).max(0.55), Color32::from_rgb(0x08, 0x0A, 0x0F)),
                );
                painter.circle_stroke(
                    center,
                    radius - (1.5 * scale),
                    Stroke::new(
                        (0.9 * scale).max(0.45),
                        with_alpha(stroke, if active { 150 } else { 110 }),
                    ),
                );
                // Soft top specular arc + bottom inner recess shadow on the dome.
                paint_arc(
                    painter,
                    center,
                    radius - (3.0 * scale),
                    -160.0 + rot_deg,
                    -22.0 + rot_deg,
                    Stroke::new(
                        (2.0 * scale).max(0.8),
                        Color32::from_white_alpha(if active { 48 } else { 92 }),
                    ),
                );
                paint_arc(
                    painter,
                    center,
                    radius - (6.0 * scale),
                    -142.0 + rot_deg,
                    -48.0 + rot_deg,
                    Stroke::new(
                        (1.1 * scale).max(0.5),
                        Color32::from_white_alpha(if active { 18 } else { 34 }),
                    ),
                );
                paint_arc(
                    painter,
                    center,
                    radius - (2.4 * scale),
                    34.0 + rot_deg,
                    146.0 + rot_deg,
                    Stroke::new(
                        (2.2 * scale).max(0.85),
                        Color32::from_black_alpha(if active { 78 } else { 68 }),
                    ),
                );
                let galley = painter.layout_no_wrap(
                    def.label.to_owned(),
                    FontId::proportional(label_size),
                    text_color,
                );
                let text_pos = Pos2::new(
                    center.x - galley.size().x * 0.5,
                    center.y - galley.size().y * 0.5,
                );
                painter.galley(text_pos, galley, text_color);
            }
            KeyStyle::Soft | KeyStyle::Call | KeyStyle::End | KeyStyle::Num => {
                let rounding = if def.style == KeyStyle::Num {
                    (7.5 * scale).max(1.0)
                } else {
                    (9.0 * scale).max(1.0)
                };
                let accent = match def.style {
                    KeyStyle::Call => Some(Color32::from_rgb(0x2B, 0xBF, 0x6A)),
                    KeyStyle::End => Some(Color32::from_rgb(0xD2, 0x56, 0x4E)),
                    KeyStyle::Soft | KeyStyle::Num => Some(theme::PRIMARY),
                    _ => None,
                };
                // Subtle lighting falloff down the numeric keypad so the
                // bottom row carries slightly richer contrast.
                let row_depth = if def.style == KeyStyle::Num {
                    ((def.rect[1] - KEYPAD_TOP) / (475.0 - KEYPAD_TOP)).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let (base_fill, hover_fill, active_fill, border) = match def.style {
                    KeyStyle::Soft => (
                        Color32::from_rgb(0x24, 0x29, 0x33),
                        Color32::from_rgb(0x2F, 0x35, 0x41),
                        Color32::from_rgb(0x1C, 0x27, 0x37),
                        Color32::from_rgb(0x3A, 0x41, 0x4D),
                    ),
                    KeyStyle::Call | KeyStyle::End => (
                        Color32::from_rgb(0x23, 0x28, 0x31),
                        Color32::from_rgb(0x2C, 0x32, 0x3E),
                        Color32::from_rgb(0x1A, 0x22, 0x2D),
                        Color32::from_rgb(0x3A, 0x41, 0x4D),
                    ),
                    KeyStyle::Num => (
                        Color32::from_rgb(0x2A, 0x30, 0x3A),
                        Color32::from_rgb(0x35, 0x3C, 0x49),
                        Color32::from_rgb(0x1D, 0x27, 0x36),
                        Color32::from_rgb(0x3A, 0x42, 0x4E),
                    ),
                    _ => unreachable!(),
                };
                let base_fill = scale_rgb(base_fill, 1.0 - row_depth * 0.09);
                let hover_fill = scale_rgb(hover_fill, 1.0 - row_depth * 0.075);
                let active_fill = scale_rgb(active_fill, 1.0 - row_depth * 0.065);
                let key_rect = paint_keycap(
                    painter,
                    rect,
                    rounding,
                    scale,
                    active,
                    hovered,
                    base_fill,
                    hover_fill,
                    active_fill,
                    border,
                    accent,
                    down_unit,
                );
                match def.style {
                    KeyStyle::Soft => {
                        let color = if active {
                            Color32::from_rgb(0xE2, 0xEE, 0xFF)
                        } else if hovered {
                            Color32::from_rgb(0xF1, 0xF4, 0xF9)
                        } else {
                            Color32::from_rgb(0xD9, 0xDE, 0xE8)
                        };
                        paint_fitted_centered_text(
                            painter,
                            key_rect,
                            def.label,
                            label_size,
                            color,
                            scale,
                        );
                    }
                    KeyStyle::Call | KeyStyle::End => {
                        let is_call = def.style == KeyStyle::Call;
                        let accent = if is_call {
                            if active {
                                Color32::from_rgb(0x6C, 0xF0, 0xA4)
                            } else if hovered {
                                Color32::from_rgb(0x3D, 0xDC, 0x82)
                            } else {
                                Color32::from_rgb(0x2F, 0xCB, 0x72)
                            }
                        } else if active {
                            Color32::from_rgb(0xFF, 0x9B, 0x93)
                        } else if hovered {
                            Color32::from_rgb(0xF0, 0x77, 0x6E)
                        } else {
                            Color32::from_rgb(0xDE, 0x60, 0x58)
                        };
                        let icon_center =
                            key_rect.center() + Vec2::new(0.0, -2.6 * scale);
                        paint_handset(painter, icon_center, scale, accent);
                        let bar = Rect::from_center_size(
                            key_rect.center() + Vec2::new(0.0, 8.2 * scale),
                            Vec2::new(15.0 * scale, 1.8 * scale),
                        );
                        painter.rect_filled(
                            bar,
                            Rounding::same((0.9 * scale).max(0.4)),
                            accent.gamma_multiply(if active { 1.0 } else { 0.85 }),
                        );
                    }
                    KeyStyle::Num => {
                        let digit_color = if active {
                            Color32::from_rgb(0xDC, 0xEA, 0xFF)
                        } else if hovered {
                            Color32::from_rgb(0xFF, 0xFF, 0xFF)
                        } else {
                            Color32::from_rgb(0xEE, 0xF1, 0xF7)
                        };
                        let digit_color = scale_rgb(digit_color, 1.0 + row_depth * 0.04);
                        let sub_color = if active {
                            Color32::from_rgb(0xA9, 0xC5, 0xF0)
                        } else if hovered {
                            Color32::from_rgb(0xA7, 0xB2, 0xC4)
                        } else {
                            Color32::from_rgb(0x8A, 0x94, 0xA6)
                        };
                        let cx = key_rect.center().x;
                        painter.text(
                            Pos2::new(cx, key_rect.center().y - 3.2 * scale),
                            Align2::CENTER_CENTER,
                            def.label,
                            FontId::proportional(label_size),
                            digit_color,
                        );
                        let sub_y = key_rect.center().y + 8.0 * scale;
                        if let Some(sub) = t9_label(def.id) {
                            painter.text(
                                Pos2::new(cx, sub_y),
                                Align2::CENTER_CENTER,
                                sub,
                                FontId::monospace((6.4 * scale).max(4.5)),
                                sub_color,
                            );
                        } else if def.id == "0" {
                            // Custom open-box space glyph (␣) so it renders
                            // crisply without relying on optional font glyphs.
                            let c = Pos2::new(cx, sub_y);
                            let w = 2.4 * scale;
                            let h = 1.7 * scale;
                            let stroke = Stroke::new((1.0 * scale).max(0.45), sub_color);
                            painter.line_segment(
                                [c + Vec2::new(-w, -h), c + Vec2::new(-w, h)],
                                stroke,
                            );
                            painter.line_segment(
                                [c + Vec2::new(-w, h), c + Vec2::new(w, h)],
                                stroke,
                            );
                            painter.line_segment(
                                [c + Vec2::new(w, h), c + Vec2::new(w, -h)],
                                stroke,
                            );
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    // External shell artwork overlays the procedural chassis; its transparent
    // screen cutout reveals the live LCD already painted above. The artwork is
    // mapped through the same logical-to-screen transform as the body.
    if let Some(tex) = overlay.texture_id() {
        paint_overlay_texture(painter, tex, &transform, Color32::WHITE);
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

/// Paint an upright legend centered in `rect`, shrinking it uniformly when the
/// rotated keycap is too narrow/tight so no glyph spills past the border.
fn paint_fitted_centered_text(
    painter: &egui::Painter,
    rect: Rect,
    text: &str,
    desired_size: f32,
    color: Color32,
    scale: f32,
) {
    let pad_x = (4.0 * scale).max(1.0);
    let pad_y = (2.0 * scale).max(1.0);
    let max_w = (rect.width() - pad_x * 2.0).max(1.0);
    let max_h = (rect.height() - pad_y * 2.0).max(1.0);
    let mut size = desired_size;
    let mut galley = painter.layout_no_wrap(text.to_owned(), FontId::proportional(size), color);
    let fit = (max_w / galley.size().x.max(0.01))
        .min(max_h / galley.size().y.max(0.01))
        .min(1.0);
    if fit < 1.0 {
        size = (size * fit).max(1.0);
        galley = painter.layout_no_wrap(text.to_owned(), FontId::proportional(size), color);
    }
    let pos = Pos2::new(
        rect.center().x - galley.size().x * 0.5,
        rect.center().y - galley.size().y * 0.5,
    );
    painter.galley(pos, galley, color);
}

/// Scale opaque RGB channels while preserving alpha.
fn scale_rgb(color: Color32, factor: f32) -> Color32 {
    let factor = factor.max(0.0);
    Color32::from_rgba_unmultiplied(
        (color.r() as f32 * factor).round().clamp(0.0, 255.0) as u8,
        (color.g() as f32 * factor).round().clamp(0.0, 255.0) as u8,
        (color.b() as f32 * factor).round().clamp(0.0, 255.0) as u8,
        color.a(),
    )
}

fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

fn lerp_premultiplied(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 {
        (x as f32 + (y as f32 - x as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_premultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// Paint a soft vertical alpha gradient clipped to an inset rounded rectangle
/// in the keycap's local frame. `down_unit` is the transformed local +Y axis,
/// so lighting rotates with the physical body exactly like the key geometry.
#[allow(clippy::too_many_arguments)]
fn paint_local_vertical_gradient(
    painter: &egui::Painter,
    rect: Rect,
    down_unit: Vec2,
    inset: f32,
    corner_radius: f32,
    y_start_frac: f32,
    y_end_frac: f32,
    start_color: Color32,
    end_color: Color32,
) {
    let right_unit = Vec2::new(down_unit.y, -down_unit.x);
    let center = rect.center();
    let local_w = (rect.width() * right_unit.x.abs() + rect.height() * right_unit.y.abs()).max(1.0);
    let local_h = (rect.width() * down_unit.x.abs() + rect.height() * down_unit.y.abs()).max(1.0);
    let w = (local_w - 2.0 * inset).max(0.0);
    let h = (local_h - 2.0 * inset).max(0.0);
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let radius = (corner_radius - inset).clamp(0.0, w * 0.5).min(h * 0.5);
    const ROWS: usize = 12;
    let mut mesh = egui::epaint::Mesh::default();
    for i in 0..=ROWS {
        let t = i as f32 / ROWS as f32;
        let y_frac = (y_start_frac + (y_end_frac - y_start_frac) * t).clamp(0.0, 1.0);
        let y_from_top = y_frac * h;
        let corner_d = (h - y_from_top).min(y_from_top);
        let side_inset = if radius > 0.0 && corner_d < radius {
            let d = radius - corner_d;
            radius - (radius * radius - d * d).max(0.0).sqrt()
        } else {
            0.0
        };
        let half_w = (w * 0.5 - side_inset).max(0.0);
        let local_y = -h * 0.5 + y_from_top;
        let base = center + down_unit * local_y;
        let left = base - right_unit * half_w;
        let right = base + right_unit * half_w;
        let color = lerp_premultiplied(start_color, end_color, t);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: left,
            uv: Pos2::ZERO,
            color,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: right,
            uv: Pos2::ZERO,
            color,
        });
    }
    for i in 0..ROWS {
        let row = (i * 2) as u32;
        let next = row + 2;
        mesh.indices
            .extend_from_slice(&[row, row + 1, next + 1, row, next + 1, next]);
    }
    painter.add(Shape::mesh(mesh));
}

fn paint_overlay_texture(
    painter: &egui::Painter,
    texture: TextureId,
    transform: &BodyTransform,
    tint: Color32,
) {
    let mut mesh = egui::epaint::Mesh::with_texture(texture);
    let corners = [
        (0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32),
        (BODY_W, 0.0, 1.0, 0.0),
        (BODY_W, BODY_H, 1.0, 1.0),
        (0.0, BODY_H, 0.0, 1.0),
    ];
    for (x, y, u, v) in corners {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: transform.point(x, y),
            uv: Pos2::new(u, v),
            color: tint,
        });
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(Shape::mesh(mesh));
}

#[allow(clippy::too_many_arguments)]
fn paint_keycap(
    painter: &egui::Painter,
    rect: Rect,
    rounding: f32,
    scale: f32,
    active: bool,
    hovered: bool,
    base_fill: Color32,
    hover_fill: Color32,
    active_fill: Color32,
    border: Color32,
    accent: Option<Color32>,
    down_unit: Vec2,
) -> Rect {
    let depth = (2.2 * scale).max(1.0);
    let base_rect = rect.translate(down_unit * depth);
    painter.rect_filled(
        base_rect,
        Rounding::same(rounding),
        Color32::from_rgb(0x08, 0x0A, 0x0E),
    );
    let press = if active {
        down_unit * (1.25 * scale)
    } else {
        Vec2::ZERO
    };
    let key_rect = rect.translate(press);
    let fill = if active {
        scale_rgb(active_fill, 0.92)
    } else if hovered {
        hover_fill
    } else {
        base_fill
    };
    let round = Rounding::same(rounding);
    painter.rect_filled(key_rect, round, fill);

    // Soft translucent top sheen fading into the key face.
    let inner_inset = (0.8 * scale).max(0.4);
    let spec_alpha = if active {
        14
    } else if hovered {
        48
    } else {
        38
    };
    paint_local_vertical_gradient(
        painter,
        key_rect,
        down_unit,
        inner_inset,
        rounding,
        0.0,
        0.58,
        Color32::from_white_alpha(spec_alpha),
        Color32::from_white_alpha(0),
    );

    // Soft inner bottom recess shadow / darker lower bevel.
    let recess_alpha = if active {
        82
    } else if hovered {
        50
    } else {
        60
    };
    paint_local_vertical_gradient(
        painter,
        key_rect,
        down_unit,
        inner_inset,
        rounding,
        0.40,
        1.0,
        Color32::from_black_alpha(0),
        Color32::from_black_alpha(recess_alpha),
    );

    // Subtle dark outer groove instead of a flat light perimeter stroke.
    let groove = scale_rgb(
        border,
        if active {
            0.26
        } else if hovered {
            0.52
        } else {
            0.35
        },
    );
    painter.rect_stroke(
        key_rect,
        round,
        Stroke::new((1.15 * scale).max(0.55), groove),
    );
    if active {
        let glow = accent.unwrap_or(theme::PRIMARY);
        let inset = (1.5 * scale).max(0.8);
        painter.rect_stroke(
            key_rect.shrink(inset),
            Rounding::same((rounding - inset).max(1.0)),
            Stroke::new(
                (1.0 * scale).max(0.5),
                Color32::from_rgba_unmultiplied(glow.r(), glow.g(), glow.b(), 125),
            ),
        );
    }
    key_rect
}

fn paint_handset(painter: &egui::Painter, center: Pos2, scale: f32, color: Color32) {
    let mut pts = Vec::with_capacity(9);
    for i in 0..=8 {
        let t = i as f32 / 8.0;
        let angle = std::f32::consts::PI * (1.0 - t);
        pts.push(center + Vec2::new(angle.cos() * 4.2 * scale, -angle.sin() * 2.5 * scale + 0.7 * scale));
    }
    painter.add(Shape::line(
        pts,
        Stroke::new((1.9 * scale).max(0.8), color),
    ));
    for dx in [-4.0_f32, 4.0] {
        let end = Rect::from_center_size(
            center + Vec2::new(dx * scale, 1.9 * scale),
            Vec2::new(2.5 * scale, 3.0 * scale),
        );
        painter.rect_filled(end, Rounding::same((0.9 * scale).max(0.4)), color);
    }
}

fn paint_arc(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    start_deg: f32,
    end_deg: f32,
    stroke: Stroke,
) {
    let steps = 20;
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let a = (start_deg + (end_deg - start_deg) * t).to_radians();
        pts.push(center + Vec2::new(a.cos(), a.sin()) * radius);
    }
    painter.add(Shape::line(pts, stroke));
}

fn dpad_sector_points(
    center: Pos2,
    r_in: f32,
    r_out: f32,
    angle_deg: f32,
) -> Vec<Pos2> {
    let half = 38.0_f32.to_radians();
    let a0 = angle_deg.to_radians() - half;
    let a1 = angle_deg.to_radians() + half;
    let steps = 8;
    let mut pts = Vec::with_capacity((steps + 1) * 2);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let a = a0 + (a1 - a0) * t;
        pts.push(center + Vec2::new(a.cos() * r_out, a.sin() * r_out));
    }
    for i in (0..=steps).rev() {
        let t = i as f32 / steps as f32;
        let a = a0 + (a1 - a0) * t;
        pts.push(center + Vec2::new(a.cos() * r_in, a.sin() * r_in));
    }
    pts
}

fn t9_label(id: &str) -> Option<&'static str> {
    match id {
        "1" => Some("+"),
        "2" => Some("ABC"),
        "3" => Some("DEF"),
        "4" => Some("GHI"),
        "5" => Some("JKL"),
        "6" => Some("MNO"),
        "7" => Some("PQRS"),
        "8" => Some("TUV"),
        "9" => Some("WXYZ"),
        "star" => Some("⇧"),
        _ => None,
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
                        Orientation::Deg0,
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

    #[test]
    fn lcd_mesh_uvs_keep_source_upright_for_all_orientations() {
        use crate::ui::rotate_rgba_dims;

        let orientations = [
            Orientation::Deg0,
            Orientation::Deg90Cw,
            Orientation::Deg180,
            Orientation::Deg270Cw,
        ];
        let src_w = 3usize;
        let src_h = 2usize;
        // Tag each source pixel by its row-major index + 1.
        let mut src = Vec::with_capacity(src_w * src_h * 4);
        for i in 0..(src_w * src_h) {
            src.extend_from_slice(&[(i + 1) as u8, 0, 0, 0xFF]);
        }
        let img_rect = Rect::from_min_size(Pos2::new(20.0, 30.0), Vec2::new(180.0, 120.0));

        for orientation in orientations {
            let mut rotated = Vec::new();
            let (tw, th) = rotate_rgba_dims(&src, src_w, src_h, &mut rotated, orientation);
            let mesh =
                lcd_texture_mesh(TextureId::Managed(0), img_rect, orientation, Color32::WHITE);

            // World/screen-space quad corners remain upright and axis-aligned.
            assert_eq!(mesh.vertices[0].pos, img_rect.left_top(), "{orientation:?}");
            assert_eq!(mesh.vertices[1].pos, img_rect.right_top(), "{orientation:?}");
            assert_eq!(mesh.vertices[2].pos, img_rect.right_bottom(), "{orientation:?}");
            assert_eq!(mesh.vertices[3].pos, img_rect.left_bottom(), "{orientation:?}");

            // UVs at world TL/TR/BR/BL point at where the source pixels landed
            // in the pre-rotated texture, so sampling the mesh restores the
            // source image upright (TL at world TL, bottom edge at world bottom).
            let expected_uvs = match orientation {
                Orientation::Deg0 => [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)],
                Orientation::Deg90Cw => [(1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 0.0)],
                Orientation::Deg180 => [(1.0, 1.0), (0.0, 1.0), (0.0, 0.0), (1.0, 0.0)],
                Orientation::Deg270Cw => [(0.0, 1.0), (0.0, 0.0), (1.0, 0.0), (1.0, 1.0)],
            };
            for (i, &(eu, ev)) in expected_uvs.iter().enumerate() {
                let uv = mesh.vertices[i].uv;
                assert!(
                    (uv.x - eu).abs() < 1e-6 && (uv.y - ev).abs() < 1e-6,
                    "{orientation:?} vertex {i}: got {uv:?}, expected ({eu}, {ev})"
                );
            }

            // Sample every source pixel center through the mapping used by the
            // mesh and verify it lands on the matching rotated texture pixel.
            for sy in 0..src_h {
                for sx in 0..src_w {
                    let u = (sx as f32 + 0.5) / src_w as f32;
                    let v = (sy as f32 + 0.5) / src_h as f32;
                    let uv = lcd_uv_for_source_point(orientation, u, v);
                    let tx = ((uv.x * tw as f32).floor() as usize).min(tw - 1);
                    let ty = ((uv.y * th as f32).floor() as usize).min(th - 1);
                    let got = rotated[(ty * tw + tx) * 4];
                    let want = (sy * src_w + sx + 1) as u8;
                    assert_eq!(
                        got, want,
                        "{orientation:?}: source ({sx},{sy}) sampled wrong rotated pixel"
                    );
                }
            }
        }
    }

    #[test]
    fn rotated_body_hitboxes_follow_shared_transform() {
        for orientation in [
            Orientation::Deg0,
            Orientation::Deg90Cw,
            Orientation::Deg180,
            Orientation::Deg270Cw,
        ] {
            let ctx = egui::Context::default();
            let mut overlay = ShellOverlay::new();
            overlay.checked = true;
            overlay.last_scan = Instant::now();

            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0));
            let avail_slot = std::rc::Rc::new(std::cell::Cell::new(Rect::NOTHING));
            let clicked_slot = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));

            let mut run_frame = |events: Vec<Event>| {
                let avail_slot = avail_slot.clone();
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
                            orientation,
                        );
                        *clicked_slot.borrow_mut() = out.clicked;
                    });
                });
            };

            run_frame(Vec::new());
            let avail = avail_slot.get();
            let transform = BodyTransform::new(avail, orientation);
            let body_rect = transform.rect([0.0, 0.0, BODY_W, BODY_H]);
            assert!(avail.contains_rect(body_rect), "{orientation:?}: {body_rect:?} not in {avail:?}");
            match orientation {
                Orientation::Deg0 | Orientation::Deg180 => {
                    assert!(body_rect.height() > body_rect.width());
                }
                Orientation::Deg90Cw | Orientation::Deg270Cw => {
                    assert!(body_rect.width() > body_rect.height());
                }
            }

            let digit5 = transform.point(130.0, 426.0);
            assert!(avail.contains(digit5));
            run_frame(vec![Event::PointerMoved(digit5)]);
            run_frame(vec![pointer_button(digit5, true), pointer_button(digit5, false)]);
            assert_eq!(*clicked_slot.borrow(), vec![key_code::DIGIT_5], "{orientation:?}");
        }
    }
}
