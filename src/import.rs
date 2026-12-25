//! Bringing scenes from a file: the ones SharkStream exports, or the scene
//! collection another streaming program keeps (a JSON file with its sources and
//! the items of each scene).
//!
//! Only the file is read, and nothing is changed: the scenes found are given to
//! the stage, which adds them to the ones there are. What SharkStream cannot do
//! yet is left out and told.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

use crate::i18n::{tr, trf};
use crate::pending::{Bounds, Fit, PendingPlace};
use crate::scenes::{free_name, Collection, Crop, Kind, Layer, Scene, BROWSER_HEIGHT, BROWSER_WIDTH, EXPORT_FORMAT};

/// The scenes of a file, and what has to be told about them.
#[derive(Debug, Default, PartialEq)]
pub struct Imported {
    pub scenes: Vec<Scene>,
    /// The sources that could not come.
    pub left_out: Vec<Remark>,
    /// The ones that came, but not quite as they were.
    pub to_check: Vec<Remark>,
}

/// Something about one source.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Remark {
    pub source: String,
    pub what: What,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum What {
    Text,
    Video,
    Slideshow,
    Colour,
    Sound,
    /// Of a plugin, or of a kind this version does not know.
    Unknown,
    /// The file names it but does not have it.
    Missing,
    /// It came without its filters.
    Filters,
    /// It was turned by something other than a quarter.
    Turned,
    /// It was in a group that cut part of it.
    CutByGroup,
}

impl What {
    pub fn text(self) -> &'static str {
        match self {
            What::Text => tr("texto", "text"),
            What::Video => tr("video o sonido de un archivo", "video or sound from a file"),
            What::Slideshow => tr("pase de imágenes", "image slideshow"),
            What::Colour => tr("fondo de color", "solid colour"),
            What::Sound => {
                tr("sonido: se elige en Ajustes, para todas las escenas", "sound: chosen in Settings, for every scene")
            }
            What::Unknown => tr("un tipo que SharkStream no tiene", "a kind SharkStream does not have"),
            What::Missing => tr("no está en el archivo", "not in the file"),
            What::Filters => tr("vino sin sus filtros", "came without its filters"),
            What::Turned => tr("giro ajustado al cuarto de vuelta más cercano", "turned to the nearest quarter"),
            What::CutByGroup => tr("su grupo recortaba una parte", "its group cut part of it"),
        }
    }
}

/// Why a file gave no scenes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportError {
    /// Not a file of scenes.
    NotScenes,
    Empty,
}

impl ImportError {
    pub fn message(self) -> String {
        match self {
            ImportError::NotScenes => {
                tr("Ese archivo no es de escenas, o está dañado.", "That is not a file of scenes, or it is damaged.")
            }
            ImportError::Empty => tr("Ese archivo no tiene ninguna escena.", "That file has no scenes."),
        }
        .to_string()
    }
}

/// Reads the scenes of a file.
pub fn read(text: &str) -> Result<Imported, ImportError> {
    // Some editors put a mark at the start of the file.
    let text = text.trim_start_matches('\u{feff}');
    let file: Value = serde_json::from_str(text).map_err(|_| ImportError::NotScenes)?;
    let imported = if file["format"] == EXPORT_FORMAT || (file["scenes"].is_array() && !file["sources"].is_array()) {
        read_own(&file)?
    } else if file["sources"].is_array() {
        Reader::new(&file).read()
    } else {
        return Err(ImportError::NotScenes);
    };
    if imported.scenes.is_empty() {
        return Err(ImportError::Empty);
    }
    Ok(imported)
}

/// Scenes exported by SharkStream. A layer of a kind of a later version is left
/// out, not the whole file.
fn read_own(file: &Value) -> Result<Imported, ImportError> {
    let mut imported = Imported::default();
    for scene in file["scenes"].as_array().ok_or(ImportError::NotScenes)? {
        let name = scene["name"].as_str().ok_or(ImportError::NotScenes)?.to_string();
        let mut layers = Vec::new();
        for layer in scene["layers"].as_array().into_iter().flatten() {
            match serde_json::from_value::<Layer>(layer.clone()) {
                Ok(layer) => layers.push(layer),
                Err(_) => {
                    let source = layer["name"].as_str().unwrap_or("?").to_string();
                    imported.left_out.push(Remark { source, what: What::Unknown });
                }
            }
        }
        let groups = scene["groups"].as_array().into_iter().flatten();
        let groups = groups.filter_map(|group| serde_json::from_value(group.clone()).ok()).collect();
        imported.scenes.push(Scene { name, layers, groups });
    }
    imported.scenes = Collection { scenes: imported.scenes, current: 0 }.fixed().scenes;
    Ok(imported)
}

