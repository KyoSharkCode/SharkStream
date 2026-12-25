//! The groups of the current scene, and the sources made from several links.

use sharkstream::groups::{link_name, links_in, Group};
use sharkstream::i18n::tr;
use sharkstream::log;
use sharkstream::scenes::{free_name, Canvas, Kind, Layer};

use super::Stage;
use crate::engine::Engine;

impl Stage {
    /// Makes a new group in the current scene, for the caller to fill.
    fn new_group(&mut self, name: &str) -> u32 {
        let name = free_name(name, self.scene().names());
        let scene = self.scene_mut();
        let id = scene.free_group_id();
        scene.groups.push(Group::new(id, name));
        id
    }

    /// Adds a group with a web source to give its links to.
    pub fn add_web_group(&mut self, engine: &Engine) -> Result<u32, String> {
        self.add_layer(engine, Kind::Browser)?;
        Ok(self.group_layer(0))
    }

    /// Puts a source without a group in one of its own.
    pub fn group_layer(&mut self, index: usize) -> u32 {
        let id = self.new_group(tr("Widgets", "Widgets"));
        self.scene_mut().layers[index].group = id;
        self.changed();
        id
    }

    /// Adds to a group a web source for each link in `text`, in the same order
    /// and in front of the ones it has. Those still without a link take the first
    /// ones. Returns how many links there were.
    pub fn add_links(&mut self, engine: &Engine, id: u32, text: &str) -> Result<usize, String> {
        let links = links_in(text);
        let mut left = links.iter();
        for index in self.scene().members(id) {
            let layer = &self.layers()[index];
            let empty = layer.settings.get("url").and_then(|url| url.as_str()).unwrap_or("").is_empty();
            if layer.kind != Kind::Browser || !empty {
                continue;
            }
            let Some(link) = left.next() else { break };
            let untouched = layer.name.starts_with(Kind::Browser.name());
            self.set_text(engine, index, Canvas::Horizontal, "url", link);
            if let Some(name) = link_name(link).filter(|_| untouched) {
                let name = free_name(&name, self.scene().names());
                self.rename_layer(index, &name);
            }
        }
        // After the ones just filled, if any.
        let members = self.scene().members(id);
        let first = if left.len() < links.len() { members.end } else { members.start };
        for (place, link) in left.enumerate() {
            let name = link_name(link).unwrap_or_else(|| Kind::Browser.name().to_string());
            let mut layer = Layer::new(Kind::Browser, free_name(&name, self.scene().names()));
            layer.settings["url"] = link.as_str().into();
            layer.group = id;
            self.put(engine, first + place, layer, None)?;
        }
        log::info(&format!("Enlaces añadidos a un grupo: {}", links.len()));
        Ok(links.len())
    }

    /// Shows in the current scene the group `group` of another one: the sources
    /// of it that this scene does not have yet.
    pub(super) fn share_group(&mut self, engine: &Engine, scene: usize, group: &Group) -> Result<(), String> {
        let here: Vec<u32> = self.layers().iter().map(|layer| layer.shared).filter(|&shared| shared != 0).collect();
        let id = self.new_group(&group.name);
        if let Some(new) = self.scene_mut().group_mut(id) {
            *new = Group { id, name: new.name.clone(), locked: false, ..group.clone() };
        }
        let mut result = Ok(());
        // Each one goes in front: from the last one to the first.
        for index in self.collection.scenes[scene].members(group.id).rev() {
            if !here.contains(&self.collection.scenes[scene].layers[index].shared) {
                result = self.share_layer(engine, scene, index, id).and(result);
            }
        }
        self.scene_mut().fix_groups();
        result
    }

    /// Puts a source in a group, behind the ones it has. Returns its new place.
    pub fn join_group(&mut self, engine: &Engine, index: usize, id: u32) -> usize {
        let members = self.scene().members(id);
        if members.is_empty() || members.contains(&index) || index >= self.layers().len() {
            return index;
        }
        let place = if index < members.start {
            self.swap_blocks(index..index + 1, index + 1..members.end);
            members.end - 1
        } else {
            self.swap_blocks(members.end..index, index..index + 1);
            members.end
        };
        self.scene_mut().layers[place].group = id;
        self.after_regrouping(engine);
        place
    }

    /// Takes a source out of its group and leaves it right in front of it.
    /// Returns its new place.
    pub fn leave_group(&mut self, engine: &Engine, index: usize) -> usize {
        let Some(id) = self.scene().group_of(index).map(|group| group.id) else { return index };
        let place = self.scene().members(id).start;
        self.swap_blocks(place..index, index..index + 1);
        self.scene_mut().layers[place].group = 0;
        self.after_regrouping(engine);
        place
    }

    /// Undoes a group: its sources stay where they are.
    pub fn undo_group(&mut self, engine: &Engine, id: u32) {
        for index in self.scene().members(id) {
            self.scene_mut().layers[index].group = 0;
        }
        self.after_regrouping(engine);
    }

    /// Tells the engine what changes when a source enters or leaves a group: its
    /// place in the pile and, if the group was hidden, whether it is seen.
    fn after_regrouping(&mut self, engine: &Engine) {
        self.scene_mut().fix_groups();
        self.order_layers(engine, self.collection.current);
        for index in 0..self.layers().len() {
            for canvas in Canvas::BOTH {
                self.show_layer(engine, index, canvas);
            }
        }
        self.changed();
    }

    /// Removes a group with everything in it.
    pub fn remove_group(&mut self, engine: &Engine, id: u32) {
        for index in self.scene().members(id).rev() {
            self.remove_layer(engine, index);
        }
    }

    pub fn rename_group(&mut self, id: u32, name: &str) {
        let name = name.trim();
        if let Some(group) = self.scene_mut().group_mut(id).filter(|group| !name.is_empty() && group.name != name) {
            group.name = name.to_string();
            self.changed();
        }
    }

    /// Shows or hides a whole group on one canvas.
    pub fn set_group_visible(&mut self, engine: &Engine, id: u32, canvas: Canvas, visible: bool) {
        if let Some(group) = self.scene_mut().group_mut(id) {
            group.set_visible(canvas, visible);
            self.changed();
        }
        for index in self.scene().members(id) {
            self.show_layer(engine, index, canvas);
        }
    }

    pub fn set_group_locked(&mut self, id: u32, locked: bool) {
        if let Some(group) = self.scene_mut().group_mut(id) {
            group.locked = locked;
            self.changed();
        }
    }

    /// Shows its sources in the list, or only the group.
    pub fn open_group(&mut self, id: u32, open: bool) {
        if let Some(group) = self.scene_mut().group_mut(id) {
            group.open = open;
            self.changed();
        }
    }

    /// Moves a group one step towards the front (`up`) or the back. Returns
    /// whether there was where to go.
    pub fn move_group(&mut self, engine: &Engine, id: u32, up: bool) -> bool {
        let Some((first, second)) = self.scene().group_step(id, up) else { return false };
        self.swap_blocks(first, second);
        self.order_layers(engine, self.collection.current);
        true
    }
}
