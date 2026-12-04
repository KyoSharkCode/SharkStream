//! The scenes and their sources, as they are saved (`escenas.json` in the
//! data folder). This is only the description; the engine builds the real
//! scenes from it.
//!
//! One scene, two layouts: every scene shows on both canvases (horizontal and
//! vertical) at once, and each of its sources exists once, with its own
//! visibility and place on each canvas.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::i18n::tr;
use crate::{log, paths};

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

    /// The same placement, kept inside sensible values.
    pub fn clamped(self) -> Placement {
        Placement {
            x: self.x.clamp(-0.5, 1.5),
            y: self.y.clamp(-0.5, 1.5),
            w: self.w.clamp(0.02, 2.0),
            h: self.h.clamp(0.02, 2.0),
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
}

impl Transform {
    /// Turned a quarter: the picture lies on its side.
    pub fn sideways(self) -> bool {
        self.rotation % 180 == 90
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
        }
    }

    /// Where a new layer of its kind starts on `canvas`.
    pub fn default_placement(&self, canvas: Canvas) -> Placement {
        self.kind.default_placement(canvas)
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
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Collection {
    pub scenes: Vec<Scene>,
    /// The scene on the canvas.
    pub current: usize,
}

impl Collection {
    fn file() -> std::path::PathBuf {
        paths::data_dir().join("escenas.json")
    }

    /// The first collection: one scene with the screen (`monitor`, the one
    /// chosen before scenes existed; empty, the first one).
    pub fn first(monitor: &str) -> Collection {
        let mut screen = Layer::new(Kind::Screen, Kind::Screen.name().to_string());
        if !monitor.is_empty() {
            screen.settings = json!({ "monitor_id": monitor });
        }
        Collection { scenes: vec![Scene { name: tr("Escena", "Scene").to_string(), layers: vec![screen] }], current: 0 }
    }

    /// The saved scenes, if there are any that can be read.
    pub fn load() -> Option<Collection> {
        let text = std::fs::read_to_string(Self::file()).ok()?;
        Self::parse(&text)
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

    /// Makes sure the current scene exists.
    fn fixed(mut self) -> Collection {
        self.current = self.current.min(self.scenes.len().saturating_sub(1));
        self
    }

    pub fn save(&self) {
        let file = Self::file();
        let result = (|| {
            if let Some(folder) = file.parent() {
                std::fs::create_dir_all(folder)?;
            }
            let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
            // Written aside and then put in place, so a cut never leaves half a file.
            let temporary = file.with_extension("json.tmp");
            std::fs::write(&temporary, text)?;
            std::fs::rename(&temporary, &file)
        })();
        if let Err(error) = result {
            log::warning(&format!("No se pudieron guardar las escenas: {error}"));
        }
    }
}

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
        let wild = Placement { x: 9.0, y: -9.0, w: 0.0, h: 7.0 }.clamped();
        assert_eq!(wild, Placement { x: 1.5, y: -0.5, w: 0.02, h: 2.0 });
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
    fn free_names() {
        let taken = ["Cámara", "Cámara 2"];
        assert_eq!(free_name("Cámara", taken.iter().copied()), "Cámara 3");
        assert_eq!(free_name("Juego", taken.iter().copied()), "Juego");
    }
}
