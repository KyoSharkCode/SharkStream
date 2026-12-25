//! Choosing, moving and resizing sources with the mouse, right on each
//! preview.
//!
//! The previews are pictures the window paints (see `paint_canvas`), so the
//! mouse over them and the box of the chosen source are the window's own.
//!
//! A click chooses the source under the pointer (the one in front); dragging it
//! moves it, snapping to the edges and the centre of the canvas; dragging a
//! corner resizes it keeping its shape, and with Alt held, crops it instead
//! (what is left keeps its size on the canvas). A locked source can be chosen
//! but not moved. A folded group is one thing: it is chosen, moved and resized
//! whole; a double click unfolds it and chooses the source under the pointer.

use eframe::egui::{self, pos2, CursorIcon, Pos2, Rect, Ui};

use sharkstream::scenes::{Canvas, Crop, Placement, Transform};

use super::scenes_panel::PanelState;
use super::SharkStreamApp;
use crate::engine;
use crate::stage::Stage;
use crate::theme;

/// How close to a corner or a guide the pointer has to be, in pixels of the
/// screen.
const CORNER_REACH: f32 = 9.0;
const SNAP_REACH: f32 = 8.0;
/// The smallest a source can be made, in pixels of the canvas.
const SMALLEST: f32 = 24.0;

/// A rectangle in pixels of a canvas: `[left, top, right, bottom]`.
pub type CanvasRect = [f32; 4];

/// What is chosen or dragged with the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Piece {
    Layer(usize),
    Group(u32),
}

/// A source or a group being dragged.
pub struct Drag {
    canvas: Canvas,
    /// The layers that go with it and their pictures when the drag began.
    layers: Vec<(usize, CanvasRect)>,
    /// `None`: moving it; else the corner (0 top left, 1 top right, 2 bottom
    /// left, 3 bottom right).
    corner: Option<usize>,
    /// Where the pointer was pressed, in pixels of the canvas.
    from: Pos2,
    /// The picture when the drag began.
    start: CanvasRect,
    /// Cropping a corner (with Alt): how it was turned and cropped, and the
    /// size of the picture of the source.
    cropping: Option<(Transform, (u32, u32))>,
}

pub fn canvas_size(canvas: Canvas) -> (f32, f32) {
    let (width, height) = engine::canvas_size(canvas);
    (width as f32, height as f32)
}

/// Where the picture of a source is on its canvas: inside its box, as large as
/// it fits keeping its shape (or filling it, if stretched), as the engine draws
/// it; on its side if turned a quarter.
pub fn picture(placement: Placement, transform: Transform, canvas: Canvas, size: Option<(u32, u32)>) -> CanvasRect {
    let (width, height) = canvas_size(canvas);
    let (box_w, box_h) = (placement.w * width, placement.h * height);
    let (centre_x, centre_y) = (placement.x * width, placement.y * height);
    let size = size.map(|(w, h)| transform.crop.visible(w, h));
    let size = if transform.stretch {
        None
    } else if transform.sideways() {
        size.map(|(w, h)| (h, w))
    } else {
        size
    };
    let (w, h) = match size {
        Some((source_w, source_h)) if source_w > 0 && source_h > 0 => {
            let scale = (box_w / source_w as f32).min(box_h / source_h as f32);
            (source_w as f32 * scale, source_h as f32 * scale)
        }
        _ => (box_w, box_h),
    };
    [centre_x - w / 2.0, centre_y - h / 2.0, centre_x + w / 2.0, centre_y + h / 2.0]
}

/// The placement whose box is exactly `picture`.
pub fn placement_of(picture: CanvasRect, canvas: Canvas) -> Placement {
    let (width, height) = canvas_size(canvas);
    Placement {
        x: (picture[0] + picture[2]) / 2.0 / width,
        y: (picture[1] + picture[3]) / 2.0 / height,
        w: (picture[2] - picture[0]) / width,
        h: (picture[3] - picture[1]) / height,
    }
}

fn contains(picture: CanvasRect, point: Pos2) -> bool {
    point.x >= picture[0] && point.x <= picture[2] && point.y >= picture[1] && point.y <= picture[3]
}

