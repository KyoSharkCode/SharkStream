//! The scenes and their sources, as they are saved (`escenas.json` in the
//! data folder). This is only the description; the engine builds the real
//! scenes from it.
//!
//! One scene, two layouts: every scene shows on both canvases (horizontal and
//! vertical) at once, and each of its sources exists once, with its own
//! visibility and place on each canvas.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::groups::Group;
use crate::i18n::tr;
use crate::log;
use crate::pending::PendingPlace;

/// The size of a new web page, in pixels: the one overlays are made for.
pub const BROWSER_WIDTH: u32 = 1920;
pub const BROWSER_HEIGHT: u32 = 1080;

/// The two canvases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Canvas {
    Horizontal,
    Vertical,
}

impl Canvas {
    pub const BOTH: [Canvas; 2] = [Canvas::Horizontal, Canvas::Vertical];

    /// The number the engine knows it by.
    pub fn index(self) -> i32 {
        match self {
            Canvas::Horizontal => 0,
            Canvas::Vertical => 1,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Canvas::Horizontal => tr("Horizontal", "Horizontal"),
            Canvas::Vertical => tr("Vertical", "Vertical"),
        }
    }

    /// One letter, for the buttons of each source.
    pub fn letter(self) -> &'static str {
        match self {
            Canvas::Horizontal => "H",
            Canvas::Vertical => "V",
        }
    }

    pub fn other(self) -> Canvas {
        match self {
            Canvas::Horizontal => Canvas::Vertical,
            Canvas::Vertical => Canvas::Horizontal,
        }
    }
}

/// What a layer shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Screen,
    Window,
    Game,
    Camera,
    Image,
    /// What an avatar application shares by Spout2.
    Spout,
    /// A web page: overlays, alerts, chat…
    Browser,
}

impl Kind {
    pub const ALL: [Kind; 7] =
        [Kind::Spout, Kind::Screen, Kind::Window, Kind::Game, Kind::Camera, Kind::Image, Kind::Browser];

    /// The source of the engine that does it.
    pub fn engine_type(self) -> &'static str {
        match self {
            Kind::Screen => "monitor_capture",
            Kind::Window => "window_capture",
            Kind::Game => "game_capture",
            Kind::Camera => "dshow_input",
            Kind::Image => "image_source",
            // Our own source (motor/puente/spout.c).
            Kind::Spout => "sharkstream_spout2",
            Kind::Browser => "browser_source",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Screen => tr("Pantalla", "Screen"),
            Kind::Window => tr("Ventana", "Window"),
            Kind::Game => tr("Juego", "Game"),
            Kind::Camera => tr("Cámara", "Camera"),
            Kind::Image => tr("Imagen", "Image"),
            Kind::Spout => tr("Avatar (Spout2)", "Avatar (Spout2)"),
            Kind::Browser => tr("Web (overlay)", "Web (overlay)"),
        }
    }

    /// Whether its picture can have a transparent background, so a stroke or a
    /// glow can go around it.
    pub fn takes_effects(self) -> bool {
        matches!(self, Kind::Spout | Kind::Image | Kind::Browser)
    }

    /// The settings of the page of its own a web source can have on the vertical
    /// canvas. Its sound goes to its own place, where nobody hears it, unless it
    /// is asked for: the page is usually the same alerts, which would sound twice.
    pub fn vertical_page(link: &str) -> Value {
        json!({ "url": link, "width": BROWSER_HEIGHT, "height": BROWSER_WIDTH, "reroute_audio": true })
    }

    /// The settings a new layer starts with.
    pub fn default_settings(self) -> Value {
        match self {
            // Any game in full screen, until one is chosen.
            Kind::Game => json!({ "capture_mode": "any_fullscreen" }),
            // A page the size of the horizontal canvas, as overlays are made.
            Kind::Browser => json!({ "url": "", "width": BROWSER_WIDTH, "height": BROWSER_HEIGHT }),
            _ => json!({}),
        }
    }

    /// Where a new layer starts: a capture fills the horizontal canvas and the
    /// top half of the vertical one; a camera or an image starts small.
    fn default_placement(self, canvas: Canvas) -> Placement {
        match (self, canvas) {
            (Kind::Camera | Kind::Image, Canvas::Horizontal) => Placement { x: 0.8, y: 0.75, w: 0.35, h: 0.35 },
            (Kind::Camera | Kind::Image, Canvas::Vertical) => Placement { x: 0.5, y: 0.78, w: 0.7, h: 0.35 },
            // The avatar: large, bottom right; in the vertical one, the lower half.
            (Kind::Spout, Canvas::Horizontal) => Placement { x: 0.78, y: 0.6, w: 0.44, h: 0.8 },
            (Kind::Spout, Canvas::Vertical) => Placement { x: 0.5, y: 0.74, w: 1.0, h: 0.52 },
            (_, Canvas::Horizontal) => Placement::FULL,
            (_, Canvas::Vertical) => Placement { x: 0.5, y: 0.25, w: 1.0, h: 0.5 },
        }
    }
}

