//! The brush studio: a panel of the plugin's own showing a brush's settings a page at a time. The
//! app opens it in place of its own studio for a brush this plugin's engine made (the card's action
//! `studio`); each change is written into the brush's code bytes and back to the brush
//! (`brush.set_data`), drawing from the next stroke on.
//!
//! Its last page holds the brush's pictures and sharing: the person attaches their own pictures for
//! the pattern, texture and blur shape the code names only by digest (each checked against it), and
//! saves the brush as a QR code picture into a folder they pick (once; kept for the next).

use procraft_plugin::serde_json::{Value, json};

use crate::brush::{Brush, data_of, load};
use crate::format::{SETTINGS, switch};

/// The pages: a title, and its settings by key with their labels; a key starting with `!` is a
/// switch (`!a` of switches A, `!b` of B, then its bit).
const PAGES: &[(&str, &[(&str, &str)])] = &[
    (
        "Basics",
        &[
            ("thickness", "Thickness (px)"),
            ("opacity", "Opacity"),
            ("spacing", "Spacing"),
            ("angle", "Angle"),
            ("pattern_opacity", "Stamp opacity"),
            ("!a27", "Constant opacity"),
        ],
    ),
    (
        "Ends",
        &[
            ("start_thickness", "Start thickness"),
            ("end_thickness", "End thickness"),
            ("start_opacity", "Start opacity"),
            ("end_opacity", "End opacity"),
            ("start_duration", "Start duration"),
            ("end_duration", "End duration"),
            ("start_blur", "Start blur"),
            ("middle_blur", "Middle blur"),
            ("end_blur", "End blur"),
        ],
    ),
    (
        "Pressure and speed",
        &[
            ("pressure_thickness", "Pressure: thickness"),
            ("pressure_opacity", "Pressure: opacity"),
            ("pressure_blur", "Pressure: blur"),
            ("speed_thickness", "Speed: thickness"),
            ("speed_opacity", "Speed: opacity"),
            ("speed_blur", "Speed: blur"),
        ],
    ),
    (
        "Jitter",
        &[
            ("jitter_position", "Position"),
            ("jitter_thickness", "Thickness"),
            ("jitter_opacity", "Opacity"),
            ("jitter_spacing", "Spacing"),
            ("jitter_angle", "Angle"),
            ("jitter_hue", "Hue"),
            ("jitter_saturation", "Saturation"),
            ("jitter_brightness", "Brightness"),
        ],
    ),
    (
        "Particles",
        &[
            ("!a16", "Scatter"),
            ("particle_size", "Particle size"),
            ("particle_density", "Particle density"),
            ("particle_deviation", "Particle deviation"),
        ],
    ),
    (
        "Type",
        &[
            ("colour_mix", "Watercolor: colour mix"),
            ("wetness", "Watercolor: wetness"),
            ("dragging", "Watercolor: dragging"),
            ("shadow_size", "Double: outline size"),
            ("shadow_distance", "Double: outline distance"),
            ("shadow_angle", "Double: outline angle"),
        ],
    ),
    (
        "Pictures and sharing",
        &[
            ("texture_opacity", "Texture opacity"),
            ("texture_scale", "Texture scale"),
            ("texture_angle", "Texture angle"),
            ("texture_lower_limit", "Texture lower limit"),
        ],
    ),
];

/// The page with the pictures and sharing rows.
const PICTURES_PAGE: usize = PAGES.len() - 1;
/// What each picture is, as its rows name it; the texture's.
const PICTURE_NAMES: [&str; 3] = ["Pattern", "Texture", "Blur shape"];
const TEXTURE: usize = 1;

const KINDS: [&str; 3] = ["Mono", "Watercolor", "Double"];

/// The blend modes a brush can lay its strokes with, by the number its code keeps, in groups (a
/// panel's choice holds eight at most).
const BLEND_GROUPS: &[(&str, &[(u16, &str)])] = &[
    ("Normal", &[(0, "Normal"), (11, "Behind"), (6, "Eraser")]),
    ("Darken", &[(2, "Multiply"), (13, "Darken"), (14, "Color burn"), (15, "Linear burn"), (16, "Darker color")]),
    (
        "Lighten",
        &[(9, "Screen"), (17, "Lighten"), (18, "Color dodge"), (19, "Linear dodge"), (1, "Add"), (20, "Lighter color")],
    ),
    (
        "Contrast",
        &[
            (5, "Overlay"),
            (21, "Soft light"),
            (22, "Hard light"),
            (42, "Vivid light"),
            (24, "Linear light"),
            (25, "Pin light"),
            (43, "Hard mix"),
        ],
    ),
    ("Difference", &[(27, "Difference"), (28, "Exclusion"), (7, "Subtract"), (29, "Divide")]),
    ("Color", &[(39, "Hue"), (40, "Saturation"), (41, "Color"), (37, "Luminosity")]),
];
/// What the blend choice shows for a mode in none of [`BLEND_GROUPS`], kept as it came.
const OTHER_BLEND: &str = "As it came";

