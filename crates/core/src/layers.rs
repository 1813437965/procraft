//! Layers: the list the layers panel shows and every change to it, each one undoable. A slider
//! drag (opacity, background colour) is one undo step from where it began to `done`.

use procraft_engine::document::{BlendMode, Document, LayerId, LayerKind, Place, Unseen};

use crate::CanvasSession;

pub(crate) const BLEND_MODE_STEP: &str = "blend mode";

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct LayerInfo {
    pub id: u64,
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    /// A blend mode id (see [`blend_modes`]).
    pub blend: u32,
    pub alpha_lock: bool,
    pub clipped: bool,
    pub locked: bool,
    pub current: bool,
    /// Picked to act on together with the current layer.
    pub picked: bool,
    pub reference: bool,
    /// Left out of the gallery's thumbnail and the time-lapse (put in by a private insert or
    /// paste).
    pub private: bool,
    /// Strokes on it follow the drawing guide.
    pub assisted: bool,
    pub kind: LayerType,
    /// A mask's layer, or the group a layer is in.
    pub parent: Option<u64>,
    /// A group shown closed.
    pub collapsed: bool,
    /// A text layer, its text still editable.
    pub text: bool,
    /// The kind of layer a plugin adds (`<id>.<key>`), if it is one: its strokes are kept as items
    /// too. Shown locked while its plugin is off.
    pub plugin_kind: Option<String>,
    /// What a plugin's layer is known by on its thumbnail: its kind's badge, or a plug when its kind
    /// draws none or its plugin is off or gone.
    #[uniffi(default = None)]
    pub plugin_badge: Option<crate::PluginBadge>,
    /// The colour (0xRRGGBB) its row shows, as a plugin labels it by the mark it keeps with it.
    #[uniffi(default = None)]
    pub label: Option<u32>,
    /// How many groups it is inside.
    pub depth: u32,
    /// Left out of the picture while another layer is shown alone (solo visibility): its box
    /// shows it hidden, whatever it is set to.
    pub soloed_out: bool,
    /// Whether Merge Down, Combine Down and Clipping Mask apply to it.
    pub can_merge: bool,
    pub can_combine: bool,
    pub can_clip: bool,
    /// A filter layer's filter, by the name its plugin gives it (its id while no plugin on offers
    /// it): it has no paint, and shows what is below it through the filter (interface 17).
    #[uniffi(default = None)]
    pub filter: Option<String>,
}

/// A layer's pixels' version: new whenever they may have changed.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct LayerVersion {
    pub id: u64,
    pub version: u64,
}

/// What a layer in the list is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum LayerType {
    Paint,
    Group,
    Mask,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct BlendModeInfo {
    pub id: u32,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct BackgroundInfo {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub visible: bool,
}

/// A small premultiplied RGBA image, rows top to bottom.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ThumbnailImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// What a row of a layer's options menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum LayerOption {
    Rename,
    Ungroup,
    Flatten,
    Select,
    Copy,
    Fill,
    Clear,
    AlphaLock,
    Mask,
    ClippingMask,
    DrawingAssist,
    Invert,
    Reference,
    EditText,
    Rasterize,
    /// A filter layer: its filter's values, in its panel.
    FilterSettings,
    /// A plugin's layer: the strokes the selection takes (every one with nothing selected) given
    /// the paint colour.
    Recolour,
    /// The same given the paint brush, with its size and opacity.
    ApplyBrush,
    MergeDown,
    CombineDown,
    MergeMask,
}

/// A row of a layer's options menu: what it does, its label, whether it can be chosen, and for a
/// switch whether it is on (a tick beside it). Every row closes the menu, a switch's too.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LayerOptionRow {
    pub option: LayerOption,
    pub label: String,
    pub enabled: bool,
    pub switch_on: Option<bool>,
}

/// A row of the layers panel where it is laid out (its top and bottom, any unit, down the
/// screen), to place a drop by.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct ShownRow {
    pub id: u64,
    pub top: f32,
    pub bottom: f32,
}

/// Where rows dragged in the layers panel land if let go now ([`CanvasSession::row_drop`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum RowDrop {
    /// Where they are: let go over their own rows.
    Stays,
    /// Just above row `target` (over its mask), in the group that row is in.
    Above { target: u64 },
    /// Just below row `target`, in the group it is in: the last row of a group keeps what is let
    /// go on its lower half in that group.
    Below { target: u64 },
    /// At the bottom of the stack, in no group.
    Bottom,
    /// Onto row `target`, held over it a moment: into a group at its top; with a layer, both in a
    /// new group.
    Onto { target: u64 },
}

/// A row held over this long while a row is dragged takes what is let go onto it.
pub const ROW_HOLD_SECONDS: f32 = 0.5;

/// How long a dragged row must be held over another to let go onto it, seconds
/// ([`ROW_HOLD_SECONDS`]).
#[uniffi::export]
pub fn row_hold_seconds() -> f32 {
    ROW_HOLD_SECONDS
}

/// A layer's row swiped left this far (points the finger went) and let go opens on its buttons
/// all the way; less springs back. Short of it, a quick flick too.
pub const ROW_SWIPE_OPENS: f32 = 21.0;

/// An open row swiped back right more than this (points) and let go shuts.
pub const ROW_SWIPE_SHUTS: f32 = 2.0;

/// Whether a layer's row, open on its buttons (`open`) or shut, is open once let go after the
/// finger went `moved` points across it (left negative), all told from where it came down: shut,
/// a slight swipe left past [`ROW_SWIPE_OPENS`] opens it all; open, any swipe back right shuts it.
#[uniffi::export]
pub fn layer_row_opens(moved: f32, open: bool) -> bool {
    if open { moved <= ROW_SWIPE_SHUTS } else { moved < -ROW_SWIPE_OPENS }
}

impl RowDrop {
    /// The engine's place for it; none for [`RowDrop::Stays`].
    pub(crate) fn engine(self) -> Option<Place> {
        Some(match self {
            RowDrop::Stays => return None,
            RowDrop::Above { target } => Place::Above(LayerId(target)),
            RowDrop::Below { target } => Place::Below(LayerId(target)),
            RowDrop::Bottom => Place::Bottom,
            RowDrop::Onto { target } => Place::Onto(LayerId(target)),
        })
    }
}

/// The shown row as [`place_drop`] weighs it: where it is laid out (if it is), whether it is the
/// last shown of the group it is in, and whether a drag held over it lets go onto it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DropRow {
    pub(crate) id: u64,
    pub(crate) span: Option<(f32, f32)>,
    pub(crate) last_in_group: bool,
    pub(crate) holdable: bool,
}

/// Where a drag lets go at `y`, by `rows` (the panel's rows shown, top down, without the ones
/// dragged; those laid out with their spans), `over_own` (`y` is over a row dragged) and `held`
/// (the row the drag has been held over): on a row held over, onto it; on the lower
/// half of the last row of a group, under it in that group; otherwise just above the first row
/// whose middle is at or under `y` (out of a group by its row's upper half, into an open one by
/// its row's lower half), or at the bottom.
pub(crate) fn place_drop(rows: &[DropRow], y: f32, over_own: bool, held: Option<u64>) -> RowDrop {
    let within = |r: &DropRow| r.span.is_some_and(|(top, bottom)| y >= top && y < bottom);
    if let Some(r) = held.and_then(|h| rows.iter().find(|r| r.id == h)).filter(|r| r.holdable && within(r)) {
        return RowDrop::Onto { target: r.id };
    }
    let over = rows.iter().position(within);
    if over.is_none() && over_own {
        return RowDrop::Stays;
    }
    if let Some(k) = over
        && let Some(r) = rows.get(k)
        && let Some((top, bottom)) = r.span
        && bottom > top
        && (y - top) / (bottom - top) > 0.5
    {
        if r.last_in_group {
            return RowDrop::Below { target: r.id };
        }
        // under its middle: above the next row, laid out or not
        return rows.get(k + 1).map_or(RowDrop::Bottom, |n| RowDrop::Above { target: n.id });
    }
    if let Some(r) = over.and_then(|k| rows.get(k)) {
        return RowDrop::Above { target: r.id };
    }
    // between rows or past them: above the first laid out under `y`, or the one after the last
    // laid out (scrolled away)
    if let Some(r) = rows.iter().find(|r| r.span.is_some_and(|(top, _)| top >= y)) {
        return RowDrop::Above { target: r.id };
    }
    let last = rows.iter().rposition(|r| r.span.is_some());
    match last.and_then(|k| rows.get(k + 1)) {
        Some(n) => RowDrop::Above { target: n.id },
        None => RowDrop::Bottom,
    }
}

/// What locking (`on`) or unlocking layer `id` is called (see [`CanvasSession::lock_said`]).
fn lock_name(d: &Document, id: LayerId, on: bool) -> &'static str {
    let by_group = |l: &procraft_engine::document::Layer| !on && !l.locked && !d.locked_groups(id).is_empty();
    let group = d.layer(id).is_some_and(|l| l.kind == LayerKind::Group || by_group(l));
    match (on, group) {
        (true, false) => "Lock layer",
        (false, false) => "Unlock layer",
        (true, true) => "Lock Layer Group",
        (false, true) => "Unlock Layer Group",
    }
}

/// The rows of layer `l`'s options menu (`masked`: it has a mask; `guided`: the drawing guide is
/// on or has been), in order: what doesn't apply to it left out. Locked, as measured, it offers
/// only what leaves its pixels, name and place as they are (a locked group or mask: nothing).
/// Lock, duplicate and delete are on its row's swipe.
fn layer_options(l: &LayerInfo, masked: bool, guided: bool) -> Vec<LayerOptionRow> {
    use LayerOption as O;
    let unlocked = !l.locked;
    let mut rows = Vec::new();
    let mut row = |option, label: &str, switch_on: Option<bool>| {
        rows.push(LayerOptionRow { option, label: label.to_owned(), enabled: true, switch_on });
    };
    if unlocked {
        row(O::Rename, "Rename", None);
    }
    match l.kind {
        LayerType::Group => {
            if unlocked {
                row(O::Ungroup, "Ungroup", None);
                row(O::Flatten, "Flatten", None);
            }
        }
        LayerType::Mask => {
            if unlocked {
                row(O::Select, "Select", None);
                row(O::Fill, "Fill Layer", None);
                row(O::Clear, "Clear", None);
                row(O::Invert, "Invert", None);
            }
        }
        // a filter layer: its settings; it has no paint to select, copy, fill or invert
        LayerType::Paint if l.filter.is_some() => {
            if unlocked {
                row(O::FilterSettings, "Filter Settings", None);
            }
            if !masked {
                row(O::Mask, "Mask", None);
            }
            if l.can_clip {
                row(O::ClippingMask, "Clipping Mask", Some(l.clipped));
            }
        }
        LayerType::Paint => {
            row(O::Select, "Select", None);
            row(O::Copy, "Copy", None);
            // a text layer's pixels come from its text, a plugin's layer's from its items: nothing to
            // fill, clear, lock or invert
            let drawn_from_data = l.text || l.plugin_kind.is_some();
            if !drawn_from_data && unlocked {
                row(O::Fill, "Fill Layer", None);
                row(O::Clear, "Clear", None);
                row(O::AlphaLock, "Alpha Lock", Some(l.alpha_lock));
            }
            // one mask each: with one, its Merge Mask comes last instead
            if !masked {
                row(O::Mask, "Mask", None);
            }
            if l.can_clip {
                row(O::ClippingMask, "Clipping Mask", Some(l.clipped));
            }
            if l.text {
                if unlocked {
                    row(O::EditText, "Edit Text", None);
                    row(O::Rasterize, "Rasterize", None);
                }
            } else if l.plugin_kind.is_some() {
                if guided || l.assisted {
                    row(O::DrawingAssist, "Drawing Assist", Some(l.assisted));
                }
                // its strokes cleared, recoloured or restyled as strokes
                if unlocked {
                    row(O::Clear, "Clear", None);
                    row(O::Recolour, "Recolour", None);
                    row(O::ApplyBrush, "Apply Brush", None);
                    row(O::Rasterize, "Rasterize", None);
                }
            } else {
                // offered once the canvas's drawing guide has been on (on or off since), or while
                // the layer has it
                if guided || l.assisted {
                    row(O::DrawingAssist, "Drawing Assist", Some(l.assisted));
                }
                if unlocked {
                    row(O::Invert, "Invert", None);
                }
            }
            row(O::Reference, "Reference", Some(l.reference));
        }
    }
    if l.kind != LayerType::Mask && unlocked {
        if l.can_merge {
            row(O::MergeDown, "Merge Down", None);
        }
        if l.can_combine {
            row(O::CombineDown, "Combine Down", None);
        }
    }
    if masked && unlocked {
        row(O::MergeMask, "Merge Mask", None);
    }
    rows
}

