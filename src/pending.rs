//! The place of a source brought from the scenes of another program.
//!
//! There, a source is held by one of its points (a corner, usually) and scaled,
//! so how much of the canvas it covers depends on the size of its picture. Here
//! a layer has a box on the canvas. One becomes the other as soon as the size of
//! the picture is known: at once for a web page, or when the source shows its
//! first picture (a camera, a game). Meanwhile the layer keeps this description.
//!
//! Lengths are in heights of the canvas (1 is its full height), so they do not
//! depend on its pixels. A point of the source goes to the canvas like this:
//! scaled (a negative scale mirrors it), moved so the held point is at the
//! origin, turned, and moved to `pos`.

use serde::{Deserialize, Serialize};

use crate::scenes::{Canvas, Crop, Placement, Transform};
use crate::settings::Resolution;

/// How a picture goes in its box there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    /// Fills it, losing its shape.
    Stretch,
    /// As large as it fits.
    Inner,
    /// Covers it whole: some may be left outside.
    Outer,
    Width,
    Height,
    /// Its own size, unless it does not fit.
    AtMost,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Bounds {
    pub fit: Fit,
    pub size: [f32; 2],
    /// Which part of the picture and of the box go together: 0 left or top, 0.5
    /// the centre, 1 right or bottom.
    pub anchor: [f32; 2],
    /// What is left outside the box is cut off.
    pub crop: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PendingPlace {
    /// Where the held point goes, from the centre of the canvas.
    pub pos: [f32; 2],
    /// Clockwise, in degrees.
    pub rotation: f32,
    /// The point it is held by: 0 left or top, 0.5 the centre, 1 right or bottom.
    pub anchor: [f32; 2],
    /// Heights of the canvas per pixel of the picture.
    pub scale: [f32; 2],
    pub bounds: Option<Bounds>,
}

/// A picture already scaled, before turning it: around the held point.
struct Fitted {
    scale: [f32; 2],
    /// Its left top corner, and its size.
    corner: [f32; 2],
    size: [f32; 2],
    /// Pixels cut off each side by its box.
    crop: Crop,
}

/// The nearest quarter of a turn, in degrees: 0, 90, 180 or 270.
pub fn quarter(rotation: f32) -> u16 {
    ((rotation / 90.0).round() as i32).rem_euclid(4) as u16 * 90
}

fn turned(point: [f32; 2], degrees: f32) -> [f32; 2] {
    let (sin, cos) = degrees.to_radians().sin_cos();
    [point[0] * cos - point[1] * sin, point[0] * sin + point[1] * cos]
}

impl PendingPlace {
    /// Whether the size of the picture is needed to know its place.
    pub fn needs_size(&self) -> bool {
        match self.bounds {
            None => true,
            Some(bounds) => match bounds.fit {
                Fit::Stretch => false,
                Fit::Inner => bounds.anchor != [0.5, 0.5],
                _ => true,
            },
        }
    }

    /// The picture, of `size` (what its crop leaves of it), scaled.
    fn fitted(&self, size: [f32; 2]) -> Fitted {
        let mut scale = self.scale;
        let Some(bounds) = self.bounds else {
            let signed = [size[0] * scale[0], size[1] * scale[1]];
            // Mirrored, it goes the other way from the held point.
            let corner = [0, 1].map(|axis| -self.anchor[axis] * signed[axis] + signed[axis].min(0.0));
            return Fitted { scale, corner, size: signed.map(f32::abs), crop: Crop::default() };
        };
        let plain = [size[0] * scale[0].abs(), size[1] * scale[1].abs()].map(|side| side.max(f32::MIN_POSITIVE));
        let [across, down] = [bounds.size[0] / plain[0], bounds.size[1] / plain[1]];
        let factors = match bounds.fit {
            Fit::Stretch => [across, down],
            Fit::Inner => [across.min(down); 2],
            Fit::Outer => [across.max(down); 2],
            Fit::Width => [across; 2],
            Fit::Height => [down; 2],
            Fit::AtMost => [across.min(down).min(1.0); 2],
        };
        let mut fitted = Fitted { scale, corner: [0.0; 2], size: [0.0; 2], crop: Crop::default() };
        for axis in 0..2 {
            scale[axis] *= factors[axis];
            let full = plain[axis] * factors[axis];
            let room = bounds.size[axis];
            let start = -self.anchor[axis] * room;
            let covers = matches!(bounds.fit, Fit::Outer | Fit::Width | Fit::Height);
            if bounds.crop && covers && full > room * 1.0005 {
                let outside = (full - room) / scale[axis].abs();
                let before = (outside * bounds.anchor[axis]).round();
                let after = (outside - before).round();
                let (low, high) = if scale[axis] < 0.0 { (after, before) } else { (before, after) };
                fitted.crop = fitted.crop.with_side(axis, low as u32).with_side(axis + 2, high as u32);
                (fitted.corner[axis], fitted.size[axis]) = (start, room);
            } else {
                (fitted.corner[axis], fitted.size[axis]) = (start + bounds.anchor[axis] * (room - full), full);
            }
        }
        fitted.scale = scale;
        fitted
    }

    /// The box of this source on the horizontal canvas and how it is turned in
    /// it, for a picture of `size` pixels cropped by `crop`.
    pub fn settle(&self, size: (u32, u32), crop: Crop) -> (Placement, Transform) {
        let mut transform = Transform {
            rotation: quarter(self.rotation),
            flip_h: self.scale[0] < 0.0,
            flip_v: self.scale[1] < 0.0,
            stretch: false,
            crop,
        };
        let (corner, size) = match self.bounds {
            Some(bounds) if !self.needs_size() => {
                transform.stretch = bounds.fit == Fit::Stretch;
                ([-self.anchor[0] * bounds.size[0], -self.anchor[1] * bounds.size[1]], bounds.size)
            }
            _ => {
                let (width, height) = crop.visible(size.0, size.1);
                let fitted = self.fitted([width as f32, height as f32]);
                let [across, down] = fitted.scale.map(f32::abs);
                transform.stretch = (across - down).abs() > 0.002 * across.max(down);
                transform.crop = Crop {
                    left: crop.left + fitted.crop.left,
                    top: crop.top + fitted.crop.top,
                    right: crop.right + fitted.crop.right,
                    bottom: crop.bottom + fitted.crop.bottom,
                };
                (fitted.corner, fitted.size)
            }
        };
        let centre = turned([corner[0] + size[0] / 2.0, corner[1] + size[1] / 2.0], self.rotation);
        let size = if transform.sideways() { [size[1], size[0]] } else { size };
        let (width, height) = Resolution::FullHd.size(Canvas::Horizontal);
        let aspect = width as f32 / height as f32;
        let placement = Placement {
            x: 0.5 + (self.pos[0] + centre[0]) / aspect,
            y: 0.5 + self.pos[1] + centre[1],
            w: size[0] / aspect,
            h: size[1],
        };
        (placement.clamped(), transform)
    }

    /// The place on the canvas of something that was inside a group (or a scene
    /// inside another): `self` is its place there, from the left top corner of
    /// the group; `size` is the size of the group and `crop` what is cut off its
    /// left and top, all in heights of the canvas.
    pub fn inside(&self, group: &PendingPlace, size: [f32; 2], crop: [f32; 2]) -> PendingPlace {
        let fitted = group.fitted(size);
        let scale = fitted.scale;
        let point = [0, 1].map(|axis| {
            let start = fitted.corner[axis] + if scale[axis] < 0.0 { fitted.size[axis] } else { 0.0 };
            start + scale[axis] * (self.pos[axis] - crop[axis])
        });
        let point = turned(point, group.rotation);
        // Seen in a mirror, a turn goes the other way.
        let mirrored = (scale[0] < 0.0) != (scale[1] < 0.0);
        let mirror = |anchor: [f32; 2]| [0, 1].map(|a: usize| if scale[a] < 0.0 { 1.0 - anchor[a] } else { anchor[a] });
        PendingPlace {
            pos: [group.pos[0] + point[0], group.pos[1] + point[1]],
            rotation: group.rotation + if mirrored { -self.rotation } else { self.rotation },
            // A box is not mirrored by a negative scale (its picture is): the box
            // is held by the other side.
            anchor: if self.bounds.is_some() { mirror(self.anchor) } else { self.anchor },
            scale: [self.scale[0] * scale[0], self.scale[1] * scale[1]],
            bounds: self.bounds.map(|bounds| Bounds {
                size: [bounds.size[0] * scale[0].abs(), bounds.size[1] * scale[1].abs()],
                anchor: mirror(bounds.anchor),
                ..bounds
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Held by its left top corner at (`x`, `y`) pixels of a 1920 x 1080 canvas.
    fn held(x: f32, y: f32, scale: f32) -> PendingPlace {
        PendingPlace {
            pos: [(x - 960.0) / 1080.0, (y - 540.0) / 1080.0],
            rotation: 0.0,
            anchor: [0.0, 0.0],
            scale: [scale / 1080.0; 2],
            bounds: None,
        }
    }

    /// The box in pixels of a 1920 x 1080 canvas: left, top, width, height.
    fn pixels(placement: Placement) -> [i32; 4] {
        let (w, h) = (placement.w * 1920.0, placement.h * 1080.0);
        [placement.x * 1920.0 - w / 2.0, placement.y * 1080.0 - h / 2.0, w, h].map(|value| value.round() as i32)
    }

    fn boxed(fit: Fit, crop: bool) -> PendingPlace {
        let bounds = Bounds { fit, size: [800.0 / 1080.0, 400.0 / 1080.0], anchor: [0.5, 0.5], crop };
        PendingPlace { bounds: Some(bounds), ..held(100.0, 200.0, 1.0) }
    }

    #[test]
    fn a_source_held_by_its_corner() {
        let (placement, transform) = held(100.0, 50.0, 0.5).settle((1280, 720), Crop::default());
        assert_eq!(pixels(placement), [100, 50, 640, 360]);
        assert_eq!(transform, Transform::default());
        // The crop shortens what is left.
        let crop = Crop { left: 200, top: 0, right: 80, bottom: 120 };
        let (placement, transform) = held(100.0, 50.0, 0.5).settle((1280, 720), crop);
        assert_eq!(pixels(placement), [100, 50, 500, 300]);
        assert_eq!(transform.crop, crop);
    }

    #[test]
    fn mirrored_and_turned_around_the_held_point() {
        let mirrored = PendingPlace { scale: [-1.0 / 1080.0, 1.0 / 1080.0], ..held(900.0, 50.0, 1.0) };
        let (placement, transform) = mirrored.settle((400, 200), Crop::default());
        assert_eq!(pixels(placement), [500, 50, 400, 200]);
        assert!(transform.flip_h && !transform.flip_v && !transform.stretch);
        // A quarter clockwise around its left top corner: it hangs to the left.
        let quarter = PendingPlace { rotation: 90.0, ..held(900.0, 50.0, 1.0) };
        let (placement, transform) = quarter.settle((400, 200), Crop::default());
        assert_eq!(pixels(placement), [700, 50, 200, 400]);
        assert_eq!(transform.rotation, 90);
        let uneven = PendingPlace { scale: [2.0 / 1080.0, 1.0 / 1080.0], ..held(0.0, 0.0, 1.0) };
        assert!(uneven.settle((400, 200), Crop::default()).1.stretch);
    }

    #[test]
    fn pictures_in_a_box() {
        // The box itself, whatever the picture.
        assert!(!boxed(Fit::Inner, false).needs_size() && !boxed(Fit::Stretch, false).needs_size());
        assert_eq!(pixels(boxed(Fit::Inner, false).settle((1, 1), Crop::default()).0), [100, 200, 800, 400]);
        assert!(boxed(Fit::Stretch, false).settle((1, 1), Crop::default()).1.stretch);
        // Covering the box, with and without cutting what is left outside.
        let (placement, _) = boxed(Fit::Outer, false).settle((400, 400), Crop::default());
        assert_eq!(pixels(placement), [100, 0, 800, 800]);
        let (placement, transform) = boxed(Fit::Outer, true).settle((400, 400), Crop::default());
        assert_eq!(pixels(placement), [100, 200, 800, 400]);
        assert_eq!(transform.crop, Crop { left: 0, top: 100, right: 0, bottom: 100 });
        // Its own size if it fits.
        let (placement, _) = boxed(Fit::AtMost, false).settle((200, 100), Crop::default());
        assert_eq!(pixels(placement), [400, 350, 200, 100]);
        assert_eq!(pixels(boxed(Fit::AtMost, false).settle((4000, 1000), Crop::default()).0), [100, 300, 800, 200]);
    }

    #[test]
    fn inside_a_group() {
        // A group of 600 x 300 at (100, 100), at half its size.
        let group = PendingPlace { scale: [0.5; 2], ..held(100.0, 100.0, 1.0) };
        let size = [600.0 / 1080.0, 300.0 / 1080.0];
        let at = |x: f32, y: f32| PendingPlace { pos: [x / 1080.0, y / 1080.0], ..held(0.0, 0.0, 1.0) };
        let place = at(200.0, 40.0).inside(&group, size, [0.0; 2]);
        assert_eq!(pixels(place.settle((100, 60), Crop::default()).0), [200, 120, 50, 30]);
        // Mirrored, what was on the left goes to the right.
        let mirrored = PendingPlace { scale: [-0.5, 0.5], anchor: [1.0, 0.0], ..group };
        let place = at(200.0, 40.0).inside(&mirrored, size, [0.0; 2]);
        let (placement, transform) = place.settle((100, 60), Crop::default());
        assert_eq!(pixels(placement), [250, 120, 50, 30]);
        assert!(transform.flip_h);
        // The same with a box.
        let bounds = Bounds { fit: Fit::Inner, size: [100.0 / 1080.0, 60.0 / 1080.0], anchor: [0.5; 2], crop: false };
        let place = PendingPlace { bounds: Some(bounds), ..at(200.0, 40.0) }.inside(&mirrored, size, [0.0; 2]);
        assert_eq!(pixels(place.settle((1, 1), Crop::default()).0), [250, 120, 50, 30]);
        // A group turned a quarter takes what it holds with it.
        let turned = PendingPlace { rotation: 90.0, scale: [1.0; 2], ..group };
        let place = at(200.0, 40.0).inside(&turned, size, [0.0; 2]);
        let (placement, transform) = place.settle((100, 60), Crop::default());
        assert_eq!(pixels(placement), [0, 300, 60, 100]);
        assert_eq!(transform.rotation, 90);
    }

    #[test]
    fn turns_go_to_the_nearest_quarter() {
        assert_eq!([-90.0, 44.0, 46.0, 359.0, 720.0].map(quarter), [270, 0, 90, 0, 0]);
    }
}
