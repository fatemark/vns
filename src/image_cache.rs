use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ggez::graphics::{Image, ImageFormat};
use ggez::{Context, GameResult};

// must match the add_resource_path in play()

const EVICTION_INTERVAL: Duration = Duration::from_secs(1);
const EVICTION_TTL: Duration = Duration::from_secs(20);
// Soft cap on the GPU memory of cached (unpinned) images. A count would mean very different
// budgets for a game of icons and a game of 4K backgrounds (60 of those are ~2 GB).
const MAX_CACHED_BYTES: usize = 640 * 1024 * 1024;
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

impl CachedImage {
    // RGBA8 texture size.
    fn bytes(&self) -> usize {
        self.image.width() as usize * self.image.height() as usize * 4
    }
}

struct LoadResult {
    path: String,
    // RGBA8 bytes + dimensions, or an error message
    result: Result<(Vec<u8>, u32, u32), String>,
}

impl Default for ImageCache {
    fn default() -> Self {
        Self::new()
    }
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

    // Synchronous load used on cache misses. Paths that need an alpha mask are decoded by us
    // (byte-identical to Image::from_path, see load_and_decode) so the mask gets built even
    // when the image never went through the worker; everything else stays on the ggez path.
    pub(crate) fn load_sync(ctx: &Context, path: &str) -> GameResult<Image> {
        if wants_alpha_mask(path) {
            if let Ok((pixels, width, height)) = load_and_decode(path) {
                return Ok(Image::from_pixels(
                    ctx,
                    &pixels,
                    ImageFormat::Rgba8UnormSrgb,
                    width,
                    height,
                ));
            }
        }
        Image::from_path(ctx, path)
    }