/// The stroke and the glow around the picture of a source with a transparent
/// background. The sizes are for a picture 1080 high, so they do not change if
/// it comes larger or smaller.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Effects {
    pub stroke: bool,
    /// Red, green and blue.
    pub stroke_color: [u8; 3],
    pub stroke_size: f32,
    pub glow: bool,
    pub glow_color: [u8; 3],
    pub glow_size: f32,
    /// From 0 to 1.
    pub glow_strength: f32,
}

impl Default for Effects {
    fn default() -> Effects {
        Effects {
            stroke: false,
            stroke_color: [255, 255, 255],
            stroke_size: 6.0,
            glow: false,
            glow_color: [0x6F, 0xE3, 0xF0],
            glow_size: 60.0,
            glow_strength: 0.6,
        }
    }
}

impl Effects {
    pub const LARGEST_STROKE: f32 = 40.0;
    pub const LARGEST_GLOW: f32 = 200.0;

    fn is_default(&self) -> bool {
        *self == Effects::default()
    }

    /// What the filter of the engine takes (motor/puente/brillo.c), or nothing
    /// if both are off.
    pub fn settings(&self) -> Option<Value> {
        let color = |[red, green, blue]: [u8; 3]| u32::from_le_bytes([red, green, blue, 0]);
        (self.stroke || self.glow).then(|| {
            json!({
                "stroke": self.stroke,
                "stroke_color": color(self.stroke_color),
                "stroke_size": self.stroke_size.clamp(1.0, Effects::LARGEST_STROKE),
                "glow": self.glow,
                "glow_color": color(self.glow_color),
                "glow_size": self.glow_size.clamp(5.0, Effects::LARGEST_GLOW),
                // At the edge of the picture there is half the light: more than
                // twice leaves the edge at its brightest.
                "glow_strength": self.glow_strength.clamp(0.0, 1.0) * 3.0,
            })
        })
    }
}

/// Where a layer goes on its canvas: a box, centred at (`x`, `y`), `w` wide
/// and `h` high, all of them fractions of the canvas. The picture keeps its
/// shape inside the box.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(from = "SavedPlacement")]
pub struct Placement {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// A placement as saved, also the one of the first versions (one `size` for
/// both sides).
#[derive(Deserialize)]
struct SavedPlacement {
    x: f32,
    y: f32,
    #[serde(default)]
    w: Option<f32>,
    #[serde(default)]
    h: Option<f32>,
    #[serde(default)]
    size: Option<f32>,
}

impl From<SavedPlacement> for Placement {
    fn from(saved: SavedPlacement) -> Placement {
        let size = saved.size.unwrap_or(1.0);
        Placement { x: saved.x, y: saved.y, w: saved.w.unwrap_or(size), h: saved.h.unwrap_or(size) }
    }
}

impl Placement {
    pub const FULL: Placement = Placement { x: 0.5, y: 0.5, w: 1.0, h: 1.0 };
    /// The largest a box can be, in canvases: room to zoom into a part of the
    /// picture (an avatar on one side of a wide picture, on the vertical canvas).
    pub const LARGEST: f32 = 10.0;