/// The memory layers may take on this device, bytes: it sets how many layers a canvas holds.
#[uniffi::export]
pub fn set_layer_budget(bytes: u64) {
    procraft_engine::document::set_layer_budget(bytes);
}

/// How many layers a canvas `width` × `height` holds on this device (Custom Canvas's Maximum
/// Layers).
#[uniffi::export]
pub fn layers_for(width: u32, height: u32) -> u32 {
    u32::try_from(procraft_engine::document::layer_cap_for(width, height)).unwrap_or(u32::MAX)
}

/// What the layers' textures may take on this device, bytes: past it, layers not worked on are
/// kept compressed off the GPU until needed. 0 keeps them all on it.
static RESIDENT_BUDGET: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Sets what the layers' textures may take, bytes (see [`RESIDENT_BUDGET`]).
#[uniffi::export]
pub fn set_resident_budget(bytes: u64) {
    RESIDENT_BUDGET.store(bytes, std::sync::atomic::Ordering::Relaxed);
}

/// What the layers' textures may take, bytes: the device's budget (see [`RESIDENT_BUDGET`]) under
/// the ceiling learnt from how the app's runs ended (see `memory_ceiling`).
pub(crate) fn resident_budget() -> u64 {
    #[cfg(test)]
    if let Some(budget) = TEST_RESIDENT_BUDGET.with(std::cell::Cell::get) {
        return crate::memory_ceiling::capped(budget);
    }
    crate::memory_ceiling::capped(RESIDENT_BUDGET.load(std::sync::atomic::Ordering::Relaxed))
}