fn corners(picture: CanvasRect) -> [Pos2; 4] {
    [
        pos2(picture[0], picture[1]),
        pos2(picture[2], picture[1]),
        pos2(picture[0], picture[3]),
        pos2(picture[2], picture[3]),
    ]
}

/// The corner of `picture` within `reach` of `point`, if any.
fn corner_at(picture: CanvasRect, point: Pos2, reach: f32) -> Option<usize> {
    corners(picture).iter().position(|corner| corner.distance(point) <= reach)
}

/// The picture resized by dragging `corner` to `point`: the opposite corner
/// stays and the shape is kept.
fn resized(start: CanvasRect, corner: usize, point: Pos2) -> CanvasRect {
    let fixed = corners(start)[3 - corner];
    let (start_w, start_h) = (start[2] - start[0], start[3] - start[1]);
    if start_w <= 0.0 || start_h <= 0.0 {
        return start;
    }
    let aspect = start_w / start_h;
    let reach_w = (point.x - fixed.x).abs().max(SMALLEST);
    let reach_h = (point.y - fixed.y).abs().max(SMALLEST / aspect);
    // The side that went further leads, the other follows the shape.
    let (w, h) = if reach_w / aspect >= reach_h { (reach_w, reach_w / aspect) } else { (reach_h * aspect, reach_h) };
    // Corners 1 and 3 are on the right, 2 and 3 at the bottom.
    let (left, right) = if corner % 2 == 1 { (fixed.x, fixed.x + w) } else { (fixed.x - w, fixed.x) };
    let (top, bottom) = if corner >= 2 { (fixed.y, fixed.y + h) } else { (fixed.y - h, fixed.y) };
    [left, top, right, bottom]
}

/// Canvas pixels per pixel of the source, across and down, for `picture`
/// showing a source of `size` turned and cropped by `transform`.
fn picture_scale(picture: CanvasRect, transform: Transform, size: (u32, u32)) -> (f32, f32) {
    let (w, h) = transform.crop.visible(size.0, size.1);
    let (seen_w, seen_h) = if transform.sideways() { (h, w) } else { (w, h) };
    ((picture[2] - picture[0]) / seen_w as f32, (picture[3] - picture[1]) / seen_h as f32)
}

/// The picture once its crop goes from the one in `transform` to `crop`: it
/// keeps its scale, and each side whose crop does not change stays where it is.
pub fn recropped(start: CanvasRect, transform: Transform, size: (u32, u32), crop: Crop) -> CanvasRect {
    let (scale_x, scale_y) = picture_scale(start, transform, size);
    let mut picture = start;
    for seen in 0..4 {
        let side = transform.source_side(seen);
        let change = crop.side(side) as f32 - transform.crop.side(side) as f32;
        match seen {
            0 => picture[0] += change * scale_x,
            1 => picture[1] += change * scale_y,
            2 => picture[2] -= change * scale_x,
            _ => picture[3] -= change * scale_y,
        }
    }
    picture
}

/// The crop after dragging `corner` of `start` to `point`: the two sides of
/// the picture that meet there are cut (or given back) as far as the pointer.
fn crop_dragged(start: CanvasRect, transform: Transform, size: (u32, u32), corner: usize, point: Pos2) -> Crop {
    let from = transform.crop;
    let (scale_x, scale_y) = picture_scale(start, transform, size);
    if !(scale_x > 0.0 && scale_y > 0.0) {
        return from;
    }
    // Corners 1 and 3 are on the right, 2 and 3 at the bottom; how far in the
    // pointer is from each side, in pixels of the canvas.
    let across = if corner.is_multiple_of(2) { (0, point.x - start[0]) } else { (2, start[2] - point.x) };
    let down = if corner < 2 { (1, point.y - start[1]) } else { (3, start[3] - point.y) };
    let mut crop = from;
    for ((seen, inward), scale) in [(across, scale_x), (down, scale_y)] {
        let side = transform.source_side(seen);
        let extent = if side.is_multiple_of(2) { size.0 } else { size.1 };
        let most = extent.saturating_sub(crop.side(side + 2)).saturating_sub(Crop::LEAST_VISIBLE);
        let value = (from.side(side) as f32 + inward / scale).round().clamp(0.0, most as f32);
        crop = crop.with_side(side, value as u32);
    }
    crop
}