    /// The same placement, kept inside sensible values.
    pub fn clamped(self) -> Placement {
        Placement {
            x: self.x.clamp(-4.5, 5.5),
            y: self.y.clamp(-4.5, 5.5),
            w: self.w.clamp(0.02, Placement::LARGEST),
            h: self.h.clamp(0.02, Placement::LARGEST),
        }
    }

    /// The same box, moved to the centre of the canvas.
    pub fn centred(self) -> Placement {
        Placement { x: 0.5, y: 0.5, ..self }
    }
}

/// How the picture of a layer is turned inside its box.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Transform {
    /// Clockwise, in degrees: 0, 90, 180 or 270.
    pub rotation: u16,
    /// Mirrored left to right, or upside down.
    pub flip_h: bool,
    pub flip_v: bool,
    /// The picture fills its box, losing its shape, instead of fitting in it.
    pub stretch: bool,
    /// What is cut off each side of the picture, before turning it.
    pub crop: Crop,
}

/// Pixels of the picture of a source cut off each side (of the picture as the
/// source gives it, before it is turned or mirrored).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Crop {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

impl Crop {
    /// The least of the picture a crop leaves, in pixels each way.
    pub const LEAST_VISIBLE: u32 = 8;

    /// This crop, made smaller where it would leave less than
    /// [`Crop::LEAST_VISIBLE`] of a picture of `width` x `height`.
    pub fn limited(self, width: u32, height: u32) -> Crop {
        let keep = |low: u32, high: u32, extent: u32| {
            let room = extent.saturating_sub(Crop::LEAST_VISIBLE);
            let low = low.min(room);
            (low, high.min(room - low))
        };
        let (left, right) = keep(self.left, self.right, width);
        let (top, bottom) = keep(self.top, self.bottom, height);
        Crop { left, top, right, bottom }
    }

    pub fn is_empty(self) -> bool {
        self == Crop::default()
    }

    /// The size left of a picture of `width` x `height` (at least one pixel).
    pub fn visible(self, width: u32, height: u32) -> (u32, u32) {
        (
            width.saturating_sub(self.left.saturating_add(self.right)).max(1),
            height.saturating_sub(self.top.saturating_add(self.bottom)).max(1),
        )
    }

    /// The side `side` (0 left, 1 top, 2 right, 3 bottom).
    pub fn side(self, side: usize) -> u32 {
        [self.left, self.top, self.right, self.bottom][side % 4]
    }

    pub fn with_side(self, side: usize, value: u32) -> Crop {
        let mut sides = [self.left, self.top, self.right, self.bottom];
        sides[side % 4] = value;
        Crop { left: sides[0], top: sides[1], right: sides[2], bottom: sides[3] }
    }
}

impl Transform {
    /// Turned a quarter: the picture lies on its side.
    pub fn sideways(self) -> bool {
        self.rotation % 180 == 90
    }

    /// The side of the picture of the source (0 left, 1 top, 2 right, 3
    /// bottom) that is seen on the side `seen` of the canvas: the picture is
    /// mirrored first and turned after.
    pub fn source_side(self, seen: usize) -> usize {
        let turned = (seen % 4 + 4 - (self.rotation as usize / 90) % 4) % 4;
        match turned {
            0 | 2 if self.flip_h => 2 - turned,
            1 | 3 if self.flip_v => 4 - turned,
            side => side,
        }
    }