#[cfg(test)]
std::thread_local! {
    /// A test's own [`RESIDENT_BUDGET`] for the canvases made on its thread, tests on other threads
    /// keeping theirs.
    pub(crate) static TEST_RESIDENT_BUDGET: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// What a canvas holds besides its layers, in layers' worth: its stroke (two), composite and
/// caches (four).
pub(crate) const CANVAS_LAYERS: u64 = 7;

/// What the layers' textures of a canvas `width` × `height` may take, bytes: the device's budget
/// less what the canvas holds besides them, so that the canvas as a whole keeps to the budget (a
/// layer's worth at least; 0, no budget, keeps every layer on the GPU).
pub(crate) fn canvas_budget(width: u32, height: u32) -> u64 {
    let budget = resident_budget();
    let per = u64::from(width) * u64::from(height) * 4;
    if budget == 0 { 0 } else { budget.saturating_sub(CANVAS_LAYERS * per).max(per.max(1)) }
}

/// [`canvas_budget`] for a canvas being made now: no more than the memory free leaves room for,
/// the canvas's other textures counted first (a layer's worth at least). A device the system has
/// left little memory opens a big artwork with fewer of its layers on the GPU, the rest kept
/// compressed until needed, rather than having the app closed for its memory as it opens (a
/// tablet of 6 GB with 1.2 GB free was, opening 20 layers of 4000 px square, #551). As it is
/// where the system doesn't say what it has free. `layers`: how many it opens with (told in the
/// log when fewer go on the GPU for it).
pub(crate) fn opening_budget(width: u32, height: u32, layers: usize) -> u64 {
    let budget = canvas_budget(width, height);
    let per = (u64::from(width) * u64::from(height) * 4).max(1);
    let Some(spare) = crate::device::memory_to_spare().filter(|_| budget > 0) else { return budget };
    let room = spare.saturating_sub(CANVAS_LAYERS * per).max(per);
    let fit = |b: u64| layers.min(procraft_gpu::most_resident(b, width, height));
    if fit(room) < fit(budget) {
        log::info!(
            "the layers' textures kept to {} MB for the memory free now ({} MB past what is left to \
             the system; their budget {} MB)",
            room >> 20,
            spare >> 20,
            budget >> 20
        );
    }
    budget.min(room)
}

/// How many layers a canvas holds, has, and of which kinds.
#[derive(uniffi::Record)]
pub struct LayerStats {
    /// Layers with pixels (paint layers and masks) the canvas can hold; each of a model's texture
    /// sets holds this many. The counts below are of all of them.
    pub maximum: u32,
    /// Layers with pixels it has.
    pub used: u32,
    /// Layers drawn with the drawing guide's help (Drawing Assist on).
    pub assisted: u32,
    pub clipping: u32,
    pub masks: u32,
    pub groups: u32,
}

/// The sRGB colour profile (ICC), as palette files carry it with their colours.
#[uniffi::export]
pub fn srgb_profile() -> Vec<u8> {
    procraft_engine::icc::icc(procraft_engine::profile::Profile::Srgb)
}

/// The layer blend modes in the order the panel lists them.
#[uniffi::export]
pub fn blend_modes() -> Vec<BlendModeInfo> {
    BlendMode::ALL.iter().map(|m| BlendModeInfo { id: m.id(), name: m.name().to_owned() }).collect()
}

/// The modes a brush and its burnt edges blend by, in the order the studio lists them.
#[uniffi::export]
pub fn brush_blend_modes() -> Vec<BlendModeInfo> {
    procraft_engine::brush::brush_blends()
        .into_iter()
        .map(|(id, name)| BlendModeInfo { id, name: name.to_owned() })
        .collect()
}

/// The modes a dual brush's two strokes combine by, in the order the studio lists them.
#[uniffi::export]
pub fn combine_blend_modes() -> Vec<BlendModeInfo> {
    procraft_engine::brush::combine_modes()
        .into_iter()
        .map(|(id, name)| BlendModeInfo { id, name: name.to_owned() })
        .collect()
}

/// The modes a brush's grain blends by, in the order the studio lists them.
#[uniffi::export]
pub fn grain_blend_modes() -> Vec<BlendModeInfo> {
    procraft_engine::brush::grain_blends()
        .into_iter()
        .map(|(id, name)| BlendModeInfo { id, name: name.to_owned() })
        .collect()
}

#[uniffi::export]
impl CanvasSession {
    /// Lets go of the GPU memory kept only to make later work quicker (spare textures, upload and
    /// readback buffers, the canvas the brushes' sample strokes are drawn on): for when the system
    /// is short of memory or the app is put away. Nothing shown changes; what is let go is made
    /// again when next wanted. Called on the app's own thread, it never waits on the canvas: held
    /// a while (a frame on a slow GPU), the next frame lets it go instead. (A tablet short of memory
    /// had its interface wait seconds here behind a frame, and the system asked whether to close
    /// the app.)
    pub fn trim_memory(&self) {
        crate::big_pictures::let_go();
        match self.shared.lock_soon(crate::touch::mail::WAIT_MOST) {
            Some(mut guard) => guard.trim_memory_now(),
            None => {
                self.shared.trim_wanted.store(true, std::sync::atomic::Ordering::Release);
                self.shared.wake.notify_all();
            }
        }
    }

    /// The visible paint layers with something drawn under window point (`x`, `y`), top first.
    pub fn layers_at(&self, x: f32, y: f32) -> Vec<u64> {
        // the copy started under the lock, waited for once it is let go: touches and frames go
        // on while the GPU finishes what it was given before
        let pending = {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            let Some((px, py)) = st.window_texel(x, y) else { return Vec::new() };
            let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) else { return Vec::new() };
            canvas.start_alphas_at(gpu, &mut st.doc, px, py)
        };
        let Ok(alphas) = pending.alphas() else { return Vec::new() };
        let st = self.shared.lock();
        let doc = &st.doc;
        alphas
            .into_iter()
            .rev()
            .filter(|(id, a)| *a >= 26 && doc.layer(*id).is_some_and(|l| l.visible))
            .map(|(id, _)| id.0)
            .collect()
    }

    pub fn layer_stats(&self) -> LayerStats {
        let st = self.shared.lock();
        let docs = st.colour_docs();
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        let all = |of: &dyn Fn(&Document) -> usize| count(docs.iter().map(|d| of(d)).sum());
        let kind = |k: LayerKind| all(&|d| d.layers().iter().filter(|l| l.kind == k).count());
        LayerStats {
            maximum: count(st.doc.layer_cap()),
            used: all(&|d| d.pixel_layer_ids().count()),
            assisted: all(&|d| d.layers().iter().filter(|l| l.assisted).count()),
            clipping: all(&|d| d.layers().iter().filter(|l| l.clipped).count()),
            masks: kind(LayerKind::Mask),
            groups: kind(LayerKind::Group),
        }
    }

    /// The rows of layer `id`'s options menu; none if there is no such layer.
    pub fn layer_options(&self, id: u64) -> Vec<LayerOptionRow> {
        let layers = self.layers();
        let Some(l) = layers.iter().find(|l| l.id == id) else { return Vec::new() };
        let masked = layers.iter().any(|m| m.kind == LayerType::Mask && m.parent == Some(id));
        let guided = {
            let g = &self.shared.lock().doc.guide;
            g.on || g.set_up
        };
        layer_options(l, masked, guided)
    }

    /// Top layer first, as the panel lists them.
    pub fn layers(&self) -> Vec<LayerInfo> {
        let st = self.shared.lock();
        let current = st.doc.current();
        st.doc
            .layers()
            .iter()
            .rev()
            .map(|l| LayerInfo {
                id: l.id.0,
                name: l.name.clone(),
                visible: l.visible,
                opacity: l.opacity,
                blend: l.blend.id(),
                alpha_lock: l.alpha_lock,
                clipped: l.clipped,
                // a plugin's layer its plugin can't take strokes on (off, say) shows locked
                locked: st.doc.is_locked(l.id) || st.plugin_layer_off(l.id),
                current: l.id == current,
                picked: st.doc.is_picked(l.id),
                reference: l.reference,
                private: l.private,
                assisted: st.doc.is_assisted(l.id),
                kind: match l.kind {
                    LayerKind::Paint => LayerType::Paint,
                    LayerKind::Group => LayerType::Group,
                    LayerKind::Mask => LayerType::Mask,
                },
                parent: match l.kind {
                    LayerKind::Mask => l.parent.map(|p| p.0),
                    _ => st.doc.group_of(l.id).map(|g| g.0),
                },
                collapsed: l.collapsed,
                text: l.text.is_some(),
                plugin_kind: l.plugin.as_ref().map(|p| p.kind.clone()),
                // a filter layer's shows it is one
                plugin_badge: l
                    .plugin
                    .as_ref()
                    .map(|p| {
                        let badge = st.hooks.as_ref().and_then(|hooks| hooks.layer_kind_badge(&p.kind));
                        badge.unwrap_or_else(crate::PluginBadge::plug)
                    })
                    .or_else(|| l.filter.as_ref().map(|_| crate::PluginBadge::filter())),
                label: st.hooks.as_ref().and_then(|hooks| hooks.layer_label(&l.marks)),
                depth: u32::try_from(st.doc.depth(l.id)).unwrap_or(u32::MAX),
                soloed_out: st.doc.soloed_out(l.id),
                // as measured, not onto a locked layer: both left out of its menu then
                can_merge: st.doc.merge_target(l.id).is_some_and(|b| !st.doc.is_locked(b)),
                can_combine: l.kind != LayerKind::Mask && st.doc.below(l.id).is_some_and(|b| !st.doc.is_locked(b)),
                can_clip: st.doc.can_clip(l.id),
                filter: l.filter.as_ref().map(|f| st.filter_label(f)),
            })
            .collect()
    }

    pub fn background(&self) -> BackgroundInfo {
        let st = self.shared.lock();
        let [r, g, b] = st.doc.background;
        BackgroundInfo { r, g, b, visible: st.doc.background_visible }
    }

    /// A new empty layer above the current one; it becomes current.
    /// A new empty layer above the current one, made current; 0 when the canvas has no room for
    /// another (see [`Document::layer_cap`]).
    pub fn add_layer(&self) -> u64 {
        let id = self.add_layer_quietly();
        // a layer added by hand: plugins told
        if id != 0 {
            self.tell_plugins(crate::plugin_run::Hook::LayerAdded);
        }
        id
    }

    /// Add Frame (New Page with Page Assist): a new empty frame above the current one, named
    /// "Frame N" ("Page N") by the frames there are with it. With a layer inside a group current,
    /// it goes above that group's frame, at the top level, not into the group.
    pub fn add_frame(&self) -> u64 {
        self.change("new layer", |d| {
            if !d.has_room(1) {
                return None;
            }
            let pages = d.animation.as_ref().is_some_and(|a| a.pages);
            // the frame the current layer is drawn in: its outermost group, or itself
            let mut frame = d.current();
            for _ in 0..64 {
                match d.group_of(frame) {
                    Some(g) => frame = g,
                    None => break,
                }
            }
            d.set_current(frame);
            let id = d.add_layer();
            let n = procraft_engine::animation::frames(d).len();
            d.rename(id, &format!("{} {n}", if pages { "Page" } else { "Frame" }));
            Some(id.0)
        })
        .unwrap_or(0)
    }

    /// Makes `id` the layer painting goes to, and the only one chosen (no picks): an undo step,
    /// unless nothing changes.
    pub fn select_layer(&self, id: u64) -> bool {
        let id = LayerId(id);
        {
            let st = self.shared.lock();
            if st.doc.current() == id && st.doc.picked().is_empty() {
                return st.doc.layer(id).is_some();
            }
        }
        let ok = self
            .change("select layer", |d| {
                d.clear_picks();
                d.set_current(id).then_some(())
            })
            .is_some();
        // the onion skins follow the current frame
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if ok
            && st.doc.animation.is_some()
            && let Some(c) = st.canvas.as_mut()
        {
            c.invalidate();
            self.shared.frame(st);
        } else if ok && st.plugin_dim > 0.0 {
            // the layers but this one dimmed now
            self.shared.frame(st);
        }
        ok
    }

    /// Picks layer `id` to act on with the current one, or unpicks it: an undo step.
    pub fn pick_layer(&self, id: u64) -> bool {
        self.change("pick layer", |d| d.toggle_pick(LayerId(id)).then_some(())).is_some()
    }

    /// Picks every layer: an undo step.
    pub fn pick_all_layers(&self) -> bool {
        self.change("select all layers", |d| d.pick_all().then_some(())).is_some()
    }

    /// The current and picked layers, bottom first.
    pub fn chosen_layers(&self) -> Vec<u64> {
        self.shared.lock().doc.chosen().iter().map(|l| l.0).collect()
    }

    /// Puts the current and picked layers in a new group where the top of them was; returns the
    /// group, or 0.
    pub fn group_picked(&self) -> u64 {
        self.change("group layers", |d| d.group_chosen().map(|g| g.0)).unwrap_or(0)
    }

    /// Copies of the current and picked layers, together above the top of them; the copies are
    /// what is chosen then. False if there is no room for them.
    pub fn duplicate_picked(&self) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        st.settle();
        let before = st.doc.clone();
        let mut trial = st.doc.clone();
        let Some(pairs) = trial.duplicate_chosen() else { return false };
        if !st.doc.has_room(pairs.len()) {
            return false;
        }
        st.doc = trial;
        note_layers("duplicate layers", before.layers().len(), &st.doc);
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.name_next_step("duplicate layers");
            canvas.duplicate_layers(pairs, before);
        }
        st.revision += 1;
        self.shared.frame(st);
        true
    }

    /// Whether the current and picked layers (and what their groups hold) include a locked one:
    /// as measured, Delete then removes nothing and says why.
    pub fn chosen_locked(&self) -> bool {
        self.shared.lock().doc.chosen_locked()
    }

    /// Removes the current and picked layers (the last layer stays); nothing while one is locked.
    pub fn delete_picked(&self) -> bool {
        self.change("delete layers", |d| d.delete_chosen().then_some(())).is_some()
    }

    /// Merges the picked layers above the bottom one of what is chosen into it.
    pub fn merge_picked(&self) -> bool {
        self.merge_chosen(None)
    }

    /// Two rows pinched together in the panel (layers `a` and `b`, either way up): they and every
    /// layer between merge into the lowest, as Merge does with layers picked. False (what was
    /// chosen kept) if they can't, a locked one among them, or nothing to merge.
    pub fn merge_between(&self, a: u64, b: u64) -> bool {
        self.merge_chosen(Some((LayerId(a), LayerId(b))))
    }

    /// Removes layer `id` with its mask, or a group with everything in it (one undo step); never a
    /// locked one. The canvas keeps a layer: a group holding every layer goes with an empty layer
    /// taking its place, and the last layer stays.
    pub fn delete_layer(&self, id: u64) -> bool {
        self.change("delete layer", |d| {
            let id = LayerId(id);
            if d.layer(id).is_none() || d.is_locked(id) {
                return None;
            }
            if d.delete_layer(id) {
                return Some(());
            }
            if d.layer(id).is_none_or(|l| l.kind != LayerKind::Group) {
                return None;
            }
            let mut trial = d.clone();
            trial.set_current(id);
            // (above the group, in the group holding it)
            let empty = trial.add_layer();
            if !trial.delete_layer(id) {
                return None;
            }
            let name = format!("Layer {}", trial.layers().len());
            trial.rename(empty, &name);
            *d = trial;
            Some(())
        })
        .is_some()
    }

    /// A copy just above `id` (a layer with its mask, a group with everything in it), made
    /// current; returns its id.
    pub fn duplicate_layer(&self, id: u64) -> Option<u64> {
        self.duplicated(id, "duplicate layer", |_, _| {})
    }

    /// Gives paint layer `id` a mask (white: showing all of it), made current; returns its id.
    pub fn add_mask(&self, id: u64) -> Option<u64> {
        let mask = self.change("mask", |d| if d.has_room(1) { d.add_mask(LayerId(id)) } else { None })?;
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let white = vec![255u8; st.doc.width() as usize * st.doc.height() as usize * 4];
        if let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) {
            let _ = canvas.upload_layer(gpu, mask, &white);
        } else if st.pixels_waiting() {
            // an artwork opened, its canvas not made yet: the mask waits for it, white, with the
            // layers' pixels as opened
            st.pending_pixels.push((mask, crate::project::Opened::Pixels(white)));
        }
        self.shared.frame(st);
        Some(mask.0)
    }

    /// Puts layer or group `id` and what is below it in a new group, or into the group below;
    /// returns the group's id.
    pub fn combine_down(&self, id: u64) -> Option<u64> {
        self.change("combine down", |d| d.combine_down(LayerId(id))).map(|g| g.0)
    }

    /// Takes the layers out of group `id` and removes it.
    pub fn ungroup(&self, id: u64) -> bool {
        self.change("ungroup", |d| d.ungroup(LayerId(id)).then_some(())).is_some()
    }

    /// Replaces group `id` with one layer showing the same; returns the layer's id.
    pub fn flatten_group(&self, id: u64) -> Option<u64> {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        st.settle();
        if st.pixels_waiting() {
            return None;
        }
        let before = st.doc.clone();
        let layer = st.doc.flatten(LayerId(id))?;
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.flatten_group(LayerId(id), layer, before);
        }
        // the version last saved kept by the next save (see `previous.rs`)
        self.shared.previous_due.store(crate::previous::DUE_FLATTEN, std::sync::atomic::Ordering::Relaxed);
        st.revision += 1;
        self.shared.frame(st);
        Some(layer.0)
    }

    /// Opens or closes a group in the list (not an undo step).
    pub fn set_group_collapsed(&self, id: u64, collapsed: bool) -> bool {
        let mut st = self.shared.lock();
        let ok = st.doc.set_collapsed(LayerId(id), collapsed);
        if ok {
            st.revision += 1;
        }
        ok
    }

    /// Moves layer or group `id` (with its mask, or everything in it) to `position`, counted from
    /// the bottom without them. Landing in a group, it joins it.
    pub fn move_layer(&self, id: u64, position: u32) -> bool {
        self.change_noted("move layer", Some(Some(LayerId(id))), |d| {
            let to = usize::try_from(position).unwrap_or(usize::MAX);
            let before = d.layers().to_vec();
            (d.move_layer(LayerId(id), to) && d.layers() != before.as_slice()).then_some(())
        })
        .is_some()
    }

    /// Where layer `id`, dragged in the panel with what goes with it (see
    /// [`CanvasSession::moving_with`]), lands if let go with its middle at `y`: `rows` are the
    /// panel's rows where they are laid out (any unit, down the screen; those scrolled away may be
    /// left out), `held` the row the drag has been held over for [`ROW_HOLD_SECONDS`], if any.
    /// With no `id`, for layers brought in from elsewhere.
    pub fn row_drop(&self, id: Option<u64>, rows: Vec<ShownRow>, y: f32, held: Option<u64>) -> RowDrop {
        let (unit, mut drop_rows) = self.drop_order(id);
        for r in &mut drop_rows {
            r.span = rows.iter().find(|s| s.id == r.id).map(|s| (s.top, s.bottom));
        }
        let over_own = rows.iter().any(|r| unit.contains(&r.id) && y >= r.top && y < r.bottom);
        place_drop(&drop_rows, y, over_own, held)
    }

    /// Rows dragged in the panel from now on: layer `id` with what goes with it (see
    /// [`CanvasSession::moving_with`]), or with no `id` layers brought in from elsewhere. It follows
    /// where they would land as they move, the rows standing aside to show it, and a row held over
    /// (see [`crate::RowDragging`]).
    pub fn drag_rows(&self, id: Option<u64>) -> std::sync::Arc<crate::RowDragging> {
        let (unit, order) = self.drop_order(id);
        crate::trail::note(crate::trail::Act::RowDrag, [unit.len() as i64, order.len() as i64, 0]);
        crate::row_drag::RowDragging::new(unit, order)
    }

    /// Moves layer `id` to `place` (as [`CanvasSession::row_drop`] gives it) with what goes with
    /// it: its mask, or a group with what is in it; the current layer with others picked (or a
    /// picked one) takes them all along, in their order. One undo step; false if nothing moved.
    pub fn drop_row(&self, id: u64, place: RowDrop) -> bool {
        let layers = self.layers();
        let let_go =
            |why: &str| crate::trail::note_named(crate::trail::Act::RowDropped, crate::trail::Name::of(why), [0; 3]);
        let Some((_, together)) = moving(&layers, id) else {
            let_go("no such layer");
            return false;
        };
        let Some(place) = place.engine() else {
            let_go("where it was");
            return false;
        };
        let combined =
            matches!(place, Place::Onto(t) if layers.iter().any(|l| l.id == t.0 && l.kind == LayerType::Paint));
        let name = match (combined, together) {
            (true, _) => "combine down",
            (false, true) => "move layers",
            (false, false) => "move layer",
        };
        let moved = self
            .change_noted(name, Some(Some(LayerId(id))), |d| {
                let moved = if together { d.move_chosen_to(place) } else { d.move_to(LayerId(id), place) };
                moved.then_some(())
            })
            .is_some();
        if !moved {
            let_go("nothing moved");
        }
        moved
    }

    /// Why the current layer takes no change (a stroke, a transform, an adjustment, clearing,
    /// cutting): it is locked, hidden (itself, by a group it is in, or left out while another
    /// layer is shown alone), or a group with nothing in it. None if it takes them.
    pub fn why_blocked(&self) -> Option<Blocked> {
        if let Some(why) = self.shared.lock().scene_blocked() {
            return Some(why);
        }
        let layers = self.layers();
        let l = layers.iter().find(|l| l.current)?;
        let unseen = self.shared.lock().doc.unseen(LayerId(l.id));
        if l.locked {
            Some(Blocked::Locked)
        } else if unseen.is_some() {
            // the alert is a group's or a layer's by what is current, whatever hides it
            Some(if l.kind == LayerType::Group { Blocked::GroupHidden } else { Blocked::Hidden })
        } else if l.kind == LayerType::Group && !layers.iter().any(|o| o.parent == Some(l.id)) {
            Some(Blocked::EmptyGroup)
        } else {
            None
        }
    }

    /// Why `adjustment` can't start, if it can't: as [`Self::why_blocked`]. Liquify works on
    /// every layer chosen (those in a chosen group too) and turns them away while the alpha of
    /// one is locked; the others work on one layer, so a group current or several layers chosen
    /// say so.
    pub fn why_not_adjusted(&self, adjustment: crate::adjust_menu::Adjustment) -> Option<Blocked> {
        self.why_blocked().or_else(|| {
            if adjustment == crate::adjust_menu::Adjustment::Liquify {
                self.alpha_locked_chosen().map(|_| Blocked::AlphaLocked)
            } else {
                self.why_not_one_layer()
            }
        })
    }

    /// Why the current layer can't be copied, or cut (`cut`), if it can't: what is copied is one
    /// layer's, so a group current or several layers chosen say so; a cut changes the layer, so
    /// also as [`Self::why_blocked`].
    pub fn why_not_copied(&self, cut: bool) -> Option<Blocked> {
        let why = if cut { self.why_blocked() } else { None };
        why.or_else(|| self.why_not_one_layer())
    }

    /// The first layer Liquify would work on whose alpha is locked (what it turns away), if any.
    pub fn alpha_locked_chosen(&self) -> Option<u64> {
        let st = self.shared.lock();
        let layers = st.edited_layers();
        layers.into_iter().find(|id| st.doc.layer(*id).is_some_and(|l| l.alpha_lock)).map(|id| id.0)
    }

    /// Why what works on one layer at a time can't: several layers are chosen, or a group is
    /// current.
    fn why_not_one_layer(&self) -> Option<Blocked> {
        let st = self.shared.lock();
        if st.doc.chosen().len() > 1 {
            Some(Blocked::Several)
        } else {
            st.doc.layer(st.doc.current()).is_some_and(|l| l.kind == LayerKind::Group).then_some(Blocked::Group)
        }
    }

    /// Why a change to the current layer would go unseen, if it would (what a hidden alert
    /// says, [`Blocked::Hidden`] and [`Blocked::GroupHidden`]).
    pub fn hidden_by(&self) -> Option<HiddenBy> {
        let st = self.shared.lock();
        Some(match st.doc.unseen(st.doc.current())? {
            Unseen::Itself => HiddenBy::Itself,
            Unseen::MaskLayer => HiddenBy::MaskLayer,
            Unseen::Group => HiddenBy::Group,
            Unseen::Inside => HiddenBy::Inside,
            Unseen::Solo => HiddenBy::Solo,
        })
    }

    /// Why a stroke or a fill on the current layer would leave nothing: why it takes no change
    /// ([`CanvasSession::why_blocked`]), or a group is current, an empty one too (strokes and fills
    /// go into layers). None if it takes paint.
    pub fn why_unpainted(&self) -> Option<Blocked> {
        let why = self.why_blocked();
        let group = {
            let st = self.shared.lock();
            st.doc.layer(st.doc.current()).is_some_and(|l| l.kind == LayerKind::Group)
        };
        match why {
            Some(Blocked::EmptyGroup) => Some(Blocked::Group),
            None if group => Some(Blocked::Group),
            other => other,
        }
    }

    /// A hidden alert's Show: layer `id`'s own box ticked (one step), nothing else, so a layer kept
    /// hidden by a group, by its layer (a mask) or by another shown alone stays so. Returns what
    /// the notice band says, or None if its box was ticked already.
    pub fn show_layer(&self, id: u64) -> Option<String> {
        self.set_layer_visible(id, true).then(|| "Show layer".to_owned())
    }

    /// The rows a drag of layer `id` in the panel takes along (see
    /// [`CanvasSession::drop_row`]), it among them.
    pub fn moving_with(&self, id: u64) -> Vec<u64> {
        let layers = self.layers();
        let Some((unit, _)) = moving(&layers, id) else { return Vec::new() };
        layers.iter().map(|l| l.id).filter(|id| unit.contains(id)).collect()
    }

    /// Moves the current and picked layers together to `position` of the stack without them
    /// (0 = bottom), as [`CanvasSession::move_layer`] moves one.
    pub fn move_chosen(&self, position: u32) -> bool {
        self.change_noted("move layers", Some(None), |d| {
            let to = usize::try_from(position).unwrap_or(usize::MAX);
            let before = d.layers().to_vec();
            (d.move_chosen(to) && d.layers() != before.as_slice()).then_some(())
        })
        .is_some()
    }

    /// Layer `id`'s mask applied to it and removed, as when the two rows are pinched together.
    /// False if it has none, or either is locked.
    pub fn merge_mask(&self, id: u64) -> bool {
        let mask = self.layers().into_iter().find(|m| m.kind == LayerType::Mask && m.parent == Some(id));
        mask.is_some_and(|m| self.merge_between(m.id, id))
    }

    /// Blends layer or group `id` into the layer below and removes it.
    pub fn merge_down(&self, id: u64) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        st.settle();
        if st.pixels_waiting() {
            return false;
        }
        let id = LayerId(id);
        // a group's takes its top layer into the one under that, in the group or not
        let pair = if st.doc.layer(id).is_some_and(|l| l.kind == LayerKind::Group) {
            st.doc.group_merge_pair(id)
        } else {
            st.doc.merge_target(id).map(|lower| (id, lower))
        };
        let Some((upper, lower)) = pair else { return false };
        if [id, upper, lower].iter().any(|l| st.doc.layer(*l).is_none() || st.doc.is_locked(*l)) {
            return false;
        }
        let before = st.doc.clone();
        // a layer changes the one below only where it is painted: only that much is kept for undo
        // (none at all for an empty one), not a copy of the whole of it; a filter layer, painted
        // nowhere, changes it wherever it is, all of it kept
        let filter = st.doc.layer(upper).is_some_and(|l| l.filter.is_some());
        let within = (!filter).then(|| st.painted_box(upper).unwrap_or(procraft_engine::geom::IRect::new(0, 0, 0, 0)));
        if let Some(canvas) = st.canvas.as_mut() {
            // each mask applied to its layer first, as one step; a hidden layer below gives up
            // what it holds (the merge keeps what showed)
            let masks = [upper, lower].into_iter().filter_map(|l| st.doc.mask_of(l).map(|m| (l, m))).collect();
            let drop_lower = st.doc.layer(lower).is_some_and(|l| !l.visible);
            canvas.name_next_step("merge down");
            canvas.merge_down_with_masks(upper, lower, masks, drop_lower, before, within);
        }
        let had = st.doc.layers().len();
        st.doc.finish_merge_down(id);
        note_layers("merge down", had, &st.doc);
        st.revision += 1;
        self.shared.frame(st);
        true
    }

    /// Shows or hides layer `id`: one step, named as measured ("Undo Toggle visibility").
    pub fn set_layer_visible(&self, id: u64, visible: bool) -> bool {
        self.change("Toggle visibility", |d| {
            changed(d, id, |l| l.visible != visible)
                .then(|| d.set_visible(LayerId(id), visible))
                .filter(|ok| *ok)
                .map(|_| ())
        })
        .is_some()
    }

    /// Shows layer `id` alone, the others left out of the picture (solo visibility), or with
    /// none every layer as it is set again: an undo step, as the reference's is. False if `id`
    /// isn't a layer.
    pub fn set_solo(&self, id: Option<u64>) -> bool {
        let solo = id.map(LayerId);
        if solo.is_some_and(|s| self.shared.lock().doc.layer(s).is_none()) {
            return false;
        }
        self.change("Solo visibility", |d| (d.solo != solo).then(|| d.solo = solo));
        true
    }

    /// The layer shown alone, if one is.
    pub fn solo(&self) -> Option<u64> {
        let st = self.shared.lock();
        st.doc.solo.filter(|s| st.doc.layer(*s).is_some()).map(|s| s.0)
    }

    /// Layer `id`'s visibility box tapped: while a layer is shown alone, every layer shows as it
    /// is set again (the others' boxes showed them hidden); otherwise the layer shows or hides.
    /// Returns what the notice band says, or None if nothing changed.
    pub fn tap_visibility(&self, id: u64) -> Option<String> {
        if self.solo().is_some() {
            return self.set_solo(None).then(|| "Solo visibility off".to_owned());
        }
        let visible = self.shared.lock().doc.layer(LayerId(id))?.visible;
        self.set_layer_visible(id, !visible).then(|| if visible { "Hide layer" } else { "Show layer" }.to_owned())
    }

    /// Layer `id`'s visibility box held: it shows alone, or, alone already, every layer shows as
    /// it is set again. Returns what the notice band says, or None if nothing changed.
    pub fn hold_visibility(&self, id: u64) -> Option<String> {
        let on = self.solo() != Some(id);
        self.set_solo(on.then_some(id))
            .then(|| if on { "Solo visibility on" } else { "Solo visibility off" }.to_owned())
    }

    /// Opacity 0..1; `done` ends the drag (one undo step for the whole drag).
    pub fn set_layer_opacity(&self, id: u64, opacity: f32, done: bool) -> bool {
        // a plugin moving picked layers together: each of them, if this is one
        let hooks = self.shared.lock().hooks.clone();
        let together = hooks.is_some_and(|hooks| hooks.opacity_together());
        self.change_live_of("layer opacity", done, Some(LayerId(id)), |d| {
            let chosen = d.chosen();
            if !(together && chosen.len() > 1 && chosen.contains(&LayerId(id))) {
                return d.set_opacity(LayerId(id), opacity);
            }
            let layers: Vec<LayerId> =
                chosen.into_iter().filter(|&c| d.layer(c).is_some_and(|l| l.kind != LayerKind::Mask)).collect();
            layers.into_iter().fold(false, |any, c| d.set_opacity(c, opacity) | any)
        })
    }

    /// `blend` is a blend mode id (see [`blend_modes`]).
    pub fn set_layer_blend(&self, id: u64, blend: u32) -> bool {
        let Some(mode) = BlendMode::from_id(blend) else { return false };
        self.change(BLEND_MODE_STEP, |d| {
            changed(d, id, |l| l.blend != mode).then(|| d.set_blend(LayerId(id), mode)).filter(|ok| *ok).map(|_| ())
        })
        .is_some()
    }

    /// Apply a centered mode immediately, keeping the picker movement as one undo step.
    pub fn preview_layer_blend(&self, id: u64, blend: u32) -> bool {
        let Some(mode) = BlendMode::from_id(blend) else { return false };
        self.change_live_of(BLEND_MODE_STEP, false, Some(LayerId(id)), |d| {
            changed(d, id, |l| l.blend != mode) && d.set_blend(LayerId(id), mode)
        })
    }

    /// Finish the current blend picker movement, if it changed a mode.
    pub fn finish_layer_blend(&self) -> bool {
        let mut st = self.shared.lock();
        if st.pending_name.as_deref() != Some(BLEND_MODE_STEP) {
            return false;
        }
        st.settle();
        self.shared.frame(&mut st);
        true
    }

    /// Turns layer `id`'s alpha lock on or off: one step, named as measured ("Undo Alpha Lock on").
    pub fn set_layer_alpha_lock(&self, id: u64, on: bool) -> bool {
        self.change(if on { "Alpha Lock on" } else { "Alpha Lock off" }, |d| {
            changed(d, id, |l| l.alpha_lock != on)
                .then(|| d.set_alpha_lock(LayerId(id), on))
                .filter(|ok| *ok)
                .map(|_| ())
        })
        .is_some()
    }

    pub fn set_layer_clipped(&self, id: u64, on: bool) -> bool {
        self.change(if on { "clip layer" } else { "unclip layer" }, |d| {
            changed(d, id, |l| l.clipped != on).then(|| d.set_clipped(LayerId(id), on)).filter(|ok| *ok).map(|_| ())
        })
        .is_some()
    }

    /// What locking (`on`) or unlocking layer `id` is called in the notice band, as measured:
    /// "Lock layer", or "Lock Layer Group" for a group; a layer locked by its group alone unlocks
    /// the group, so "Unlock Layer Group".
    pub fn lock_said(&self, id: u64, on: bool) -> String {
        lock_name(&self.shared.lock().doc, LayerId(id), on).to_owned()
    }

    /// Locks layer `id`, or unlocks it: as measured, a layer locked by its group shows locked and
    /// its Unlock unlocks the group (its own lock, if any, too). The step is named as
    /// [`CanvasSession::lock_said`] says, its first letter lowered (undo says "Undo lock layer",
    /// "Undo lock Layer Group").
    pub fn set_layer_locked(&self, id: u64, on: bool) -> bool {
        let said = lock_name(&self.shared.lock().doc, LayerId(id), on);
        let name = said[..1].to_lowercase() + &said[1..];
        self.change(&name, |d| {
            let id = LayerId(id);
            let differs = if on { d.layer(id).is_some_and(|l| !l.locked) } else { d.is_locked(id) };
            (differs && d.set_locked(id, on)).then_some(())
        })
        .is_some()
    }

    /// The number plugin `owner` keeps with layer `id`: 0 for none, or no such layer.
    pub(crate) fn layer_mark(&self, owner: &str, id: u64) -> i64 {
        self.shared.lock().doc.layer(LayerId(id)).map_or(0, |l| l.mark(owner))
    }

    /// `mark` kept with layer `id` for plugin `owner` (0 takes it off), one step undo takes back;
    /// false if that changed nothing.
    pub(crate) fn set_layer_mark(&self, owner: &str, id: u64, mark: i64) -> bool {
        self.change("label layer", |d| d.set_mark(LayerId(id), owner, mark).then_some(())).is_some()
    }

    pub fn rename_layer(&self, id: u64, name: String) -> bool {
        self.change("rename layer", |d| {
            changed(d, id, |l| l.name != name.trim()).then(|| d.rename(LayerId(id), &name)).filter(|ok| *ok).map(|_| ())
        })
        .is_some()
    }

    /// Background colour, sRGB 0..1; `done` ends the drag.
    pub fn set_background_color(&self, r: f32, g: f32, b: f32, done: bool) -> bool {
        let c = [r, g, b];
        if c.iter().any(|v| !v.is_finite()) {
            return false;
        }
        self.change_live("change background color", done, |d| {
            d.background = c.map(|v| v.clamp(0.0, 1.0));
            true
        })
    }

    pub fn set_background_visible(&self, visible: bool) -> bool {
        self.change(if visible { "show background" } else { "hide background" }, |d| {
            (d.background_visible != visible).then(|| {
                d.background_visible = visible;
            })
        })
        .is_some()
    }

    /// The whole picture scaled to fit `max_side` pixels (premultiplied), for the reference
    /// window; none before the canvas exists. The copy is started under the lock and waited for
    /// once it is let go: frames and touches go on while the GPU gets through the work before it
    /// (read after each stroke, with a heavy brush's end before it that held them for most of a
    /// second). Work the frames, being drawn on another thread, still lay a share at a time is left
    /// to them: the picture is as it shows, as they keep it until that is laid (the app's own thread
    /// asks for it as the artwork closes, and laid at once, a heavy stroke's end held it for
    /// seconds on a phone).
    pub fn canvas_thumbnail(&self, max_side: u32) -> Option<ThumbnailImage> {
        let pending = {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            let laying = st.paced_work_waiting() && st.frame_thread != Some(std::thread::current().id());
            // (none rather than a composite never made: a canvas made anew, its first frame to come)
            if laying && !st.composite_shown() {
                return None;
            }
            let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) else { return None };
            if laying {
                canvas.start_composite_thumbnail_as_laid(gpu, max_side)
            } else {
                canvas.start_composite_thumbnail_without(gpu, &mut st.doc, max_side, &[])
            }
        };
        let t = pending.pixels().ok()?;
        Some(ThumbnailImage { width: t.width, height: t.height, rgba: t.rgba })
    }

    /// The picture a time-lapse frame keeps, scaled to fit `max_side` pixels (premultiplied): as
    /// [`Self::canvas_thumbnail`], but without the private layers, so a private insert or paste
    /// never shows in the replay or its video. None before the canvas exists, or while the frames
    /// are still laying a stroke's end after waiting for them a while.
    pub fn time_lapse_frame(&self, max_side: u32) -> Option<ThumbnailImage> {
        // read once the frames have laid what they lay a share at a time (a stroke's end), which
        // the read would otherwise lay at once, touches and frames waiting on it; strokes ending
        // one after another, each with its end still being laid, none is read (the frame after
        // the next stroke has it)
        if !self.shared.await_frames_laid() {
            return None;
        }
        // the copy started under the lock, waited for once it is let go: touches and frames go
        // on while the GPU copies it
        let pending = {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            // (a device lost reads back nothing)
            let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref().filter(|g| !g.is_lost())) else {
                return None;
            };
            let private = st.doc.private_layers();
            canvas.start_composite_thumbnail_without(gpu, &mut st.doc, max_side, &private)
        };
        let t = pending.pixels().ok()?;
        Some(ThumbnailImage { width: t.width, height: t.height, rgba: t.rgba })
    }

    /// Records the canvas as `lapse`'s next frame (unless it is the same as the last), read back
    /// at the size frames are kept (not the video's): the picture stays in the core, never
    /// crossing to the app and back. It is taken from the composite in a frame that has laid the
    /// change: while frames are being drawn, the first frame that has laid what the frames lay a
    /// share at a time (a stroke's end) takes the picture, its copy started on the GPU after that
    /// frame's work and made into the frame on a thread of its own, in order; the call returns at
    /// once (true). Nothing waits for the frames or lays their work at once,
    /// and a stroke right after another doesn't leave the first one's frame out. With no frames
    /// drawn (the app away, an artwork never shown) it is taken now and kept before this returns:
    /// whether it was. False before the canvas exists, while it doesn't record, or while it waits for
    /// room on a full storage.
    pub fn record_time_lapse(&self, lapse: std::sync::Arc<crate::timelapse::TimeLapse>) -> bool {
        if !lapse.recording() {
            return false;
        }
        // the storage full: nothing read back or encoded only to be refused, until a save of the
        // artwork works again (which then says there is room)
        if lapse.waits_for_room() {
            self.shared.found_full.store(true, std::sync::atomic::Ordering::Relaxed);
            return false;
        }
        let keeper = {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            // (a device lost reads back nothing: no frame, nor an error each change)
            if st.canvas.is_none() || st.gpu.is_none() || st.lost_device() {
                return false;
            }
            if st.frames_drawn() {
                st.lapse_wanted = Some(lapse);
                self.shared.frame(st);
                return true;
            }
            st.lapse_keeper.clone()
        };
        // none drawn: taken now, those taken before kept first, so the count tells of this one
        keeper.settle(crate::timelapse::KEEP_MOST);
        let before = lapse.count();
        {
            let mut st = self.shared.lock();
            st.lapse_wanted = Some(std::sync::Arc::clone(&lapse));
            st.take_lapse_picture(true);
        }
        keeper.settle(crate::timelapse::KEEP_MOST);
        lapse.count() > before
    }

    /// Takes a time-lapse frame asked for and not taken yet (the frames stopped before laying what
    /// it waited for), laying that at once, and waits until every frame taken is kept (at most
    /// [`crate::timelapse::KEEP_MOST`]): the app may make a video of them next.
    pub(crate) fn keep_time_lapse(&self) {
        let keeper = {
            let mut st = self.shared.lock();
            st.take_lapse_picture(true);
            st.lapse_keeper.clone()
        };
        keeper.settle(crate::timelapse::KEEP_MOST);
    }

    /// Each paint layer's and mask's pixels' version, the queued work done first: a thumbnail
    /// need only be read again when its layer's is new. Read beside the frames (see
    /// [`crate::Shared::lock_beside_frames`]): once they have laid what they lay a share at a time,
    /// or, still laying it after a while, as far as they have laid it.
    pub fn layer_versions(&self) -> Vec<LayerVersion> {
        let (mut guard, laid) = self.shared.lock_beside_frames();
        let st = &mut *guard;
        if laid {
            st.flush();
        }
        let Some(canvas) = st.canvas.as_ref() else {
            // before the canvas is made, those whose thumbnails were kept with the artwork (see
            // `layer_thumbnail`), at a version no canvas's layer has: read again once it is made
            return st
                .doc
                .layers()
                .iter()
                .filter(|l| l.kind != LayerKind::Group && st.opened_thumbnails.contains_key(&l.id))
                .map(|l| LayerVersion { id: l.id.0, version: 0 })
                .collect();
        };
        st.doc
            .layers()
            .iter()
            .filter(|l| l.kind != LayerKind::Group)
            .map(|l| LayerVersion { id: l.id.0, version: canvas.layer_version(l.id) })
            .collect()
    }

    /// The layer scaled to fit `max_side` pixels; before the canvas exists, its thumbnail kept with
    /// the artwork, or none.
    pub fn layer_thumbnail(&self, id: u64, max_side: u32) -> Option<ThumbnailImage> {
        let id = LayerId(id);
        // (an artwork of big layers takes a while to make its canvas of: the Layers panel shows
        // them meanwhile as they were saved)
        let (kept, queue) = {
            let st = self.shared.lock();
            let kept = if st.canvas.is_none() { st.opened_thumbnails.get(&id).cloned() } else { None };
            (kept, st.gpu.as_ref().map(|gpu| gpu.queue.clone()))
        };
        if let Some(path) = kept {
            return crate::project::read_layer_thumbnail(&path, max_side);
        }
        // the GPU's backlog that the read's own submissions would wait for in its hold of the
        // canvas waited for first, with it let go
        if let Some(queue) = queue {
            queue.catch_up();
        }
        // each read started under the lock and waited for once it is let go, so touches and
        // frames go on meanwhile (thumbnails are read after every change while Layers is open)
        let no_canvas = || procraft_gpu::GpuError::Readback("no canvas".into());
        let read = || -> Result<Option<procraft_gpu::Thumbnail>, procraft_gpu::GpuError> {
            // (beside the frames, once they have laid a heavy stroke's end rather than all the rest
            // of it at once; still laying it after a while, none: the layer is part laid, perhaps
            // half laid again, a picture that never showed, and the app keeps the one it has)
            let first = {
                let (mut guard, laid) = self.shared.lock_beside_frames();
                let st = &mut *guard;
                let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) else { return Err(no_canvas()) };
                if !laid {
                    return Ok(None);
                }
                canvas.start_layer_thumbnail(gpu, &mut st.doc, id, max_side)?
            };
            let (coarse, mask) = match first {
                procraft_gpu::LayerThumbnailStep::Ready(t) => return Ok(Some(t)),
                procraft_gpu::LayerThumbnailStep::Coarse { pending, mask } => (pending.pixels()?, mask),
            };
            let fine = {
                let mut guard = self.shared.lock();
                let st = &mut *guard;
                let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) else { return Err(no_canvas()) };
                // (a stroke ended meanwhile being laid again: none, as above)
                if canvas.relaying() {
                    return Ok(None);
                }
                canvas.start_layer_thumbnail_fine(gpu, id, &coarse, mask, max_side)?
            };
            fine.pixels().map(Some)
        };
        match read() {
            Ok(t) => t.map(|t| ThumbnailImage { width: t.width, height: t.height, rgba: t.rgba }),
            Err(e) => {
                log::warn!("thumbnail: {e}");
                None
            }
        }
    }
}