    // check if image is in cache, if not, add it (synchronous fallback on miss)
    pub fn get<'a>(&'a mut self, ctx: &Context, path: &str) -> GameResult<&'a Image> {
        if !self.cache.contains_key(path) {
            let image = Self::load_sync(ctx, path)?;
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
            let image = Self::load_sync(ctx, path).ok()?;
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
                            log::warn!("image worker failed to load {}: {}", loaded.path, err);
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

        // Soft cap: drop the least recently used unpinned entries (never one drawn in the latest
        // frame) until the cache fits its memory budget.
        let mut cached_bytes: usize = self.cache.values().map(CachedImage::bytes).sum();
        if cached_bytes > MAX_CACHED_BYTES {
            let mut candidates: Vec<(String, Instant, usize)> = self
                .cache
                .iter()
                .filter(|(_, e)| !e.pinned && e.last_draw_id != draw_id)
                .map(|(path, e)| (path.clone(), e.last_used, e.bytes()))
                .collect();
            candidates.sort_by_key(|(_, last_used, _)| *last_used);
            for (path, _, bytes) in candidates {
                if cached_bytes <= MAX_CACHED_BYTES {
                    break;
                }
                self.cache.remove(&path);
                cached_bytes -= bytes;
            }
        }

        let removed = before.saturating_sub(self.cache.len());
        if removed > 0 {
            log::trace!(
                "image cache: evicted {}, {} remaining",
                removed,
                self.cache.len()
            );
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
    let fs_path = crate::paths::game_path(path);
    let encoded = std::fs::read(&fs_path).map_err(|e| format!("{}: {}", fs_path.display(), e))?;
    let decoded = image::load_from_memory(&encoded).map_err(|e| e.to_string())?;
    let rgba8 = decoded.to_rgba8();
    let (width, height) = (rgba8.width(), rgba8.height());
    if wants_alpha_mask(path) {
        store_alpha_mask(path, rgba8.as_raw(), width, height);
    }
    Ok((rgba8.into_raw(), width, height))
}

// ---- alpha masks: pixel-accurate hit shapes for art with transparent backgrounds ----
//
// Characters and gateway hover overlays get a mask built from the decoded RGBA, on whatever
// thread decodes the file. Masks live in a global registry keyed by resource path because the
// input handlers that hit-test (world mouse events) have no ImageCache access. They are never
// evicted: at 1 bit per 4x4 pixel block a mask is 1/512 the size of its RGBA image.

const ALPHA_MASK_THRESHOLD: u8 = 24; // ~10% alpha: ignores antialiased fringes, faint shadows
const ALPHA_MASK_DOWNSCALE: u32 = 4; // block size in pixels; a block is opaque if any pixel is

static ALPHA_MASKS: LazyLock<Mutex<HashMap<String, Arc<AlphaMask>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub struct AlphaMask {
    grid_width: u32,
    grid_height: u32,
    width: u32,
    height: u32,
    bits: Vec<u64>,
    // An opaque point near the shape's centroid, in full-resolution pixel coords. Synthesized
    // dev-api clicks land here; a bounding-box center may sit on transparent background.
    anchor: (f32, f32),
}

impl AlphaMask {
    // Image dimensions in full-resolution pixels.
    pub fn size(&self) -> (f32, f32) {
        (self.width as f32, self.height as f32)
    }

    pub fn anchor(&self) -> (f32, f32) {
        self.anchor
    }

    // x/y in full-resolution image pixel coords; out-of-bounds points are transparent.
    pub fn opaque_at(&self, x: f32, y: f32) -> bool {
        if x < 0.0 || y < 0.0 {
            return false;
        }
        let gx = x as u32 / ALPHA_MASK_DOWNSCALE;
        let gy = y as u32 / ALPHA_MASK_DOWNSCALE;
        if gx >= self.grid_width || gy >= self.grid_height {
            return false;
        }
        let idx = (gy * self.grid_width + gx) as usize;
        self.bits[idx / 64] & (1 << (idx % 64)) != 0
    }

    // None when the image is entirely transparent or entirely opaque: neither shape carries
    // more information than the configured position box, so callers keep the box fallback.
    fn build(rgba: &[u8], width: u32, height: u32) -> Option<AlphaMask> {
        if width == 0 || height == 0 || rgba.len() < (width as usize) * (height as usize) * 4 {
            return None;
        }
        let grid_width = width.div_ceil(ALPHA_MASK_DOWNSCALE);
        let grid_height = height.div_ceil(ALPHA_MASK_DOWNSCALE);
        let mut bits = vec![0u64; ((grid_width * grid_height) as usize).div_ceil(64)];
        for y in 0..height {
            let row = (y as usize) * (width as usize) * 4;
            let gy = y / ALPHA_MASK_DOWNSCALE;
            for x in 0..width {
                if rgba[row + (x as usize) * 4 + 3] >= ALPHA_MASK_THRESHOLD {
                    let idx = (gy * grid_width + x / ALPHA_MASK_DOWNSCALE) as usize;
                    bits[idx / 64] |= 1 << (idx % 64);
                }
            }
        }

        let is_set = |gx: u32, gy: u32| {
            let idx = (gy * grid_width + gx) as usize;
            bits[idx / 64] & (1 << (idx % 64)) != 0
        };
        let mut count: u64 = 0;
        let (mut sum_x, mut sum_y) = (0.0f64, 0.0f64);
        for gy in 0..grid_height {
            for gx in 0..grid_width {
                if is_set(gx, gy) {
                    count += 1;
                    sum_x += gx as f64;
                    sum_y += gy as f64;
                }
            }
        }
        if count == 0 || count == grid_width as u64 * grid_height as u64 {
            return None;
        }

        // Anchor = the opaque block nearest the shape's centroid (the centroid itself can fall
        // on transparent background for ring- or L-shaped art).
        let (cx, cy) = (sum_x / count as f64, sum_y / count as f64);
        let mut best = (f64::MAX, 0u32, 0u32);
        for gy in 0..grid_height {
            for gx in 0..grid_width {
                if is_set(gx, gy) {
                    let d = (gx as f64 - cx).powi(2) + (gy as f64 - cy).powi(2);
                    if d < best.0 {
                        best = (d, gx, gy);
                    }
                }
            }
        }
        let anchor = (
            ((best.1 as f32 + 0.5) * ALPHA_MASK_DOWNSCALE as f32).min(width as f32 - 0.5),
            ((best.2 as f32 + 0.5) * ALPHA_MASK_DOWNSCALE as f32).min(height as f32 - 0.5),
        );

        Some(AlphaMask {
            grid_width,
            grid_height,
            width,
            height,
            bits,
            anchor,
        })
    }
}

pub fn alpha_mask(path: &str) -> Option<Arc<AlphaMask>> {
    ALPHA_MASKS.lock().unwrap().get(path).cloned()
}

fn wants_alpha_mask(path: &str) -> bool {
    path.starts_with("/characters/")
        || path.contains("/gateways/")
        || path.contains("/night_gateways/")
        || path == crate::world::ARROW_GATEWAY_IMAGE_PATH
}

fn store_alpha_mask(path: &str, rgba: &[u8], width: u32, height: u32) {
    // Build outside the lock (large images take a while); racing builds produce identical masks.
    if ALPHA_MASKS.lock().unwrap().contains_key(path) {
        return;
    }
    if let Some(mask) = AlphaMask::build(rgba, width, height) {
        ALPHA_MASKS
            .lock()
            .unwrap()
            .insert(path.to_string(), Arc::new(mask));
    }
}

#[cfg(test)]
mod tests {
    use super::{AlphaMask, ALPHA_MASK_DOWNSCALE};

    // 16x16 RGBA image, opaque only inside the given pixel rect.
    fn image_with_opaque_rect(x0: u32, y0: u32, x1: u32, y1: u32) -> Vec<u8> {
        let mut rgba = vec![0u8; 16 * 16 * 4];
        for y in y0..y1 {
            for x in x0..x1 {
                rgba[(y as usize * 16 + x as usize) * 4 + 3] = 255;
            }
        }
        rgba
    }

    #[test]
    fn mask_hits_only_opaque_pixels() {
        let mask = AlphaMask::build(&image_with_opaque_rect(8, 0, 16, 8), 16, 16).unwrap();
        assert!(mask.opaque_at(12.0, 4.0));
        assert!(!mask.opaque_at(2.0, 12.0));
        assert!(!mask.opaque_at(-1.0, 4.0));
        assert!(!mask.opaque_at(12.0, 400.0));
    }

    #[test]
    fn empty_and_fully_opaque_images_get_no_mask() {
        assert!(AlphaMask::build(&image_with_opaque_rect(0, 0, 0, 0), 16, 16).is_none());
        assert!(AlphaMask::build(&image_with_opaque_rect(0, 0, 16, 16), 16, 16).is_none());
    }

    #[test]
    fn anchor_lands_on_an_opaque_block() {
        let mask = AlphaMask::build(&image_with_opaque_rect(8, 0, 16, 8), 16, 16).unwrap();
        let (ax, ay) = mask.anchor();
        assert!(mask.opaque_at(ax, ay));
        // inside the opaque rect, with at most one block of quantization slack
        let slack = ALPHA_MASK_DOWNSCALE as f32;
        assert!(ax >= 8.0 - slack && ay <= 8.0 + slack);
    }
}