    /// Turned by `degrees` more (clockwise; negative, the other way).
    pub fn rotated(self, degrees: i32) -> Transform {
        Transform { rotation: (self.rotation as i32 + degrees).rem_euclid(360) as u16, ..self }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub name: String,
    pub kind: Kind,
    /// The settings of its engine source, as the engine writes them.
    pub settings: Value,
    /// Shown on the horizontal canvas.
    #[serde(alias = "visible")]
    pub visible_h: bool,
    #[serde(alias = "placement")]
    pub placement_h: Placement,
    /// Shown on the vertical canvas (not in the scenes saved before it existed).
    #[serde(default)]
    pub visible_v: bool,
    #[serde(default = "full")]
    pub placement_v: Placement,
    /// How it is turned on each canvas.
    #[serde(default)]
    pub transform_h: Transform,
    #[serde(default)]
    pub transform_v: Transform,
    /// It cannot be moved by mistake.
    #[serde(default)]
    pub locked: bool,
    /// The layers with the same number (in any scene) show one and the same
    /// source: its name and its settings are common, its places are not. 0: the
    /// source is only of this layer.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub shared: u32,
    /// Its place on the horizontal canvas, brought from another program, until
    /// the size of its picture is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<PendingPlace>,
    /// The stroke and the glow of its source.
    #[serde(default, skip_serializing_if = "Effects::is_default")]
    pub effects: Effects,
    /// The settings of the source the vertical canvas shows instead, if it has
    /// one of its own (a web page with a version for each canvas).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical: Option<Value>,
    /// The group of its scene it is in, or 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub group: u32,
}

fn is_zero(number: &u32) -> bool {
    *number == 0
}

fn full() -> Placement {
    Placement::FULL
}

impl Layer {
    pub fn new(kind: Kind, name: String) -> Layer {
        Layer {
            name,
            kind,
            settings: kind.default_settings(),
            visible_h: true,
            placement_h: kind.default_placement(Canvas::Horizontal),
            visible_v: true,
            placement_v: kind.default_placement(Canvas::Vertical),
            transform_h: Transform::default(),
            transform_v: Transform::default(),
            locked: false,
            shared: 0,
            pending: None,
            effects: Effects::default(),
            vertical: None,
            group: 0,
        }
    }

    /// Finds out its place on the horizontal canvas, now that its picture is
    /// known to be `size`. Nothing to do if it had it already.
    pub fn settle(&mut self, size: (u32, u32)) {
        if let Some(pending) = self.pending.take() {
            (self.placement_h, self.transform_h) = pending.settle(size, self.transform_h.crop);
        }
    }

    /// Where a new layer of its kind starts on `canvas`.
    pub fn default_placement(&self, canvas: Canvas) -> Placement {
        match (canvas, &self.vertical) {
            // A page made for this canvas fills it.
            (Canvas::Vertical, Some(_)) => Placement::FULL,
            _ => self.kind.default_placement(canvas),
        }
    }

    pub fn transform(&self, canvas: Canvas) -> Transform {
        match canvas {
            Canvas::Horizontal => self.transform_h,
            Canvas::Vertical => self.transform_v,
        }
    }

    pub fn set_transform(&mut self, canvas: Canvas, transform: Transform) {
        match canvas {
            Canvas::Horizontal => self.transform_h = transform,
            Canvas::Vertical => self.transform_v = transform,
        }
    }

    pub fn visible(&self, canvas: Canvas) -> bool {
        match canvas {
            Canvas::Horizontal => self.visible_h,
            Canvas::Vertical => self.visible_v,
        }
    }

    pub fn set_visible(&mut self, canvas: Canvas, visible: bool) {
        match canvas {
            Canvas::Horizontal => self.visible_h = visible,
            Canvas::Vertical => self.visible_v = visible,
        }
    }

    pub fn placement(&self, canvas: Canvas) -> Placement {
        match canvas {
            Canvas::Horizontal => self.placement_h,
            Canvas::Vertical => self.placement_v,
        }
    }