/// Whether layer `id` exists and `differs` holds for it.
fn changed(d: &Document, id: u64, differs: impl FnOnce(&procraft_engine::document::Layer) -> bool) -> bool {
    d.layer(LayerId(id)).is_some_and(differs)
}

impl CanvasSession {
    /// A copy of layer `id` above it, and made current: an undo step called `name`, `then` seeing
    /// to the document with the copy in it. None if there is no room.
    pub(crate) fn duplicated(&self, id: u64, name: &str, then: impl FnOnce(&mut Document, LayerId)) -> Option<u64> {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        st.settle();
        let before = st.doc.clone();
        let unit = st.doc.layer(LayerId(id)).map_or(0, |_| {
            st.doc
                .pixel_layer_ids()
                .filter(|&l| {
                    l == LayerId(id) || st.doc.is_inside(l, LayerId(id)) || st.doc.mask_of(LayerId(id)) == Some(l)
                })
                .count()
        });
        if !st.doc.has_room(unit) {
            return None;
        }
        let (copy, pairs) = st.doc.duplicate(LayerId(id))?;
        then(&mut st.doc, copy);
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.name_next_step(name);
            canvas.duplicate_layers(pairs, before);
        } else {
            // its canvas not made yet: each copy waits for it with its layer's pixels as opened
            let copies: Vec<_> = pairs
                .iter()
                .filter_map(|(from, to)| {
                    st.pending_pixels.iter().find(|(at, _)| at == from).map(|(_, p)| (*to, p.clone()))
                })
                .collect();
            st.pending_pixels.extend(copies);
        }
        st.revision += 1;
        self.shared.frame(st);
        Some(copy.0)
    }

    /// Merges what is chosen, or the layers between `between` (chosen first).
    fn merge_chosen(&self, between: Option<(LayerId, LayerId)>) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        st.settle();
        if st.pixels_waiting() {
            return false;
        }
        // a mask pinched into its own layer is merged into it
        if let Some((a, b)) = between {
            let mask_of = |m: LayerId, l: LayerId| {
                st.doc.layer(m).is_some_and(|m| m.kind == LayerKind::Mask && m.parent == Some(l))
            };
            let mask = if mask_of(a, b) { Some((a, b)) } else { mask_of(b, a).then_some((b, a)) };
            if let Some((mask, layer)) = mask {
                if [mask, layer].iter().any(|l| st.doc.layer(*l).is_none() || st.doc.is_locked(*l)) {
                    return false;
                }
                let before = st.doc.clone();
                if let Some(canvas) = st.canvas.as_mut() {
                    canvas.name_next_step("merge mask");
                    canvas.apply_mask(layer, mask, before);
                }
                st.doc.delete_layer(mask);
                st.doc.set_current(layer);
                st.doc.rasterize(layer);
                st.revision += 1;
                self.shared.frame(st);
                return true;
            }
        }
        let chosen_before = st.doc.clone();
        if let Some((a, b)) = between
            && !st.doc.choose_between(a, b)
        {
            return false;
        }
        let Some((base, uppers)) = st.doc.merge_chosen_plan() else {
            st.doc = chosen_before;
            return false;
        };
        // undone, the layers come back chosen as they were before the pinch
        let before = chosen_before;
        // a group at the bottom goes whole: flattened into one layer first (named after its bottom
        // layer), which the rest merge into, the two one step
        let lower = if st.doc.layer(base).is_some_and(|l| l.kind == LayerKind::Group) {
            let Some(flat) = st.doc.flatten(base) else {
                st.doc = before;
                return false;
            };
            if let Some(canvas) = st.canvas.as_mut() {
                canvas.mark_steps();
                canvas.name_next_step("merge layers");
                canvas.flatten_group(base, flat, before.clone());
            }
            if uppers.is_empty() {
                st.doc.clear_picks();
                if let Some(canvas) = st.canvas.as_mut() {
                    canvas.collapse_steps();
                }
                st.revision += 1;
                self.shared.frame(st);
                return true;
            }
            flat
        } else {
            base
        };
        let flattened = lower != base;
        // the merge draws into the flattened layer, as the document now has it
        let before = if flattened { st.doc.clone() } else { before };
        // the layer below changes only where they (a group's layers within it) are painted: only
        // that much is kept for undo, where the GPU can tell
        st.flush();
        let painted: Vec<LayerId> = uppers
            .iter()
            .flat_map(|&u| {
                if st.doc.layer(u).is_some_and(|l| l.kind == LayerKind::Group) { st.doc.contents(u) } else { vec![u] }
            })
            .collect();
        // (a filter layer among them changes it wherever it is: all of it kept)
        let filters = painted.iter().any(|&l| st.doc.layer(l).is_some_and(|l| l.filter.is_some()));
        let within = match (st.canvas.as_ref(), st.gpu.as_ref()) {
            _ if filters => None,
            (Some(canvas), Some(gpu)) => canvas
                .painted_boxes_or_why(gpu, &painted)
                .into_iter()
                .try_fold(procraft_engine::geom::IRect::new(0, 0, 0, 0), |all, b| {
                    b.ok().map(|b| b.map_or(all, |b| if all.is_empty() { b } else { all.union(b) }))
                }),
            _ => None,
        };
        // each layer's mask applied to it first, as one step
        let masks = std::iter::once(lower)
            .chain(uppers.iter().copied())
            .filter_map(|l| st.doc.mask_of(l).map(|m| (l, m)))
            .collect();
        let drop_lower = st.doc.layer(lower).is_some_and(|l| !l.visible);
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.name_next_step("merge layers");
            canvas.merge_layers_with_masks(uppers.clone(), lower, masks, drop_lower, before, within);
            if flattened {
                canvas.collapse_steps();
            }
        }
        let had = st.doc.layers().len();
        st.doc.finish_merge_chosen(lower, &uppers);
        note_layers("merge layers", had, &st.doc);
        st.revision += 1;
        self.shared.frame(st);
        true
    }

    /// An undoable change to the document, called `name` by undo and redo; `f` returns `Some`
    /// when it changed something (and must leave the document alone otherwise).
    pub(crate) fn change<T>(&self, name: &str, f: impl FnOnce(&mut Document) -> Option<T>) -> Option<T> {
        self.change_noted(name, None, f)
    }

    /// [`CanvasSession::change`], noted in the actions trail: as a layer `moved` (or the current
    /// one, `Some(None)`) from its place to its new one, or as a change to the layers.
    fn change_noted<T>(
        &self,
        name: &str,
        moved: Option<Option<LayerId>>,
        f: impl FnOnce(&mut Document) -> Option<T>,
    ) -> Option<T> {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        st.settle();
        let before = st.doc.clone();
        let out = f(&mut st.doc)?;
        note_change(name, moved, &before, &st.doc);
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.name_next_step(name);
            // (another layer chosen, nothing else: the composite's caches kept, #484)
            if only_chosen(&before, &st.doc) {
                canvas.record_chosen(before);
            } else {
                canvas.record_document(before);
            }
        }
        st.revision += 1;
        self.shared.frame(st);
        Some(out)
    }

    /// A change made continuously, called `name` by undo and redo: shown at once, recorded as one
    /// step when `done`.
    pub(crate) fn change_live(&self, name: &str, done: bool, f: impl FnOnce(&mut Document) -> bool) -> bool {
        self.change_live_of(name, done, None, f)
    }

    /// [`CanvasSession::change_live`] of the settings of layer `dragged`, if one: it composites
    /// live with the layers worked on until the change is done, the composite's caches kept as
    /// they are meanwhile (see `Canvas::settings_dragged`).
    pub(crate) fn change_live_of(
        &self,
        name: &str,
        done: bool,
        dragged: Option<LayerId>,
        f: impl FnOnce(&mut Document) -> bool,
    ) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        if st.pending_name.as_deref() != Some(name) && (st.pending_doc.is_some() || name == BLEND_MODE_STEP) {
            st.settle();
        }
        let before = st.doc.clone();
        if !f(&mut st.doc) {
            return false;
        }
        st.pending_doc.get_or_insert(before);
        st.pending_name = Some(name.to_owned());
        if let Some(canvas) = st.canvas.as_mut() {
            canvas.settings_dragged(dragged);
        }
        if done {
            st.settle();
            note_layers(name, st.doc.layers().len(), &st.doc);
        }
        st.revision += 1;
        self.shared.frame(st);
        true
    }
}

