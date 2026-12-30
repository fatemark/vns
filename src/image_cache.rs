use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

use ggez::graphics::{Image, ImageFormat};
use ggez::{Context, GameResult};
use image::codecs::png::{CompressionType, FilterType as PngFilterType, PngEncoder};
use image::ImageEncoder;

// must match the add_resource_path in play()

const EVICTION_INTERVAL: Duration = Duration::from_secs(1);
const EVICTION_TTL: Duration = Duration::from_secs(20);
// Soft cap on the GPU memory of cached (unpinned) images. A count would mean very different
// budgets for a game of icons and a game of 4K backgrounds (60 of those are ~2 GB).
const MAX_CACHED_BYTES: usize = 640 * 1024 * 1024;
// Upload budget per frame: full-res images cost 4 units, tiny thumbnails cost 1 unit, so an
// entire 8-12 card preview gallery uploads in a single frame without stalling 60 FPS.
const UPLOAD_BUDGET_PER_FRAME: usize = 12;
const WORKER_COUNT: usize = 4;
pub const THUMBNAIL_MAX_WIDTH: u32 = 448;
pub const THUMBNAIL_MAX_HEIGHT: u32 = 252;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WorkKind {
    Full,
    Thumbnail,
}

struct WorkItem {
    cache_key: String,
    asset_path: String,
    kind: WorkKind,
}

#[derive(Default)]
struct WorkQueue {
    high: VecDeque<WorkItem>,
    low: VecDeque<WorkItem>,
    stopped: bool,
}

pub struct ImageCache {
    cache: HashMap<String, CachedImage>,
    in_flight: HashSet<String>,
    work_queue: Arc<(Mutex<WorkQueue>, Condvar)>,
    result_rx: Receiver<LoadResult>,
    workers: Vec<JoinHandle<()>>,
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
    // Tiny room/map preview thumbnails stay warm across the 20s room-idle TTL so opening the
    // Locations drawer after standing in a room or reading a scene never re-loads from disk.
    keep_warm: bool,
}

impl CachedImage {
    // RGBA8 texture size.
    fn bytes(&self) -> usize {
        self.image.width() as usize * self.image.height() as usize * 4
    }
}

struct LoadResult {
    cache_key: String,
    kind: WorkKind,
    // RGBA8 bytes + dimensions, or an error message
    result: Result<(Vec<u8>, u32, u32), String>,
}

impl Default for ImageCache {
    fn default() -> Self {
        Self::new()
    }
}

pub fn thumbnail_cache_key(path: &str) -> String {
    format!("thumb:{}", path)
}

