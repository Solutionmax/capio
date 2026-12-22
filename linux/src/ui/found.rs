//! Where the words of a search are in a picture, for the marks on its card. Tesseract reads the picture once more, now
//! with the places; only when the search found the picture by its text, and one picture at a time.
use crate::core::geometry::Rect;
use crate::core::history::CaptureRecord;
use crate::core::shelf_plan;
use gtk::glib;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::OnceLock;
use uuid::Uuid;

/// A word and its place, as parts of the width and height of the piece that was read.
type Word = (String, Rect);
type Job = (PathBuf, Option<u32>, async_channel::Sender<Vec<Word>>);

const MEMORY_LIMIT: usize = 200;

thread_local! {
    static WORDS: RefCell<HashMap<Uuid, Rc<Vec<Word>>>> = RefCell::new(HashMap::new());
}

/// Hands `done` the places of the words of `query`, in pixels of the picture. Quiet when there is nothing to mark.
pub fn find(r: &CaptureRecord, query: &str, done: impl FnOnce(Vec<Rect>) + 'static) {
    if query.trim().is_empty() || r.ocr_text.as_deref().is_none_or(str::is_empty) || r.pixel_width <= 1 {
        return;
    }
    // Of a long page only the part its card shows: all of it would take long.
    let shown = f64::from(r.pixel_width) * shelf_plan::FACE / shelf_plan::width(r);
    let part = r.is_long().then_some(shown.ceil() as u32);
    let size = (f64::from(r.pixel_width), part.map_or(f64::from(r.pixel_height), f64::from));
    let (id, query, file) = (r.id, query.to_string(), crate::library::path(r));
    let places = move |words: &[Word]| {
        let texts: Vec<&str> = words.iter().map(|(t, _)| t.as_str()).collect();
        let hits = shelf_plan::found_words(&texts, &query);
        hits.into_iter().map(|i| words[i].1).map(|b| Rect::new(b.x * size.0, b.y * size.1, b.w * size.0, b.h * size.1)).collect()
    };
    if let Some(words) = WORDS.with(|w| w.borrow().get(&id).cloned()) {
        done(places(&words));
        return;
    }
    let (send, recv) = async_channel::bounded(1);
    if queue().send_blocking((file, part, send)).is_err() {
        return;
    }
    glib::spawn_future_local(async move {
        let Ok(words) = recv.recv().await else { return };
        let words = Rc::new(words);
        WORDS.with(|w| {
            let mut w = w.borrow_mut();
            if w.len() >= MEMORY_LIMIT {
                w.clear();
            }
            w.insert(id, words.clone());
        });
        done(places(&words));
    });
}

fn queue() -> &'static async_channel::Sender<Job> {
    static QUEUE: OnceLock<async_channel::Sender<Job>> = OnceLock::new();
    QUEUE.get_or_init(|| {
        let (send, recv) = async_channel::unbounded::<Job>();
        let started = std::thread::Builder::new().name("capio-words".into()).spawn(move || {
            while let Ok((file, part, done)) = recv.recv_blocking() {
                // The card is gone or the search is another one: nobody waits for it any more.
                if !done.is_closed() {
                    let _ = done.send_blocking(read(&file, part).unwrap_or_default());
                }
            }
        });
        if let Err(e) = started {
            eprintln!("capio: no thread to read words: {e}");
        }
        send
    })
}

/// The words of the picture, or of its upper `part` pixels.
fn read(file: &Path, part: Option<u32>) -> Option<Vec<Word>> {
    let piece = match part {
        None => None,
        Some(h) => {
            let image = image::open(file).ok()?.to_rgba8();
            let top = image::imageops::crop_imm(&image, 0, 0, image.width(), h.min(image.height())).to_image();
            let mut png = std::io::Cursor::new(Vec::new());
            top.write_to(&mut png, image::ImageFormat::Png).ok()?;
            Some(png.into_inner())
        }
    };
    // The same languages as when the text was read.
    let run = |langs: &str| {
        let source = if piece.is_some() { Path::new("-") } else { file };
        let mut child = Command::new("tesseract")
            .arg(source)
            .args(["-", "-l", langs, "tsv"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut input = child.stdin.take()?;
        if let Some(png) = &piece {
            let _ = input.write_all(png);
        }
        drop(input);
        let out = child.wait_with_output().ok().filter(|o| o.status.success())?;
        Some(parse(&String::from_utf8_lossy(&out.stdout)))
    };
    run("eng+nld").or_else(|| run("eng"))
}

/// Tesseract's table: level, page, block, paragraph, line, word, left, top, width, height, how sure, text.
/// The row of level 1 is the page itself; words are level 5.
fn parse(table: &str) -> Vec<Word> {
    let rows = table.lines().filter_map(|l| {
        let f: Vec<&str> = l.split('\t').collect();
        let n = |i: usize| f.get(i)?.parse::<f64>().ok();
        Some((n(0)? as i32, Rect::new(n(6)?, n(7)?, n(8)?, n(9)?), f.get(11).copied().unwrap_or_default().trim().to_string()))
    });
    let mut page = Rect::new(0.0, 0.0, 1.0, 1.0);
    let mut words = Vec::new();
    for (level, r, text) in rows {
        if level == 1 {
            page = r;
        } else if level == 5 && !text.is_empty() && !page.is_empty() {
            words.push((text, Rect::new(r.x / page.w, r.y / page.h, r.w / page.w, r.h / page.h)));
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_of_tesseract_gives_words_and_places() {
        let table = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
                     1\t1\t0\t0\t0\t0\t0\t0\t200\t100\t-1\t\n\
                     5\t1\t1\t1\t1\t1\t20\t10\t50\t10\t96.1\tOrange\n\
                     5\t1\t1\t1\t1\t2\t80\t10\t40\t10\t95.0\tcake\n\
                     5\t1\t1\t1\t1\t3\t130\t10\t4\t10\t95.0\t \n";
        let words = parse(table);
        assert_eq!(words.len(), 2);
        assert_eq!(words[1], ("cake".to_string(), Rect::new(0.4, 0.1, 0.2, 0.1)));
        assert!(parse("nothing").is_empty());
    }
}