/// The scenes in `imported`, ready to join the ones of `collection`: with names
/// and numbers of shared sources of their own.
pub fn joined(collection: &Collection, imported: Vec<Scene>) -> Vec<Scene> {
    let last = collection.last_shared();
    let mut taken: Vec<String> = collection.scenes.iter().map(|scene| scene.name.clone()).collect();
    imported
        .into_iter()
        .map(|mut scene| {
            scene.name = free_name(&scene.name, taken.iter().map(String::as_str));
            taken.push(scene.name.clone());
            for layer in scene.layers.iter_mut().filter(|layer| layer.shared != 0) {
                layer.shared = layer.shared.saturating_add(last);
            }
            scene
        })
        .collect()
}

/// How deep groups and scenes inside scenes are followed.
const DEEPEST: usize = 8;

/// The groups an item is in, already joined: where they put what they hold.
#[derive(Clone, Copy)]
struct Container {
    place: PendingPlace,
    size: [f32; 2],
    crop: [f32; 2],
    visible: bool,
    locked: bool,
    cuts: bool,
}

/// Reads the scene collection of another program.
struct Reader<'a> {
    file: &'a Value,
    by_uuid: HashMap<&'a str, &'a Value>,
    by_name: HashMap<&'a str, &'a Value>,
    /// The size of its canvas, in pixels.
    canvas: [f32; 2],
    /// The number of each source already used, by the place of its description.
    numbers: HashMap<*const Value, u32>,
    imported: Imported,
    told: HashSet<Remark>,
}

fn number(value: &Value, default: f32) -> f32 {
    value.as_f64().map(|number| number as f32).filter(|number| number.is_finite()).unwrap_or(default)
}

/// A pair `{"x": …, "y": …}`, if it is there.
fn pair(value: &Value) -> Option<[f32; 2]> {
    value.is_object().then(|| [number(&value["x"], 0.0), number(&value["y"], 0.0)])
}

fn flag(value: &Value, default: bool) -> bool {
    value.as_bool().unwrap_or(default)
}

/// The held point of the engine's alignment: 1 left, 2 right, 4 top, 8 bottom.
fn anchor(value: &Value, default: u64) -> [f32; 2] {
    let bits = value.as_u64().unwrap_or(default);
    let axis = |low: u64, high: u64| match (bits & low != 0, bits & high != 0) {
        (true, _) => 0.0,
        (_, true) => 1.0,
        _ => 0.5,
    };
    [axis(1, 2), axis(4, 8)]
}

fn crop_of(item: &Value) -> Crop {
    let side = |key: &str| item[key].as_i64().unwrap_or(0).clamp(0, 16384) as u32;
    Crop { left: side("crop_left"), top: side("crop_top"), right: side("crop_right"), bottom: side("crop_bottom") }
}

fn items_of(source: &Value) -> &[Value] {
    source["settings"]["items"].as_array().map(Vec::as_slice).unwrap_or_default()
}

fn is_container(source: &Value) -> bool {
    matches!(source["id"].as_str(), Some("group" | "scene"))
}

