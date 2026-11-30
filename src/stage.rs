//! The stage: the scenes built in the engine, always in step with their saved
//! description ([`Collection`]). Every change goes through here, which applies
//! it to the engine and to the description, and saves it.

use serde_json::Value;

use sharkstream::i18n::{tr, trf};
use sharkstream::log;
use sharkstream::scenes::{free_name, Collection, Kind, Layer, Placement, Scene};

use crate::engine::{Choice, Engine, LayerHandle, SceneHandle};

/// A scene in the engine, with a handle for each of its layers (in the same
/// order as the description; `None` where the engine could not make it).
struct Built {
    scene: Option<SceneHandle>,
    layers: Vec<Option<LayerHandle>>,
}

pub struct Stage {
    collection: Collection,
    built: Vec<Built>,
    /// There are changes not yet saved.
    unsaved: bool,
    /// Whether changes are saved at all (not in the test of the engine).
    keep: bool,
}

impl Stage {
    /// Builds the scenes of `collection` and shows the current one.
    pub fn build(engine: &Engine, collection: Collection) -> Stage {
        let built = collection.scenes.iter().map(|scene| build_scene(engine, scene)).collect();
        let mut stage = Stage { collection, built, unsaved: false, keep: true };
        // Settings filled in by the engine (the first monitor, the first camera…).
        for scene in 0..stage.collection.scenes.len() {
            for layer in 0..stage.collection.scenes[scene].layers.len() {
                stage.fill_defaults(engine, scene, layer);
            }
        }
        stage.show_current(engine);
        stage
    }

    /// A stage whose changes are never saved: for trying things out.
    pub fn without_saving(mut self) -> Stage {
        self.keep = false;
        self
    }

    /// Gives every scene back to the engine (before it shuts down).
    pub fn release(&mut self, engine: &Engine) {
        engine.show_scene(None);
        for built in self.built.drain(..) {
            for layer in built.layers.into_iter().flatten() {
                engine.release_layer(layer);
            }
            if let Some(scene) = built.scene {
                engine.destroy_scene(scene);
            }
        }
        self.save();
    }

    /// Saves the changes, if there are any.
    pub fn save(&mut self) {
        if self.unsaved && self.keep {
            self.collection.save();
            self.unsaved = false;
        }
    }

    fn changed(&mut self) {
        self.unsaved = true;
    }

    // ---- Scenes ----

    pub fn scenes(&self) -> &[Scene] {
        &self.collection.scenes
    }

    pub fn current(&self) -> usize {
        self.collection.current
    }

    fn show_current(&self, engine: &Engine) {
        engine.show_scene(self.built.get(self.collection.current).and_then(|built| built.scene));
    }

    pub fn select_scene(&mut self, engine: &Engine, index: usize) {
        if index < self.collection.scenes.len() && index != self.collection.current {
            self.collection.current = index;
            self.show_current(engine);
            self.changed();
        }
    }

    /// Adds an empty scene and shows it.
    pub fn add_scene(&mut self, engine: &Engine) {
        let name = free_name(tr("Escena", "Scene"), self.collection.scenes.iter().map(|scene| scene.name.as_str()));
        let scene = Scene { name, layers: Vec::new() };
        self.built.push(build_scene(engine, &scene));
        self.collection.scenes.push(scene);
        self.select_scene(engine, self.collection.scenes.len() - 1);
        self.changed();
    }

    /// Removes a scene (never the last one).
    pub fn remove_scene(&mut self, engine: &Engine, index: usize) {
        if self.collection.scenes.len() < 2 || index >= self.collection.scenes.len() {
            return;
        }
        let built = self.built.remove(index);
        self.collection.scenes.remove(index);
        if self.collection.current >= index && self.collection.current > 0 {
            self.collection.current -= 1;
        }
        // The new current scene goes on the canvas before the old one goes.
        self.show_current(engine);
        for layer in built.layers.into_iter().flatten() {
            engine.release_layer(layer);
        }
        if let Some(scene) = built.scene {
            engine.destroy_scene(scene);
        }
        self.changed();
    }

    pub fn rename_scene(&mut self, index: usize, name: &str) {
        let name = name.trim();
        if let Some(scene) = self.collection.scenes.get_mut(index) {
            if !name.is_empty() && scene.name != name {
                scene.name = name.to_string();
                self.changed();
            }
        }
    }

    // ---- Layers of the current scene ----

    pub fn layers(&self) -> &[Layer] {
        &self.collection.scenes[self.collection.current].layers
    }

    /// Whether the engine could make the layer.
    pub fn layer_works(&self, index: usize) -> bool {
        self.handle(index).is_some()
    }

    fn handle(&self, index: usize) -> Option<LayerHandle> {
        self.built.get(self.collection.current)?.layers.get(index).copied().flatten()
    }

    /// Adds a layer of `kind` on top of the current scene.
    pub fn add_layer(&mut self, engine: &Engine, kind: Kind) -> Result<(), String> {
        let current = self.collection.current;
        let layers = &self.collection.scenes[current].layers;
        let layer = Layer::new(kind, free_name(kind.name(), layers.iter().map(|layer| layer.name.as_str())));
        let handle = self.built[current].scene.and_then(|scene| make_layer(engine, scene, &layer));
        if handle.is_none() {
            return Err(trf("No se pudo crear la capa «{}».", "The layer «{}» could not be created.", &[&layer.name]));
        }
        log::info(&format!("Capa nueva: {:?}", kind));
        self.collection.scenes[current].layers.insert(0, layer);
        self.built[current].layers.insert(0, handle);
        self.fill_defaults(engine, current, 0);
        self.changed();
        Ok(())
    }

