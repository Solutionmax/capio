//! What a step needs from its picture, worked out off the GTK thread: the calm sides for the arrow, a small copy for the
//! bar, the words under the click and what is private in it. And the folder these pictures are in: only this user can read
//! it, it is in memory, and it is gone when the guide is closed.
use crate::core::geometry::{Point, Rect, SelectionMath, Size};
use crate::core::private_details::PrivateDetail;
use crate::core::read_text::TextLine;
use crate::core::step_guide::StepShot;
use crate::core::step_layout::{StepArrow, label, step_crop};
use crate::capture::export;
use crate::capture::reading::Reading;
use crate::ui::found::ReadJob;
use gtk::glib;
use image::RgbaImage;
use std::path::{Path, PathBuf};

/// How wide the small copy is, in pixels.
const SMALL: u32 = 280;
/// Read round a click: that is done in a moment, a whole screen is not.
const PIECE: Size = Size::new(520.0, 120.0);
const FOLDER: &str = "guide-";

/// Removed with the last one that holds it.
#[derive(Debug)]
pub struct StepFolder(PathBuf);

impl StepFolder {
    pub fn new() -> std::io::Result<StepFolder> {
        use std::os::unix::fs::DirBuilderExt;
        sweep();
        let path = runtime().join(format!("{FOLDER}{}", uuid::Uuid::new_v4().simple()));
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&path)?;
        Ok(StepFolder(path))
    }

    /// The helper writes over its files at the next guide, so a picture is moved in here at once.
    pub fn keep(&self, file: &Path, id: u32) -> std::io::Result<PathBuf> {
        let to = self.0.join(format!("{id}.png"));
        std::fs::rename(file, &to)?;
        Ok(to)
    }
}

impl Drop for StepFolder {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.0) {
            eprintln!("capio: the pictures of a guide were not removed: {e}");
        }
    }
}

fn runtime() -> PathBuf {
    glib::user_runtime_dir().join("capio")
}

/// Pictures nobody waits for any more: of a click just before the end, or of a Capio that stopped halfway.
pub fn sweep() {
    for entry in std::fs::read_dir(runtime()).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("step-") && name.ends_with(".png") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Also the folders of guides, when none is open.
pub fn sweep_all() {
    sweep();
    for entry in std::fs::read_dir(runtime()).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(FOLDER) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// A picture that came in.
pub struct Taken {
    pub shot: StepShot,
    pub busy: Vec<f64>,
    /// Close round the click, so there is something to see on something this small.
    pub small: RgbaImage,
    /// To read the words at the click from, with the scale and its place in points of the picture.
    pub piece: (RgbaImage, f64, Rect),
}

/// `size`: what it shows in points of the screen. None when it cannot be opened.
pub fn take(file: PathBuf, size: Size, click: Point) -> Option<Taken> {
    let image = image::open(&file).map_err(|e| eprintln!("capio: the picture of a step: {e}")).ok()?.to_rgba8();
    let scale = f64::from(image.width()) / size.w.max(1.0);
    let all = Rect::new(0.0, 0.0, size.w, size.h);
    let cut = |r: &Rect| export::crop(&image, &SelectionMath::pixel_rect(r, scale));
    let near = cut(&step_crop::part(size, click, false))?;
    let high = (u64::from(SMALL) * u64::from(near.height()) / u64::from(near.width().max(1))).max(1) as u32;
    let small = image::imageops::thumbnail(&near, SMALL.min(near.width()), high.min(near.height()));
    let around = Rect::new(click.x - PIECE.w / 2.0, click.y - PIECE.h / 2.0, PIECE.w, PIECE.h).intersection(&all);
    let piece = (cut(&around)?, scale, around);
    Some(Taken { busy: StepArrow::busy(&image, scale, click), shot: StepShot { file, size, scale }, small, piece })
}

/// The words at the click, in points of the picture.
pub fn words((image, scale, place): &(RgbaImage, f64, Rect), click: Point) -> Option<TextLine> {
    // Letters of an ordinary screen are small for Tesseract.
    let k = if *scale < 1.5 { 2 } else { 1 };
    let larger = image::imageops::resize(image, image.width() * k, image.height() * k, image::imageops::FilterType::CatmullRom);
    let scale = scale * f64::from(k);
    let lines = Reading::read(&larger, scale, &ReadJob::default()).lines;
    let lines: Vec<TextLine> = lines.iter().map(|l| l.mapped(Size::new(1.0, 1.0), place.origin())).collect();
    label::at(click, &lines)
}

/// What is private in the picture of a step. None when it could not be read: that is not the same as nothing.
pub fn private(shot: &StepShot) -> Option<Vec<PrivateDetail>> {
    let image = image::open(&shot.file).ok()?.to_rgba8();
    Some(Reading::read(&image, shot.scale, &ReadJob::default())).filter(|r| !r.failed).map(|r| r.details)
}