impl<'a> Reader<'a> {
    fn new(file: &'a Value) -> Reader<'a> {
        let list = |key: &str| file[key].as_array().map(Vec::as_slice).unwrap_or_default();
        let sources = || list("sources").iter().chain(list("groups"));
        let mut by_uuid = HashMap::new();
        let mut by_name = HashMap::new();
        for source in sources() {
            if let Some(uuid) = source["uuid"].as_str().filter(|uuid| !uuid.is_empty()) {
                by_uuid.entry(uuid).or_insert(source);
            }
            if let Some(name) = source["name"].as_str() {
                by_name.entry(name).or_insert(source);
            }
        }
        // The size of its canvas: said in the file, or in the items themselves.
        let canvas = [&file["resolution"], &file["migration_resolution"]]
            .into_iter()
            .chain(sources().flat_map(items_of).map(|item| &item["scale_ref"]))
            .filter_map(pair)
            .find(|size| size[0] >= 8.0 && size[1] >= 8.0)
            .unwrap_or([1920.0, 1080.0]);
        Reader {
            file,
            by_uuid,
            by_name,
            canvas,
            numbers: HashMap::new(),
            imported: Imported::default(),
            told: HashSet::new(),
        }
    }

    fn read(mut self) -> Imported {
        let order: Vec<&Value> = match self.file["scene_order"].as_array() {
            Some(order) if !order.is_empty() => {
                order.iter().filter_map(|scene| self.by_name.get(scene["name"].as_str()?).copied()).collect()
            }
            _ => self.file["sources"].as_array().into_iter().flatten().collect(),
        };
        for scene in order.into_iter().filter(|source| source["id"] == "scene") {
            let mut layers = Vec::new();
            self.read_items(scene, None, 0, &mut layers);
            // The file goes from the one at the back to the one in front.
            layers.reverse();
            let name = scene["name"].as_str().unwrap_or_default().trim();
            let name = if name.is_empty() { tr("Escena", "Scene") } else { name };
            self.imported.scenes.push(Scene::new(name.to_string(), layers));
        }
        self.forget_lone_numbers();
        self.imported
    }

    /// Only a source shown more than once needs a number.
    fn forget_lone_numbers(&mut self) {
        let mut uses: HashMap<u32, usize> = HashMap::new();
        let layers = || self.imported.scenes.iter().flat_map(|scene| &scene.layers);
        layers().for_each(|layer| *uses.entry(layer.shared).or_default() += 1);
        for layer in self.imported.scenes.iter_mut().flat_map(|scene| &mut scene.layers) {
            if uses[&layer.shared] < 2 {
                layer.shared = 0;
            }
        }
    }

    fn remark(&mut self, source: &str, what: What) {
        let remark = Remark { source: source.to_string(), what };
        // A source in several scenes is told once.
        if !self.told.insert(remark.clone()) {
            return;
        }
        match what {
            What::Filters | What::Turned | What::CutByGroup => self.imported.to_check.push(remark),
            _ => self.imported.left_out.push(remark),
        }
    }

    fn find(&self, item: &Value) -> Option<&'a Value> {
        let by = |map: &HashMap<&'a str, &'a Value>, key: &str| map.get(item[key].as_str()?).copied();
        by(&self.by_uuid, "source_uuid").or_else(|| by(&self.by_name, "name"))
    }

    /// Adds the items of `parent` (a scene or a group) to `layers`, from back to
    /// front.
    fn read_items(&mut self, parent: &'a Value, container: Option<Container>, depth: usize, layers: &mut Vec<Layer>) {
        for item in items_of(parent) {
            // A copy of what a group holds, for older versions of that program.
            if flag(&item["group_item_backup"], false) {
                continue;
            }
            let Some(source) = self.find(item) else {
                self.remark(item["name"].as_str().unwrap_or("?"), What::Missing);
                continue;
            };
            let mut place = self.place(item, is_container(source));
            let mut visible = flag(&item["visible"], true);
            let mut locked = flag(&item["locked"], false);
            if let Some(container) = &container {
                place = place.inside(&container.place, container.size, container.crop);
                visible &= container.visible;
                locked |= container.locked;
            }
            let mut cuts = container.is_some_and(|container| container.cuts);
            if is_container(source) {
                if depth >= DEEPEST {
                    continue;
                }
                let height = self.canvas[1];
                let crop = crop_of(item);
                let settings = &source["settings"];
                let size = if source["id"] == "group" || flag(&settings["custom_size"], false) {
                    [number(&settings["cx"], self.canvas[0]), number(&settings["cy"], height)]
                } else {
                    self.canvas
                };
                cuts |= !crop.is_empty();
                let left = [size[0] - (crop.left + crop.right) as f32, size[1] - (crop.top + crop.bottom) as f32];
                let inner = Container {
                    place,
                    size: left.map(|side| side.max(1.0) / height),
                    crop: [crop.left as f32 / height, crop.top as f32 / height],
                    visible,
                    locked,
                    cuts,
                };
                self.read_items(source, Some(inner), depth + 1, layers);
            } else if let Some(mut layer) = self.layer(source) {
                layer.visible_h = visible;
                layer.locked = locked;
                layer.transform_h.crop = crop_of(item);
                if cuts {
                    self.remark(&layer.name, What::CutByGroup);
                }
                if ((place.rotation / 90.0).round() * 90.0 - place.rotation).abs() > 0.5 {
                    self.remark(&layer.name, What::Turned);
                }
                // From the corner of the canvas to its centre.
                place.pos = [place.pos[0] - self.canvas[0] / self.canvas[1] / 2.0, place.pos[1] - 0.5];
                put(&mut layer, place);
                layers.push(layer);
            }
        }
    }