/// Whether `after` differs from `before` only in which layers are chosen (the current one, those
/// picked).
fn only_chosen(before: &Document, after: &Document) -> bool {
    let mut chosen = before.clone();
    chosen.clear_picks();
    chosen.set_current(after.current());
    for id in after.picked() {
        chosen.toggle_pick(id);
    }
    chosen == *after
}

/// The change `name` from `before` to `after` noted in the actions trail: a layer moved (`moved`:
/// which, or the current one) from its place to its new one (counted from the bottom), or else
/// as a change to the layers (see [`note_layers`]).
fn note_change(name: &str, moved: Option<Option<LayerId>>, before: &Document, after: &Document) {
    use crate::trail::{Act, Name, note_named};
    let place = |doc: &Document, id: LayerId| doc.layers().iter().position(|l| l.id == id).map_or(-1, |i| i as i64);
    match moved {
        Some(which) => {
            let id = which.unwrap_or_else(|| before.current());
            let to = [place(before, id), place(after, id), after.layers().len() as i64];
            note_named(Act::LayerMoved, Name::step(name), to);
        }
        None => note_layers(name, before.layers().len(), after),
    }
}

/// The change `name` to the layers, `before` of them before it, noted in the actions trail: how
/// many there are now, and where the current one is (from the bottom).
pub(crate) fn note_layers(name: &str, before: usize, after: &Document) {
    use crate::trail::{Act, Name, note_named};
    let current = after.layers().iter().position(|l| l.id == after.current()).map_or(-1, |i| i as i64);
    note_named(Act::Layers, Name::step(name), [before as i64, after.layers().len() as i64, current]);
}

