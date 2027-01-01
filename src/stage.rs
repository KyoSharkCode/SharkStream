//! The stage: the scenes built in the engine, always in step with their saved
//! description ([`Collection`]). Every change goes through here, which applies
//! it to the engine and to the description, and saves it.
//!
//! Each scene of the description is two scenes of the engine, one per canvas;
//! each of its sources is one source of the engine with a layer in each of the
//! two (its own place and visibility on each canvas). A source shared by several
//! scenes (`Layer::shared`) is also one source of the engine, held once by each
//! of them. A source with a page of its own for the vertical canvas
//! (`Layer::vertical`) is two: one per canvas.

mod groups;

use std::ops::Range;
use std::path::PathBuf;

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
    /// The one the vertical canvas shows instead, if it has its own.
    vertical: Option<SourceHandle>,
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
    /// Where the changes are saved (nowhere in the test of the engine).
    file: Option<PathBuf>,
}

impl BuiltSource {
    /// The source seen on `canvas`.
    fn on(&self, canvas: Canvas) -> Option<SourceHandle> {
        self.vertical.filter(|_| canvas == Canvas::Vertical).or(self.source)
    }

    /// Its sources, for another layer to show them too.
    fn sources(&self) -> Option<Sources> {
        self.source.map(|main| (main, self.vertical))
    }
}

/// The source of the current scene that is recorded apart.
pub struct Apart {
    pub index: usize,
    pub name: String,
}

impl Apart {
    pub fn shown(&self, stage: &Stage, canvas: Canvas) -> bool {
        stage.shown(self.index, canvas)
    }

    pub fn hide(&self, stage: &mut Stage, engine: &Engine, canvas: Canvas) {
        stage.set_visible(engine, self.index, canvas, false);
    }

    /// The size of its picture, if it has one now.
    pub fn size(&self, stage: &Stage, engine: &Engine) -> Option<(u32, u32)> {
        stage.source_size(engine, self.index, Canvas::Horizontal)
    }
}

/// The source of a layer and the one of its own for the vertical canvas.
type Sources = (SourceHandle, Option<SourceHandle>);

/// A source of another scene that the current one can show too, or a group.
pub struct Shareable {
    pub scene: usize,
    pub index: usize,
    pub name: String,
}

fn slot(canvas: Canvas) -> usize {
    canvas.index() as usize
}