    /// The place of an item, from the left top corner of what holds it.
    fn place(&self, item: &Value, container: bool) -> PendingPlace {
        let [width, height] = self.canvas;
        let pos = match pair(&item["pos_rel"]) {
            // Newer files: from the centre, half the height of the canvas is 1.
            Some([x, y]) => [(x + width / height) / 2.0, (y + 1.0) / 2.0],
            None => pair(&item["pos"]).unwrap_or_default().map(|side| side / height),
        };
        let scale = match (pair(&item["scale_rel"]), pair(&item["scale_ref"])) {
            (Some(scale), _) if container => scale,
            (Some(scale), Some([_, reference])) if reference > 0.0 => scale.map(|side| side / reference),
            _ => {
                let scale = pair(&item["scale"]).unwrap_or([1.0; 2]);
                // A group goes from heights to heights; a picture, from its pixels.
                if container {
                    scale
                } else {
                    scale.map(|side| side / height)
                }
            }
        };
        let fit = match item["bounds_type"].as_u64().unwrap_or(0) {
            1 => Some(Fit::Stretch),
            2 => Some(Fit::Inner),
            3 => Some(Fit::Outer),
            4 => Some(Fit::Width),
            5 => Some(Fit::Height),
            6 => Some(Fit::AtMost),
            _ => None,
        };
        let bounds = fit.map(|fit| Bounds {
            fit,
            size: match pair(&item["bounds_rel"]) {
                Some(size) => size.map(|side| side / 2.0),
                None => pair(&item["bounds"]).unwrap_or([width, height]).map(|side| side / height),
            },
            anchor: anchor(&item["bounds_align"], 0),
            crop: flag(&item["bounds_crop"], false),
        });
        PendingPlace { pos, rotation: number(&item["rot"], 0.0), anchor: anchor(&item["align"], 5), scale, bounds }
    }

    /// A layer showing `source`, if it is of a kind SharkStream has.
    fn layer(&mut self, source: &'a Value) -> Option<Layer> {
        let name = source["name"].as_str().unwrap_or("?").trim();
        let id = source["id"].as_str().unwrap_or_default();
        let kind = match id {
            "monitor_capture" => Kind::Screen,
            "window_capture" => Kind::Window,
            "game_capture" => Kind::Game,
            "dshow_input" => Kind::Camera,
            "image_source" => Kind::Image,
            "browser_source" => Kind::Browser,
            "spout_capture" => Kind::Spout,
            _ => {
                let what = match id {
                    "ffmpeg_source" | "vlc_source" => What::Video,
                    "slideshow" => What::Slideshow,
                    "color_source" => What::Colour,
                    _ if id.starts_with("text_") => What::Text,
                    _ if id.starts_with("wasapi_") => What::Sound,
                    _ => What::Unknown,
                };
                self.remark(name, what);
                return None;
            }
        };
        if source["filters"].as_array().is_some_and(|filters| !filters.is_empty()) {
            self.remark(name, What::Filters);
        }
        let mut layer = Layer::new(kind, name.to_string());
        layer.settings = settings_of(kind, &source["settings"]);
        // Its place there says nothing about the vertical canvas.
        layer.visible_v = false;
        let next = self.numbers.len() as u32 + 1;
        layer.shared = *self.numbers.entry(source).or_insert(next);
        Some(layer)
    }
}