impl crate::State {
    /// The layers an edit of what is chosen works on (a transform, Liquify): with several chosen
    /// or a group current, every paint layer chosen or in a chosen group; else the current layer.
    /// Only those that can change: unlocked, shown, and not drawn from data (`also` lets one of
    /// those in).
    pub(crate) fn edited_layers_but(&self, also: impl Fn(LayerId) -> bool) -> Vec<LayerId> {
        let doc = &self.doc;
        let changes = |l: &procraft_engine::document::Layer| {
            (!doc.is_locked(l.id) && l.visible && !l.drawn_from_data()) || also(l.id)
        };
        let chosen = doc.chosen();
        let current = doc.current();
        let group = doc.layer(current).is_some_and(|l| l.kind == LayerKind::Group);
        if chosen.len() > 1 || group {
            doc.layers()
                .iter()
                .filter(|l| l.kind == LayerKind::Paint && changes(l))
                .filter(|l| chosen.iter().any(|c| *c == l.id || doc.is_inside(l.id, *c)))
                .map(|l| l.id)
                .collect()
        } else {
            doc.layer(current).filter(|l| changes(l)).map(|_| current).into_iter().collect()
        }
    }

    /// [`State::edited_layers_but`] with none let in.
    pub(crate) fn edited_layers(&self) -> Vec<LayerId> {
        self.edited_layers_but(|_| false)
    }
}