/// Where blend mode `blend` is in [`BLEND_GROUPS`]: its group and its place there.
fn blend_place(blend: u16) -> Option<(usize, usize)> {
    BLEND_GROUPS.iter().enumerate().find_map(|(g, (_, modes))| Some((g, modes.iter().position(|m| m.0 == blend)?)))
}

/// What a row does when touched.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Does {
    Nothing,
    Page,
    Kind,
    BlendGroup,
    Blend(usize),
    Setting(&'static str),
    Switch(bool, u32),
    Which,
    Picture(usize),
    Invert(usize),
    Export,
    Folder,
    Reset,
}

#[derive(Default)]
pub struct Studio {
    brush: Option<Brush>,
    original: Option<Vec<u8>>,
    page: usize,
    /// Which picture the pictures page is about.
    picture: usize,
    rows: Vec<Does>,
    /// The file pick asked for a picture, by its request, and which picture.
    picking: Option<(u64, usize)>,
    /// The folder pick asked for, by its request, and whether a picture waits to be saved there.
    picking_folder: Option<(u64, bool)>,
}

/// The storage key of the folder QR code pictures are saved in (its handle).
const FOLDER_KEY: &str = "qr_folder";

impl Studio {
    pub fn open(&mut self) {
        let data = procraft_plugin::call("brush.data", &Value::Null)
            .ok()
            .and_then(|a| procraft_plugin::base64::decode(a.get("data")?.as_str()?));
        self.brush = data.as_deref().and_then(load);
        self.original = data;
        self.page = 0;
        self.show();
    }

    fn save(&self) {
        if let Some(b) = &self.brush {
            let data = data_of(&b.ibis, &b.pictures);
            let _ = procraft_plugin::call("brush.set_data", &json!({ "data": procraft_plugin::base64::encode(&data) }));
        }
    }

    fn show(&mut self) {
        let (rows, does) = self.panel();
        self.rows = does;
        let shown = json!({ "id": "studio", "title": "ibisPaint brush studio", "rows": rows });
        let _ = procraft_plugin::call("ui.show_panel", &shown);
    }

