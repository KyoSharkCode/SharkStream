//! The groups of a scene: several sources that are one row of the list, shown,
//! locked and moved as one (the widgets of an overlay, each with its link).
//!
//! Each layer says its group (`Layer::group`), and the layers of a group are
//! always together in the list. A group without layers does not exist.

use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::scenes::{Canvas, Layer, Scene};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Group {
    /// Its number in the scene, from 1.
    pub id: u32,
    pub name: String,
    /// Hidden on a canvas, none of its sources shows there, whatever they say.
    #[serde(default = "yes")]
    pub visible_h: bool,
    #[serde(default = "yes")]
    pub visible_v: bool,
    #[serde(default)]
    pub locked: bool,
    /// Its sources are seen in the list.
    #[serde(default = "yes")]
    pub open: bool,
}

fn yes() -> bool {
    true
}

impl Group {
    pub fn new(id: u32, name: String) -> Group {
        Group { id, name, visible_h: true, visible_v: true, locked: false, open: true }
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
}

impl Scene {
    pub fn new(name: String, layers: Vec<Layer>) -> Scene {
        Scene { name, layers, groups: Vec::new() }
    }

    pub fn group(&self, id: u32) -> Option<&Group> {
        self.groups.iter().find(|group| group.id == id)
    }

    pub fn group_mut(&mut self, id: u32) -> Option<&mut Group> {
        self.groups.iter_mut().find(|group| group.id == id)
    }

    /// The group the layer `index` is in.
    pub fn group_of(&self, index: usize) -> Option<&Group> {
        self.group(self.layers.get(index)?.group)
    }

    /// Where the layers of a group are in the list (empty if there is no such group).
    pub fn members(&self, id: u32) -> Range<usize> {
        let Some(start) = self.layers.iter().position(|layer| id != 0 && layer.group == id) else { return 0..0 };
        let count = self.layers[start..].iter().take_while(|layer| layer.group == id).count();
        start..start + count
    }

    /// Whether the layer `index` is seen on `canvas`: it and its group say so.
    pub fn shown(&self, index: usize, canvas: Canvas) -> bool {
        self.layers.get(index).is_some_and(|layer| layer.visible(canvas))
            && self.group_of(index).is_none_or(|group| group.visible(canvas))
    }

    /// Whether the layer `index` cannot be moved: it or its group is locked.
    pub fn locked(&self, index: usize) -> bool {
        self.layers.get(index).is_some_and(|layer| layer.locked)
            || self.group_of(index).is_some_and(|group| group.locked)
    }

    /// A number no group of the scene has.
    pub fn free_group_id(&self) -> u32 {
        self.groups.iter().map(|group| group.id).max().unwrap_or(0).saturating_add(1)
    }

    /// The names in use, of sources and of groups.
    pub fn names(&self) -> impl Iterator<Item = &str> + Clone {
        let groups = self.groups.iter().map(|group| group.name.as_str());
        self.layers.iter().map(|layer| layer.name.as_str()).chain(groups)
    }

    /// What moves as one with the layer `index` among the others: its group, or
    /// itself.
    fn block(&self, index: usize) -> Range<usize> {
        match self.layers[index].group {
            0 => index..index + 1,
            id => self.members(id),
        }
    }

    /// The two blocks to swap (the first in the list, and the one after it) for
    /// the layer `index` to go one step up or down: inside its group if it is in
    /// one, else past the source or the group next to it.
    pub fn layer_step(&self, index: usize, up: bool) -> Option<(Range<usize>, Range<usize>)> {
        let layer = self.layers.get(index)?;
        let own = index..index + 1;
        let next = self.next_to(&own, up)?;
        if layer.group == 0 {
            Some(in_order(own, self.block(next), up))
        } else {
            (self.layers[next].group == layer.group).then(|| in_order(own, next..next + 1, up))
        }
    }

    /// The same for a whole group.
    pub fn group_step(&self, id: u32, up: bool) -> Option<(Range<usize>, Range<usize>)> {
        let own = self.members(id);
        if own.is_empty() {
            return None;
        }
        let next = self.next_to(&own, up)?;
        Some(in_order(own, self.block(next), up))
    }

    fn next_to(&self, block: &Range<usize>, up: bool) -> Option<usize> {
        if up {
            block.start.checked_sub(1)
        } else {
            Some(block.end).filter(|&next| next < self.layers.len())
        }
    }

