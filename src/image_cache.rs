use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ggez::graphics::{Image, ImageFormat};
use ggez::{Context, GameResult};

// must match the add_resource_path in play()
const RESOURCES_ROOT: &str = "./resources";

const EVICTION_INTERVAL: Duration = Duration::from_secs(1);
const EVICTION_TTL: Duration = Duration::from_secs(20);
const MAX_CACHED_IMAGES: usize = 60;
const MAX_UPLOADS_PER_FRAME: usize = 3;

pub struct ImageCache {
    cache: HashMap<String, CachedImage>,
    in_flight: HashSet<String>,
    request_tx: Sender<String>,
    result_rx: Receiver<LoadResult>,
    stop_signal: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    draw_id: u64,
    last_eviction_check: Instant,
    // Reusable offscreen render targets keyed by size. Allocating GPU textures every frame
    // (glass panels, scene captures, blur passes) stalls the driver and shows up as input lag;
    // acquire_render_target hands back the same textures frame after frame instead.
    render_targets: HashMap<(u32, u32), Vec<Image>>,
    render_targets_used: HashMap<(u32, u32), usize>,
}

struct CachedImage {
    image: Image,
    last_used: Instant,
    last_draw_id: u64,
    pinned: bool,
}

struct LoadResult {
    path: String,
    // RGBA8 bytes + dimensions, or an error message
    result: Result<(Vec<u8>, u32, u32), String>,
}

impl ImageCache {
    pub fn new() -> Self {
        let (request_tx, request_rx) = mpsc::channel::<String>();
        let (result_tx, result_rx) = mpsc::channel::<LoadResult>();
        let stop_signal = Arc::new(AtomicBool::new(false));

        let worker_stop = Arc::clone(&stop_signal);
        let worker = thread::spawn(move || {
            while let Ok(path) = request_rx.recv() {
                if worker_stop.load(Ordering::Relaxed) {
                    break;
                }
                let result = load_and_decode(&path);
                if result_tx.send(LoadResult { path, result }).is_err() {
                    break;
                }
            }
        });

        ImageCache {
            cache: HashMap::new(),
            in_flight: HashSet::new(),
            request_tx,
            result_rx,
            stop_signal,
            worker: Some(worker),
            draw_id: 0,
            last_eviction_check: Instant::now(),
            render_targets: HashMap::new(),
            render_targets_used: HashMap::new(),
        }
    }

    // Hand out a render target of the given size, reusing pool textures across frames. Callers
    // must not assume contents survive: clear via Canvas::from_image's clear color. Within one
    // frame every acquire returns a DISTINCT texture (ggez defers main-canvas sampling to
    // Canvas::finish, so sharing one texture between two panels would corrupt the first).
    pub fn acquire_render_target(&mut self, ctx: &mut Context, width: u32, height: u32) -> Image {
        let key = (width.max(1), height.max(1));
        let used = self.render_targets_used.entry(key).or_insert(0);
        let pool = self.render_targets.entry(key).or_default();
        let image = if *used < pool.len() {
            pool[*used].clone()
        } else {
            let image = Image::new_canvas_image(ctx, ctx.gfx.surface_format(), key.0, key.1, 1);
            pool.push(image.clone());
            image
        };
        *used += 1;
        image
    }

