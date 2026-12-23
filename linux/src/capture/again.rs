//! Mirrors Capio/Again.swift: the same area once more. Where the last one was on every screen, which picture came before
//! which, and the two in one.
use super::{canvas_drawing, export, frozen, render, style};
use crate::core::geometry::{Point, Rect, Size};
use crate::core::history::CaptureRecord;
use crate::core::same_area;
use crate::library::{self, SourceApp};
use crate::ui::toast;
use crate::{helper, prefs};
use gtk::prelude::*;
use gtk::{cairo, gdk, gio, glib, pango};
use image::RgbaImage;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Clone)]
pub struct Shot {
    pub record: CaptureRecord,
    pub picture: gdk::Texture,
}

/// Until Capio quits: the newest picture of an area, and per picture the one before it.
#[derive(Default)]
struct Shots {
    newest: HashMap<String, Shot>,
    before: HashMap<Uuid, Shot>,
}

thread_local! {
    static SHOTS: RefCell<Shots> = RefCell::default();
}

/// The same after a restart. ponytail: with the plug it is in, GTK does not tell the number of a monitor; in another plug the
/// last area is not found, and Capio says how to choose one.
pub fn name_of(monitor: &gdk::Monitor) -> String {
    let parts = [monitor.manufacturer(), monitor.model(), monitor.connector()];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

/// `area` in logical pixels from the top left corner of its screen.
pub fn keep(area: &Rect, monitor: &gdk::Monitor) {
    let name = name_of(monitor);
    prefs::set(|p| p.last_areas = p.last_areas.keeping(area, &name));
}

/// The last area on the screen with the pointer, else the very last one, with the name of its screen.
pub fn find() -> Option<(String, Rect)> {
    let screens = frozen::monitors();
    let mouse = helper::pointer().map(|(x, y)| Point::new(x.into(), y.into()));
    let pointer = screens.iter().find(|(_, f)| mouse.is_some_and(|m| f.contains(m))).map(|(m, _)| name_of(m));
    let sizes: Vec<(String, Size)> = screens.iter().map(|(m, f)| (name_of(m), f.size())).collect();
    prefs::get().last_areas.pick(pointer.as_deref(), &sizes)
}

/// A picture of this area is saved: what was the newest one until now came before it, when it is as large.
pub fn saved(record: &CaptureRecord, picture: &gdk::Texture, area: &Rect, monitor: &gdk::Monitor) {
    let spot = format!("{} {} {} {} {}", name_of(monitor), area.x, area.y, area.w, area.h);
    let shot = Shot { record: record.clone(), picture: picture.clone() };
    SHOTS.with_borrow_mut(|s| {
        let old = s.newest.insert(spot, shot);
        if let Some(old) = old.filter(|o| (o.record.pixel_width, o.record.pixel_height) == (record.pixel_width, record.pixel_height)) {
            s.before.insert(record.id, old);
        }
    });
}

/// It is deleted: it comes before nothing any more.
pub fn forget(id: Uuid) {
    SHOTS.with_borrow_mut(|s| {
        s.newest.retain(|_, shot| shot.record.id != id);
        s.before.retain(|after, shot| *after != id && shot.record.id != id);
    });
}

pub fn shot_before(id: Uuid) -> Option<Shot> {
    SHOTS.with_borrow(|s| s.before.get(&id).cloned())
}

/// The picture before this one and this one in one: a new screenshot, in the large view.
pub fn pair(record: &CaptureRecord) {
    use crate::ui::look;
    let Some(old) = shot_before(record.id).filter(|_| look::leave()) else { return };
    let (files, work) = ([library::path(&old.record), library::path(record)], library::saving());
    let app = record.app.clone().map(|name| SourceApp { name, id: record.app_id.clone().unwrap_or_default() });
    glib::spawn_future_local(async move {
        let _work = work;
        let made = gio::spawn_blocking(move || both(&files)).await.ok().flatten();
        let Some((picture, scale)) = made else {
            toast::error("Could not make before and after", "One of the two pictures was moved, changed or deleted.");
            return;
        };
        library::save_and(picture, scale, app, library::Save { card: false, ..Default::default() }, |made, _| {
            // It comes out of the card, and later goes back to nothing: that card is gone by then.
            let place = std::cell::Cell::new(toast::picture_rect());
            toast::hide();
            look::open(made, look::Home { place: Box::new(move || place.take()), ..look::Home::default() });
        });
    });
}

fn both(files: &[PathBuf; 2]) -> Option<(RgbaImage, f64)> {
    let read = |file: &PathBuf| {
        let bytes = std::fs::read(file).ok()?;
        let scale = export::density_scale(&bytes).unwrap_or(1.0).max(1.0);
        Some((image::load_from_memory(&bytes).ok()?.to_rgba8(), scale))
    };
    let ((before, _), (after, scale)) = (read(&files[0])?, read(&files[1])?);
    Some((before_and_after(&before, &after, scale)?, scale))
}

/// None when they are not the same size. `scale`: pixels to a point.
fn before_and_after(before: &RgbaImage, after: &RgbaImage, scale: f64) -> Option<RgbaImage> {
    const INSET: f64 = 14.0;
    if before.dimensions() != after.dimensions() {
        return None;
    }
    let size = Size::new(f64::from(before.width()) / scale, f64::from(before.height()) / scale);
    let (all, first, second) = same_area::pair(size);
    let px = |v: f64| (v * scale).round() as i64;
    let mut out = RgbaImage::from_pixel(px(all.w) as u32, px(all.h) as u32, image::Rgba([255; 4]));
    for (name, picture, place) in [("Before", before, first), ("After", after, second)] {
        image::imageops::overlay(&mut out, picture, px(place.x), px(place.y));
        image::imageops::overlay(&mut out, &tag(name, scale)?, px(place.x + INSET), px(place.y + INSET));
    }
    Some(out)
}

/// A name on a dark tag.
fn tag(name: &str, scale: f64) -> Option<RgbaImage> {
    const HEIGHT: f64 = 30.0;
    const SIDE: f64 = 13.0;
    let (wide, high) = canvas_drawing::text_size(name, 14.0, pango::Weight::Bold);
    let r = Rect::new(0.0, 0.0, (wide + 2.0 * SIDE).ceil(), HEIGHT);
    let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, (r.w * scale).ceil() as i32, (r.h * scale).ceil() as i32).ok()?;
    {
        let cr = cairo::Context::new(&surface).ok()?;
        cr.scale(scale, scale);
        render::rounded(&cr, &r, HEIGHT / 2.0);
        cr.set_source_rgba(12.0 / 255.0, 20.0 / 255.0, 27.0 / 255.0, 0.88);
        cr.fill().ok()?;
        cr.move_to(SIDE, (HEIGHT - high) / 2.0);
        cr.set_source_rgb(1.0, 1.0, 1.0);
        pangocairo::functions::show_layout(&cr, &style::layout(&cr, name, &style::font(14.0, pango::Weight::Bold)));
    }
    export::from_surface(&mut surface)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_pictures_become_one_with_white_between_them() {
        let plain = |c: u8| RgbaImage::from_pixel(400, 200, image::Rgba([c, 0, 0, 255]));
        let out = before_and_after(&plain(100), &plain(200), 2.0).expect("both");
        assert_eq!(out.dimensions(), (400, 428));
        let at = |x, y| out.get_pixel(x, y).0;
        assert_eq!((at(300, 199), at(300, 200), at(300, 227), at(300, 228)), ([100, 0, 0, 255], [255; 4], [255; 4], [200, 0, 0, 255]));
        assert!(at(50, 58)[0] < 60 && at(50, 286)[0] < 60, "a tag on each");
        assert!(before_and_after(&plain(1), &RgbaImage::new(400, 201), 2.0).is_none());
    }
}