/// `picture` moved by (`dx`, `dy`), snapping its edges and its centre to the
/// edges and the centre of the canvas when within `reach`.
fn moved(start: CanvasRect, dx: f32, dy: f32, canvas: Canvas, reach: f32) -> CanvasRect {
    let (width, height) = canvas_size(canvas);
    let snap = |low: f32, high: f32, size: f32| -> f32 {
        let centre = (low + high) / 2.0;
        let candidates = [(low, 0.0), (high, size), (centre, size / 2.0)];
        candidates
            .iter()
            .map(|(edge, guide)| guide - edge)
            .filter(|shift: &f32| shift.abs() <= reach)
            .min_by(|a, b| a.abs().total_cmp(&b.abs()))
            .unwrap_or(0.0)
    };
    let mut picture = [start[0] + dx, start[1] + dy, start[2] + dx, start[3] + dy];
    let shift_x = snap(picture[0], picture[2], width);
    let shift_y = snap(picture[1], picture[3], height);
    picture[0] += shift_x;
    picture[2] += shift_x;
    picture[1] += shift_y;
    picture[3] += shift_y;
    picture
}

/// The rectangle around `pictures`, if there are any.
fn around(pictures: impl Iterator<Item = CanvasRect>) -> Option<CanvasRect> {
    pictures.reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
}

/// Where `picture` goes when the rectangle `from`, which has it inside, becomes `to`.
fn carried(picture: CanvasRect, from: CanvasRect, to: CanvasRect) -> CanvasRect {
    let along = |value: f32, side: usize| {
        let (low, high) = (from[side], from[side + 2]);
        let scale = if high > low { (to[side + 2] - to[side]) / (high - low) } else { 1.0 };
        to[side] + (value - low) * scale
    };
    [along(picture[0], 0), along(picture[1], 1), along(picture[2], 0), along(picture[3], 1)]
}

/// The pictures on `canvas` of the layers of a piece that are seen there.
fn pictures(stage: &Stage, engine: &engine::Engine, piece: Piece, canvas: Canvas) -> Vec<(usize, CanvasRect)> {
    let layers = match piece {
        Piece::Layer(index) => index..index + 1,
        Piece::Group(id) => stage.scene().members(id),
    };
    let seen = layers.filter(|&index| stage.shown(index, canvas));
    seen.map(|index| {
        let layer = &stage.layers()[index];
        let size = stage.source_size(engine, index, canvas);
        (index, picture(layer.placement(canvas), layer.transform(canvas), canvas, size))
    })
    .collect()
}

fn movable(stage: &Stage, piece: Piece) -> bool {
    match piece {
        Piece::Layer(index) => !stage.locked(index),
        Piece::Group(id) => stage.scene().group(id).is_some_and(|group| !group.locked),
    }
}

/// Puts a group in the middle of `canvas`.
pub(super) fn centre_group(stage: &mut Stage, engine: &engine::Engine, id: u32, canvas: Canvas) {
    let layers = pictures(stage, engine, Piece::Group(id), canvas);
    let Some(start) = around(layers.iter().map(|(_, picture)| *picture)) else { return };
    let (width, height) = canvas_size(canvas);
    let shift = [(width - start[0] - start[2]) / 2.0, (height - start[1] - start[3]) / 2.0];
    move_group(stage, engine, id, canvas, shift);
}

/// Moves a group by `shift`, in pixels of `canvas`.
pub(super) fn move_group(stage: &mut Stage, engine: &engine::Engine, id: u32, canvas: Canvas, shift: [f32; 2]) {
    if !movable(stage, Piece::Group(id)) {
        return;
    }
    for (index, picture) in pictures(stage, engine, Piece::Group(id), canvas) {
        let [left, top, right, bottom] = picture;
        let moved = [left + shift[0], top + shift[1], right + shift[0], bottom + shift[1]];
        stage.place(engine, index, canvas, placement_of(moved, canvas));
    }
}