    // check if image is in cache, if not, add it (synchronous fallback on miss)
    pub fn get<'a>(&'a mut self, ctx: &Context, path: &str) -> GameResult<&'a Image> {
        if !self.cache.contains_key(path) {
            let image = Image::from_path(ctx, path)?;
            self.insert(path, image, false);
        }
        let draw_id = self.draw_id;
        let entry = self.cache.get_mut(path).unwrap();
        entry.last_used = Instant::now();
        entry.last_draw_id = draw_id;
        Ok(&entry.image)
    }

    // like get, but returns None instead of an error when the file can't be loaded
    pub fn try_get_or_load(&mut self, ctx: &Context, path: &str) -> Option<&Image> {
        if !self.cache.contains_key(path) {
            let image = Image::from_path(ctx, path).ok()?;
            self.insert(path, image, false);
        }
        let draw_id = self.draw_id;
        let entry = self.cache.get_mut(path)?;
        entry.last_used = Instant::now();
        entry.last_draw_id = draw_id;
        Some(&entry.image)
    }

    // return a cached image without loading anything
    pub fn peek(&mut self, path: &str) -> Option<&Image> {
        let draw_id = self.draw_id;
        let entry = self.cache.get_mut(path)?;
        entry.last_used = Instant::now();
        entry.last_draw_id = draw_id;
        Some(&entry.image)
    }

    // fire-and-forget prefetch: file read + decode happen on the worker thread
    pub fn request(&mut self, path: &str) {
        if self.cache.contains_key(path) || self.in_flight.contains(path) {
            return;
        }
        if self.request_tx.send(path.to_string()).is_ok() {
            self.in_flight.insert(path.to_string());
        }
    }

    // load an image and protect it from eviction (startup UI images)
    pub fn pin(&mut self, ctx: &Context, path: &str) -> GameResult {
        let image = Image::from_path(ctx, path)?;
        self.insert(path, image, true);
        Ok(())
    }

    // call once per frame from the update loop: uploads finished loads and runs eviction
    pub fn update(&mut self, ctx: &mut Context) {
        for _ in 0..MAX_UPLOADS_PER_FRAME {
            match self.result_rx.try_recv() {
                Ok(loaded) => {
                    self.in_flight.remove(&loaded.path);
                    match loaded.result {
                        // a sync fallback may have already inserted it; keep the existing entry
                        Ok((pixels, width, height)) if !self.cache.contains_key(&loaded.path) => {
                            let image = Image::from_pixels(
                                ctx,
                                &pixels,
                                ImageFormat::Rgba8UnormSrgb,
                                width,
                                height,
                            );
                            self.insert(&loaded.path, image, false);
                        }
                        Ok(_) => {}
                        Err(err) => {
                            println!("image worker failed to load {}: {}", loaded.path, err);
                        }
                    }
                }
                Err(_) => break,
            }
        }

        if self.last_eviction_check.elapsed() >= EVICTION_INTERVAL {
            self.last_eviction_check = Instant::now();
            self.evict();
        }
    }

    // bump the draw generation; anything drawn in the most recent frame is safe from eviction
    pub fn mark_frame_drawn(&mut self) {
        self.draw_id += 1;
        // New frame: all pooled render targets are up for reuse again.
        self.render_targets_used.clear();
    }

    fn evict(&mut self) {
        let draw_id = self.draw_id;
        let before = self.cache.len();
        self.cache.retain(|_, entry| {
            entry.pinned
                || entry.last_draw_id == draw_id
                || entry.last_used.elapsed() < EVICTION_TTL
        });

        // soft cap: drop the least recently used unpinned entries beyond the limit
        if self.cache.len() > MAX_CACHED_IMAGES {
            let mut candidates: Vec<(String, Instant)> = self
                .cache
                .iter()
                .filter(|(_, e)| !e.pinned && e.last_draw_id != draw_id)
                .map(|(path, e)| (path.clone(), e.last_used))
                .collect();
            candidates.sort_by_key(|(_, last_used)| *last_used);
            let excess = self.cache.len().saturating_sub(MAX_CACHED_IMAGES);
            for (path, _) in candidates.into_iter().take(excess) {
                self.cache.remove(&path);
            }
        }

        let removed = before.saturating_sub(self.cache.len());
        if removed > 0 {
            println!("image cache: evicted {}, {} remaining", removed, self.cache.len());
        }

        // Drop pooled render targets once per eviction pass so stale sizes (window resizes,
        // zoom-dependent panels) don't accumulate; re-creating the live ones is a once-per-second
        // cost instead of a per-frame one.
        self.render_targets.clear();
        self.render_targets_used.clear();
    }

    fn insert(&mut self, path: &str, image: Image, pinned: bool) {
        self.cache.insert(
            path.to_string(),
            CachedImage {
                image,
                last_used: Instant::now(),
                last_draw_id: self.draw_id,
                pinned,
            },
        );
    }
}

impl Drop for ImageCache {
    fn drop(&mut self) {
        self.stop_signal.store(true, Ordering::Relaxed);
        // dropping the sender unblocks the worker's recv; replace it with a dead channel
        let (dead_tx, _) = mpsc::channel();
        self.request_tx = dead_tx;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

// runs on the worker thread; mirrors ggez's Image::from_path decode exactly
// (read -> image::load_from_memory -> to_rgba8) so pixels are byte-identical
fn load_and_decode(path: &str) -> Result<(Vec<u8>, u32, u32), String> {
    let fs_path = PathBuf::from(RESOURCES_ROOT).join(path.trim_start_matches('/'));
    let encoded = std::fs::read(&fs_path).map_err(|e| format!("{}: {}", fs_path.display(), e))?;
    let decoded = image::load_from_memory(&encoded).map_err(|e| e.to_string())?;
    let rgba8 = decoded.to_rgba8();
    let (width, height) = (rgba8.width(), rgba8.height());
    Ok((rgba8.into_raw(), width, height))
}
