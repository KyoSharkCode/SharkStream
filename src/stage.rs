//! The stage: the scenes built in the engine, always in step with their saved
//! description ([`Collection`]). Every change goes through here, which applies
//! it to the engine and to the description, and saves it.
//!
//! Each scene of the description is two scenes of the engine, one per canvas;
//! each of its sources is one source of the engine with a layer in each of the
//! two (its own place and visibility on each canvas).

use serde_json::Value;

use sharkstream::i18n::{tr, trf};
use sharkstream::log;
use sharkstream::scenes::{free_name, Canvas, Collection, Kind, Layer, Placement, Scene, Transform};

use crate::engine::{Choice, Engine, LayerHandle, SceneHandle, SourceHandle};

/// A source in the engine and its layer on each canvas (`None` where the engine
/// could not make it).
struct BuiltSource {
    source: Option<SourceHandle>,
    layers: [Option<LayerHandle>; 2],
}

/// A scene in the engine: one per canvas, with its sources in the same order as
/// the description.
struct Built {
    scenes: [Option<SceneHandle>; 2],
    sources: Vec<BuiltSource>,
}

pub struct Stage {
    collection: Collection,
    built: Vec<Built>,
    /// There are changes not yet saved.
    unsaved: bool,
    /// Whether changes are saved at all (not in the test of the engine).
    keep: bool,
}

