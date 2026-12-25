//! Loads shell icons and thumbnails on background threads and keeps them as textures.

use crate::filesystem::metadata::FileEntry;
use crate::theme::motion;
use crate::windows::com::ComApartment;
use crate::windows::shell_image::{self, ImageSource};
use crossbeam_channel::{Receiver, Sender, unbounded};
use egui::{
    Color32, ColorImage, Context, Painter, Pos2, Rect, TextureHandle, TextureOptions, vec2,
};
use lru::LruCache;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

const THREADS: usize = 3;
/// Requests beyond this are for items that were scrolled past long ago.
const MAX_QUEUED: usize = 400;
const MAX_TEXTURE_BYTES: usize = 160 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ImageKey {
    source: ImageSource,
    px: u32,
    thumbnail: bool,
}

struct Job {
    key: ImageKey,
    sample: PathBuf,
}

enum Outcome {
    Loaded(Option<ColorImage>),
    Dropped,
}

enum Slot {
    Pending,
    /// The picture, and since when it is on screen.
    Ready(TextureHandle, Option<f64>),
    Missing,
}

/// Where an image went, and how much of it is there already, from 0 to 1.
struct Painted {
    rect: Rect,
    amount: f32,
}

#[derive(Default)]
struct Queue {
    jobs: Mutex<Vec<Job>>,
    wake: Condvar,
}

pub struct ImageCache {
    slots: LruCache<ImageKey, Slot>,
    bytes: usize,
    queue: Arc<Queue>,
    results_tx: Sender<(ImageKey, Outcome)>,
    results: Receiver<(ImageKey, Outcome)>,
}

impl ImageCache {
    pub fn new(ctx: &Context) -> Self {
        let queue = Arc::new(Queue::default());
        let (results_tx, results) = unbounded();
        for i in 0..THREADS {
            let queue = queue.clone();
            let tx = results_tx.clone();
            let ctx = ctx.clone();
            let _ = std::thread::Builder::new()
                .name(format!("images-{i}"))
                .spawn(move || worker(&queue, &tx, &ctx));
        }
        Self {
            slots: LruCache::unbounded(),
            bytes: 0,
            queue,
            results_tx,
            results,
        }
    }

    /// Turn finished images into textures. Call once per frame.
    pub fn poll(&mut self, ctx: &Context) {
        while let Ok((key, outcome)) = self.results.try_recv() {
            let slot = match outcome {
                Outcome::Dropped => {
                    self.slots.pop(&key);
                    continue;
                }
                Outcome::Loaded(None) => Slot::Missing,
                Outcome::Loaded(Some(image)) => {
                    self.bytes += image.width() * image.height() * 4;
                    Slot::Ready(
                        ctx.load_texture("shell", image, TextureOptions::LINEAR),
                        None,
                    )
                }
            };
            self.slots.put(key, slot);
        }
        while self.bytes > MAX_TEXTURE_BYTES {
            match self.slots.pop_lru() {
                Some((_, Slot::Ready(t, _))) => {
                    self.bytes = self
                        .bytes
                        .saturating_sub(t.resolution()[0] * t.resolution()[1] * 4);
                }
                Some(_) => {}
                None => break,
            }
        }
    }

    /// Forget everything, so a refresh picks up changed icons and thumbnails.
    pub fn clear(&mut self) {
        self.slots.clear();
        self.bytes = 0;
    }

    fn get(&mut self, key: ImageKey, sample: &Path, now: f64) -> Option<(&TextureHandle, f64)> {
        if !self.slots.contains(&key) {
            self.slots.put(key.clone(), Slot::Pending);
            if let Ok(mut jobs) = self.queue.jobs.lock() {
                if jobs.len() >= MAX_QUEUED {
                    let old = jobs.remove(0);
                    let _ = self.results_tx.send((old.key, Outcome::Dropped));
                }
                jobs.push(Job {
                    key: key.clone(),
                    sample: sample.to_path_buf(),
                });
            }
            self.queue.wake.notify_one();
        }
        match self.slots.get_mut(&key) {
            Some(Slot::Ready(texture, since)) => Some((texture, *since.get_or_insert(now))),
            _ => None,
        }
    }