impl SharkStreamApp {
    /// The mouse over the preview of `canvas`, shown at `rect`.
    pub(super) fn edit_canvas(&mut self, ui: &mut Ui, canvas: Canvas, rect: Rect) {
        let (Some(stage), Ok(engine)) = (&mut self.stage, &self.engine) else {
            return;
        };
        let (width, height) = canvas_size(canvas);
        if rect.width() < 2.0 || rect.height() < 2.0 {
            return;
        }
        // Pixels of the canvas per pixel of the screen.
        let pixel = width / rect.width();
        let to_canvas =
            |point: Pos2| pos2((point.x - rect.left()) * pixel, (point.y - rect.top()) * height / rect.height());

        let response = ui.interact(rect, ui.scope_id().with(("lienzo", canvas.index())), egui::Sense::click_and_drag());
        let pointer = ui.input(|input| input.pointer.interact_pos()).map(to_canvas);
        let pressed = ui.input(|input| input.pointer.primary_pressed()) && response.hovered();
        let down = ui.input(|input| input.pointer.primary_down());
        let alt = ui.input(|input| input.modifiers.alt);

        let box_of = |stage: &Stage, piece: Piece| {
            around(pictures(stage, engine, piece, canvas).into_iter().map(|(_, picture)| picture))
        };
        // The layer in front under a point (the list goes from front to back).
        let layer_at = |stage: &Stage, point: Pos2| {
            (0..stage.layers().len())
                .find(|&index| box_of(stage, Piece::Layer(index)).is_some_and(|picture| contains(picture, point)))
        };
        // What a click there chooses: the layer, or its group if it is folded.
        let piece_at = |stage: &Stage, point: Pos2| {
            let index = layer_at(stage, point)?;
            let folded = stage.scene().group_of(index).filter(|group| !group.open);
            Some(folded.map_or(Piece::Layer(index), |group| Piece::Group(group.id)))
        };
        let chosen = match (self.panel.group, self.panel.selected) {
            (Some(id), _) => Some(Piece::Group(id)),
            (None, selected) => selected.filter(|&index| index < stage.layers().len()).map(Piece::Layer),
        };

        // Choosing (and starting to drag) on press.
        if pressed {
            if let Some(point) = pointer {
                let free = chosen.filter(|&piece| movable(stage, piece));
                let grabbed = free
                    .and_then(|piece| box_of(stage, piece).map(|picture| (piece, picture)))
                    .and_then(|(piece, start)| Some((piece, start, corner_at(start, point, CORNER_REACH * pixel)?)));
                if let Some((piece, start, corner)) = grabbed {
                    let cropping = match piece {
                        Piece::Layer(index) if alt => stage
                            .source_size(engine, index, canvas)
                            .map(|size| (stage.layers()[index].transform(canvas), size)),
                        _ => None,
                    };
                    let layers = pictures(stage, engine, piece, canvas);
                    self.drag = Some(Drag { canvas, layers, corner: Some(corner), from: point, start, cropping });
                } else {
                    // A chosen group stays chosen when it is pressed, folded or not.
                    let inside = |piece: Piece| {
                        let layers = pictures(stage, engine, piece, canvas);
                        layers.iter().any(|(_, picture)| contains(*picture, point))
                    };
                    let group = chosen.filter(|&piece| matches!(piece, Piece::Group(_)) && inside(piece));
                    let hit = group.or_else(|| piece_at(stage, point));
                    self.panel.choose(hit);
                    self.panel.placing = canvas;
                    self.drag = hit.filter(|&piece| movable(stage, piece)).and_then(|piece| {
                        let layers = pictures(stage, engine, piece, canvas);
                        let start = around(layers.iter().map(|(_, picture)| *picture))?;
                        Some(Drag { canvas, layers, corner: None, from: point, start, cropping: None })
                    });
                }
            }
        }

        // A double click goes into a group.
        if response.double_clicked() {
            let inside = pointer.and_then(|point| layer_at(stage, point));
            if let Some((index, id)) = inside.and_then(|index| Some((index, stage.scene().group_of(index)?.id))) {
                stage.open_group(id, true);
                self.panel.select(Some(index));
                stage.save();
            }
        }

        // A right click chooses the source under the pointer and opens its menu.
        let mut menu = None;
        if response.secondary_clicked() {
            if let Some(point) = pointer {
                let hit = piece_at(stage, point);
                self.panel.choose(hit);
                self.panel.placing = canvas;
                let at = ui.input(|input| input.pointer.interact_pos());
                menu = hit.zip(at);
            }
        }

        // Dragging.
        if let (Some(drag), Some(point)) = (&self.drag, pointer) {
            if drag.canvas == canvas && down {
                let count = stage.layers().len();
                let still = drag.layers.iter().filter(|(index, _)| *index < count);
                match (drag.corner, drag.cropping) {
                    (Some(corner), Some((transform, size))) => {
                        let crop = crop_dragged(drag.start, transform, size, corner, point);
                        let new = recropped(drag.start, transform, size, crop);
                        let transform = Transform { crop, ..transform };
                        for (index, _) in still {
                            stage.arrange(engine, *index, canvas, placement_of(new, canvas), transform);
                        }
                    }
                    (corner, _) => {
                        let new = match corner {
                            Some(corner) => resized(drag.start, corner, point),
                            None => moved(
                                drag.start,
                                point.x - drag.from.x,
                                point.y - drag.from.y,
                                canvas,
                                SNAP_REACH * pixel,
                            ),
                        };
                        for (index, picture) in still {
                            let picture = carried(*picture, drag.start, new);
                            stage.place(engine, *index, canvas, placement_of(picture, canvas));
                        }
                    }
                }
            }
        }
        if !down && self.drag.as_ref().is_some_and(|drag| drag.canvas == canvas) {
            self.drag = None;
            stage.save();
        }

        // What is chosen now, and its box.
        let chosen = match (self.panel.group, self.panel.selected) {
            (Some(id), _) => Some(Piece::Group(id)),
            (None, selected) => selected.filter(|&index| index < stage.layers().len()).map(Piece::Layer),
        };
        let chosen = chosen.and_then(|piece| Some((box_of(stage, piece)?, movable(stage, piece))));

        // The pointer says what a drag would do.
        if response.hovered() {
            let icon = match (&self.drag, pointer) {
                (Some(drag), _) if drag.cropping.is_some() => CursorIcon::Crosshair,
                (Some(drag), _) if drag.corner.is_some() => corner_icon(drag.corner.unwrap_or(0)),
                (Some(_), _) => CursorIcon::Grabbing,
                (None, Some(point)) => match chosen {
                    Some((picture, true)) => match corner_at(picture, point, CORNER_REACH * pixel) {
                        Some(_) if alt && self.panel.selected.is_some() => CursorIcon::Crosshair,
                        Some(corner) => corner_icon(corner),
                        None if contains(picture, point) => CursorIcon::Grab,
                        None => CursorIcon::Default,
                    },
                    _ => CursorIcon::Default,
                },
                (None, None) => CursorIcon::Default,
            };
            ui.ctx().set_cursor_icon(icon);
        }

        // The box of the chosen source, painted over the preview.
        paint_box(ui, rect, canvas, chosen);
        match menu {
            Some((Piece::Layer(index), at)) => {
                self.open_source_menu(ui.ctx(), at, super::menus::Target { index, canvas });
            }
            Some((Piece::Group(id), at)) => self.open_group_menu(ui.ctx(), at, id, canvas),
            None => {}
        }
    }
}

