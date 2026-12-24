//! The stage: the scenes built in the engine, always in step with their saved
//! description ([`Collection`]). Every change goes through here, which applies
//! it to the engine and to the description, and saves it.
//!
//! Each scene of the description is two scenes of the engine, one per canvas;
//! each of its sources is one source of the engine with a layer in each of the
//! two (its own place and visibility on each canvas). A source shared by several
//! scenes (`Layer::shared`) is also one source of the engine, held once by each
//! of them.

use serde_json::Value;

use sharkstream::i18n::{tr, trf};
use sharkstream::import::joined;
use sharkstream::log;
use sharkstream::scenes::{free_name, Canvas, Collection, Effects, Kind, Layer, Placement, Scene, Transform};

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
        let empty = Collection { scenes: Vec::new(), current: collection.current };
        let mut stage = Stage { collection: empty, built: Vec::new(), unsaved: false, keep: true };
        for scene in collection.scenes {
            stage.push_scene(engine, scene);
        }
        stage.show_current(engine, true);
        stage
    }

    /// Builds a scene after the ones there are.
    fn push_scene(&mut self, engine: &Engine, scene: Scene) {
        let handles = Canvas::BOTH.map(|canvas| {
            let handle = engine.create_scene(canvas, &scene.name);
            if handle.is_none() {
                log::error(&format!("No se pudo crear la escena «{}» ({canvas:?})", scene.name));
            }
            handle
        });
        let mut sources: Vec<BuiltSource> = Vec::with_capacity(scene.layers.len());
        // Each new layer goes on top: from the bottom one up.
        for (index, layer) in scene.layers.iter().enumerate().rev() {
            // The source may be in another scene, or already in this one.
            let mut here = scene.layers[index + 1..].iter().zip(sources.iter().rev());
            let shared = here
                .find(|(other, _)| layer.shared != 0 && other.shared == layer.shared)
                .and_then(|(_, built)| built.source)
                .or_else(|| self.shared_source(layer.shared));
            sources.push(make_source(engine, &handles, layer, shared));
        }
        sources.reverse();
        let count = scene.layers.len();
        self.collection.scenes.push(scene);
        self.built.push(Built { scenes: handles, sources });
        // Settings filled in by the engine (the first monitor, the first camera…).
        for layer in 0..count {
            self.fill_defaults(engine, self.collection.scenes.len() - 1, layer);
        }
    }

    /// Adds scenes brought from a file after the ones there are, and shows the
    /// first of them.
    pub fn import(&mut self, engine: &Engine, scenes: Vec<Scene>) {
        let first = self.collection.scenes.len();
        for scene in joined(&self.collection, scenes) {
            self.push_scene(engine, scene);
        }
        self.changed();
        self.select_scene(engine, first);
    }

    /// The scenes, as a file to export.
    pub fn export(&self, links: bool) -> String {
        self.collection.export(links)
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
        self.push_scene(engine, Scene { name, layers: Vec::new() });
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
        self.put_on_top(engine, layer, None)?;
        log::info(&format!("Fuente nueva: {kind:?}"));
        self.fill_defaults(engine, current, 0);
        Ok(())
    }

    /// Puts `layer` in front of the current scene, with a source of its own or
    /// with `shared`.
    fn put_on_top(&mut self, engine: &Engine, layer: Layer, shared: Option<SourceHandle>) -> Result<(), String> {
        let current = self.collection.current;
        let built = make_source(engine, &self.built[current].scenes, &layer, shared);
        if built.source.is_none() {
            return Err(not_created(&layer.name));
        }
        self.collection.scenes[current].layers.insert(0, layer);
        self.built[current].sources.insert(0, built);
        self.changed();
        Ok(())
    }

    // ---- Sources in several scenes ----

    /// The source of the engine with this number, if a scene has it.
    fn shared_source(&self, shared: u32) -> Option<SourceHandle> {
        self.sharing(shared).find_map(|(scene, layer)| self.built[scene].sources[layer].source)
    }

    /// The layers (scene and place in it) that show the shared source `shared`.
    fn sharing(&self, shared: u32) -> impl Iterator<Item = (usize, usize)> + '_ {
        let scenes = self.collection.scenes.iter().enumerate();
        scenes
            .flat_map(|(scene, content)| content.layers.iter().enumerate().map(move |(at, layer)| (scene, at, layer)))
            .filter(move |(_, _, layer)| shared != 0 && layer.shared == shared)
            .map(|(scene, at, _)| (scene, at))
    }

    /// The other scenes that show the source `index` of the current one.
    pub fn also_in(&self, index: usize) -> Vec<&str> {
        let shared = self.layers().get(index).map_or(0, |layer| layer.shared);
        let mut scenes: Vec<usize> = self.sharing(shared).map(|(scene, _)| scene).collect();
        scenes.retain(|&scene| scene != self.collection.current);
        scenes.dedup();
        scenes.into_iter().map(|scene| self.collection.scenes[scene].name.as_str()).collect()
    }

    /// The sources of the other scenes the current one does not have, each once:
    /// its scene, its place in it and its layer.
    pub fn shareable_sources(&self) -> Vec<(usize, usize, &Layer)> {
        let mut seen: Vec<u32> = self.layers().iter().map(|layer| layer.shared).filter(|&shared| shared != 0).collect();
        let mut found = Vec::new();
        for (scene, content) in self.collection.scenes.iter().enumerate() {
            if scene == self.collection.current {
                continue;
            }
            for (at, layer) in content.layers.iter().enumerate() {
                let known = layer.shared != 0 && seen.contains(&layer.shared);
                if !known && self.built[scene].sources[at].source.is_some() {
                    seen.push(layer.shared);
                    found.push((scene, at, layer));
                }
            }
        }
        found
    }

    /// Shows in the current scene a source of another one: the same source, in
    /// front and at the same place it has there.
    pub fn add_shared(&mut self, engine: &Engine, scene: usize, index: usize) -> Result<(), String> {
        let Some(mut layer) = self.collection.scenes.get(scene).and_then(|scene| scene.layers.get(index)).cloned()
        else {
            return Ok(());
        };
        if layer.shared == 0 {
            layer.shared = self.collection.last_shared() + 1;
        }
        let source = self.built[scene].sources[index].source;
        // Without it there would be a second source with the same number.
        if source.is_none() {
            return Err(not_created(&layer.name));
        }
        layer.locked = false;
        if !layer.visible_h && !layer.visible_v {
            layer.visible_h = true;
        }
        let shared = layer.shared;
        self.put_on_top(engine, layer, source)?;
        self.collection.scenes[scene].layers[index].shared = shared;
        log::info("Fuente de otra escena");
        Ok(())
    }

    /// Gives the source `index` of the current scene a life of its own: from now
    /// on its changes do not reach the other scenes.
    pub fn separate(&mut self, engine: &Engine, index: usize) -> Result<(), String> {
        let current = self.collection.current;
        let Some(layer) = self.layers().get(index).cloned() else { return Ok(()) };
        let built = make_source(engine, &self.built[current].scenes, &layer, None);
        if built.source.is_none() {
            return Err(not_created(&layer.name));
        }
        let old = std::mem::replace(&mut self.built[current].sources[index], built);
        discard(engine, old);
        // The new layers were made on top of the others.
        self.order_layers(engine);
        self.collection.scenes[current].layers[index].shared = 0;
        self.changed();
        Ok(())
    }

    pub fn remove_layer(&mut self, engine: &Engine, index: usize) {
        let current = self.collection.current;
        if index >= self.collection.scenes[current].layers.len() {
            return;
        }
        self.collection.scenes[current].layers.remove(index);
        discard(engine, self.built[current].sources.remove(index));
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
        self.order_layers(engine);
        self.changed();
    }

    /// Piles up the layers of the current scene as they are in the list.
    fn order_layers(&self, engine: &Engine) {
        // The engine counts from the bottom; the list, from the top.
        let sources = &self.built[self.collection.current].sources;
        for (position, built) in sources.iter().rev().enumerate() {
            for layer in built.layers.iter().flatten() {
                engine.set_layer_order(*layer, position);
            }
        }
    }

    pub fn rename_layer(&mut self, index: usize, name: &str) {
        let name = name.trim().to_string();
        if name.is_empty() || self.layers().get(index).is_none_or(|layer| layer.name == name) {
            return;
        }
        self.for_each_sharing(self.collection.current, index, |layer| layer.name = name.clone());
        self.changed();
    }

    /// Changes the layer `index` of `scene` and the ones that share its source.
    fn for_each_sharing(&mut self, scene: usize, index: usize, change: impl Fn(&mut Layer)) {
        let shared = self.collection.scenes[scene].layers[index].shared;
        change(&mut self.collection.scenes[scene].layers[index]);
        for (scene, index) in self.sharing(shared).collect::<Vec<_>>() {
            change(&mut self.collection.scenes[scene].layers[index]);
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
            if canvas == Canvas::Horizontal {
                // Placed by hand: the place it was going to have no longer counts.
                layer.pending = None;
            }
            self.changed();
        }
    }

    /// Gives their place to the sources brought from another program whose
    /// picture is now known.
    pub fn settle(&mut self, engine: &Engine) {
        let mut settled = false;
        for (scene, built) in self.collection.scenes.iter_mut().zip(&self.built) {
            for (layer, built) in scene.layers.iter_mut().zip(&built.sources) {
                let (Some(_), Some(source)) = (layer.pending, built.source) else { continue };
                let size = engine.source_size(source);
                if size.0 == 0 || size.1 == 0 {
                    continue;
                }
                layer.settle(size);
                settled = true;
                if let Some(handle) = built.layers[slot(Canvas::Horizontal)] {
                    engine.place_layer(handle, Canvas::Horizontal, layer.placement_h, layer.transform_h);
                }
            }
        }
        if settled {
            self.changed();
            self.save();
        }
    }

    /// Places every layer again, after the canvases change their size.
    pub fn place_all(&self, engine: &Engine) {
        for (scene, built) in self.collection.scenes.iter().zip(&self.built) {
            for (layer, built) in scene.layers.iter().zip(&built.sources) {
                for canvas in Canvas::BOTH {
                    if let Some(handle) = built.layers[slot(canvas)] {
                        engine.place_layer(handle, canvas, layer.placement(canvas), layer.transform(canvas));
                    }
                }
            }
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

    /// The stroke and the glow of a source, in every scene that shows it.
    pub fn set_effects(&mut self, engine: &Engine, index: usize, effects: Effects) {
        let Some(source) = self.source(index) else { return };
        engine.set_effects(source, &effects);
        self.for_each_sharing(self.collection.current, index, |layer| layer.effects = effects);
        self.changed();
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
            self.for_each_sharing(scene, index, |layer| layer.settings = settings.clone());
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

fn not_created(name: &str) -> String {
    trf("No se pudo crear la fuente «{}».", "The source «{}» could not be created.", &[name])
}

/// Makes the source of `layer`, or takes `shared` (the one another layer shows),
/// and puts it on top of both scenes.
fn make_source(
    engine: &Engine,
    scenes: &[Option<SceneHandle>; 2],
    layer: &Layer,
    shared: Option<SourceHandle>,
) -> BuiltSource {
    let source = match shared {
        Some(source) => engine.share_source(source),
        None => engine.create_source(layer.kind.engine_type(), &layer.name, &layer.settings),
    };
    if let (Some(source), None) = (source, shared) {
        engine.set_effects(source, &layer.effects);
    }
    let Some(source) = source else {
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

/// Takes a source out of its scene and gives it back.
fn discard(engine: &Engine, built: BuiltSource) {
    for layer in built.layers.into_iter().flatten() {
        engine.remove_layer(layer);
    }
    if let Some(source) = built.source {
        engine.release_source(source);
    }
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