    fn paint(
        &mut self,
        painter: &Painter,
        rect: Rect,
        key: ImageKey,
        sample: &Path,
        tint: Color32,
    ) -> Option<Painted> {
        let ppp = painter.pixels_per_point();
        let ctx = painter.ctx();
        let is_thumbnail = key.thumbnail;
        let (texture, since) = self.get(key, sample, ctx.input(|i| i.time))?;
        let amount = motion::arrival(ctx, since);
        let opacity = if is_thumbnail {
            (2.0 * amount).min(1.0)
        } else {
            amount
        };
        let px = vec2(
            texture.resolution()[0] as f32,
            texture.resolution()[1] as f32,
        );
        let fit = (rect.size() * ppp / px).min_elem().min(1.0);
        let size = px * fit / ppp;
        // Land exactly on pixels, or small icons turn blurry.
        let min = ((rect.center() - size / 2.0).to_vec2() * ppp).round() / ppp;
        let target = Rect::from_min_size(min.to_pos2(), size);
        painter.image(
            texture.id(),
            target,
            Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)),
            tint.gamma_multiply(opacity),
        );
        Some(Painted {
            rect: target,
            amount,
        })
    }

    /// Paint a shell image that is not tied to a directory entry.
    pub fn paint_source(&mut self, painter: &Painter, rect: Rect, source: &ImageSource) -> bool {
        let key = ImageKey {
            source: source.clone(),
            px: pixels(painter, rect),
            thumbnail: false,
        };
        self.paint(painter, rect, key, Path::new(""), Color32::WHITE)
            .is_some()
    }

    /// Paint the own icon of a folder, drive or file.
    pub fn paint_path(&mut self, painter: &Painter, rect: Rect, path: &Path) -> bool {
        self.paint_source(painter, rect, &ImageSource::Item(path.to_path_buf(), 0))
    }

    /// Paint the icon of an entry, or its thumbnail in the larger views. Returns where the
    /// image ended up.
    pub fn paint_entry(
        &mut self,
        painter: &Painter,
        rect: Rect,
        entry: &FileEntry,
        thumbnail: bool,
        dimmed: bool,
    ) -> Option<Rect> {
        let tint = if dimmed {
            Color32::from_white_alpha(120)
        } else {
            Color32::WHITE
        };
        let px = pixels(painter, rect);
        let mut painted = None;
        let mut rest = tint;
        if thumbnail {
            let key = ImageKey {
                source: ImageSource::Item(entry.path.clone(), entry.stamp()),
                px,
                thumbnail: true,
            };
            painted = self.paint(painter, rect, key, &entry.path, tint);
            // The icon only goes once the thumbnail covers it. Otherwise both look pale halfway.
            let amount = painted.as_ref().map_or(0.0, |p| p.amount);
            rest = tint.gamma_multiply((2.0 - 2.0 * amount).min(1.0));
        }
        if rest != Color32::TRANSPARENT {
            let key = ImageKey {
                source: entry.icon_source(),
                px,
                thumbnail: false,
            };
            let icon = self.paint(painter, rect, key, &entry.path, rest);
            painted = painted.or(icon);
        }
        if painted.is_some() && entry.is_shortcut() {
            let overlay = ImageKey {
                source: ImageSource::LinkOverlay,
                px: px.min(48),
                thumbnail: false,
            };
            let size = rect.width().min(48.0);
            let corner = Rect::from_min_max(
                egui::pos2(rect.left(), rect.bottom() - size),
                egui::pos2(rect.left() + size, rect.bottom()),
            );
            self.paint(painter, corner, overlay, Path::new(""), tint);
        }
        painted.map(|p| p.rect)
    }
}

fn pixels(painter: &Painter, rect: Rect) -> u32 {
    (rect.width().min(rect.height()) * painter.pixels_per_point())
        .round()
        .clamp(16.0, 1024.0) as u32
}

fn worker(queue: &Queue, results: &Sender<(ImageKey, Outcome)>, ctx: &Context) {
    let _com = ComApartment::new();
    loop {
        // Newest first: that is what the user is looking at right now.
        let job = {
            let Ok(mut jobs) = queue.jobs.lock() else {
                return;
            };
            loop {
                if let Some(job) = jobs.pop() {
                    break job;
                }
                jobs = match queue.wake.wait(jobs) {
                    Ok(guard) => guard,
                    Err(_) => return,
                };
            }
        };
        let image = shell_image::load(&job.key.source, &job.sample, job.key.px, job.key.thumbnail);
        if results.send((job.key, Outcome::Loaded(image))).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}