    /// The panel's rows, and what each does.
    fn panel(&self) -> (Vec<Value>, Vec<Does>) {
        let Some(b) = &self.brush else {
            let text = "Pick a brush that came from a brush QR code picture, then open its studio.";
            return (vec![json!({ "type": "text", "text": text })], vec![Does::Nothing]);
        };
        let mut rows = Vec::new();
        let mut does = Vec::new();
        let names: Vec<&str> = PAGES.iter().map(|p| p.0).collect();
        rows.push(json!({ "type": "choice", "label": "Page", "options": names, "chosen": self.page }));
        does.push(Does::Page);
        if self.page == 0 {
            let kind = match b.ibis.kind() {
                crate::format::Kind::Water => 1,
                crate::format::Kind::Double => 2,
                _ => 0,
            };
            rows.push(json!({ "type": "choice", "label": "Type", "options": KINDS, "chosen": kind }));
            does.push(Does::Kind);
            let mut groups: Vec<&str> = BLEND_GROUPS.iter().map(|g| g.0).collect();
            match blend_place(b.ibis.blend()) {
                Some((g, m)) => {
                    rows.push(json!({ "type": "choice", "label": "Blend modes", "options": groups, "chosen": g }));
                    does.push(Does::BlendGroup);
                    let modes: Vec<&str> = BLEND_GROUPS[g].1.iter().map(|m| m.1).collect();
                    rows.push(json!({ "type": "choice", "label": "Blend mode", "options": modes, "chosen": m }));
                    does.push(Does::Blend(g));
                }
                None => {
                    groups.push(OTHER_BLEND);
                    let chosen = groups.len() - 1;
                    rows.push(json!({ "type": "choice", "label": "Blend modes", "options": groups, "chosen": chosen }));
                    does.push(Does::BlendGroup);
                }
            }
        }
        if self.page == PICTURES_PAGE {
            rows.push(
                json!({ "type": "choice", "label": "Picture", "options": PICTURE_NAMES, "chosen": self.picture }),
            );
            does.push(Does::Which);
            let k = self.picture;
            let label = picture_label(PICTURE_NAMES[k], b.ibis.pictures()[k], b.pictures[k].as_ref());
            rows.push(json!({ "type": "button", "label": label }));
            does.push(Does::Picture(k));
            if let Some(m) = &b.pictures[k] {
                let on = if k == TEXTURE { b.ibis.switches() & switch::TEXTURE_INVERT != 0 } else { m.inverted };
                rows.push(json!({ "type": "switch", "label": "Invert", "on": on }));
                does.push(Does::Invert(k));
                let shown = if k == TEXTURE { crate::brush::texture_mask(&b.ibis, m) } else { m.clone() };
                rows.push(json!({ "type": "text", "text": preview(&shown) }));
                does.push(Does::Nothing);
            }
        }
        let texture_rows = self.page != PICTURES_PAGE || self.picture == TEXTURE;
        for &(key, label) in PAGES[self.page.min(PAGES.len() - 1)].1.iter().filter(|_| texture_rows) {
            if let Some(bit) = key.strip_prefix('!') {
                let (second, n) = (bit.starts_with('b'), bit[1..].parse::<u32>().unwrap_or(0));
                let word = if second { b.ibis.switches_b() } else { b.ibis.switches() };
                rows.push(json!({ "type": "switch", "label": label, "on": word & (1 << n) != 0 }));
                does.push(Does::Switch(second, 1 << n));
                continue;
            }
            let Some(s) = SETTINGS.iter().find(|s| s.key == key) else { continue };
            let (least, most) = match key {
                "thickness" => (s.least, b.ibis.get("max_thickness").max(1.0)),
                "jitter_position" => (0.0, 5.0),
                "particle_size" | "shadow_size" | "shadow_distance" => (0.0, 2.0),
                "particle_density" => (1.0, 50.0),
                _ => (s.least, s.most),
            };
            let step = if most - least > 20.0 { 1.0 } else { 0.01 };
            rows.push(json!({
                "type": "slider", "label": label, "least": least, "most": most, "step": step,
                "value": b.ibis.get(key).clamp(least, most), "unit": ""
            }));
            does.push(Does::Setting(s.key));
        }
        if self.page == PICTURES_PAGE {
            rows.push(json!({ "type": "button", "label": "Save as a QR code picture" }));
            does.push(Does::Export);
            if let Some((_, label)) = export_folder() {
                let words: String = format!("QR pictures go to {label}").chars().take(40).collect();
                rows.push(json!({ "type": "button", "label": words }));
                does.push(Does::Folder);
            }
        }
        rows.push(json!({ "type": "button", "label": "Reset" }));
        does.push(Does::Reset);
        (rows, does)
    }

    /// A touch on row `row` with `value`.
    pub fn touched(&mut self, row: usize, value: f32) {
        let Some(&does) = self.rows.get(row) else { return };
        if does == Does::Page {
            self.page = (value.max(0.0) as usize).min(PAGES.len() - 1);
            self.show();
            return;
        }
        match does {
            Does::Which => {
                self.picture = (value.max(0.0) as usize).min(PICTURE_NAMES.len() - 1);
                self.show();
                return;
            }
            Does::Picture(k) => {
                self.picking = procraft_plugin::files::pick(&["image/png", "image/jpeg"]).ok().map(|r| (r, k));
                return;
            }
            Does::Export => {
                self.export();
                return;
            }
            Does::Folder => {
                self.picking_folder = procraft_plugin::files::pick_folder().ok().map(|r| (r, false));
                return;
            }
            _ => {}
        }
        let Some(b) = self.brush.as_mut() else { return };
        match does {
            Does::Kind => b.ibis.set_kind(value.max(0.0) as u16),
            Does::BlendGroup => match BLEND_GROUPS.get(value.max(0.0) as usize) {
                Some((_, modes)) => b.ibis.set_blend(modes[0].0),
                None => return,
            },
            Does::Blend(g) => match BLEND_GROUPS[g].1.get(value.max(0.0) as usize) {
                Some(&(blend, _)) => b.ibis.set_blend(blend),
                None => return,
            },
            Does::Setting(key) => {
                b.ibis.set(key, value);
            }
            Does::Switch(second, bit) => b.ibis.set_switch(second, bit, value >= 0.5),
            Does::Invert(TEXTURE) => b.ibis.set_switch(false, switch::TEXTURE_INVERT, value >= 0.5),
            Does::Invert(k) => match b.pictures[k].as_mut() {
                Some(m) if m.inverted != (value >= 0.5) => m.invert(),
                _ => return,
            },
            Does::Reset => self.brush = self.original.as_deref().and_then(load),
            _ => return,
        }
        self.save();
        self.show();
    }