    pub fn set_placement(&mut self, canvas: Canvas, placement: Placement) {
        match canvas {
            Canvas::Horizontal => self.placement_h = placement,
            Canvas::Vertical => self.placement_v = placement,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub name: String,
    /// From the top one (in front) to the bottom one.
    pub layers: Vec<Layer>,
    /// The groups its layers are in (see [`crate::groups`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Group>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Collection {
    pub scenes: Vec<Scene>,
    /// The scene on the canvas.
    pub current: usize,
}

impl Collection {
    /// The first collection: one scene with the screen (`monitor`, the one
    /// chosen before scenes existed; empty, the first one).
    pub fn first(monitor: &str) -> Collection {
        let mut screen = Layer::new(Kind::Screen, Kind::Screen.name().to_string());
        if !monitor.is_empty() {
            screen.settings = json!({ "monitor_id": monitor });
        }
        Collection { scenes: vec![Scene::new(tr("Escena", "Scene").to_string(), vec![screen])], current: 0 }
    }

    /// The scenes saved in `file`, if there are any that can be read. A file that
    /// cannot be is kept beside it, since the new scenes will take its place.
    pub fn load(file: &std::path::Path) -> Option<Collection> {
        let text = std::fs::read_to_string(file).ok()?;
        let read = Self::parse(&text);
        if read.is_none() {
            let _ = std::fs::copy(file, file.with_extension("ilegible.txt"));
        }
        read
    }

    fn parse(text: &str) -> Option<Collection> {
        match serde_json::from_str::<Collection>(text) {
            Ok(collection) if !collection.scenes.is_empty() => Some(collection.fixed()),
            Ok(_) => None,
            Err(error) => {
                log::warning(&format!("Escenas ilegibles: se empieza de nuevo ({error})"));
                None
            }
        }
    }

    /// Makes sure the current scene exists, that the layers that share a source
    /// say the same about it and that the groups are as they must be.
    pub(crate) fn fixed(mut self) -> Collection {
        self.current = self.current.min(self.scenes.len().saturating_sub(1));
        self.scenes.iter_mut().for_each(Scene::fix_groups);
        let mut sources: HashMap<u32, Layer> = HashMap::new();
        for layer in self.scenes.iter_mut().flat_map(|scene| &mut scene.layers).filter(|layer| layer.shared != 0) {
            let first = sources.entry(layer.shared).or_insert_with(|| layer.clone());
            if first.kind == layer.kind {
                (layer.name, layer.settings) = (first.name.clone(), first.settings.clone());
                (layer.effects, layer.vertical) = (first.effects, first.vertical.clone());
            } else {
                layer.shared = 0;
            }
        }
        self
    }

    /// The highest number in use for a shared source.
    pub fn last_shared(&self) -> u32 {
        self.scenes.iter().flat_map(|scene| &scene.layers).map(|layer| layer.shared).max().unwrap_or(0)
    }

    /// The scenes as a file to keep or to give, readable by [`crate::import`].
    /// Without `links`, the addresses of the web pages are left out: those of
    /// the overlays usually carry the key of their owner.
    pub fn export(&self, links: bool) -> String {
        let mut scenes = self.scenes.clone();
        if !links {
            for layer in scenes.iter_mut().flat_map(|scene| &mut scene.layers) {
                if layer.kind != Kind::Browser {
                    continue;
                }
                // Without its link there is no page of its own for the vertical canvas.
                layer.vertical = None;
                if let Some(settings) = layer.settings.as_object_mut() {
                    // The style can have addresses inside too.
                    for key in ["url", "local_file", "css"] {
                        settings.remove(key);
                    }
                }
            }
        }
        let file = json!({ "format": EXPORT_FORMAT, "scenes": scenes });
        serde_json::to_string_pretty(&file).unwrap_or_default()
    }

    pub fn save(&self, file: &std::path::Path) {
        let result = serde_json::to_string_pretty(self)
            .map_err(std::io::Error::other)
            .and_then(|text| crate::collections::write_whole(file, &text));
        if let Err(error) = result {
            log::warning(&format!("No se pudieron guardar las escenas: {error}"));
        }
    }

    /// A copy of `scene` after the ones there are.
    pub fn take(&mut self, scene: Scene) {
        let scenes = crate::import::joined(self, vec![scene]);
        self.scenes.extend(scenes);
    }
}

/// What a file of exported scenes says it is.
pub const EXPORT_FORMAT: &str = "sharkstream-escenas";

/// A name not used yet among `taken`: `base`, or `base 2`, `base 3`…
pub fn free_name<'a>(base: &str, taken: impl Iterator<Item = &'a str> + Clone) -> String {
    if !taken.clone().any(|name| name == base) {
        return base.to_string();
    }
    (2..).map(|number| format!("{base} {number}")).find(|name| !taken.clone().any(|used| used == name)).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_collection_shows_the_chosen_monitor() {
        let collection = Collection::first("monitor-2");
        assert_eq!(collection.scenes.len(), 1);
        let layer = &collection.scenes[0].layers[0];
        assert_eq!(layer.kind, Kind::Screen);
        assert_eq!(layer.settings["monitor_id"], "monitor-2");
        assert_eq!(layer.placement_h, Placement::FULL);
    }

    #[test]
    fn round_trip_and_repair() {
        let mut collection = Collection::first("");
        collection.scenes[0].layers.push(Layer::new(Kind::Camera, "Cámara".into()));
        collection.current = 7;
        let text = serde_json::to_string(&collection).unwrap();
        let loaded = Collection::parse(&text).expect("legible");
        assert_eq!(loaded.current, 0);
        assert_eq!(loaded.scenes[0].layers[1].kind, Kind::Camera);
        assert_eq!(Collection::parse(r#"{"scenes": [], "current": 0}"#), None);
        assert_eq!(Collection::parse("no es json"), None);
    }

    #[test]
    fn placements_are_kept_inside_sensible_values() {
        let wild = Placement { x: 9.0, y: -9.0, w: 0.0, h: 17.0 }.clamped();
        assert_eq!(wild, Placement { x: 5.5, y: -4.5, w: 0.02, h: 10.0 });
        assert_eq!(Placement { x: 0.1, y: 0.9, w: 0.3, h: 0.2 }.centred().x, 0.5);
    }

    #[test]
    fn scenes_of_the_first_versions_still_load() {
        let old = r#"{"scenes":[{"name":"Escena","layers":[{"name":"Cámara","kind":"camera","settings":{},
            "visible":true,"placement":{"x":0.8,"y":0.75,"size":0.35}}]}],"current":0}"#;
        let layer = &Collection::parse(old).expect("legible").scenes[0].layers[0];
        assert!(layer.visible_h);
        assert!(!layer.visible_v);
        assert_eq!(layer.placement_h, Placement { x: 0.8, y: 0.75, w: 0.35, h: 0.35 });
        assert_eq!(layer.placement_v, Placement::FULL);
        assert!(!layer.locked);
    }

    #[test]
    fn the_crop_leaves_some_picture() {
        let crop = Crop { left: 100, top: 0, right: 300, bottom: 50 };
        assert_eq!(crop.visible(1920, 1080), (1520, 1030));
        assert_eq!(Crop { left: 5000, ..crop }.visible(1920, 1080).0, 1);
        let limited = Crop { left: 1000, top: 0, right: 1000, bottom: 2000 }.limited(1920, 1080);
        assert_eq!(limited, Crop { left: 1000, top: 0, right: 912, bottom: 1072 });
        assert_eq!(crop.with_side(2, 7).right, 7);
        assert_eq!(crop.side(6), 300);
    }

    #[test]
    fn the_sides_seen_follow_the_turn_and_the_mirror() {
        let plain = Transform::default();
        assert_eq!((0..4).map(|seen| plain.source_side(seen)).collect::<Vec<_>>(), [0, 1, 2, 3]);
        // A quarter clockwise: the left of the source is seen at the top.
        let turned = plain.rotated(90);
        assert_eq!(turned.source_side(1), 0);
        assert_eq!(turned.source_side(2), 1);
        // Mirrored across: left and right swap, top and bottom stay.
        let mirrored = Transform { flip_h: true, ..plain };
        assert_eq!(mirrored.source_side(0), 2);
        assert_eq!(mirrored.source_side(1), 1);
        // Mirrored and turned: mirrored first, turned after.
        let both = Transform { flip_h: true, ..turned };
        assert_eq!(both.source_side(1), 2);
    }

    #[test]
    fn transforms_saved_without_a_crop_are_read() {
        let old: Transform = serde_json::from_str(r#"{"rotation":90,"flip_h":true}"#).unwrap();
        assert_eq!(old.crop, Crop::default());
        assert!(old.sideways() && old.flip_h);
        let cropped = Transform { crop: Crop { left: 4, top: 3, right: 2, bottom: 1 }, ..old };
        let back: Transform = serde_json::from_str(&serde_json::to_string(&cropped).unwrap()).unwrap();
        assert_eq!(back, cropped);
    }

    #[test]
    fn turning_goes_round() {
        let turned = Transform::default().rotated(90);
        assert!(turned.sideways());
        assert_eq!(turned.rotated(-180).rotation, 270);
        assert_eq!(turned.rotated(270).rotation, 0);
    }

    #[test]
    fn new_layers_show_on_both_canvases() {
        let layer = Layer::new(Kind::Game, "Juego".into());
        assert!(layer.visible(Canvas::Horizontal) && layer.visible(Canvas::Vertical));
        assert_ne!(layer.placement(Canvas::Horizontal), layer.placement(Canvas::Vertical));
    }

    #[test]
    fn layers_that_share_a_source_say_the_same() {
        let layer = |kind, name: &str, shared| Layer { shared, ..Layer::new(kind, name.into()) };
        let scene = |layers| Scene::new("Escena".into(), layers);
        let mut camera = layer(Kind::Camera, "Cámara", 3);
        camera.settings = json!({ "video_device_id": "una" });
        camera.effects.glow = true;
        camera.vertical = Some(json!({ "video_device_id": "otra" }));
        let collection = Collection {
            scenes: vec![
                scene(vec![camera.clone()]),
                scene(vec![layer(Kind::Camera, "Otra", 3), layer(Kind::Image, "Logo", 3)]),
            ],
            current: 0,
        };
        assert_eq!(collection.last_shared(), 3);
        let fixed = Collection::parse(&serde_json::to_string(&collection).unwrap()).unwrap();
        let second = &fixed.scenes[1].layers;
        assert_eq!((second[0].name.as_str(), &second[0].settings), ("Cámara", &camera.settings));
        assert_eq!((second[0].effects, &second[0].vertical), (camera.effects, &camera.vertical));
        // Not the same kind: it was not the same source.
        assert_eq!((second[1].shared, second[1].name.as_str()), (0, "Logo"));
        // A source of one layer is saved as before.
        let plain = serde_json::to_string(&layer(Kind::Image, "Logo", 0)).unwrap();
        for new in ["shared", "effects", "vertical\"", "group"] {
            assert!(!plain.contains(new), "{new}");
        }
    }

    #[test]
    fn what_the_stroke_and_the_glow_ask_of_the_engine() {
        let mut effects = Effects::default();
        assert_eq!(effects.settings(), None);
        effects.stroke = true;
        effects.stroke_color = [0x11, 0x22, 0x33];
        effects.stroke_size = 900.0;
        let settings = effects.settings().unwrap();
        assert_eq!(
            (settings["stroke_color"].as_u64(), settings["stroke_size"].as_f64()),
            (Some(0x33_22_11), Some(40.0))
        );
        assert_eq!((settings["stroke"].as_bool(), settings["glow"].as_bool()), (Some(true), Some(false)));
        // A file with only some of them.
        let read: Effects = serde_json::from_str(r#"{"glow": true}"#).unwrap();
        assert_eq!(read, Effects { glow: true, ..Effects::default() });
    }

    #[test]
    fn free_names() {
        let taken = ["Cámara", "Cámara 2"];
        assert_eq!(free_name("Cámara", taken.iter().copied()), "Cámara 3");
        assert_eq!(free_name("Juego", taken.iter().copied()), "Juego");
    }
}