impl Stage {
    /// Builds the scenes of `collection`, which is kept in `file`, and shows the
    /// current one.
    pub fn build(engine: &Engine, collection: Collection, file: Option<PathBuf>) -> Stage {
        let empty = Collection { scenes: Vec::new(), current: collection.current };
        let mut stage = Stage { collection: empty, built: Vec::new(), unsaved: false, file };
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
                .and_then(|(_, built)| built.sources())
                .or_else(|| self.shared_source(layer.shared));
            sources.push(make_source(engine, &handles, layer, shown(&scene, index), shared));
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

    /// The source of the current scene to record apart: the one called `name` or, if
    /// it is not there, the avatar.
    pub fn apart(&self, name: &str) -> Option<Apart> {
        let layers = self.layers().iter().map(|layer| (layer.name.as_str(), layer.kind));
        let index = crate::app::choose_apart(layers, name)?;
        Some(Apart { index, name: self.layers()[index].name.clone() })
    }

    pub fn collection(&self) -> &Collection {
        &self.collection
    }

    /// The scenes, as a file to export.
    pub fn export(&self, links: bool) -> String {
        self.collection.export(links)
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
        if let (true, Some(file)) = (self.unsaved, &self.file) {
            self.collection.save(file);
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
        self.push_scene(engine, Scene::new(name, Vec::new()));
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

    /// The current scene.
    pub fn scene(&self) -> &Scene {
        &self.collection.scenes[self.collection.current]
    }

    fn scene_mut(&mut self) -> &mut Scene {
        &mut self.collection.scenes[self.collection.current]
    }

    /// Whether the source is seen on `canvas` (it and its group are).
    pub fn shown(&self, index: usize, canvas: Canvas) -> bool {
        self.scene().shown(index, canvas)
    }

    pub fn locked(&self, index: usize) -> bool {
        self.scene().locked(index)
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

    fn source_on(&self, index: usize, canvas: Canvas) -> Option<SourceHandle> {
        self.built_source(index)?.on(canvas)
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
        let layer = Layer::new(kind, free_name(kind.name(), self.scene().names()));
        self.put(engine, 0, layer, None)?;
        log::info(&format!("Fuente nueva: {kind:?}"));
        self.fill_defaults(engine, current, 0);
        Ok(())
    }

    /// Puts `layer` in the place `at` of the list of the current scene, with
    /// sources of its own or with `shared`.
    fn put(&mut self, engine: &Engine, at: usize, layer: Layer, shared: Option<Sources>) -> Result<(), String> {
        let current = self.collection.current;
        self.collection.scenes[current].layers.insert(at, layer);
        let scene = &self.collection.scenes[current];
        let built = make_source(engine, &self.built[current].scenes, &scene.layers[at], shown(scene, at), shared);
        if built.source.is_none() {
            let layer = self.collection.scenes[current].layers.remove(at);
            return Err(not_created(&layer.name));
        }
        self.built[current].sources.insert(at, built);
        if at > 0 {
            self.order_layers(engine, current);
        }
        self.changed();
        Ok(())
    }

    // ---- Sources in several scenes ----

    /// The source of the engine with this number, if a scene has it.
    fn shared_source(&self, shared: u32) -> Option<Sources> {
        self.sharing(shared).find_map(|(scene, layer)| self.built[scene].sources[layer].sources())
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

    /// The sources of the other scenes the current one does not have, each once.
    /// Those of a group are the group.
    pub fn shareable_sources(&self) -> Vec<Shareable> {
        let mut seen: Vec<u32> = self.layers().iter().map(|layer| layer.shared).filter(|&shared| shared != 0).collect();
        let mut found: Vec<Shareable> = Vec::new();
        for (scene, content) in self.collection.scenes.iter().enumerate() {
            if scene == self.collection.current {
                continue;
            }
            let mut last_group = 0;
            for (index, layer) in content.layers.iter().enumerate() {
                let known = layer.shared != 0 && seen.contains(&layer.shared);
                if known || self.built[scene].sources[index].source.is_none() {
                    continue;
                }
                seen.push(layer.shared);
                let group = content.group_of(index);
                if group.is_none_or(|group| group.id != last_group) {
                    let name = group.map_or(&layer.name, |group| &group.name).clone();
                    found.push(Shareable { scene, index, name });
                }
                last_group = layer.group;
            }
        }
        found
    }

    /// Shows in the current scene a source of another one, or the whole group it
    /// is in: the same sources, in front and at the same place they have there.
    pub fn add_shared(&mut self, engine: &Engine, scene: usize, index: usize) -> Result<(), String> {
        match self.collection.scenes.get(scene).and_then(|scene| scene.group_of(index)).cloned() {
            Some(group) => self.share_group(engine, scene, &group),
            None => self.share_layer(engine, scene, index, 0),
        }
    }

    /// Shows in the current scene the source `index` of another one, in front
    /// and in the group `group` of this scene.
    fn share_layer(&mut self, engine: &Engine, scene: usize, index: usize, group: u32) -> Result<(), String> {
        let Some(mut layer) = self.collection.scenes.get(scene).and_then(|scene| scene.layers.get(index)).cloned()
        else {
            return Ok(());
        };
        if layer.shared == 0 {
            layer.shared = self.collection.last_shared() + 1;
        }
        let sources = self.built[scene].sources[index].sources();
        // Without it there would be a second source with the same number.
        if sources.is_none() {
            return Err(not_created(&layer.name));
        }
        layer.locked = false;
        layer.group = group;
        if !layer.visible_h && !layer.visible_v {
            layer.visible_h = true;
        }
        let shared = layer.shared;
        self.put(engine, 0, layer, sources)?;
        self.collection.scenes[scene].layers[index].shared = shared;
        log::info("Fuente de otra escena");
        Ok(())
    }

    /// Gives the source `index` of the current scene a life of its own: from now
    /// on its changes do not reach the other scenes.
    pub fn separate(&mut self, engine: &Engine, index: usize) -> Result<(), String> {
        let current = self.collection.current;
        let Some(layer) = self.layers().get(index).cloned() else { return Ok(()) };
        let shown = shown(self.scene(), index);
        let built = make_source(engine, &self.built[current].scenes, &layer, shown, None);
        if built.source.is_none() {
            return Err(not_created(&layer.name));
        }
        let old = std::mem::replace(&mut self.built[current].sources[index], built);
        discard(engine, old);
        // The new layers were made on top of the others.
        self.order_layers(engine, current);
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
        // A group left empty goes too.
        self.scene_mut().fix_groups();
        self.changed();
    }

    /// Moves a source one step towards the front (`up`) or the back, on both
    /// canvases and inside its group. Returns its new place in the list.
    pub fn move_layer(&mut self, engine: &Engine, index: usize, up: bool) -> usize {
        let Some((first, second)) = self.scene().layer_step(index, up) else { return index };
        let place = if up { first.start } else { first.start + second.len() };
        self.swap_blocks(first, second);
        self.order_layers(engine, self.collection.current);
        place
    }

    /// Swaps two blocks of the list, one right after the other.
    fn swap_blocks(&mut self, first: Range<usize>, second: Range<usize>) {
        let current = self.collection.current;
        let (all, count) = (first.start..second.end, first.len());
        self.collection.scenes[current].layers[all.clone()].rotate_left(count);
        self.built[current].sources[all].rotate_left(count);
        self.changed();
    }

    /// Piles up the layers of a scene as they are in the list.
    fn order_layers(&self, engine: &Engine, scene: usize) {
        // The engine counts from the bottom; the list, from the top.
        let sources = &self.built[scene].sources;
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
        if let Some(layer) = self.layer_mut(index) {
            layer.set_visible(canvas, visible);
            self.changed();
        }
        self.show_layer(engine, index, canvas);
    }

    /// Tells the engine whether the source is seen on `canvas`.
    fn show_layer(&self, engine: &Engine, index: usize, canvas: Canvas) {
        if let Some(layer) = self.layer_handle(index, canvas) {
            engine.set_layer_visible(layer, self.shown(index, canvas));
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

    /// Takes a source to the front of the scene (`front`) or to the back, inside
    /// its group. Returns its new place in the list.
    pub fn move_layer_to_end(&mut self, engine: &Engine, index: usize, front: bool) -> usize {
        let mut at = index;
        loop {
            let next = self.move_layer(engine, at, front);
            if next == at {
                return at;
            }
            at = next;
        }
    }

    /// Changes a text setting of the source seen on `canvas` (the same one on
    /// both, unless the vertical one has its own).
    pub fn set_text(&mut self, engine: &Engine, index: usize, canvas: Canvas, key: &str, value: &str) {
        if let Some(source) = self.source_on(index, canvas) {
            engine.set_source_text(source, key, value);
            self.read_settings(engine, self.collection.current, index);
        }
    }

    /// Changes a yes/no setting of a source.
    pub fn set_flag(&mut self, engine: &Engine, index: usize, canvas: Canvas, key: &str, value: bool) {
        if let Some(source) = self.source_on(index, canvas) {
            engine.set_source_flag(source, key, value);
            self.read_settings(engine, self.collection.current, index);
        }
    }

    /// Changes a number setting of a source.
    pub fn set_number(&mut self, engine: &Engine, index: usize, canvas: Canvas, key: &str, value: i64) {
        if let Some(source) = self.source_on(index, canvas) {
            engine.set_source_number(source, key, value);
            self.read_settings(engine, self.collection.current, index);
        }
    }

    /// Gives the vertical canvas a page of its own (`link`), changes the one it
    /// has or, if `link` is empty, goes back to the one of the horizontal canvas.
    /// A new page fills the canvas.
    pub fn set_vertical_link(&mut self, engine: &Engine, index: usize, link: &str) -> Result<(), String> {
        let current = self.collection.current;
        let has = self.built_source(index).is_some_and(|built| built.vertical.is_some());
        if self.source(index).is_none() || (link.is_empty() && !has) {
            return Ok(());
        }
        if has && !link.is_empty() {
            self.set_text(engine, index, Canvas::Vertical, "url", link);
            return Ok(());
        }
        let layer = &self.layers()[index];
        let mut vertical = None;
        if !link.is_empty() {
            let settings = Kind::vertical_page(link);
            let Some(source) = engine.create_source(layer.kind.engine_type(), &layer.name, &settings) else {
                return Err(not_created(&layer.name));
            };
            engine.set_effects(source, &layer.effects);
            vertical = Some((source, settings));
        }
        let mut places: Vec<(usize, usize)> = self.sharing(layer.shared).collect();
        if places.is_empty() {
            places.push((current, index));
        }
        for (count, &(scene, at)) in places.iter().enumerate() {
            let layer = &mut self.collection.scenes[scene].layers[at];
            layer.vertical = vertical.as_ref().map(|(_, settings)| settings.clone());
            if vertical.is_some() {
                (layer.placement_v, layer.transform_v) = (Placement::FULL, Transform::default());
                layer.visible_v |= (scene, at) == (current, index);
            }
            // Each layer holds the source once; the first one, since it was made.
            let source = match &vertical {
                Some((source, _)) if count > 0 => engine.share_source(*source),
                Some((source, _)) => Some(*source),
                None => None,
            };
            self.replace_vertical(engine, scene, at, source);
        }
        self.changed();
        Ok(())
    }

    /// Makes a layer show `vertical` on the vertical canvas, or its main source.
    fn replace_vertical(&mut self, engine: &Engine, scene: usize, index: usize, vertical: Option<SourceHandle>) {
        let seen = shown(&self.collection.scenes[scene], index);
        let layer = &self.collection.scenes[scene].layers[index];
        let built = &mut self.built[scene];
        let place = slot(Canvas::Vertical);
        let old = std::mem::replace(&mut built.sources[index].vertical, vertical);
        if let Some(old) = built.sources[index].layers[place].take() {
            engine.remove_layer(old);
        }
        let source = built.sources[index].on(Canvas::Vertical);
        built.sources[index].layers[place] =
            source.and_then(|source| put_layer(engine, built.scenes[place], source, layer, Canvas::Vertical, seen));
        if let Some(old) = old {
            engine.release_source(old);
        }
        // The new layer was made on top of the others.
        self.order_layers(engine, scene);
    }

    /// Presses a button of a source (the reload of a web page).
    pub fn press(&self, engine: &Engine, index: usize, canvas: Canvas, button: &str) {
        if let Some(source) = self.source_on(index, canvas) {
            if !engine.press_source_button(source, button) {
                log::warning(&format!("La fuente no tiene el botón {button}"));
            }
        }
    }

    /// The stroke and the glow of a source, in every scene that shows it.
    pub fn set_effects(&mut self, engine: &Engine, index: usize, effects: Effects) {
        let Some((main, vertical)) = self.built_source(index).and_then(BuiltSource::sources) else { return };
        for source in [Some(main), vertical].into_iter().flatten() {
            engine.set_effects(source, &effects);
        }
        self.for_each_sharing(self.collection.current, index, |layer| layer.effects = effects);
        self.changed();
    }

    /// The size of the picture a source shows on `canvas`, if it has one yet.
    pub fn source_size(&self, engine: &Engine, index: usize, canvas: Canvas) -> Option<(u32, u32)> {
        let size = engine.source_size(self.source_on(index, canvas)?);
        (size.0 > 0 && size.1 > 0).then_some(size)
    }

    /// Records a source alone, without background (see [`Engine::start_transparent`]).
    pub fn record_transparent(
        &self,
        engine: &Engine,
        index: usize,
        folder: &std::path::Path,
        size: (u32, u32),
        half: bool,
        follow: bool,
    ) -> Result<std::path::PathBuf, crate::engine::RecordingError> {
        match self.source(index) {
            Some(source) => engine.start_transparent(source, folder, size, half, follow),
            None => Err(crate::engine::RecordingError::NotStarted(None)),
        }
    }

    /// A photo of a source alone, without background (see [`Engine::photo`]).
    pub fn photo(&self, engine: &Engine, index: usize, size: (u32, u32)) -> Option<Vec<u8>> {
        engine.photo(self.source(index)?, size)
    }

    /// The options a source offers for one of its settings.
    pub fn options(&self, engine: &Engine, index: usize, setting: &str) -> Vec<Choice> {
        self.source(index).map(|source| engine.source_options(source, setting)).unwrap_or_default()
    }

    /// Keeps in the description the settings as the engine has them.
    fn read_settings(&mut self, engine: &Engine, scene: usize, index: usize) {
        let Some((main, vertical)) = self.built[scene].sources[index].sources() else {
            return;
        };
        let settings = engine.source_settings(main);
        if settings.is_object() {
            self.for_each_sharing(scene, index, |layer| layer.settings = settings.clone());
            self.changed();
        }
        let settings = vertical.map(|source| engine.source_settings(source)).filter(Value::is_object);
        if settings.is_some() {
            self.for_each_sharing(scene, index, |layer| layer.vertical = settings.clone());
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

/// Whether the layer `index` of `scene` is seen on each canvas.
fn shown(scene: &Scene, index: usize) -> [bool; 2] {
    Canvas::BOTH.map(|canvas| scene.shown(index, canvas))
}

/// Makes the sources of `layer`, or takes `shared` (the ones another layer
/// shows), and puts them on top of both scenes, seen or not on each one.
fn make_source(
    engine: &Engine,
    scenes: &[Option<SceneHandle>; 2],
    layer: &Layer,
    seen: [bool; 2],
    shared: Option<Sources>,
) -> BuiltSource {
    let create = |settings: &Value| {
        let source = engine.create_source(layer.kind.engine_type(), &layer.name, settings);
        match source {
            Some(source) => engine.set_effects(source, &layer.effects),
            None => log::error(&format!("No se pudo crear la fuente «{}» ({:?})", layer.name, layer.kind)),
        }
        source
    };
    let source = match shared {
        Some((main, _)) => engine.share_source(main),
        None => create(&layer.settings),
    };
    let mut built = BuiltSource { source, vertical: None, layers: [None, None] };
    if source.is_none() {
        return built;
    }
    built.vertical = match shared {
        Some((_, vertical)) => vertical.and_then(|vertical| engine.share_source(vertical)),
        None => layer.vertical.as_ref().and_then(create),
    };
    built.layers = Canvas::BOTH.map(|canvas| {
        built.on(canvas).and_then(|source| put_layer(engine, scenes[slot(canvas)], source, layer, canvas, seen))
    });
    built
}

/// Puts `source` on top of a scene of `canvas`, as `layer` says.
fn put_layer(
    engine: &Engine,
    scene: Option<SceneHandle>,
    source: SourceHandle,
    layer: &Layer,
    canvas: Canvas,
    seen: [bool; 2],
) -> Option<LayerHandle> {
    let handle = scene.and_then(|scene| engine.add_layer(scene, source))?;
    engine.place_layer(handle, canvas, layer.placement(canvas), layer.transform(canvas));
    engine.set_layer_visible(handle, seen[slot(canvas)]);
    Some(handle)
}

/// Takes a source out of its scene and gives it back.
fn discard(engine: &Engine, built: BuiltSource) {
    for layer in built.layers.into_iter().flatten() {
        engine.remove_layer(layer);
    }
    for source in [built.source, built.vertical].into_iter().flatten() {
        engine.release_source(source);
    }
}

fn release_built(engine: &Engine, built: Built) {
    for source in built.sources {
        for layer in source.layers.into_iter().flatten() {
            engine.release_layer(layer);
        }
        for source in [source.source, source.vertical].into_iter().flatten() {
            engine.release_source(source);
        }
    }
    for canvas in Canvas::BOTH {
        if let Some(scene) = built.scenes[slot(canvas)] {
            engine.destroy_scene(canvas, scene);
        }
    }
}