    pub fn remove_layer(&mut self, engine: &Engine, index: usize) {
        let current = self.collection.current;
        if index >= self.collection.scenes[current].layers.len() {
            return;
        }
        self.collection.scenes[current].layers.remove(index);
        if let Some(handle) = self.built[current].layers.remove(index) {
            engine.remove_layer(handle);
        }
        self.changed();
    }

    /// Moves a layer one step towards the front (`up`) or the back.
    pub fn move_layer(&mut self, engine: &Engine, index: usize, up: bool) {
        let current = self.collection.current;
        let count = self.collection.scenes[current].layers.len();
        let other = if up { index.checked_sub(1) } else { Some(index + 1).filter(|&other| other < count) };
        let Some(other) = other else { return };
        self.collection.scenes[current].layers.swap(index, other);
        self.built[current].layers.swap(index, other);
        // The engine counts from the bottom; the list, from the top.
        for (position, handle) in self.built[current].layers.iter().enumerate() {
            if let Some(handle) = handle {
                engine.set_layer_order(*handle, count - 1 - position);
            }
        }
        self.changed();
    }

    pub fn rename_layer(&mut self, index: usize, name: &str) {
        let name = name.trim();
        let current = self.collection.current;
        if let Some(layer) = self.collection.scenes[current].layers.get_mut(index) {
            if !name.is_empty() && layer.name != name {
                layer.name = name.to_string();
                self.changed();
            }
        }
    }

    pub fn set_visible(&mut self, engine: &Engine, index: usize, visible: bool) {
        let current = self.collection.current;
        if let Some(handle) = self.handle(index) {
            engine.set_layer_visible(handle, visible);
        }
        if let Some(layer) = self.collection.scenes[current].layers.get_mut(index) {
            layer.visible = visible;
            self.changed();
        }
    }

    pub fn place(&mut self, engine: &Engine, index: usize, placement: Placement) {
        let placement = placement.clamped();
        let current = self.collection.current;
        if let Some(handle) = self.handle(index) {
            engine.place_layer(handle, placement);
        }
        if let Some(layer) = self.collection.scenes[current].layers.get_mut(index) {
            layer.placement = placement;
            self.changed();
        }
    }

    /// Changes a text setting of the source of a layer.
    pub fn set_text(&mut self, engine: &Engine, index: usize, key: &str, value: &str) {
        if let Some(handle) = self.handle(index) {
            engine.set_layer_text(handle, key, value);
            self.read_settings(engine, self.collection.current, index);
        }
    }

    /// Changes a yes/no setting of the source of a layer.
    pub fn set_flag(&mut self, engine: &Engine, index: usize, key: &str, value: bool) {
        if let Some(handle) = self.handle(index) {
            engine.set_layer_flag(handle, key, value);
            self.read_settings(engine, self.collection.current, index);
        }
    }

    /// The options the source of a layer offers for one of its settings.
    pub fn options(&self, engine: &Engine, index: usize, setting: &str) -> Vec<Choice> {
        self.handle(index).map(|handle| engine.layer_options(handle, setting)).unwrap_or_default()
    }

    /// Keeps in the description the settings as the engine has them.
    fn read_settings(&mut self, engine: &Engine, scene: usize, index: usize) {
        let Some(handle) = self.built[scene].layers[index] else { return };
        let settings = engine.layer_settings(handle);
        if settings.is_object() {
            self.collection.scenes[scene].layers[index].settings = settings;
            self.changed();
        }
    }

    /// A screen or a camera without one chosen gets the first one there is, so
    /// it shows something from the start.
    fn fill_defaults(&mut self, engine: &Engine, scene: usize, index: usize) {
        let layer = &self.collection.scenes[scene].layers[index];
        let key = match layer.kind {
            Kind::Screen => "monitor_id",
            Kind::Camera => "video_device_id",
            _ => return,
        };
        let chosen = layer.settings.get(key).and_then(Value::as_str).is_some_and(|value| !value.is_empty());
        let Some(handle) = self.built[scene].layers[index] else { return };
        if chosen {
            return;
        }
        if let Some(first) = engine.layer_options(handle, key).into_iter().next() {
            engine.set_layer_text(handle, key, &first.id);
            self.read_settings(engine, scene, index);
        }
    }
}

fn build_scene(engine: &Engine, scene: &Scene) -> Built {
    let Some(handle) = engine.create_scene(&scene.name) else {
        log::error(&format!("No se pudo crear la escena «{}»", scene.name));
        return Built { scene: None, layers: vec![None; scene.layers.len()] };
    };
    // Each new layer goes on top: from the bottom one up.
    let mut layers: Vec<Option<LayerHandle>> =
        scene.layers.iter().rev().map(|layer| make_layer(engine, handle, layer)).collect();
    layers.reverse();
    Built { scene: Some(handle), layers }
}

fn make_layer(engine: &Engine, scene: SceneHandle, layer: &Layer) -> Option<LayerHandle> {
    let handle = engine.add_layer(scene, layer.kind.engine_type(), &layer.name, &layer.settings);
    match handle {
        Some(handle) => {
            engine.place_layer(handle, layer.placement);
            engine.set_layer_visible(handle, layer.visible);
        }
        None => log::error(&format!("No se pudo crear la capa «{}» ({:?})", layer.name, layer.kind)),
    }
    handle
}