impl PanelState {
    fn choose(&mut self, piece: Option<Piece>) {
        match piece {
            Some(Piece::Group(id)) => self.select_group(Some(id)),
            Some(Piece::Layer(index)) => self.select(Some(index)),
            None => self.select(None),
        }
    }
}

/// The box of the chosen source over the preview at `rect`: a thin frame in the
/// colour of the brand, with a square at each corner when it can be moved.
fn paint_box(ui: &Ui, rect: Rect, canvas: Canvas, chosen: Option<(CanvasRect, bool)>) {
    let Some((picture, handles)) = chosen else { return };
    let (width, height) = canvas_size(canvas);
    let to_screen =
        |x: f32, y: f32| pos2(rect.left() + x / width * rect.width(), rect.top() + y / height * rect.height());
    let frame = Rect::from_min_max(to_screen(picture[0], picture[1]), to_screen(picture[2], picture[3]));
    let painter = ui.painter_at(rect.expand(6.0));
    painter.rect_stroke(frame, 0.0, egui::Stroke::new(2.0, theme::ACENTO), egui::StrokeKind::Middle);
    if handles {
        for corner in [frame.left_top(), frame.right_top(), frame.left_bottom(), frame.right_bottom()] {
            let square = Rect::from_center_size(corner, egui::vec2(9.0, 9.0));
            painter.rect(square, 1.0, theme::TEXTO, egui::Stroke::new(1.5, theme::ACENTO), egui::StrokeKind::Inside);
        }
    }
}