    /// The files picked for request `request`: the first, if it is a picture, attached as the
    /// brush's pattern, texture or blur shape (a code names each by the MD5 of its pixels; any
    /// picture the person picks is taken, and the studio says whether it is the one named).
    pub fn picked(&mut self, request: u64, files: &[procraft_plugin::Picked]) {
        let Some((asked, k)) = self.picking else { return };
        if asked != request {
            return;
        }
        self.picking = None;
        let Some(f) = files.first() else { return };
        let Ok(bytes) = procraft_plugin::files::read(&f.path) else { return };
        let _ = procraft_plugin::files::delete(&f.path);
        let Some(b) = self.brush.as_mut() else { return };
        let Some(mask) = crate::brush::attached(&bytes) else {
            let _ = procraft_plugin::ui::notice("That file isn't a picture this studio can read (PNG or JPEG).");
            return;
        };
        b.pictures[k] = Some(mask);
        self.save();
        self.show();
    }

    /// The brush saved as a QR code picture: into the folder picked for them, or once one is picked.
    fn export(&mut self) {
        match export_folder() {
            Some((folder, label)) => self.save_picture(&folder, &label),
            None => self.picking_folder = procraft_plugin::files::pick_folder().ok().map(|r| (r, true)),
        }
    }

    /// The folder picked for request `request` (none: cancelled): kept for QR code pictures, and the
    /// picture waiting for it saved there.
    pub fn folder_picked(&mut self, request: u64, folder: Option<String>, label: &str) {
        let Some((asked, waiting)) = self.picking_folder else { return };
        if asked != request {
            return;
        }
        self.picking_folder = None;
        let Some(folder) = folder else { return };
        let _ = procraft_plugin::storage::set(FOLDER_KEY, json!(&folder));
        if waiting {
            self.save_picture(&folder, label);
        } else {
            self.show();
        }
    }

    fn save_picture(&mut self, folder: &str, label: &str) {
        let Some(b) = &self.brush else { return };
        // named as the app names the brush (its name in the code; none if it keeps its base's)
        let shown = procraft_plugin::call("brush.get", &Value::Null)
            .ok()
            .and_then(|a| Some(a.get("name")?.as_str()?.trim().to_owned()))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| b.ibis.name.clone());
        let code_name = if shown == crate::brush::UNNAMED { "" } else { shown.as_str() };
        let ibis = b.ibis.renamed(code_name).unwrap_or_else(|| b.ibis.clone());
        let Some(png) = crate::export::picture(&ibis) else {
            let _ = procraft_plugin::ui::notice("This brush's settings are too long for one QR code.");
            return;
        };
        let taken: Vec<String> = procraft_plugin::files::folder_list(folder)
            .map(|l| l.into_iter().map(|f| f.name).collect())
            .unwrap_or_default();
        let file = free_name(&file_stem(&shown), &taken);
        let written = procraft_plugin::call(
            "files.write",
            &json!({ "folder": folder, "path": file, "data": procraft_plugin::base64::encode(&png) }),
        );
        let said = match written {
            Ok(_) => format!("Saved {file} in {label}"),
            Err(e) => format!("The QR code picture couldn't be saved: {}", e.message),
        };
        let _ = procraft_plugin::ui::notice(&said);
        self.show();
    }
}

/// The folder QR code pictures are saved in, if one was picked and is still granted: its handle
/// and what it is called.
fn export_folder() -> Option<(String, String)> {
    let kept = procraft_plugin::storage::get(FOLDER_KEY).ok()??;
    let handle = kept.as_str()?;
    let granted = procraft_plugin::files::folders().ok()?;
    let g = granted.into_iter().find(|g| g.folder == handle)?;
    let label = if g.label.is_empty() { "the folder".to_owned() } else { g.label };
    Some((g.folder, label))
}

/// A picture row's words (40 characters at most): what is attached, and whether it is the
/// picture the code names.
fn picture_label(what: &str, named: Option<[u8; 16]>, attached: Option<&crate::brush::Mask>) -> String {
    match (attached, named) {
        (None, None) => format!("{what}: attach a picture"),
        (None, Some(_)) => format!("{what}: attach (the code names one)"),
        (Some(m), Some(d)) if m.digest == Some(d) => format!("{what}: the code's own picture"),
        (Some(_), Some(_)) => format!("{what}: not the code's picture"),
        (Some(_), None) => format!("{what}: a picture attached"),
    }
}

