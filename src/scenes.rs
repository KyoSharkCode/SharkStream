//! The scenes and their layers, as they are saved (`escenas.json` in the data
//! folder). This is only the description; the engine builds the real scenes
//! from it.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::i18n::tr;
use crate::{log, paths};

/// What a layer shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Screen,
    Window,
    Game,
    Camera,
    Image,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Screen, Kind::Window, Kind::Game, Kind::Camera, Kind::Image];

    /// The source of the engine that does it.
    pub fn engine_type(self) -> &'static str {
        match self {
            Kind::Screen => "monitor_capture",
            Kind::Window => "window_capture",
            Kind::Game => "game_capture",
            Kind::Camera => "dshow_input",
            Kind::Image => "image_source",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Screen => tr("Pantalla", "Screen"),
            Kind::Window => tr("Ventana", "Window"),
            Kind::Game => tr("Juego", "Game"),
            Kind::Camera => tr("Cámara", "Camera"),
            Kind::Image => tr("Imagen", "Image"),
        }
    }

    /// The settings a new layer starts with.
    pub fn default_settings(self) -> Value {
        match self {
            // Any game in full screen, until one is chosen.
            Kind::Game => json!({ "capture_mode": "any_fullscreen" }),
            _ => json!({}),
        }
    }

    /// Whether a new layer fills the canvas (a capture) or starts small (a
    /// camera, an image).
    fn default_placement(self) -> Placement {
        match self {
            Kind::Camera | Kind::Image => Placement { x: 0.8, y: 0.75, size: 0.35 },
            _ => Placement::FULL,
        }
    }
}

/// Where a layer goes on the canvas: the centre of its box (as a fraction of
/// the width and height of the canvas) and the size of the box (a fraction of
/// the canvas). The picture keeps its shape inside the box.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    pub x: f32,
    pub y: f32,
    pub size: f32,
}

impl Placement {
    pub const FULL: Placement = Placement { x: 0.5, y: 0.5, size: 1.0 };

    /// The same placement, kept inside sensible values.
    pub fn clamped(self) -> Placement {
        Placement { x: self.x.clamp(0.0, 1.0), y: self.y.clamp(0.0, 1.0), size: self.size.clamp(0.05, 1.0) }
    }

    /// The placement that puts a box of this size at one of the nine spots of
    /// the canvas: `column` and `row` from 0 (left, top) to 2 (right, bottom).
    pub fn at_spot(self, column: u8, row: u8) -> Placement {
        let half = self.size / 2.0;
        let place = |spot: u8| match spot {
            0 => half,
            1 => 0.5,
            _ => 1.0 - half,
        };
        Placement { x: place(column), y: place(row), size: self.size }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub name: String,
    pub kind: Kind,
    /// The settings of its engine source, as the engine writes them.
    pub settings: Value,
    pub visible: bool,
    pub placement: Placement,
}

impl Layer {
    pub fn new(kind: Kind, name: String) -> Layer {
        Layer { name, kind, settings: kind.default_settings(), visible: true, placement: kind.default_placement() }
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
        assert_eq!(layer.placement, Placement::FULL);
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
    fn spots_keep_the_box_inside_the_canvas() {
        let small = Placement { x: 0.5, y: 0.5, size: 0.4 };
        assert_eq!(small.at_spot(0, 0), Placement { x: 0.2, y: 0.2, size: 0.4 });
        assert_eq!(small.at_spot(2, 1), Placement { x: 0.8, y: 0.5, size: 0.4 });
        assert_eq!(Placement { x: 2.0, y: -1.0, size: 0.0 }.clamped(), Placement { x: 1.0, y: 0.0, size: 0.05 });
    }

    #[test]
    fn free_names() {
        let taken = ["Cámara", "Cámara 2"];
        assert_eq!(free_name("Cámara", taken.iter().copied()), "Cámara 3");
        assert_eq!(free_name("Juego", taken.iter().copied()), "Juego");
    }
}