/// The settings of a source of `kind`, from the ones it had: the engine is the
/// same, so they are too, but for what SharkStream does its own way.
fn settings_of(kind: Kind, from: &Value) -> Value {
    if kind == Kind::Spout {
        // Another piece did it there: only the sender counts.
        let sender = from["spoutsenders"].as_str().filter(|&name| name != "usefirstavailablesender");
        return json!({ "sender": sender.unwrap_or_default() });
    }
    let mut settings = from.as_object().cloned().unwrap_or_default();
    // All the sound of the computer is recorded already: it would sound twice.
    for key in ["capture_audio", "reroute_audio"] {
        settings.remove(key);
    }
    Value::Object(settings)
}

/// Gives `layer` its place: now if it can be known, or once its picture is.
fn put(layer: &mut Layer, place: PendingPlace) {
    let size = |key: &str, default: u32| {
        layer.settings[key].as_u64().filter(|&side| side > 0).unwrap_or(u64::from(default)) as u32
    };
    // A web page without a size of its own takes the one it had there.
    let page = (size("width", 800), size("height", 600));
    let known = layer.kind == Kind::Browser || !place.needs_size();
    let guess = if layer.kind == Kind::Browser { page } else { (BROWSER_WIDTH, BROWSER_HEIGHT) };
    layer.pending = Some(place);
    let crop = layer.transform_h.crop;
    layer.settle(guess);
    if !known {
        // A guess to show meanwhile.
        layer.transform_h.crop = crop;
        layer.pending = Some(place);
    }
}