impl ImageCache {
    pub fn new() -> Self {
        let (result_tx, result_rx) = mpsc::channel::<LoadResult>();
        let work_queue = Arc::new((Mutex::new(WorkQueue::default()), Condvar::new()));
        let mut workers = Vec::with_capacity(WORKER_COUNT);

        for _ in 0..WORKER_COUNT {
            let shared = Arc::clone(&work_queue);
            let tx = result_tx.clone();
            workers.push(thread::spawn(move || loop {
                let item = {
                    let (lock, cvar) = &*shared;
                    let mut q = lock.lock().unwrap();
                    loop {
                        if q.stopped {
                            return;
                        }
                        if let Some(item) = q.high.pop_front().or_else(|| q.low.pop_front()) {
                            break item;
                        }
                        q = cvar.wait(q).unwrap();
                    }
                };

                let result = match item.kind {
                    WorkKind::Full => load_and_decode(&item.asset_path),
                    WorkKind::Thumbnail => load_or_build_thumbnail(&item.asset_path),
                };
                if tx
                    .send(LoadResult {
                        cache_key: item.cache_key,
                        kind: item.kind,
                        result,
                    })
                    .is_err()
                {
                    return;
                }
            }));
        }

        ImageCache {
            cache: HashMap::new(),
            in_flight: HashSet::new(),
            work_queue,
            result_rx,
            workers,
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
            self.insert(path, image, false, false);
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
            self.insert(path, image, false, false);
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

    fn enqueue(&mut self, item: WorkItem, high_priority: bool) {
        if self.cache.contains_key(&item.cache_key) || self.in_flight.contains(&item.cache_key) {
            return;
        }
        let (lock, cvar) = &*self.work_queue;
        let mut q = lock.lock().unwrap();
        if q.stopped {
            return;
        }
        self.in_flight.insert(item.cache_key.clone());
        if high_priority {
            q.high.push_back(item);
        } else {
            q.low.push_back(item);
        }
        cvar.notify_one();
    }

    // fire-and-forget prefetch: file read + decode happen on the worker pool
    pub fn request(&mut self, path: &str) {
        self.enqueue(
            WorkItem {
                cache_key: path.to_string(),
                asset_path: path.to_string(),
                kind: WorkKind::Full,
            },
            true,
        );
    }

    // High-priority prefetch of a tiny 448x252 thumbnail (persisted on disk for instant reloads).
    pub fn request_thumbnail(&mut self, path: &str) {
        self.enqueue(
            WorkItem {
                cache_key: thumbnail_cache_key(path),
                asset_path: path.to_string(),
                kind: WorkKind::Thumbnail,
            },
            true,
        );
    }

    // Background warmup prefetch of a tiny thumbnail (yields to high-priority room requests).
    pub fn request_thumbnail_low(&mut self, path: &str) {
        self.enqueue(
            WorkItem {
                cache_key: thumbnail_cache_key(path),
                asset_path: path.to_string(),
                kind: WorkKind::Thumbnail,
            },
            false,
        );
    }

    // Non-blocking thumbnail lookup for UI cards: returns the cached tiny thumbnail immediately,
    // or queues a high-priority worker build and returns any already-cached full-res image in the
    // meantime so the main rendering thread NEVER stalls on disk I/O or WebP decoding.
    pub fn peek_or_request_thumbnail(&mut self, path: &str) -> Option<&Image> {
        let tkey = thumbnail_cache_key(path);
        if self.cache.contains_key(&tkey) {
            let draw_id = self.draw_id;
            let entry = self.cache.get_mut(&tkey)?;
            entry.last_used = Instant::now();
            entry.last_draw_id = draw_id;
            return Some(&entry.image);
        }
        self.request_thumbnail(path);
        self.peek(path)
    }

    // Scan all location backgrounds and overworld maps at startup and warm their tiny thumbnails
    // in the background so every preview drawer in the game opens instantaneously.
    pub fn warm_all_location_thumbnails(&mut self) {
        if let Some(bg) = crate::game_config::get()
            .world_rules
            .overworld_settings
            .get("background")
            .and_then(|v| v.as_str())
        {
            self.request_thumbnail_low(bg);
        }
        let locations_root = crate::paths::game_path("locations");
        let Ok(buildings) = std::fs::read_dir(&locations_root) else {
            return;
        };
        for bldg_entry in buildings.flatten() {
            if !bldg_entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let Ok(rooms) = std::fs::read_dir(bldg_entry.path()) else {
                continue;
            };
            for room_entry in rooms.flatten() {
                if !room_entry.file_type().is_ok_and(|t| t.is_dir()) {
                    continue;
                }
                let Ok(files) = std::fs::read_dir(room_entry.path()) else {
                    continue;
                };
                for file_entry in files.flatten() {
                    if !file_entry.file_type().is_ok_and(|t| t.is_file()) {
                        continue;
                    }
                    let path = file_entry.path();
                    let is_art = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "webp" | "png" | "jpg" | "jpeg"));
                    if is_art {
                        if let Some(runtime) = crate::paths::runtime_path(&path) {
                            self.request_thumbnail_low(&runtime);
                        }
                    }
                }
            }
        }
    }

    // load an image and protect it from eviction (startup UI images)
    pub fn pin(&mut self, ctx: &Context, path: &str) -> GameResult {
        let image = Image::from_path(ctx, path)?;
        self.insert(path, image, true, true);
        Ok(())
    }