/// A small picture of a mask in words, twelve blocks across (light where it lays nothing, full
/// where it lays all), as a panel can show it.
fn preview(m: &crate::brush::Mask) -> String {
    const ACROSS: u32 = 12;
    let down = ((ACROSS * m.height + m.width / 2) / m.width.max(1)).clamp(1, ACROSS);
    let mut out = String::new();
    for row in 0..down {
        if row > 0 {
            out.push('\n');
        }
        for col in 0..ACROSS {
            let (x0, x1) = (col * m.width / ACROSS, ((col + 1) * m.width / ACROSS).max(col * m.width / ACROSS + 1));
            let (y0, y1) = (row * m.height / down, ((row + 1) * m.height / down).max(row * m.height / down + 1));
            let (mut sum, mut n) = (0_u32, 0_u32);
            for y in y0..y1.min(m.height) {
                for x in x0..x1.min(m.width) {
                    sum += u32::from(m.pixels[(y * m.width + x) as usize]);
                    n += 1;
                }
            }
            let v = sum / n.max(1);
            out.push(match v {
                0..=31 => '\u{2591}',
                32..=111 => '\u{2592}',
                112..=191 => '\u{2593}',
                _ => '\u{2588}',
            });
        }
    }
    out
}

/// A file name's stem for a brush named `name`: what a folder can hold, "Brush" for none.
fn file_stem(name: &str) -> String {
    let stem: String =
        name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).take(80).collect();
    let stem = stem.trim().trim_matches('.').to_owned();
    if stem.is_empty() { "Brush".to_owned() } else { stem }
}