/// Why the current layer takes no change (see [`CanvasSession::why_blocked`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Blocked {
    Locked,
    /// A layer that doesn't show: hidden itself, in a hidden group (a mask, on a hidden layer),
    /// or left out while another layer is shown alone.
    Hidden,
    EmptyGroup,
    /// On a model, every mesh a stroke is meant for is hidden.
    MeshHidden,
    /// On a model, every mesh a stroke is meant for is hidden or locked.
    MeshLocked,
    /// A group that doesn't show (as [`Blocked::Hidden`] is a layer).
    GroupHidden,
    /// A group is current where a stroke, a fill, an adjustment or a copy takes a layer
    /// ([`CanvasSession::why_unpainted`], [`CanvasSession::why_not_adjusted`]).
    Group,
    /// Several layers are chosen where an adjustment or a copy takes one.
    Several,
    /// Liquify on a layer whose alpha is locked ([`CanvasSession::why_not_adjusted`]).
    AlphaLocked,
}

/// Why a change to the current layer would go unseen (see [`CanvasSession::hidden_by`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum HiddenBy {
    /// Its own box is off.
    Itself,
    /// A mask whose layer is hidden.
    MaskLayer,
    /// A group it is in is hidden.
    Group,
    /// A group with something hidden in it.
    Inside,
    /// Left out while another layer is shown alone, and so is every layer picked with it.
    Solo,
}

/// What a drag of layer `id` takes along, and whether that is the chosen layers together: it with
/// its mask (or a group with what is in it), or, the current layer with others picked (or a picked
/// one), them all, a picked mask going with its layer.
fn moving(layers: &[LayerInfo], id: u64) -> Option<(std::collections::HashSet<u64>, bool)> {
    let l = layers.iter().find(|l| l.id == id)?;
    let together = layers.iter().any(|l| l.picked) && (l.current || l.picked);
    let unit = if together {
        layers.iter().filter(|c| c.current || c.picked).flat_map(|c| unit_of(layers, owner_of(layers, c))).collect()
    } else {
        unit_of(layers, l)
    };
    Some((unit, together))
}

/// A mask's layer; anything else itself.
fn owner_of<'a>(layers: &'a [LayerInfo], l: &'a LayerInfo) -> &'a LayerInfo {
    if l.kind == LayerType::Mask { layers.iter().find(|o| Some(o.id) == l.parent).unwrap_or(l) } else { l }
}

/// Whether `l` is somewhere inside group `group`.
fn is_inside(layers: &[LayerInfo], l: &LayerInfo, group: u64) -> bool {
    let mut at = owner_of(layers, l).parent;
    for _ in 0..layers.len() {
        let Some(id) = at else { return false };
        if id == group {
            return true;
        }
        at = layers.iter().find(|o| o.id == id).and_then(|o| o.parent);
    }
    false
}

/// The rows that go with `l`: it with its mask, or a group with everything in it.
fn unit_of(layers: &[LayerInfo], l: &LayerInfo) -> std::collections::HashSet<u64> {
    layers
        .iter()
        .filter(|o| {
            o.id == l.id
                || (o.kind == LayerType::Mask && o.parent == Some(l.id))
                || (l.kind == LayerType::Group && is_inside(layers, o, l.id))
        })
        .map(|o| o.id)
        .collect()
}

impl CanvasSession {
    /// What a drop of layer `id` (none: layers brought in) is weighed by: the rows it takes along,
    /// and the panel's other rows shown (a closed group's layers left out), top down, without
    /// their spans.
    fn drop_order(&self, id: Option<u64>) -> (std::collections::HashSet<u64>, Vec<DropRow>) {
        let layers = self.layers();
        let unit = id.and_then(|id| moving(&layers, id)).map(|(unit, _)| unit).unwrap_or_default();
        let by_id: std::collections::HashMap<u64, &LayerInfo> = layers.iter().map(|l| (l.id, l)).collect();
        let by_id = &by_id;
        // the groups a row is in, innermost first (a mask's, its layer's)
        let groups = |l: &LayerInfo| {
            let mut at =
                if l.kind == LayerType::Mask { l.parent.and_then(|p| by_id.get(&p)?.parent) } else { l.parent };
            std::iter::from_fn(move || {
                let g = at?;
                at = by_id.get(&g).and_then(|o| o.parent);
                Some(g)
            })
            .take(layers.len())
        };
        let closed = |g: u64| by_id.get(&g).is_some_and(|o| o.collapsed);
        let shown: Vec<&LayerInfo> =
            layers.iter().filter(|l| !unit.contains(&l.id) && !groups(l).any(closed)).collect();
        let order = shown
            .iter()
            .enumerate()
            .map(|(k, l)| {
                let next = shown.get(k + 1);
                DropRow {
                    id: l.id,
                    span: None,
                    last_in_group: groups(l).next().is_some_and(|g| next.is_none_or(|n| !groups(n).any(|o| o == g))),
                    holdable: l.kind != LayerType::Mask,
                }
            })
            .collect();
        (unit, order)
    }

    /// A new empty layer above the current one, as [`CanvasSession::add_layer`] adds, telling no
    /// plugin: for the core's own work that makes one (a picture of a model, a selection copied to a
    /// layer, a plugin's own).
    pub(crate) fn add_layer_quietly(&self) -> u64 {
        self.change("new layer", |d| d.has_room(1).then(|| d.add_layer().0)).unwrap_or(0)
    }
}

impl crate::State {
    /// Whether layers' pixels as opened are still waiting for the canvas (an artwork opened and
    /// not shown yet, its canvas still being made, or one that couldn't be made): a change that
    /// needs them (a merge, a group flattened) waits for it, as made without them it would take
    /// away layers whose paint was never on it, lost at the next save.
    pub(crate) fn pixels_waiting(&self) -> bool {
        self.canvas.is_none() && !self.pending_pixels.is_empty()
    }

    /// Takes the time-lapse frame asked for (see [`CanvasSession::record_time_lapse`]), if there
    /// is one: in a frame (`at_once` false) once the frames have laid what they lay a share at a
    /// time, an open shape's stroke among it (not the stroke the pen is drawing), and the caches are
    /// whole (else a frame after this one does, more asked for until then), and once a change made
    /// continuously (a slider dragged) is done, as it is one step (the frame after it takes it: the
    /// apps ask for one at each of its moves, and each frame of the drag took one); otherwise now,
    /// laying that at once. Its picture
    /// (private layers left out, so a private insert never shows in the replay or its video) is
    /// only started on the GPU here and handed to the keeper, never waited for. (Taken while a big
    /// shape's stroke was still being laid a share a frame, the render it is read with laid all
    /// that was left at once: the app asks for a frame as the pen lifts, and the frame after a big
    /// shape of a heavy brush was dragged about held the canvas for a minute and more.)
    pub(crate) fn take_lapse_picture(&mut self, at_once: bool) {
        if self.lapse_wanted.is_none() {
            return;
        }
        // a device lost reads back nothing: the frame asked for is let go
        if self.lost_device() {
            self.lapse_wanted = None;
            return;
        }
        let (Some(canvas), Some(gpu)) = (self.canvas.as_mut(), self.gpu.as_ref()) else { return };
        // (and an open shape's stroke still being laid: not the pen's own stroke, whose work comes as
        // it moves)
        let laying_shape = self.shape.is_some() && (canvas.catching_up() || canvas.relaying());
        // (a change still being made: its end asks for a frame, which takes it)
        if !at_once && self.pending_doc.is_some() {
            return;
        }
        if !at_once && (canvas.busy() || canvas.lays_over_frames() || laying_shape) {
            self.needs_frame = true;
            return;
        }
        let Some(lapse) = self.lapse_wanted.take() else { return };
        if !lapse.recording() {
            return;
        }
        let private = self.doc.private_layers();
        let picture =
            canvas.start_composite_thumbnail_without(gpu, &mut self.doc, crate::timelapse::FRAME_SIDE, &private);
        self.lapse_keeper.keep(lapse, picture);
    }
}

#[cfg(test)]
mod tests {
    use super::RowDrop::{Above, Below, Bottom, Onto, Stays};
    use super::{DropRow, LayerType, ShownRow, layer_row_opens, only_chosen, place_drop};
    use crate::CanvasSession;
    use procraft_engine::document::Document;

    /// Another layer chosen, or one picked, is a change of what is chosen alone (the composite's
    /// caches are kept: #484); one hidden, renamed or added is not, nor one chosen with it.
    #[test]
    fn only_another_layer_chosen_keeps_to_what_is_chosen() {
        let mut before = Document::new(64, 64);
        let a = before.add_layer();
        let b = before.add_layer();
        assert!(before.set_current(a));
        let mut after = before.clone();
        assert!(after.set_current(b));
        assert!(only_chosen(&before, &after), "another layer chosen");
        assert!(after.toggle_pick(a));
        assert!(only_chosen(&before, &after), "and one picked");
        assert!(only_chosen(&before, &before.clone()), "nothing changed");
        let mut hidden = after.clone();
        assert!(hidden.set_visible(a, false));
        assert!(!only_chosen(&before, &hidden), "one hidden as well");
        let mut added = before.clone();
        added.add_layer();
        assert!(!only_chosen(&before, &added), "one added (and chosen)");
    }

    /// As measured on the iPad, slow swipes across a shut row: 21.5 points or more opened it all,
    /// 20 or less sprang back, and so did a quick 15-point flick; an open row swiped back shut at
    /// 4 points already. Before, a shut row took a quarter of its buttons' reach (64 points).
    #[test]
    fn a_layer_s_row_opens_past_a_slight_swipe_and_shuts_at_any_swipe_back() {
        for moved in [-21.5f32, -23.0, -30.0, -60.0, -200.0] {
            assert!(layer_row_opens(moved, false), "shut, {moved} points");
        }
        for moved in [-20.0f32, -18.0, -15.0, -8.0, 0.0, 10.0] {
            assert!(!layer_row_opens(moved, false), "shut, {moved} points");
        }
        for moved in [4.0f32, 9.0, 15.0, 30.0] {
            assert!(!layer_row_opens(moved, true), "open, {moved} points back");
        }
        for moved in [0.0f32, 1.0, -20.0] {
            assert!(layer_row_opens(moved, true), "open, {moved} points");
        }
    }

    #[test]
    fn a_row_dropped_by_another_goes_above_or_below_it_with_its_mask() {
        let s = CanvasSession::new(64, 64);
        let bottom = s.layers().first().map(|l| l.id).unwrap_or_default();
        let middle = s.add_layer();
        let top = s.add_layer();
        let order = |s: &CanvasSession| {
            s.layers().iter().filter(|l| l.kind != super::LayerType::Mask).map(|l| l.id).collect::<Vec<_>>()
        };
        assert_eq!(order(&s), vec![top, middle, bottom]);
        assert!(s.drop_row(bottom, Above { target: top }));
        assert_eq!(order(&s), vec![bottom, top, middle]);
        assert!(s.drop_row(bottom, Below { target: middle }));
        assert_eq!(order(&s), vec![top, middle, bottom]);
        assert!(!s.drop_row(top, Above { target: top }), "onto itself it stays");
        assert_eq!(s.why_blocked(), None);
        s.set_layer_locked(top, true);
        assert_eq!(s.why_blocked(), Some(super::Blocked::Locked));
        s.set_layer_locked(top, false);
        s.set_layer_visible(top, false);
        assert_eq!(s.why_blocked(), Some(super::Blocked::Hidden));
        s.set_layer_visible(top, true);
        // a layer's mask goes with it
        let mask = s.add_mask(middle).unwrap_or_default();
        assert!(s.drop_row(middle, Above { target: top }));
        let ids: Vec<u64> = s.layers().iter().map(|l| l.id).collect();
        let at = |id| ids.iter().position(|&i| i == id).unwrap_or(usize::MAX);
        assert!(at(mask) < at(middle) && at(middle) < at(top), "{ids:?}");
        assert!(!s.drop_row(middle, Above { target: mask }), "onto its own mask it stays");
        let mut with = s.moving_with(middle);
        with.sort_unstable();
        let mut expected = vec![middle, mask];
        expected.sort_unstable();
        assert_eq!(with, expected);
    }