    // call once per frame from the update loop: uploads finished loads and runs eviction.
    // Returns true if any new texture was uploaded so callers can mark the frame dirty.
    pub fn update(&mut self, ctx: &mut Context) -> bool {
        let mut budget_used = 0usize;
        let mut uploaded_any = false;
        while budget_used < UPLOAD_BUDGET_PER_FRAME {
            match self.result_rx.try_recv() {
                Ok(loaded) => {
                    self.in_flight.remove(&loaded.cache_key);
                    let cost = match loaded.kind {
                        WorkKind::Thumbnail => 1,
                        WorkKind::Full => 4,
                    };
                    budget_used += cost;
                    match loaded.result {
                        // a sync fallback may have already inserted it; keep the existing entry
                        Ok((pixels, width, height))
                            if !self.cache.contains_key(&loaded.cache_key) =>
                        {
                            let image = Image::from_pixels(
                                ctx,
                                &pixels,
                                ImageFormat::Rgba8UnormSrgb,
                                width,
                                height,
                            );
                            let keep_warm = loaded.kind == WorkKind::Thumbnail;
                            self.insert(&loaded.cache_key, image, false, keep_warm);
                            uploaded_any = true;
                        }
                        Ok(_) => {}
                        Err(err) => {
                            log::warn!("image worker failed to load {}: {}", loaded.cache_key, err);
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
        uploaded_any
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
                || entry.keep_warm
                || entry.last_draw_id == draw_id
                || entry.last_used.elapsed() < EVICTION_TTL
        });

        // Soft cap: drop the least recently used unpinned entries (preferring full-res entries
        // before warm thumbnails, and never one drawn in the latest frame) until within budget.
        let mut cached_bytes: usize = self.cache.values().map(CachedImage::bytes).sum();
        if cached_bytes > MAX_CACHED_BYTES {
            let mut candidates: Vec<(String, bool, Instant, usize)> = self
                .cache
                .iter()
                .filter(|(_, e)| !e.pinned && e.last_draw_id != draw_id)
                .map(|(path, e)| (path.clone(), e.keep_warm, e.last_used, e.bytes()))
                .collect();
            candidates.sort_by_key(|(_, keep_warm, last_used, _)| (*keep_warm, *last_used));
            for (path, _, _, bytes) in candidates {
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

    fn insert(&mut self, path: &str, image: Image, pinned: bool, keep_warm: bool) {
        self.cache.insert(
            path.to_string(),
            CachedImage {
                image,
                last_used: Instant::now(),
                last_draw_id: self.draw_id,
                pinned,
                keep_warm,
            },
        );
    }
}

impl Drop for ImageCache {
    fn drop(&mut self) {
        {
            let (lock, cvar) = &*self.work_queue;
            let mut q = lock.lock().unwrap();
            q.stopped = true;
            q.high.clear();
            q.low.clear();
            cvar.notify_all();
        }
        for worker in self.workers.drain(..) {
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

fn thumbnail_relative_png_path(asset_path: &str) -> PathBuf {
    let stripped = crate::paths::strip_root_prefix(asset_path);
    let mut rel = PathBuf::from(stripped);
    rel.set_extension("png");
    rel
}

fn candidate_thumbnail_paths(asset_path: &str) -> (PathBuf, PathBuf) {
    let rel = thumbnail_relative_png_path(asset_path);
    let game_thumb = crate::paths::game_path("thumbnails").join(&rel);
    let user_thumb = crate::paths::user_path("thumbnails").join(&rel);
    (game_thumb, user_thumb)
}

fn is_thumbnail_fresh(thumb_path: &Path, source_mtime: Option<SystemTime>) -> bool {
    let Ok(meta) = std::fs::metadata(thumb_path) else {
        return false;
    };
    if !meta.is_file() || meta.len() == 0 {
        return false;
    }
    match (meta.modified().ok(), source_mtime) {
        (Some(t_mod), Some(s_mod)) => t_mod >= s_mod,
        (Some(_), None) => true,
        _ => false,
    }
}

fn downscale_rgba_thumbnail(
    decoded: image::DynamicImage,
    max_w: u32,
    max_h: u32,
) -> image::RgbaImage {
    let rgba = decoded.to_rgba8();
    let (w, h) = (rgba.width().max(1), rgba.height().max(1));
    if w <= max_w && h <= max_h {
        return rgba;
    }
    let scale = (max_w as f32 / w as f32).min(max_h as f32 / h as f32);
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    image::imageops::resize(&rgba, nw, nh, image::imageops::FilterType::Triangle)
}

fn write_thumbnail_atomic(dest: &Path, png_bytes: &[u8]) -> Result<(), std::io::Error> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let unique = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = dest.with_extension(format!("png.tmp.{}.{}", std::process::id(), unique));
    std::fs::write(&tmp, png_bytes)?;
    if let Err(err) = std::fs::rename(&tmp, dest) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

// Loads a tiny pre-scaled 448x252 PNG thumbnail from disk if fresh; otherwise decodes the source
// image, downscales it once, persists the tiny PNG automatically to `resources/thumbnails/` (or
// user_dir/thumbnails/ when the game root is read-only or `resources_example`), and returns the
// tiny RGBA buffer.
fn load_or_build_thumbnail(path: &str) -> Result<(Vec<u8>, u32, u32), String> {
    let source_fs = crate::paths::game_path(path);
    let source_mtime = std::fs::metadata(&source_fs)
        .ok()
        .and_then(|m| m.modified().ok());
    let (game_thumb, user_thumb) = candidate_thumbnail_paths(path);

    for candidate in [&game_thumb, &user_thumb] {
        if is_thumbnail_fresh(candidate, source_mtime) {
            if let Ok(bytes) = std::fs::read(candidate) {
                if let Ok(decoded) = image::load_from_memory(&bytes) {
                    let rgba = decoded.to_rgba8();
                    let (w, h) = (rgba.width(), rgba.height());
                    return Ok((rgba.into_raw(), w, h));
                }
            }
        }
    }

    let encoded =
        std::fs::read(&source_fs).map_err(|e| format!("{}: {}", source_fs.display(), e))?;
    let decoded = image::load_from_memory(&encoded).map_err(|e| e.to_string())?;
    let thumb = downscale_rgba_thumbnail(decoded, THUMBNAIL_MAX_WIDTH, THUMBNAIL_MAX_HEIGHT);
    let (w, h) = (thumb.width(), thumb.height());

    let mut png_bytes = Vec::new();
    let encoder =
        PngEncoder::new_with_quality(&mut png_bytes, CompressionType::Fast, PngFilterType::Sub);
    if encoder
        .write_image(thumb.as_raw(), w, h, image::ColorType::Rgba8)
        .is_ok()
    {
        let prefer_game_dir = !cfg!(test)
            && crate::paths::game_root()
                .file_name()
                .and_then(|n| n.to_str())
                != Some("resources_example");
        let saved_in_game = prefer_game_dir && write_thumbnail_atomic(&game_thumb, &png_bytes).is_ok();
        if !saved_in_game {
            let _ = write_thumbnail_atomic(&user_thumb, &png_bytes);
        }
    }

    Ok((thumb.into_raw(), w, h))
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

    #[test]
    fn thumbnail_downscale_caps_dimensions_and_preserves_aspect_ratio() {
        let big = image::DynamicImage::ImageRgba8(image::RgbaImage::new(1920, 1080));
        let thumb = super::downscale_rgba_thumbnail(
            big,
            super::THUMBNAIL_MAX_WIDTH,
            super::THUMBNAIL_MAX_HEIGHT,
        );
        assert_eq!(thumb.width(), 448);
        assert_eq!(thumb.height(), 252);

        let already_tiny = image::DynamicImage::ImageRgba8(image::RgbaImage::new(200, 100));
        let kept = super::downscale_rgba_thumbnail(
            already_tiny,
            super::THUMBNAIL_MAX_WIDTH,
            super::THUMBNAIL_MAX_HEIGHT,
        );
        assert_eq!(kept.width(), 200);
        assert_eq!(kept.height(), 100);
    }

    #[test]
    fn thumbnail_relative_path_normalizes_extensions_to_png() {
        assert_eq!(
            super::thumbnail_relative_png_path("/locations/cottage/den/default.webp"),
            std::path::PathBuf::from("locations/cottage/den/default.png")
        );
    }
}