/// `stem.png`, or `stem 2.png` and on, whichever no file in `taken` is called.
fn free_name(stem: &str, taken: &[String]) -> String {
    let is_taken = |n: &str| taken.iter().any(|t| t.eq_ignore_ascii_case(n));
    let first = format!("{stem}.png");
    if !is_taken(&first) {
        return first;
    }
    (2..).map(|k| format!("{stem} {k}.png")).find(|n| !is_taken(n)).unwrap_or(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every page of the studio, for each brush type and for a blend mode it doesn't list, is a panel
    /// the app shows: 16 rows at most, a choice of 1 to 8 options, labels of 40 characters at most,
    /// each slider's value within its ends; and each touch of a row changes what it says.
    #[test]
    fn every_page_holds_up_as_a_panel() {
        use crate::format::tests::{FRESH_A, FRESH_B, chunk};
        for (kind, blend) in [(0, 0), (1, 14), (2, 34)] {
            let mut ibis = crate::format::Ibis::read(140100, chunk(kind, "", &[], FRESH_A, FRESH_B)).unwrap();
            ibis.set_blend(blend);
            let brush = load(&data_of(&ibis, &[None, None, None])).unwrap();
            for page in 0..PAGES.len() {
                let studio = Studio { brush: Some(brush.clone()), page, ..Studio::default() };
                let (rows, does) = studio.panel();
                assert!(
                    !rows.is_empty() && rows.len() <= 16 && rows.len() == does.len(),
                    "page {page}: {} rows",
                    rows.len()
                );
                for row in &rows {
                    let label = row.get("label").and_then(Value::as_str).unwrap_or_default();
                    assert!(label.chars().count() <= 40, "{label}");
                    if row["type"] == "choice" {
                        let n = row["options"].as_array().unwrap().len();
                        assert!((1..=8).contains(&n) && row["chosen"].as_u64().unwrap() < n as u64, "{row}");
                        assert!(
                            row["options"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .all(|o| o.as_str().unwrap().chars().count() <= 24)
                        );
                    }
                    if row["type"] == "slider" {
                        let [least, most, value] = ["least", "most", "value"].map(|k| row[k].as_f64().unwrap());
                        assert!(least < most && (least..=most).contains(&value), "{row}");
                    }
                }
            }
        }
        // a blend mode chosen within its group is kept, and shown as chosen
        let ibis = crate::format::Ibis::read(140100, chunk(0, "", &[], FRESH_A, FRESH_B)).unwrap();
        let mut studio = Studio { brush: load(&data_of(&ibis, &[None, None, None])), ..Studio::default() };
        studio.rows = studio.panel().1;
        let group = studio.rows.iter().position(|d| *d == Does::BlendGroup).unwrap();
        let brush = studio.brush.as_mut().unwrap();
        brush.ibis.set_blend(BLEND_GROUPS[3].1[0].0);
        assert_eq!(blend_place(brush.ibis.blend()), Some((3, 0)));
        assert!(matches!(studio.panel().1[group + 1], Does::Blend(3)));
    }

    /// A brush an older version wrote takes a touch on each of its sliders, page by page, the ends'
    /// durations among them (it has no place for them until it grows into 14.1's layout): the
    /// brush, and the page shown again, say what the touch set.
    #[test]
    fn an_older_brush_s_sliders_each_keep_what_a_touch_sets() {
        use crate::format::tests::{FRESH_A, FRESH_B, OLDER, chunk, older};
        for (version, after_name) in OLDER {
            let ibis = crate::format::Ibis::read(version, older(&chunk(0, "", &[], FRESH_A, FRESH_B), after_name));
            let brush = load(&data_of(&ibis.unwrap(), &[None, None, None])).unwrap();
            let mut touched = Vec::new();
            for page in 0..PAGES.len() {
                let mut studio = Studio { brush: Some(brush.clone()), page, ..Studio::default() };
                let (rows, does) = studio.panel();
                studio.rows = does.clone();
                for (row, d) in does.iter().enumerate() {
                    let Does::Setting(key) = *d else { continue };
                    let [least, most] = ["least", "most"].map(|k| rows[row][k].as_f64().unwrap() as f32);
                    let to = least + (most - least) * 0.37;
                    studio.touched(row, to);
                    let now = studio.brush.as_ref().unwrap().ibis.get(key);
                    let shown = studio.panel().0[row]["value"].as_f64().unwrap() as f32;
                    assert!(
                        (now - to).abs() < 1e-3 && (shown - to).abs() < 1e-3,
                        "{version}: {key} {now}, {shown} for {to}"
                    );
                    touched.push(key);
                }
            }
            assert!(touched.contains(&"start_duration") && touched.contains(&"end_duration"), "{touched:?}");
        }
    }

    #[test]
    fn a_picture_is_named_after_its_brush_and_never_over_another() {
        assert_eq!(file_stem("Pen: hard/soft"), "Pen_ hard_soft");
        assert_eq!(file_stem("  "), "Brush");
        assert_eq!(free_name("Pen", &[]), "Pen.png");
        assert_eq!(free_name("Pen", &["pen.PNG".into(), "Pen 2.png".into()]), "Pen 3.png");
    }

    #[test]
    fn a_picture_row_says_whether_it_is_the_one_the_code_names() {
        let mask = |digest| crate::brush::Mask { digest, ..crate::brush::Mask::plain(1, 1, vec![255]) };
        let d = [7; 16];
        for what in PICTURE_NAMES {
            for named in [None, Some(d)] {
                for attached in [None, Some(mask(Some(d))), Some(mask(Some([8; 16])))] {
                    assert!(picture_label(what, named, attached.as_ref()).chars().count() <= 40);
                }
            }
        }
        assert_eq!(picture_label("Texture", Some(d), None), "Texture: attach (the code names one)");
        assert_eq!(picture_label("Texture", Some(d), Some(&mask(Some(d)))), "Texture: the code's own picture");
        assert_eq!(picture_label("Texture", Some(d), Some(&mask(Some([8; 16])))), "Texture: not the code's picture");
        assert_eq!(picture_label("Pattern", None, None), "Pattern: attach a picture");
    }

    #[test]
    fn a_preview_shows_the_stamp_in_blocks() {
        // a disc in the middle of a clear square: full blocks in the middle, light ones at the corners
        let side = 48_u32;
        let pixels = (0..side * side)
            .map(|i| {
                let (x, y) = ((i % side) as f32 - 23.5, (i / side) as f32 - 23.5);
                if x * x + y * y < 16.0 * 16.0 { 255 } else { 0 }
            })
            .collect();
        let shown = preview(&crate::brush::Mask::plain(side, side, pixels));
        let rows: Vec<Vec<char>> = shown.lines().map(|l| l.chars().collect()).collect();
        println!("{shown}");
        assert_eq!((rows.len(), rows[0].len()), (12, 12));
        assert_eq!((rows[6][6], rows[0][0], rows[11][11]), ('\u{2588}', '\u{2591}', '\u{2591}'));
        assert!(shown.chars().count() <= 400);
    }
}