/// How many scenes and sources came, in words.
pub fn summary(imported: &Imported) -> String {
    let scenes = imported.scenes.len();
    let sources: usize = imported.scenes.iter().map(|scene| scene.layers.len()).sum();
    let count = |number: usize, one: &'static str, many: &'static str| {
        format!("{number} {}", if number == 1 { one } else { many })
    };
    trf(
        "{} y {}, después de las que ya tenías.",
        "{} and {}, after the ones you had.",
        &[
            &count(scenes, tr("escena", "scene"), tr("escenas", "scenes")),
            &count(sources, tr("fuente", "source"), tr("fuentes", "sources")),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenes::Placement;

    fn item(name: &str, more: Value) -> Value {
        let mut item = json!({
            "name": name, "visible": true, "align": 5, "rot": 0.0, "bounds_type": 0,
            "pos": { "x": 0.0, "y": 0.0 }, "scale": { "x": 1.0, "y": 1.0 }
        });
        item.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        item
    }

    fn scene(name: &str, items: Vec<Value>) -> Value {
        json!({ "id": "scene", "name": name, "uuid": format!("{name}-uuid"), "settings": { "items": items } })
    }

    fn source(id: &str, name: &str, settings: Value) -> Value {
        json!({ "id": id, "name": name, "uuid": format!("{name}-uuid"), "settings": settings })
    }

    fn file(sources: Vec<Value>, groups: Vec<Value>, order: &[&str]) -> String {
        let order: Vec<Value> = order.iter().map(|name| json!({ "name": name })).collect();
        json!({
            "name": "Mis escenas", "sources": sources, "groups": groups, "scene_order": order,
            "resolution": { "x": 2560, "y": 1440 }
        })
        .to_string()
    }

    fn pixels(placement: Placement) -> [i32; 4] {
        let (w, h) = (placement.w * 2560.0, placement.h * 1440.0);
        [placement.x * 2560.0 - w / 2.0, placement.y * 1440.0 - h / 2.0, w, h].map(|value| value.round() as i32)
    }

    #[test]
    fn scenes_come_in_order_and_share_their_sources() {
        let sources = vec![
            source("browser_source", "Alertas", json!({ "url": "https://a.b/c", "width": 800, "height": 600 })),
            source("dshow_input", "Cámara", json!({ "video_device_id": "cam" })),
            scene("Charla", vec![item("Cámara", json!({})), item("Alertas", json!({ "pos": { "x": 100, "y": 50 } }))]),
            scene("Juego", vec![item("Cámara", json!({ "visible": false }))]),
        ];
        let imported = read(&file(sources, vec![], &["Juego", "Charla"])).unwrap();
        let names: Vec<_> = imported.scenes.iter().map(|scene| scene.name.as_str()).collect();
        assert_eq!(names, ["Juego", "Charla"]);
        let layers = &imported.scenes[1].layers;
        // The one in front first.
        assert_eq!((layers[0].name.as_str(), layers[1].name.as_str()), ("Alertas", "Cámara"));
        assert_eq!(layers[0].settings["url"], "https://a.b/c");
        assert_eq!(pixels(layers[0].placement_h), [100, 50, 800, 600]);
        // The page has its size; the camera, when it shows something.
        assert!(layers[0].pending.is_none() && layers[1].pending.is_some());
        // The camera is in both scenes; the alerts, only in one.
        assert_eq!(layers[0].shared, 0);
        assert_ne!(layers[1].shared, 0);
        assert_eq!(layers[1].shared, imported.scenes[0].layers[0].shared);
        assert!(!imported.scenes[0].layers[0].visible_h && layers[1].visible_h);
        assert!(!layers[1].visible_v);
        assert!(imported.left_out.is_empty() && imported.to_check.is_empty());
    }

    #[test]
    fn a_camera_finds_its_place_with_its_first_picture() {
        let camera = item(
            "Cámara",
            json!({ "pos": { "x": 2560, "y": 1440 }, "align": 10, "scale": { "x": 0.5, "y": 0.5 },
                    "crop_left": 280, "crop_right": 280 }),
        );
        let sources = vec![source("dshow_input", "Cámara", json!({})), scene("A", vec![camera])];
        let mut layer = read(&file(sources, vec![], &["A"])).unwrap().scenes.remove(0).layers.remove(0);
        // It is kept in the file until then.
        layer = serde_json::from_str(&serde_json::to_string(&layer).unwrap()).unwrap();
        assert_eq!(layer.transform_h.crop, Crop { left: 280, top: 0, right: 280, bottom: 0 });
        layer.settle((1280, 720));
        assert_eq!(pixels(layer.placement_h), [2200, 1080, 360, 360]);
        assert_eq!(layer.pending, None);
        let settled = layer.clone();
        layer.settle((640, 480));
        assert_eq!(layer, settled);
    }

    #[test]
    fn newer_files_place_things_from_the_centre() {
        let place = json!({
            "pos_rel": { "x": -1.0, "y": -0.5 }, "scale_rel": { "x": 1.0, "y": 1.0 },
            "scale_ref": { "x": 1920.0, "y": 1080.0 }, "bounds_rel": { "x": 0.0, "y": 0.0 }
        });
        let sources = vec![
            source("browser_source", "Chat", json!({ "width": 540, "height": 540 })),
            scene("A", vec![item("Chat", place)]),
        ];
        let imported = read(&file(sources, vec![], &["A"])).unwrap();
        // 1280 - 720 across, 720 - 360 down; half the height of the canvas.
        assert_eq!(pixels(imported.scenes[0].layers[0].placement_h), [560, 360, 720, 720]);
    }

    #[test]
    fn boxes_groups_and_scenes_inside_scenes() {
        let page = || source("browser_source", "Marco", json!({ "width": 400, "height": 200 }));
        let boxed = json!({ "bounds_type": 2, "bounds": { "x": 1280, "y": 720 }, "pos": { "x": 1280, "y": 0 } });
        let group = json!({
            "id": "group", "name": "Grupo", "uuid": "g", "settings": {
                "custom_size": true, "cx": 500, "cy": 300, "items": [item("Marco", json!({ "pos": { "x": 100, "y": 100 } }))]
            }
        });
        let sources = vec![
            page(),
            source("monitor_capture", "Pantalla", json!({ "monitor_id": "m" })),
            scene(
                "Dentro",
                vec![
                    item("Pantalla", boxed),
                    item("Grupo", json!({ "pos": { "x": 40, "y": 60 }, "scale": { "x": 2.0, "y": 2.0 } })),
                    // The copy for older versions.
                    item("Marco", json!({ "group_item_backup": true })),
                ],
            ),
            scene("Fuera", vec![item("Dentro", json!({ "scale": { "x": 0.5, "y": 0.5 }, "visible": false }))]),
        ];
        let imported = read(&file(sources, vec![group], &["Dentro", "Fuera"])).unwrap();
        let inside = &imported.scenes[0].layers;
        assert_eq!(inside.len(), 2);
        assert_eq!(pixels(inside[1].placement_h), [1280, 0, 1280, 720]);
        assert!(inside[1].pending.is_none());
        assert_eq!(pixels(inside[0].placement_h), [240, 260, 800, 400]);
        let outside = &imported.scenes[1].layers;
        assert_eq!(pixels(outside[1].placement_h), [640, 0, 640, 360]);
        assert_eq!(pixels(outside[0].placement_h), [120, 130, 400, 200]);
        assert!(outside.iter().all(|layer| !layer.visible_h && layer.shared != 0));
    }

    #[test]
    fn what_cannot_come_is_told_once() {
        let filtered = json!({
            "id": "image_source", "name": "Logo", "settings": { "file": "C:/logo.png" }, "filters": [{ "id": "color" }]
        });
        let all = || {
            vec![
                item("Hora", json!({})),
                item("Intro", json!({})),
                item("Micro", json!({})),
                item("Raro", json!({})),
                item("Perdida", json!({})),
                item("Logo", json!({ "rot": 12.0 })),
            ]
        };
        let sources = vec![
            source("text_gdiplus", "Hora", json!({})),
            source("ffmpeg_source", "Intro", json!({})),
            source("wasapi_input_capture", "Micro", json!({})),
            source("algo_de_un_plugin", "Raro", json!({})),
            filtered,
            scene("A", all()),
            scene("B", all()),
        ];
        let imported = read(&file(sources, vec![], &["A", "B"])).unwrap();
        let left_out: Vec<_> = imported.left_out.iter().map(|remark| (remark.source.as_str(), remark.what)).collect();
        assert_eq!(
            left_out,
            [
                ("Hora", What::Text),
                ("Intro", What::Video),
                ("Micro", What::Sound),
                ("Raro", What::Unknown),
                ("Perdida", What::Missing)
            ]
        );
        let to_check: Vec<_> = imported.to_check.iter().map(|remark| remark.what).collect();
        assert_eq!(to_check, [What::Filters, What::Turned]);
        assert_eq!(imported.scenes[1].layers.len(), 1);
    }

    #[test]
    fn settings_that_change() {
        let from = json!({ "spoutsenders": "Warudo", "compositemode": 1 });
        assert_eq!(settings_of(Kind::Spout, &from), json!({ "sender": "Warudo" }));
        let first = json!({ "spoutsenders": "usefirstavailablesender" });
        assert_eq!(settings_of(Kind::Spout, &first), json!({ "sender": "" }));
        let page = json!({ "url": "https://a.b", "reroute_audio": true });
        assert_eq!(settings_of(Kind::Browser, &page), json!({ "url": "https://a.b" }));
    }

    #[test]
    fn exported_scenes_come_back() {
        let mut collection = Collection::first("m");
        let mut page = Layer::new(Kind::Browser, "Alertas".into());
        page.settings["url"] = json!("https://overlay.example/clave-privada");
        page.vertical = Some(json!({ "url": "https://overlay.example/otra-clave-privada" }));
        page.shared = 1;
        collection.scenes[0].layers.push(page.clone());
        let mut other = Scene::new("Otra".into(), vec![page]);
        other.layers[0].group = 1;
        other.groups = vec![crate::groups::Group::new(1, "Widgets".into())];
        collection.scenes.push(other);
        assert_eq!(read(&collection.export(true)).unwrap().scenes, collection.scenes);
        let shared = collection.export(false);
        assert!(!shared.contains("clave-privada"));
        let scenes = joined(&collection, read(&shared).unwrap().scenes);
        assert_eq!((scenes[0].name.as_str(), scenes[1].name.as_str()), ("Escena 2", "Otra 2"));
        assert_eq!((scenes[1].layers[0].shared, scenes[0].layers[1].shared), (2, 2));
        // One of a later version, with a kind of source this one does not have.
        let later = shared.replace("\"screen\"", "\"hologram\"");
        let imported = read(&later).unwrap();
        assert_eq!(imported.left_out.len(), 1);
        assert_eq!(imported.scenes[0].layers.len(), 1);
    }

    #[test]
    fn other_files_are_refused() {
        assert_eq!(read("hola"), Err(ImportError::NotScenes));
        assert_eq!(read("{\"a\": 1}"), Err(ImportError::NotScenes));
        assert_eq!(read("{\"sources\": []}"), Err(ImportError::Empty));
        // Damaged inside, but a file of scenes: whatever can be read.
        let odd = r#"{"sources":[{"id":"scene","name":"A","settings":{"items":[{"name":3},7,null]}}]}"#;
        assert_eq!(read(odd).unwrap().scenes[0].layers.len(), 0);
    }
}