    /// Leaves the groups as they must be: none empty or repeated, no layer in
    /// one that does not exist, and the layers of each one together.
    pub fn fix_groups(&mut self) {
        let mut known = Vec::new();
        self.groups.retain(|group| {
            let good = group.id != 0 && !known.contains(&group.id);
            known.push(group.id);
            good
        });
        for index in 0..self.layers.len() {
            let id = self.layers[index].group;
            if id != 0 && (self.group(id).is_none() || !self.members(id).contains(&index)) {
                self.layers[index].group = 0;
            }
        }
        let layers = &self.layers;
        self.groups.retain(|group| layers.iter().any(|layer| layer.group == group.id));
    }
}

fn in_order(own: Range<usize>, other: Range<usize>, up: bool) -> (Range<usize>, Range<usize>) {
    if up {
        (other, own)
    } else {
        (own, other)
    }
}

/// The links written in `text`, one per line or separated by spaces.
pub fn links_in(text: &str) -> Vec<String> {
    text.split_whitespace().filter(|piece| piece.contains("://")).map(str::to_string).collect()
}

/// What to call the source of `link`: the site it is from. Nothing else of the
/// link, which may carry the key of its owner.
pub fn link_name(link: &str) -> Option<String> {
    let rest = link.split_once("://")?.1;
    let site = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?.split(':').next()?;
    let site = site.strip_prefix("www.").unwrap_or(site);
    (!site.is_empty()).then(|| site.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenes::Kind;

    /// A scene with a layer per letter and its group: `a0 b1 c1 d0`.
    fn scene(layers: &str) -> Scene {
        let layers = layers.split(' ').map(|text| {
            let mut layer = Layer::new(Kind::Browser, text[..1].to_string());
            layer.group = text[1..].parse().unwrap();
            layer
        });
        let mut scene = Scene::new("Escena".into(), layers.collect());
        scene.groups = vec![Group::new(1, "Uno".into()), Group::new(2, "Dos".into())];
        scene
    }

    #[test]
    fn groups_stay_together_and_are_never_empty() {
        let mut scene = scene("a1 b0 c1 d7 e1");
        scene.groups.push(Group::new(1, "Repetido".into()));
        scene.fix_groups();
        assert_eq!(scene.layers.iter().map(|layer| layer.group).collect::<Vec<_>>(), [1, 0, 0, 0, 0]);
        assert_eq!(scene.groups.iter().map(|group| group.name.as_str()).collect::<Vec<_>>(), ["Uno"]);
        assert_eq!((scene.members(1), scene.members(2), scene.members(0)), (0..1, 0..0, 0..0));
    }

    #[test]
    fn steps_go_past_whole_groups_and_not_out_of_them() {
        let scene = scene("a0 b1 c1 d0 e2");
        assert_eq!(scene.layer_step(0, false), Some((0..1, 1..3)));
        assert_eq!(scene.layer_step(3, true), Some((1..3, 3..4)));
        assert_eq!(scene.layer_step(1, false), Some((1..2, 2..3)));
        assert_eq!(scene.layer_step(1, true), None);
        assert_eq!(scene.layer_step(2, false), None);
        assert_eq!(scene.group_step(1, false), Some((1..3, 3..4)));
        assert_eq!(scene.group_step(1, true), Some((0..1, 1..3)));
        assert_eq!(scene.group_step(2, false), None);
        assert_eq!(scene.group_step(9, true), None);
    }

    #[test]
    fn a_hidden_or_locked_group_rules_over_its_sources() {
        let mut scene = scene("a0 b1");
        scene.group_mut(1).unwrap().set_visible(Canvas::Vertical, false);
        scene.group_mut(1).unwrap().locked = true;
        assert!(scene.shown(1, Canvas::Horizontal) && !scene.shown(1, Canvas::Vertical));
        assert!(scene.shown(0, Canvas::Vertical));
        assert!(scene.locked(1) && !scene.locked(0));
    }

    #[test]
    fn several_links_at_once() {
        let text = " https://a.example/uno?clave=1\nhttps://www.b.example\r\n\n hola https://c.example:8080/x ";
        let links = links_in(text);
        assert_eq!(links, ["https://a.example/uno?clave=1", "https://www.b.example", "https://c.example:8080/x"]);
        let names: Vec<_> = links.iter().map(|link| link_name(link).unwrap()).collect();
        assert_eq!(names, ["a.example", "b.example", "c.example"]);
        assert_eq!((link_name("hola"), link_name("https://")), (None, None));
    }
}