fn slot(canvas: Canvas) -> usize {
    canvas.index() as usize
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
        stage.show_current(engine, true);
        stage
    }

    /// A stage whose changes are never saved: for trying things out.
    pub fn without_saving(mut self) -> Stage {
        self.keep = false;
        self
    }

    /// Gives every scene back to the engine (before it shuts down).
    pub fn release(&mut self, engine: &Engine) {
        for canvas in Canvas::BOTH {
            engine.show_scene(canvas, None, true);
        }
        for built in self.built.drain(..) {
            release_built(engine, built);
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

    /// Shows the current scene: through the transition, or at once.
    fn show_current(&self, engine: &Engine, instant: bool) {
        let built = self.built.get(self.collection.current);
        for canvas in Canvas::BOTH {
            engine.show_scene(canvas, built.and_then(|built| built.scenes[slot(canvas)]), instant);
        }
    }

    pub fn select_scene(&mut self, engine: &Engine, index: usize) {
        if index < self.collection.scenes.len() && index != self.collection.current {
            self.collection.current = index;
            self.show_current(engine, false);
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
        // The new current scene goes on the canvases before the old one goes.
        self.show_current(engine, false);
        release_built(engine, built);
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

    // ---- Sources of the current scene ----

    pub fn layers(&self) -> &[Layer] {
        &self.collection.scenes[self.collection.current].layers
    }

    /// Whether the engine could make the source.
    pub fn layer_works(&self, index: usize) -> bool {
        self.source(index).is_some()
    }

    fn built_source(&self, index: usize) -> Option<&BuiltSource> {
        self.built.get(self.collection.current)?.sources.get(index)
    }

    fn source(&self, index: usize) -> Option<SourceHandle> {
        self.built_source(index)?.source
    }

    fn layer_handle(&self, index: usize, canvas: Canvas) -> Option<LayerHandle> {
        self.built_source(index)?.layers[slot(canvas)]
    }

    fn layer_mut(&mut self, index: usize) -> Option<&mut Layer> {
        let current = self.collection.current;
        self.collection.scenes[current].layers.get_mut(index)
    }

    /// Adds a source of `kind` on top of the current scene, on both canvases.
    pub fn add_layer(&mut self, engine: &Engine, kind: Kind) -> Result<(), String> {
        let current = self.collection.current;
        let layers = &self.collection.scenes[current].layers;
        let layer = Layer::new(kind, free_name(kind.name(), layers.iter().map(|layer| layer.name.as_str())));
        let built = make_source(engine, &self.built[current].scenes, &layer);
        if built.source.is_none() {
            return Err(trf(
                "No se pudo crear la fuente «{}».",
                "The source «{}» could not be created.",
                &[&layer.name],
            ));
        }
        log::info(&format!("Fuente nueva: {kind:?}"));
        self.collection.scenes[current].layers.insert(0, layer);
        self.built[current].sources.insert(0, built);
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
        let built = self.built[current].sources.remove(index);
        for layer in built.layers.into_iter().flatten() {
            engine.remove_layer(layer);
        }
        if let Some(source) = built.source {
            engine.release_source(source);
        }
        self.changed();
    }

    /// Moves a source one step towards the front (`up`) or the back, on both
    /// canvases.
    pub fn move_layer(&mut self, engine: &Engine, index: usize, up: bool) {
        let current = self.collection.current;
        let count = self.collection.scenes[current].layers.len();
        let other = if up { index.checked_sub(1) } else { Some(index + 1).filter(|&other| other < count) };
        let Some(other) = other else { return };
        self.collection.scenes[current].layers.swap(index, other);
        self.built[current].sources.swap(index, other);
        // The engine counts from the bottom; the list, from the top.
        for (position, built) in self.built[current].sources.iter().enumerate() {
            for layer in built.layers.iter().flatten() {
                engine.set_layer_order(*layer, count - 1 - position);
            }
        }
        self.changed();
    }

    pub fn rename_layer(&mut self, index: usize, name: &str) {
        let name = name.trim().to_string();
        if let Some(layer) = self.layer_mut(index) {
            if !name.is_empty() && layer.name != name {
                layer.name = name;
                self.changed();
            }
        }
    }

    /// Shows or hides a source on one canvas.
    pub fn set_visible(&mut self, engine: &Engine, index: usize, canvas: Canvas, visible: bool) {
        if let Some(layer) = self.layer_handle(index, canvas) {
            engine.set_layer_visible(layer, visible);
        }
        if let Some(layer) = self.layer_mut(index) {
            layer.set_visible(canvas, visible);
            self.changed();
        }
    }

    pub fn set_locked(&mut self, index: usize, locked: bool) {
        if let Some(layer) = self.layer_mut(index) {
            layer.locked = locked;
            self.changed();
        }
    }

    /// Places a source on one canvas.
    pub fn place(&mut self, engine: &Engine, index: usize, canvas: Canvas, placement: Placement) {
        let Some(transform) = self.layers().get(index).map(|layer| layer.transform(canvas)) else {
            return;
        };
        self.arrange(engine, index, canvas, placement, transform);
    }

    /// Turns, mirrors or stretches a source on one canvas.
    pub fn set_transform(&mut self, engine: &Engine, index: usize, canvas: Canvas, transform: Transform) {
        let Some(placement) = self.layers().get(index).map(|layer| layer.placement(canvas)) else {
            return;
        };
        self.arrange(engine, index, canvas, placement, transform);
    }

    /// Places and turns a source on one canvas, as both in one.
    pub fn arrange(
        &mut self,
        engine: &Engine,
        index: usize,
        canvas: Canvas,
        placement: Placement,
        transform: Transform,
    ) {
        let placement = placement.clamped();
        if let Some(layer) = self.layer_handle(index, canvas) {
            engine.place_layer(layer, canvas, placement, transform);
        }
        if let Some(layer) = self.layer_mut(index) {
            layer.set_placement(canvas, placement);
            layer.set_transform(canvas, transform);
            self.changed();
        }
    }

    /// Takes a source to the front of the scene (`front`) or to the back.
    pub fn move_layer_to_end(&mut self, engine: &Engine, index: usize, front: bool) {
        let count = self.layers().len();
        let steps = if front { index } else { count.saturating_sub(1 + index) };
        let mut at = index;
        for _ in 0..steps {
            self.move_layer(engine, at, front);
            at = if front { at - 1 } else { at + 1 };
        }
    }

    /// Changes a text setting of a source (on both canvases: it is one source).
    pub fn set_text(&mut self, engine: &Engine, index: usize, key: &str, value: &str) {
        if let Some(source) = self.source(index) {
            engine.set_source_text(source, key, value);
            self.read_settings(engine, self.collection.current, index);
        }
    }

    /// Changes a yes/no setting of a source.
    pub fn set_flag(&mut self, engine: &Engine, index: usize, key: &str, value: bool) {
        if let Some(source) = self.source(index) {
            engine.set_source_flag(source, key, value);
            self.read_settings(engine, self.collection.current, index);
        }
    }

    /// Changes a number setting of a source.
    pub fn set_number(&mut self, engine: &Engine, index: usize, key: &str, value: i64) {
        if let Some(source) = self.source(index) {
            engine.set_source_number(source, key, value);
            self.read_settings(engine, self.collection.current, index);
        }
    }

    /// Presses a button of a source (the reload of a web page).
    pub fn press(&self, engine: &Engine, index: usize, button: &str) {
        if let Some(source) = self.source(index) {
            if !engine.press_source_button(source, button) {
                log::warning(&format!("La fuente no tiene el botón {button}"));
            }
        }
    }

    /// The size of the picture of a source, if it has one yet.
    pub fn source_size(&self, engine: &Engine, index: usize) -> Option<(u32, u32)> {
        let size = engine.source_size(self.source(index)?);
        (size.0 > 0 && size.1 > 0).then_some(size)
    }

    /// The options a source offers for one of its settings.
    pub fn options(&self, engine: &Engine, index: usize, setting: &str) -> Vec<Choice> {
        self.source(index).map(|source| engine.source_options(source, setting)).unwrap_or_default()
    }

    /// Keeps in the description the settings as the engine has them.
    fn read_settings(&mut self, engine: &Engine, scene: usize, index: usize) {
        let Some(source) = self.built[scene].sources[index].source else {
            return;
        };
        let settings = engine.source_settings(source);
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
        let Some(source) = self.built[scene].sources[index].source else {
            return;
        };
        if chosen {
            return;
        }
        if let Some(first) = engine.source_options(source, key).into_iter().next() {
            engine.set_source_text(source, key, &first.id);
            self.read_settings(engine, scene, index);
        }
    }
}

fn build_scene(engine: &Engine, scene: &Scene) -> Built {
    let scenes = Canvas::BOTH.map(|canvas| {
        let handle = engine.create_scene(canvas, &scene.name);
        if handle.is_none() {
            log::error(&format!("No se pudo crear la escena «{}» ({canvas:?})", scene.name));
        }
        handle
    });
    // Each new layer goes on top: from the bottom one up.
    let mut sources: Vec<BuiltSource> =
        scene.layers.iter().rev().map(|layer| make_source(engine, &scenes, layer)).collect();
    sources.reverse();
    Built { scenes, sources }
}

/// Makes the source of `layer` and puts it on top of both scenes.
fn make_source(engine: &Engine, scenes: &[Option<SceneHandle>; 2], layer: &Layer) -> BuiltSource {
    let Some(source) = engine.create_source(layer.kind.engine_type(), &layer.name, &layer.settings) else {
        log::error(&format!("No se pudo crear la fuente «{}» ({:?})", layer.name, layer.kind));
        return BuiltSource { source: None, layers: [None, None] };
    };
    let layers = Canvas::BOTH.map(|canvas| {
        let layer_handle = scenes[slot(canvas)].and_then(|scene| engine.add_layer(scene, source))?;
        engine.place_layer(layer_handle, canvas, layer.placement(canvas), layer.transform(canvas));
        engine.set_layer_visible(layer_handle, layer.visible(canvas));
        Some(layer_handle)
    });
    BuiltSource { source: Some(source), layers }
}

fn release_built(engine: &Engine, built: Built) {
    for source in built.sources {
        for layer in source.layers.into_iter().flatten() {
            engine.release_layer(layer);
        }
        if let Some(source) = source.source {
            engine.release_source(source);
        }
    }
    for canvas in Canvas::BOTH {
        if let Some(scene) = built.scenes[slot(canvas)] {
            engine.destroy_scene(canvas, scene);
        }
    }
}