    /// Top down: x, a, the group (c1, c2), b; x current. Returns the session and the ids.
    fn grouped() -> (std::sync::Arc<CanvasSession>, [u64; 6]) {
        let s = CanvasSession::new(64, 64);
        let b = s.layers().first().map(|l| l.id).unwrap_or_default();
        let c2 = s.add_layer();
        let c1 = s.add_layer();
        s.pick_layer(c2);
        let g = s.group_picked();
        s.select_layer(g);
        let a = s.add_layer();
        let x = s.add_layer();
        let ids = [x, a, g, c1, c2, b];
        let order: Vec<u64> = s.layers().iter().map(|l| l.id).collect();
        assert_eq!(order, ids);
        (s, ids)
    }

    /// The rows shown, laid out down from 0 as the panel does: a group 44 high, a layer 69, 1
    /// apart; `skip`: rows scrolled away.
    fn laid_out(s: &CanvasSession, skip: &[u64]) -> Vec<ShownRow> {
        let layers = s.layers();
        let closed: Vec<u64> = layers.iter().filter(|l| l.collapsed).map(|l| l.id).collect();
        let mut y = 0.0;
        let mut rows = Vec::new();
        for l in &layers {
            if closed.iter().any(|g| super::is_inside(&layers, l, *g)) {
                continue;
            }
            let h = if l.kind == LayerType::Group { 44.0 } else { 69.0 };
            if !skip.contains(&l.id) {
                rows.push(ShownRow { id: l.id, top: y, bottom: y + h });
            }
            y += h + 1.0;
        }
        rows
    }

    fn parent(s: &CanvasSession, id: u64) -> Option<u64> {
        s.layers().into_iter().find(|l| l.id == id).and_then(|l| l.parent)
    }

    fn order(s: &CanvasSession) -> Vec<u64> {
        s.layers().iter().map(|l| l.id).collect()
    }

    #[test]
    fn a_row_let_go_by_an_open_group_goes_in_only_among_its_layers() {
        let (s, [x, a, g, c1, c2, b]) = grouped();
        let rows = laid_out(&s, &[]);
        // x 0..69, a 70..139, the group 140..184, c1 185..254, c2 255..324, b 325..394
        let at = |y: f32| s.row_drop(Some(x), rows.clone(), y, None);
        assert_eq!(at(30.0), Stays, "over its own row");
        assert_eq!(at(80.0), Above { target: a });
        assert_eq!(at(130.0), Above { target: g }, "the lower half of the row over the group: above it, out of it");
        assert_eq!(at(150.0), Above { target: g }, "the group's upper half: above it");
        assert_eq!(at(175.0), Above { target: c1 }, "the open group's lower half: in it at its top");
        assert_eq!(at(240.0), Above { target: c2 });
        assert_eq!(at(310.0), Below { target: c2 }, "its last layer's lower half: in it at its bottom");
        assert_eq!(at(324.5), Above { target: b }, "between the group and the row under it: out of it");
        assert_eq!(at(330.0), Above { target: b });
        assert_eq!(at(390.0), Bottom);
        assert_eq!(at(500.0), Bottom);
        // let go there: in or out of the group as placed
        assert!(s.drop_row(x, at(330.0)));
        assert_eq!(parent(&s, x), None);
        assert_eq!(order(&s), [a, g, c1, c2, x, b]);
        let rows = laid_out(&s, &[]);
        // a 0..69, the group 70..114, c1 115..184, c2 185..254, x 255..324: c2's lower half
        assert!(s.drop_row(x, s.row_drop(Some(x), rows, 240.0, None)));
        assert_eq!(parent(&s, x), Some(g), "on its last layer's lower half");
        assert_eq!(order(&s), [a, g, c1, c2, x, b]);
    }

    #[test]
    fn a_row_let_go_by_a_closed_group_goes_by_it_and_into_it_only_held_onto_its_row() {
        let (s, [x, a, g, _, _, b]) = grouped();
        s.set_group_collapsed(g, true);
        let rows = laid_out(&s, &[]);
        // x 0..69, a 70..139, the group 140..184, b 185..254
        let at = |y: f32, held| s.row_drop(Some(x), rows.clone(), y, held);
        assert_eq!(at(80.0, None), Above { target: a });
        assert_eq!(at(150.0, None), Above { target: g });
        assert_eq!(at(175.0, None), Above { target: b }, "the closed group's lower half: under it, out of it");
        assert_eq!(at(190.0, None), Above { target: b });
        // held over its row, anywhere on it: onto it
        assert_eq!(at(150.0, Some(g)), Onto { target: g });
        assert_eq!(at(175.0, Some(g)), Onto { target: g });
        assert_eq!(at(190.0, Some(g)), Above { target: b }, "moved off the row held over");
        assert!(s.drop_row(x, at(175.0, None)));
        assert_eq!(parent(&s, x), None);
        let rows = laid_out(&s, &[]);
        // a 0..69, the group 70..114, x 115..184
        let onto = s.row_drop(Some(x), rows, 100.0, Some(g));
        assert_eq!(onto, Onto { target: g });
        assert!(s.drop_row(x, onto));
        assert_eq!(parent(&s, x), Some(g));
        let ids = order(&s);
        assert_eq!(ids.iter().position(|i| *i == x), Some(2), "at the group's top: {ids:?}");
    }

    #[test]
    fn a_row_held_onto_a_layer_makes_a_group_with_it_but_never_onto_a_mask() {
        let (s, [x, a, ..]) = grouped();
        let mask = s.add_mask(a).unwrap_or_default();
        s.select_layer(x);
        let rows = laid_out(&s, &[]);
        let row = |id| rows.iter().find(|r| r.id == id).copied().unwrap();
        let on_mask = row(mask).top + 10.0;
        assert_eq!(s.row_drop(Some(x), rows.clone(), on_mask, Some(mask)), Above { target: mask });
        let on_a = row(a).top + 10.0;
        let onto = s.row_drop(Some(x), rows, on_a, Some(a));
        assert_eq!(onto, Onto { target: a });
        assert!(s.drop_row(x, onto));
        let group = parent(&s, a).unwrap();
        assert_eq!(parent(&s, x), Some(group));
        let layers = s.layers();
        let new = layers.iter().find(|l| l.id == group).unwrap();
        assert_eq!((new.kind, new.parent), (LayerType::Group, None));
    }

    #[test]
    fn a_group_s_last_layer_dragged_keeps_the_one_over_it_last_and_its_own_place_stays() {
        let (s, [_, _, g, c1, c2, b]) = grouped();
        let rows = laid_out(&s, &[]);
        let row = |id| rows.iter().find(|r| r.id == id).copied().unwrap();
        let at = |y: f32| s.row_drop(Some(c2), rows.clone(), y, None);
        assert_eq!(at(row(c2).top + 30.0), Stays);
        assert_eq!(at(row(c1).bottom - 5.0), Below { target: c1 }, "c1 is the group's last without it");
        assert_eq!(at(row(b).top + 5.0), Above { target: b });
        assert!(!s.drop_row(c2, at(row(c1).bottom - 5.0)), "where it was: nothing moves");
        // the group dragged: never into itself
        let at = |y: f32| s.row_drop(Some(g), rows.clone(), y, None);
        assert_eq!(at(row(c1).top + 5.0), Stays);
        assert_eq!(at(row(b).top + 5.0), Above { target: b });
    }

    #[test]
    fn rows_scrolled_away_still_place_a_drop_by_their_order() {
        let (s, [x, _, _, c1, c2, b]) = grouped();
        // only x, a, the group and c1 laid out
        let rows = laid_out(&s, &[c2, b]);
        let y = rows.iter().find(|r| r.id == c1).map_or(0.0, |r| r.bottom - 5.0);
        assert_eq!(s.row_drop(Some(x), rows.clone(), y, None), Above { target: c2 });
        assert_eq!(s.row_drop(Some(x), rows, 1000.0, None), Above { target: c2 });
        // layers brought in from elsewhere: nothing of theirs to stay by
        let rows = laid_out(&s, &[]);
        assert_eq!(s.row_drop(None, rows, 30.0, None), Above { target: x });
    }

    #[test]
    fn a_group_made_by_a_drop_offers_ungroup_and_is_ungrouped_or_deleted_whole() {
        let (s, [x, a, g, c1, c2, b]) = grouped();
        // x held onto a: a new group of the two
        assert!(s.drop_row(x, Onto { target: a }));
        let made = parent(&s, a).unwrap();
        let options: Vec<_> = s.layer_options(made).into_iter().map(|o| o.option).collect();
        assert!(options.contains(&super::LayerOption::Ungroup), "{options:?}");
        assert!(s.ungroup(made));
        assert_eq!((parent(&s, x), parent(&s, a)), (None, None));
        assert_eq!(order(&s), [x, a, g, c1, c2, b]);
        // a locked group stays; unlocked, it goes with what is in it, other layers beside it
        s.set_layer_locked(g, true);
        assert!(!s.delete_layer(g));
        s.set_layer_locked(g, false);
        assert!(s.delete_layer(g));
        assert_eq!(order(&s), [x, a, b]);
    }

    #[test]
    fn a_group_holding_every_layer_is_deleted_an_empty_layer_taking_its_place() {
        // (on a GPU, for the step to undo)
        let Some(s) = crate::tests::session(64, 64) else { return };
        // two layers dragged one onto the other: the group holds every layer
        let bottom = s.layers().first().map(|l| l.id).unwrap_or_default();
        let top = s.add_layer();
        assert!(s.drop_row(top, Onto { target: bottom }));
        let g = parent(&s, top).unwrap();
        assert!(s.delete_layer(g));
        let layers = s.layers();
        assert_eq!(layers.len(), 1, "{layers:?}");
        let left = &layers[0];
        assert!(left.kind == LayerType::Paint && left.parent.is_none() && left.current, "{left:?}");
        assert!(![g, top, bottom].contains(&left.id));
        assert_eq!(left.name, "Layer 1");
        // one step: undone, the group is back with both
        assert!(s.undo().is_some());
        assert_eq!(order(&s), [g, top, bottom]);
        // the last layer itself still stays
        let s = CanvasSession::new(64, 64);
        let only = s.layers().first().map(|l| l.id).unwrap_or_default();
        assert!(!s.delete_layer(only));
    }

    #[test]
    fn a_drop_is_placed_by_halves_of_rows_and_the_last_rows_of_groups() {
        let row = |id, top: f32, bottom: f32, last_in_group| DropRow {
            id,
            span: Some((top, bottom)),
            last_in_group,
            holdable: true,
        };
        // 1 at the top level; 2 the last in a group; 3 under it
        let rows = [row(1, 0.0, 10.0, false), row(2, 10.0, 20.0, true), row(3, 20.0, 30.0, false)];
        let place = |y, held| place_drop(&rows, y, false, held);
        assert_eq!(place(5.0, None), Above { target: 1 }, "a row's middle counts as its upper half");
        assert_eq!(place(5.1, None), Above { target: 2 });
        assert_eq!(place(15.1, None), Below { target: 2 });
        assert_eq!(place(25.1, None), Bottom);
        assert_eq!(place(-5.0, None), Above { target: 1 });
        assert_eq!(place(25.1, Some(3)), Onto { target: 3 });
        assert_eq!(place(25.1, Some(1)), Bottom, "held over a row it has left");
        assert_eq!(place_drop(&rows, 40.0, true, None), Stays, "over its own rows, past the others");
        assert_eq!(place_drop(&[], 40.0, false, None), Bottom);
    }
}
