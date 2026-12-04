//! Choosing, moving and resizing sources with the mouse, right on each
//! preview.
//!
//! The previews are pictures the window paints (see `paint_canvas`), so the
//! mouse over them and the box of the chosen source are the window's own.
//!
//! A click chooses the source under the pointer (the one in front); dragging it
//! moves it, snapping to the edges and the centre of the canvas; dragging a
//! corner resizes it keeping its shape. A locked source can be chosen but not
//! moved.

use eframe::egui::{self, pos2, CursorIcon, Pos2, Rect, Ui};

use sharkstream::scenes::{Canvas, Placement, Transform};

use super::SharkStreamApp;
use crate::engine::{HEIGHT, WIDTH};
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

/// A source being dragged.
pub struct Drag {
    canvas: Canvas,
    index: usize,
    /// `None`: moving it; else the corner (0 top left, 1 top right, 2 bottom
    /// left, 3 bottom right).
    corner: Option<usize>,
    /// Where the pointer was pressed, in pixels of the canvas.
    from: Pos2,
    /// The picture when the drag began.
    start: CanvasRect,
}

pub fn canvas_size(canvas: Canvas) -> (f32, f32) {
    match canvas {
        Canvas::Horizontal => (WIDTH as f32, HEIGHT as f32),
        Canvas::Vertical => (HEIGHT as f32, WIDTH as f32),
    }
}

/// Where the picture of a source is on its canvas: inside its box, as large as
/// it fits keeping its shape (or filling it, if stretched), as the engine draws
/// it; on its side if turned a quarter.
pub fn picture(placement: Placement, transform: Transform, canvas: Canvas, size: Option<(u32, u32)>) -> CanvasRect {
    let (width, height) = canvas_size(canvas);
    let (box_w, box_h) = (placement.w * width, placement.h * height);
    let (centre_x, centre_y) = (placement.x * width, placement.y * height);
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

        let picture_of = |stage: &Stage, index: usize| {
            let layer = &stage.layers()[index];
            picture(layer.placement(canvas), layer.transform(canvas), canvas, stage.source_size(engine, index))
        };
        let selected = self.panel.selected.filter(|&index| index < stage.layers().len());
        let chosen_here = selected.filter(|&index| stage.layers()[index].visible(canvas));

        // Choosing (and starting to drag) on press.
        if pressed {
            if let Some(point) = pointer {
                let corner = chosen_here.filter(|&index| !stage.layers()[index].locked).and_then(|index| {
                    corner_at(picture_of(stage, index), point, CORNER_REACH * pixel).map(|corner| (index, corner))
                });
                if let Some((index, corner)) = corner {
                    self.drag = Some(Drag {
                        canvas,
                        index,
                        corner: Some(corner),
                        from: point,
                        start: picture_of(stage, index),
                    });
                } else {
                    // The one in front under the pointer (the list goes from front to back).
                    let hit = (0..stage.layers().len()).find(|&index| {
                        stage.layers()[index].visible(canvas) && contains(picture_of(stage, index), point)
                    });
                    self.panel.select(hit);
                    self.panel.placing = canvas;
                    self.drag = hit.filter(|&index| !stage.layers()[index].locked).map(|index| Drag {
                        canvas,
                        index,
                        corner: None,
                        from: point,
                        start: picture_of(stage, index),
                    });
                }
            }
        }

        // A right click chooses the source under the pointer and opens its menu.
        let mut menu = None;
        if response.secondary_clicked() {
            if let Some(point) = pointer {
                let hit = (0..stage.layers().len())
                    .find(|&index| stage.layers()[index].visible(canvas) && contains(picture_of(stage, index), point));
                self.panel.select(hit);
                self.panel.placing = canvas;
                let at = ui.input(|input| input.pointer.interact_pos());
                menu = hit.zip(at);
            }
        }

        // Dragging.
        if let (Some(drag), Some(point)) = (&self.drag, pointer) {
            if drag.canvas == canvas && down {
                let new = match drag.corner {
                    Some(corner) => resized(drag.start, corner, point),
                    None => moved(drag.start, point.x - drag.from.x, point.y - drag.from.y, canvas, SNAP_REACH * pixel),
                };
                stage.place(engine, drag.index, canvas, placement_of(new, canvas));
            }
        }
        if !down && self.drag.as_ref().is_some_and(|drag| drag.canvas == canvas) {
            self.drag = None;
            stage.save();
        }

        // The pointer says what a drag would do.
        if response.hovered() {
            let icon = match (&self.drag, pointer) {
                (Some(drag), _) if drag.corner.is_some() => corner_icon(drag.corner.unwrap_or(0)),
                (Some(_), _) => CursorIcon::Grabbing,
                (None, Some(point)) => {
                    let over_chosen = chosen_here.filter(|&index| !stage.layers()[index].locked);
                    match over_chosen.map(|index| (picture_of(stage, index), index)) {
                        Some((picture, _)) => match corner_at(picture, point, CORNER_REACH * pixel) {
                            Some(corner) => corner_icon(corner),
                            None if contains(picture, point) => CursorIcon::Grab,
                            None => CursorIcon::Default,
                        },
                        None => CursorIcon::Default,
                    }
                }
                (None, None) => CursorIcon::Default,
            };
            ui.ctx().set_cursor_icon(icon);
        }

        // The box of the chosen source, drawn by the engine.
        let chosen = chosen_here.map(|index| (picture_of(stage, index), !stage.layers()[index].locked));
        paint_box(ui, rect, canvas, chosen);
        if let Some((index, at)) = menu {
            self.open_source_menu(ui.ctx(), at, super::menus::Target { index, canvas });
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
    fn corners_are_found_near_the_pointer() {
        let picture = [100.0, 100.0, 300.0, 200.0];
        assert_eq!(corner_at(picture, pos2(298.0, 203.0), 9.0), Some(3));
        assert_eq!(corner_at(picture, pos2(200.0, 150.0), 9.0), None);
        assert!(contains(picture, pos2(200.0, 150.0)));
    }
}