fn corner_icon(corner: usize) -> CursorIcon {
    // Top left and bottom right pull along one diagonal; the others, the other.
    if corner == 0 || corner == 3 {
        CursorIcon::ResizeNwSe
    } else {
        CursorIcon::ResizeNeSw
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_keeps_its_shape_inside_its_box() {
        // A 16:9 picture in a square box half the height of the canvas.
        let placement = Placement { x: 0.5, y: 0.5, w: 540.0 / 1920.0, h: 0.5 };
        let [left, top, right, bottom] =
            picture(placement, Transform::default(), Canvas::Horizontal, Some((1920, 1080)));
        assert!((right - left - 540.0).abs() < 0.01);
        assert!((bottom - top - 303.75).abs() < 0.01);
        assert!(((left + right) / 2.0 - 960.0).abs() < 0.01);
    }

    #[test]
    fn a_box_without_a_picture_is_the_whole_box() {
        let picture = picture(Placement::FULL, Transform::default(), Canvas::Vertical, None);
        assert_eq!(picture, [0.0, 0.0, 1080.0, 1920.0]);
        let back = placement_of(picture, Canvas::Vertical);
        assert_eq!(back, Placement::FULL);
    }

    #[test]
    fn a_turned_picture_lies_on_its_side() {
        let turned = Transform::default().rotated(90);
        let [left, top, right, bottom] = picture(Placement::FULL, turned, Canvas::Horizontal, Some((1920, 1080)));
        // 1080 wide and 1920 high, fitted in 1920 x 1080: 607.5 x 1080.
        assert!((right - left - 607.5).abs() < 0.01);
        assert!((bottom - top - 1080.0).abs() < 0.01);
        let stretched = Transform { stretch: true, ..Transform::default() };
        assert_eq!(
            picture(Placement::FULL, stretched, Canvas::Horizontal, Some((640, 480))),
            [0.0, 0.0, 1920.0, 1080.0]
        );
    }

    #[test]
    fn a_cropped_picture_has_the_shape_of_what_is_left() {
        // The right half of a 1920 x 1080 picture cut off: 960 x 1080 fitted in
        // the whole vertical canvas.
        let crop = Crop { right: 960, ..Crop::default() };
        let transform = Transform { crop, ..Transform::default() };
        let [left, top, right, bottom] = picture(Placement::FULL, transform, Canvas::Vertical, Some((1920, 1080)));
        assert!((right - left - 1080.0).abs() < 0.01);
        assert!((bottom - top - 1215.0).abs() < 0.01);
    }

    #[test]
    fn cropping_a_corner_cuts_the_two_sides_there() {
        // A 1920 x 1080 picture shown at half size.
        let start = [0.0, 0.0, 960.0, 540.0];
        let size = (1920, 1080);
        // The bottom right corner taken 100 px in and 50 px up: 200 and 100 px
        // of the source.
        let crop = crop_dragged(start, Transform::default(), size, 3, pos2(860.0, 490.0));
        assert_eq!(crop, Crop { left: 0, top: 0, right: 200, bottom: 100 });
        // What is left keeps its scale and its top left corner.
        let after = recropped(start, Transform::default(), size, crop);
        assert_eq!(after, [0.0, 0.0, 860.0, 490.0]);
        // Dragged out past the edge: it gives back only what was cut.
        let back = Transform { crop, ..Transform::default() };
        let crop = crop_dragged(after, back, size, 3, pos2(2000.0, 2000.0));
        assert_eq!(crop, Crop::default());
        // Dragged past the other side: a sliver is left.
        let crop = crop_dragged(start, Transform::default(), size, 0, pos2(5000.0, 5000.0));
        assert_eq!(crop, Crop { left: 1912, top: 1072, right: 0, bottom: 0 });
    }

    #[test]
    fn cropping_a_turned_picture_cuts_the_side_seen() {
        // On its side (a quarter clockwise), 1080 wide and 1920 high, at half
        // size: the top seen is the left of the source.
        let turned = Transform::default().rotated(90);
        let start = [0.0, 0.0, 540.0, 960.0];
        let crop = crop_dragged(start, turned, (1920, 1080), 0, pos2(0.0, 100.0));
        assert_eq!(crop, Crop { left: 200, ..Crop::default() });
        let after = recropped(start, turned, (1920, 1080), crop);
        assert_eq!(after, [0.0, 100.0, 540.0, 960.0]);
    }

    #[test]
    fn resizing_keeps_the_opposite_corner_and_the_shape() {
        let start = [100.0, 100.0, 300.0, 200.0];
        // Dragging the bottom right corner further right.
        let bigger = resized(start, 3, pos2(500.0, 210.0));
        assert_eq!(&bigger[..2], &[100.0, 100.0]);
        assert!(((bigger[2] - bigger[0]) / (bigger[3] - bigger[1]) - 2.0).abs() < 0.001);
        assert!((bigger[2] - 500.0).abs() < 0.001);
        // Dragging the top left corner: the bottom right one stays.
        let smaller = resized(start, 0, pos2(250.0, 150.0));
        assert_eq!(&smaller[2..], &[300.0, 200.0]);
    }

    #[test]
    fn moving_snaps_to_the_edges_and_the_centre() {
        let start = [100.0, 100.0, 300.0, 200.0];
        // Left edge 5 px from the left of the canvas: it sticks to it.
        let stuck = moved(start, -95.0, 0.0, Canvas::Horizontal, 8.0);
        assert_eq!(stuck[0], 0.0);
        // Centre near the centre of the canvas.
        let centred = moved(start, 758.0, 0.0, Canvas::Horizontal, 8.0);
        assert_eq!((centred[0] + centred[2]) / 2.0, 960.0);
        // Far from any guide: it goes where it is taken.
        let free = moved(start, 400.0, 300.0, Canvas::Horizontal, 8.0);
        assert_eq!(free, [500.0, 400.0, 700.0, 500.0]);
    }

    #[test]
    fn a_group_is_carried_whole() {
        let pictures = [[100.0, 100.0, 300.0, 200.0], [400.0, 300.0, 500.0, 500.0]];
        let from = around(pictures.into_iter()).unwrap();
        assert_eq!(from, [100.0, 100.0, 500.0, 500.0]);
        assert_eq!(around(std::iter::empty()), None);
        // Moved, each one keeps its size; at half size, they get closer too.
        assert_eq!(carried(pictures[1], from, [110.0, 90.0, 510.0, 490.0]), [410.0, 290.0, 510.0, 490.0]);
        assert_eq!(carried(pictures[1], from, [100.0, 100.0, 300.0, 300.0]), [250.0, 200.0, 300.0, 300.0]);
        assert_eq!(carried(from, from, [0.0, 0.0, 50.0, 100.0]), [0.0, 0.0, 50.0, 100.0]);
    }

    #[test]
    fn corners_are_found_near_the_pointer() {
        let picture = [100.0, 100.0, 300.0, 200.0];
        assert_eq!(corner_at(picture, pos2(298.0, 203.0), 9.0), Some(3));
        assert_eq!(corner_at(picture, pos2(200.0, 150.0), 9.0), None);
        assert!(contains(picture, pos2(200.0, 150.0)));
    }
}
