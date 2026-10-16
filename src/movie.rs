use ggez::{
    audio::SoundData,
    graphics::{self, Canvas, DrawParam, Image},
    Context,
};

use std::rc::Rc;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, OnceLock,
};

use std::thread::{self, JoinHandle};

// Import necessary modules from ffmpeg-next
use ffmpeg_next as ffmpeg;
use ffmpeg_next::ffi::{AVDiscard, AVHWDeviceType};

/// Number of decoded frames a freshly started movie waits for before its playback clock starts.
/// Skipping quickly through dialogue can reach a movie before the decoder has produced anything;
/// starting the clock at that point makes every frame late for the whole playback.
const STARTUP_READY_FRAMES: usize = 4;
/// Safety valve: begin playback anyway if the decoder cannot produce the first frames in time,
/// so a broken or missing file never freezes the game on the start of a movie.
const STARTUP_WAIT_TIMEOUT_SECONDS: f32 = 2.0;
/// If a forward frame request is this many frames past what the decoder last produced, the
/// playhead has fallen behind badly (startup miss, lag spike). The decoder then fast-skips to
/// the request instead of fully decoding and shipping frames that are already in the past.
const FORWARD_CATCH_UP_GAP: usize = 30;

/// Where and how a movie is drawn inside the game's viewport.
///
/// The named layouts preserve the game's existing responsive behavior. `Custom` is intended for
/// reusable UI components and cut-scenes that already know their destination and scale.
#[derive(Clone, Debug, PartialEq)]
pub enum MovieLayout {
    Right,
    Left,
    Fullscreen,
    Phone,
    Custom { dest: [f32; 2], scale: [f32; 2] },
}

/// Backwards-compatible name used by the dialogue and main-state code.
pub type MovieDisplayType = MovieLayout;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovieAudioTrack {
    pub path: String,
    pub looped: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlaybackDirection {
    #[default]
    Forward,
    Reverse,
}

/// What happens after the final frame of a movie sequence.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MovieEndBehavior {
    /// Leave the player finished on the final clip.
    Stop,
    /// Advance through every clip and then start the sequence again.
    Loop,
    /// Play each active clip forwards and backwards continuously.
    #[default]
    PingPong,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MovieTransition {
    None,
    CrossFade { duration_seconds: f32 },
}

impl Default for MovieTransition {
    fn default() -> Self {
        Self::CrossFade {
            duration_seconds: 1.0,
        }
    }
}

/// Reusable playback and rendering configuration for a movie or ordered movie sequence.
#[derive(Clone, Debug, PartialEq)]
pub struct MovieOptions {
    pub layout: MovieLayout,
    pub end_behavior: MovieEndBehavior,
    pub direction: PlaybackDirection,
    pub max_duration_seconds: Option<f32>,
    pub transition: MovieTransition,
}

impl Default for MovieOptions {
    fn default() -> Self {
        Self {
            layout: MovieLayout::Fullscreen,
            end_behavior: MovieEndBehavior::PingPong,
            direction: PlaybackDirection::Forward,
            max_duration_seconds: None,
            transition: MovieTransition::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MovieViewport {
    pub width: f32,
    pub height: f32,
    pub offset_x: f32,
    pub offset_y: f32,
}

impl MovieViewport {
    pub fn new(width: f32, height: f32, offset_x: f32, offset_y: f32) -> Self {
        Self {
            width,
            height,
            offset_x,
            offset_y,
        }
    }
}

/// High-level state for one movie or an ordered sequence of movies.
///
/// Decoding remains in `DecodedVideo`, while this type owns author-facing policy: layout,
/// direction, looping, clip order, cross-fade state, and optional external audio.
#[derive(Clone, Debug)]
pub struct MoviePlayer {
    paths: Vec<String>,
    current_index: usize,
    options: MovieOptions,
    fading_into_index: Option<usize>,
    fading_alpha: f32,
    movie_audio: Option<MovieAudioTrack>,
    finished: bool,
}

/// Backwards-compatible name used by existing dialogue state.
pub type MoviePlaying = MoviePlayer;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MoviePlayerUpdate {
    pub dirty: bool,
    pub finished: bool,
    /// Embedded audio to start at a clip boundary. External movie audio is owned by the caller and
    /// deliberately does not restart for each item in a sequence.
    pub embedded_audio_boundary: Option<(String, bool)>,
}

impl MoviePlayer {
    pub fn new<I, P>(paths: I, options: MovieOptions) -> Result<Self, String>
    where
        I: IntoIterator<Item = P>,
        P: Into<String>,
    {
        let paths: Vec<String> = paths.into_iter().map(Into::into).collect();
        if paths.is_empty() {
            return Err("a movie player requires at least one path".to_string());
        }
        if options
            .max_duration_seconds
            .is_some_and(|seconds| !seconds.is_finite() || seconds <= 0.0)
        {
            return Err("movie max duration must be a positive finite number".to_string());
        }
        if matches!(
            options.transition,
            MovieTransition::CrossFade { duration_seconds }
                if !duration_seconds.is_finite() || duration_seconds <= 0.0
        ) {
            return Err("movie transition duration must be a positive finite number".to_string());
        }

        Ok(Self {
            paths,
            current_index: 0,
            options,
            fading_into_index: None,
            fading_alpha: 0.0,
            movie_audio: None,
            finished: false,
        })
    }

    /// Configuration matching the historical `$movie` behavior.
    pub fn legacy<I, P>(paths: I, ping_pong: bool) -> Self
    where
        I: IntoIterator<Item = P>,
        P: Into<String>,
    {
        let options = MovieOptions {
            end_behavior: if ping_pong {
                MovieEndBehavior::PingPong
            } else {
                MovieEndBehavior::Loop
            },
            ..MovieOptions::default()
        };
        Self::new(paths, options).expect("legacy movie paths must not be empty")
    }

    pub fn paths(&self) -> &[String] {
        &self.paths
    }

    pub fn current_index(&self) -> usize {
        self.current_index
    }

    pub fn current_path(&self) -> &str {
        &self.paths[self.current_index]
    }

    pub fn path(&self, index: usize) -> Option<&str> {
        self.paths.get(index).map(String::as_str)
    }

    pub fn options(&self) -> &MovieOptions {
        &self.options
    }

    pub fn layout(&self) -> &MovieLayout {
        &self.options.layout
    }

    pub fn end_behavior(&self) -> MovieEndBehavior {
        self.options.end_behavior
    }

    pub fn direction(&self) -> PlaybackDirection {
        self.options.direction
    }

    pub fn transition(&self) -> MovieTransition {
        self.options.transition
    }

    pub fn max_duration_seconds(&self) -> Option<f32> {
        self.options.max_duration_seconds
    }

    pub fn uses_ping_pong(&self) -> bool {
        self.options.end_behavior == MovieEndBehavior::PingPong
    }

    pub fn audio(&self) -> Option<&MovieAudioTrack> {
        self.movie_audio.as_ref()
    }

    pub fn set_audio(&mut self, audio: Option<MovieAudioTrack>) {
        self.movie_audio = audio;
    }

    pub fn set_layout(&mut self, layout: MovieLayout) {
        self.options.layout = layout;
    }

    pub fn set_end_behavior(&mut self, behavior: MovieEndBehavior) {
        self.options.end_behavior = behavior;
    }

    pub fn set_max_duration_seconds(&mut self, seconds: Option<f32>) {
        self.options.max_duration_seconds = seconds;
    }

    pub fn restart(&mut self) {
        self.current_index = 0;
        self.fading_into_index = None;
        self.fading_alpha = 0.0;
        self.finished = false;
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Index to start after the active clip ends. Ping-pong is handled inside the clip decoder.
    pub fn next_index(&self) -> Option<usize> {
        if self.current_index + 1 < self.paths.len() {
            Some(self.current_index + 1)
        } else if self.options.end_behavior == MovieEndBehavior::Loop {
            Some(0)
        } else {
            None
        }
    }

    pub fn advance_to(&mut self, index: usize) {
        assert!(index < self.paths.len(), "movie index out of bounds");
        self.current_index = index;
        self.finished = false;
    }

    pub fn finish(&mut self) {
        self.finished = true;
        self.fading_into_index = None;
        self.fading_alpha = 0.0;
    }

    pub fn fading_into_index(&self) -> Option<usize> {
        self.fading_into_index
    }

    pub fn fading_alpha(&self) -> f32 {
        self.fading_alpha
    }

    pub fn begin_transition(&mut self, index: usize) {
        if self.options.transition != MovieTransition::None && index != self.current_index {
            self.fading_into_index = Some(index);
            self.fading_alpha = 0.0;
        }
    }

    pub fn update_transition(&mut self, delta_seconds: f32) {
        if self.fading_into_index.is_none() {
            return;
        }
        let duration = match self.options.transition {
            MovieTransition::None => return,
            MovieTransition::CrossFade { duration_seconds } => duration_seconds,
        };
        self.fading_alpha += delta_seconds.max(0.0) / duration;
    }

    pub fn complete_transition(&mut self) -> Option<usize> {
        let index = self.fading_into_index.take()?;
        self.current_index = index;
        self.fading_alpha = 0.0;
        Some(index)
    }

    pub fn cancel_transition(&mut self) -> Option<usize> {
        let index = self.fading_into_index.take();
        self.fading_alpha = 0.0;
        index
    }

    /// Start this sequence from its first clip using the configured direction and playback policy.
    pub fn start(&mut self, decoded: &mut std::collections::HashMap<String, DecodedVideo>) -> bool {
        self.restart();
        let Some(video) = decoded.get_mut(self.current_path()) else {
            return false;
        };
        video.configure(&self.options);
        video.play(self.options.direction);
        true
    }

    /// Stop and rewind the active clip while retaining the sequence configuration for reuse.
    pub fn stop(&mut self, decoded: &mut std::collections::HashMap<String, DecodedVideo>) {
        if let Some(video) = decoded.get_mut(self.current_path()) {
            video.restart();
        }
        self.finish();
    }

    /// Update decoding, ordered playback, looping, reverse playback, and cross-fades.
    pub fn update(
        &mut self,
        ctx: &mut Context,
        decoded: &mut std::collections::HashMap<String, DecodedVideo>,
    ) -> MoviePlayerUpdate {
        if self.finished {
            return MoviePlayerUpdate {
                finished: true,
                ..MoviePlayerUpdate::default()
            };
        }

        let movie_path = self.current_path().to_string();
        let Some(frame_result) = decoded.get_mut(&movie_path).map(|video| {
            video.update_texture_cache(ctx);
            video.update()
        }) else {
            return MoviePlayerUpdate::default();
        };

        let mut result = MoviePlayerUpdate {
            dirty: frame_result.dirty,
            ..MoviePlayerUpdate::default()
        };
        let next_index = self.next_index();

        if let Some(fading_index) = self.fading_into_index {
            self.update_transition(ctx.time.delta().as_secs_f32());
            let fading_path = self.path(fading_index).unwrap().to_string();
            if let Some(fading_video) = decoded.get_mut(&fading_path) {
                fading_video.update_texture_cache(ctx);
                fading_video.update();
            }
        }

        if frame_result.end_video {
            if let Some(next) = next_index {
                if self.fading_into_index == Some(next) {
                    // The next clip was already started when its cross-fade began.
                    self.complete_transition();
                } else if next == self.current_index {
                    // Single-clip loop: update_frame already wrapped the playhead and clock, and
                    // the decoder already rewound via its deferred wrap request. Restarting the
                    // clip here would re-seek the decoder and stall the seamless wrap, so only
                    // the embedded audio follows the loop boundary.
                    result.embedded_audio_boundary = self.embedded_audio_boundary(next);
                } else {
                    self.advance_to(next);
                    if let Some(next_video) = decoded.get_mut(self.current_path()) {
                        next_video.configure(&self.options);
                        next_video.play(self.options.direction);
                    }
                    result.embedded_audio_boundary = self.embedded_audio_boundary(next);
                }
            } else {
                self.finish();
                result.finished = true;
            }
        }

        if let Some(transition_window) = frame_result.pre_end_video_transition {
            if transition_window {
                if let Some(next) = next_index {
                    if next != self.current_index
                        && self.fading_into_index != Some(next)
                        && self.options.transition != MovieTransition::None
                    {
                        if let Some(next_video) = decoded.get_mut(self.path(next).unwrap()) {
                            next_video.configure(&self.options);
                            next_video.play(self.options.direction);
                        }
                        result.embedded_audio_boundary = self.embedded_audio_boundary(next);
                        self.begin_transition(next);
                    }
                }
            } else if let Some(fade_target) = self.fading_into_index {
                // Reset the movie we were fading into, not the currently active movie.
                if fade_target != self.current_index {
                    if let Some(cancel_video) = decoded.get_mut(self.path(fade_target).unwrap()) {
                        cancel_video.restart();
                    }
                }
                self.cancel_transition();
            }
        }

        result
    }

    pub fn embedded_audio_boundary(&self, index: usize) -> Option<(String, bool)> {
        if self.movie_audio.is_some() {
            None
        } else {
            self.path(index)
                .map(|path| (path.to_string(), self.uses_ping_pong()))
        }
    }

    /// Draw the active frame and any cross-fading frame from a shared decoder cache.
    pub fn draw(
        &self,
        canvas: &mut Canvas,
        decoded: &std::collections::HashMap<String, DecodedVideo>,
        viewport: MovieViewport,
    ) -> bool {
        let Some(video) = decoded.get(self.current_path()) else {
            return false;
        };
        let Some(frame) = video.current_frame() else {
            return false;
        };

        let (dest, scale) = movie_transform(
            frame.width() as f32,
            frame.height() as f32,
            viewport,
            self.layout(),
        );
        canvas.draw(frame, DrawParam::new().dest(dest).scale(scale));

        if let Some(index) = self.fading_into_index {
            if let Some(fading_frame) = self
                .path(index)
                .and_then(|path| decoded.get(path))
                .and_then(DecodedVideo::current_frame)
            {
                let (dest, scale) = movie_transform(
                    fading_frame.width() as f32,
                    fading_frame.height() as f32,
                    viewport,
                    self.layout(),
                );
                canvas.draw(
                    fading_frame,
                    DrawParam::new().dest(dest).scale(scale).color([
                        1.0,
                        1.0,
                        1.0,
                        self.fading_alpha.clamp(0.0, 1.0),
                    ]),
                );
            }
        }

        true
    }
}

pub fn movie_transform(
    frame_width: f32,
    frame_height: f32,
    viewport: MovieViewport,
    layout: &MovieLayout,
) -> ([f32; 2], [f32; 2]) {
    if let MovieLayout::Custom { dest, scale } = layout {
        return (*dest, *scale);
    }

    let frame_width = frame_width.max(1.0);
    let frame_height = frame_height.max(1.0);
    let uniform_scale = match layout {
        MovieLayout::Fullscreen => {
            (viewport.width / frame_width).max(viewport.height / frame_height)
        }
        MovieLayout::Phone => {
            ((viewport.width * 0.8) / frame_width).min((viewport.height * 0.8) / frame_height)
        }
        MovieLayout::Right | MovieLayout::Left => viewport.height / frame_height,
        MovieLayout::Custom { .. } => unreachable!(),
    };

    let scaled_width = frame_width * uniform_scale;
    let scaled_height = frame_height * uniform_scale;
    let dest_y = viewport.offset_y + (viewport.height - scaled_height) / 2.0;
    let dest_x = match layout {
        MovieLayout::Right => viewport.offset_x + viewport.width - scaled_width,
        MovieLayout::Left => viewport.offset_x,
        MovieLayout::Fullscreen | MovieLayout::Phone => {
            viewport.offset_x + (viewport.width - scaled_width) / 2.0
        }
        MovieLayout::Custom { .. } => unreachable!(),
    };

    ([dest_x, dest_y], [uniform_scale, uniform_scale])
}

struct RawFrame {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

pub enum EmbeddedAudioStatus {
    Loading,
    Ready(Option<SoundData>),
}

enum EmbeddedAudioState {
    Loading(mpsc::Receiver<Result<Option<SoundData>, String>>),
    Ready(Option<SoundData>),
}

struct AudioDecodeJob {
    path: String,
    max_limit: Option<f32>,
    result_sender: mpsc::Sender<Result<Option<SoundData>, String>>,
}

fn audio_decode_sender() -> &'static mpsc::Sender<AudioDecodeJob> {
    static AUDIO_DECODE_SENDER: OnceLock<mpsc::Sender<AudioDecodeJob>> = OnceLock::new();

    AUDIO_DECODE_SENDER.get_or_init(|| {
        let (job_sender, job_receiver) = mpsc::channel::<AudioDecodeJob>();
        thread::Builder::new()
            .name("movie-audio-decoder".to_string())
            .spawn(move || {
                while let Ok(job) = job_receiver.recv() {
                    let result = decode_embedded_audio(&job.path, job.max_limit).map_err(|error| {
                        format!(
                            "could not decode embedded audio from '{}': {}",
                            job.path, error
                        )
                    });
                    let _ = job.result_sender.send(result);
                }
            })
            .expect("failed to start movie audio decoder thread");
        job_sender
    })
}

fn start_embedded_audio_decode(path: String, max_limit: Option<f32>) -> EmbeddedAudioState {
    let (result_sender, result_receiver) = mpsc::channel();
    let job = AudioDecodeJob {
        path,
        max_limit,
        result_sender,
    };

    if audio_decode_sender().send(job).is_err() {
        log::warn!("movie audio decoder thread is unavailable");
        EmbeddedAudioState::Ready(None)
    } else {
        EmbeddedAudioState::Loading(result_receiver)
    }
}

pub struct DecodedVideo {
    /// Frames that have been converted to `ggez::Image` and are ready for display.
    pub frames: std::collections::HashMap<usize, Image>,

    pub requested_frames: std::collections::HashSet<usize>,
    /// Decoder manager reference
    decoder_manager: Rc<VideoDecoderManager>,
    /// Current frame index being displayed.
    pub current_frame_index: usize,
    /// The target time for one frame (e.g., 1.0 / 30.0 for 30 FPS).
    pub frame_duration: f32,
    /// Frame interpolation factor (0.0 = previous frame, 1.0 = current frame)
    pub interpolation_factor: f32,
    /// Start time of video playback
    pub start_time: std::time::Instant,
    /// Total number of frames (can be an estimate).
    pub total_frames: usize,
    /// The frame index at which to start a fade-out transition.
    pub index_to_start_fading: usize,
    /// Maximum number of frames to keep in memory
    pub frame_cache_size: usize,
    pub reverse_frame_cache_size: usize,

    pub double_loop: bool,
    pub all_frames_loaded: bool,
    pub is_currently_reversing: bool,

    /// True between start_movie() and the moment the first frames are decoded; the playback
    /// clock is held at zero while set so the movie never starts already behind the decoder.
    pub waiting_to_start: bool,

    pub total_duration_in_frames: usize,
    pub actual_fps: f32,

    /// True once the decoder has reported the container's real frame count at end of stream.
    /// Until then `total_frames` is a duration-based estimate and must not act as a wrap or
    /// reverse boundary: an undershooting estimate would cut the tail of every loop.
    end_confirmed: bool,
    /// The authored `$limit` in seconds, kept so the exact count can reapply it.
    playback_limit_seconds: Option<f32>,

    /// The asynchronously extracted forward-only audio track. This is deliberately separate from
    /// the frame decoder so reverse video playback never reverses or seeks the audio.
    embedded_audio: EmbeddedAudioState,

    /// GPU textures recycled from evicted frames. Uploading new frame pixels into an existing
    /// texture avoids allocating a fresh ~14MB wgpu texture for every decoded frame.
    texture_pool: Vec<Image>,
}
pub struct UpdateVideoResult {
    pub dirty: bool,
    pub end_video: bool,
    pub pre_end_video_transition: Option<bool>,
}

enum DecoderCommand {
    LoadVideo(String),   // Load a specific video file
    RequestFrame(usize), // Request a specific frame to be decoded
    SeekToStart,
    SetForward,
    StartReverse,
    Stop, // Stop the decoder thread
    ClearRequests,
}

enum PlaybackMode {
    Forward,
    Reverse,
}

// Response from the decoder thread
struct DecoderResponse {
    frame_index: usize,
    frame: RawFrame,
}

/// RGBA converter bound to one input format. Rebuilt whenever the decoder starts producing
/// frames in a different format (e.g. hardware NV12/P010 downloads vs. software planar YUV).
struct ScalerState {
    input_format: ffmpeg::format::Pixel,
    input_width: u32,
    input_height: u32,
    context: ffmpeg::software::scaling::Context,
}

// Hardware decoder backends to try for the current platform, in preference order. The FFI enum
// values exist in the bindings on every platform; only runtime availability differs.
// - Windows: D3D11VA is available on every machine that can run the game's renderer (wgpu needs
//   D3D11-era hardware or newer), so the legacy DXVA2 backend is deliberately not a fallback.
// - Linux: VAAPI covers Intel and AMD (Mesa); VDPAU catches NVIDIA's proprietary driver where
//   no VAAPI shim is installed.
#[cfg(target_os = "macos")]
const HW_DEVICE_CANDIDATES: &[AVHWDeviceType] =
    &[AVHWDeviceType::AV_HWDEVICE_TYPE_VIDEOTOOLBOX];
#[cfg(target_os = "windows")]
const HW_DEVICE_CANDIDATES: &[AVHWDeviceType] = &[AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA];
#[cfg(target_os = "linux")]
const HW_DEVICE_CANDIDATES: &[AVHWDeviceType] = &[
    AVHWDeviceType::AV_HWDEVICE_TYPE_VAAPI,
    AVHWDeviceType::AV_HWDEVICE_TYPE_VDPAU,
];
#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
const HW_DEVICE_CANDIDATES: &[AVHWDeviceType] = &[];

/// Backend name for a hardware surface pixel format, or None for software formats. Doubles as
/// the "does this frame live in GPU memory" test that decides whether a download is needed
/// before color conversion, so it must list exactly the formats the candidate devices produce.
fn hw_backend_label(format: ffmpeg::format::Pixel) -> Option<&'static str> {
    match format {
        ffmpeg::format::Pixel::VIDEOTOOLBOX => Some("VideoToolbox"),
        ffmpeg::format::Pixel::D3D11 => Some("D3D11VA"),
        ffmpeg::format::Pixel::VAAPI => Some("VAAPI"),
        ffmpeg::format::Pixel::VDPAU => Some("VDPAU"),
        _ => None,
    }
}

/// Attach the platform's hardware video decoder (VideoToolbox on macOS, D3D11VA on Windows,
/// VAAPI or VDPAU on Linux) to a not-yet-opened codec context. Returns whether a device was
/// attached. Even when attached, format negotiation can still fall back to software decoding
/// for streams the hardware cannot handle, so playback never breaks.
fn try_attach_hw_decoder(
    codec_context: &mut ffmpeg::codec::context::Context,
    codec_id: ffmpeg::codec::Id,
) -> bool {
    use ffmpeg::ffi::{
        av_buffer_ref, av_buffer_unref, av_hwdevice_ctx_create, avcodec_get_hw_config,
        AVBufferRef, AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX,
    };

    if std::env::var_os("GAME_DISABLE_HW_DECODE").is_some() {
        return false;
    }
    let Some(codec) = ffmpeg::codec::decoder::find(codec_id) else {
        return false;
    };
    for &device_type in HW_DEVICE_CANDIDATES {
        unsafe {
            let mut supported = false;
            let mut index = 0;
            loop {
                let config = avcodec_get_hw_config(codec.as_ptr(), index);
                if config.is_null() {
                    break;
                }
                if (*config).device_type == device_type
                    && (*config).methods & AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX as i32 != 0
                {
                    supported = true;
                    break;
                }
                index += 1;
            }
            if !supported {
                continue;
            }

            // Creation fails harmlessly where the backend has no usable device (e.g. VAAPI
            // without a DRM render node); the next candidate or software decoding takes over.
            let mut device: *mut AVBufferRef = std::ptr::null_mut();
            if av_hwdevice_ctx_create(
                &mut device,
                device_type,
                std::ptr::null(),
                std::ptr::null_mut(),
                0,
            ) < 0
            {
                continue;
            }
            let raw = codec_context.as_mut_ptr();
            (*raw).hw_device_ctx = av_buffer_ref(device);
            av_buffer_unref(&mut device);
            (*raw).get_format = Some(pick_hw_format);
        }
        return true;
    }
    false
}

/// avcodec format negotiation callback: prefer the attached device's hardware surface format,
/// otherwise fall back to the first software format so unsupported streams keep decoding on
/// the CPU. When hardware initialization fails, avcodec calls this again without the hardware
/// entry.
unsafe extern "C" fn pick_hw_format(
    _context: *mut ffmpeg::ffi::AVCodecContext,
    mut formats: *const ffmpeg::ffi::AVPixelFormat,
) -> ffmpeg::ffi::AVPixelFormat {
    use ffmpeg::ffi::{av_pix_fmt_desc_get, AVPixelFormat, AV_PIX_FMT_FLAG_HWACCEL};

    let mut fallback = AVPixelFormat::AV_PIX_FMT_NONE;
    while !formats.is_null() && *formats != AVPixelFormat::AV_PIX_FMT_NONE {
        if hw_backend_label(ffmpeg::format::Pixel::from(*formats)).is_some() {
            return *formats;
        }
        // The fallback must be a true software format. The offered list can hold further
        // hwaccel entries (e.g. D3D11VA_VLD, DXVA2_VLD on Windows builds) that would need
        // accel contexts this decoder never sets up.
        let descriptor = av_pix_fmt_desc_get(*formats);
        let is_hwaccel =
            !descriptor.is_null() && (*descriptor).flags & AV_PIX_FMT_FLAG_HWACCEL as u64 != 0;
        if fallback == AVPixelFormat::AV_PIX_FMT_NONE && !is_hwaccel {
            fallback = *formats;
        }
        formats = formats.add(1);
    }
    fallback
}

// Manages the communication with the decoder thread
pub struct VideoDecoderManager {
    command_sender: mpsc::Sender<DecoderCommand>,
    response_receiver: mpsc::Receiver<DecoderResponse>,
    /// True frame count of the loaded container, sent once decoding first reaches end of stream.
    end_of_stream_receiver: mpsc::Receiver<usize>,
    recycle_sender: mpsc::Sender<Vec<u8>>,

    thread_handle: JoinHandle<()>,
    stop_signal: Arc<AtomicBool>,
}

impl VideoDecoderManager {
    pub fn new() -> Self {
        let (cmd_sender, cmd_receiver) = mpsc::channel::<DecoderCommand>();
        let (resp_sender, resp_receiver) = mpsc::channel::<DecoderResponse>();
        let (end_of_stream_sender, end_of_stream_receiver) = mpsc::channel::<usize>();
        let stop_signal = Arc::new(AtomicBool::new(false));

        let (recycle_sender, recycle_receiver) = mpsc::channel::<Vec<u8>>();

        let stop_signal_clone = stop_signal.clone();

        let thread_handle = thread::spawn(move || {
            // println!("🎬 Decoder thread started");
            let mut current_video: Option<(
                ffmpeg::format::context::Input,
                ffmpeg::codec::decoder::Video,
            )> = None;
            // Created lazily from the first decoded frame rather than from the stream's declared
            // format: with hardware decoding the frames actually produced (NV12/P010 downloads) differ
            // from the declared format, and a runtime fallback to software changes it back again.
            let mut scaler: Option<ScalerState> = None;
            let mut current_path = String::new();
            let mut decode_mode_reported = false;

            // Forward state, sequential decoding progress and demand
            let mut last_decoded_index: usize = 0;
            let mut desired_max_index: Option<usize> = None;
            // Wrap-around demand queued while the current pass still decodes toward its tail.
            let mut pending_wrap_max: Option<usize> = None;
            // Highest frame index decoded so far; +1 is the true frame count at end of stream.
            let mut highest_decoded_index: Option<usize> = None;

            // reverse state
            let mut playback_mode = PlaybackMode::Forward;
            let mut fps: f64 = 30.0;
            let mut skip_to_index_before_decoding: Option<usize> = None;

            let mut time_base_num: i64 = 1;
            let mut time_base_den: i64 = 30000;

            // Initialize FFmpeg
            if let Err(e) = ffmpeg::init() {
                log::warn!("Could not initialize FFmpeg: {}", e);
                return;
            }

            loop {
                if stop_signal_clone.load(Ordering::Relaxed) {
                    // println!("🎬 Decoder thread stopping");
                    break;
                }

                // When there is no decode work, block until a command arrives. This keeps every
                // cached movie from waking hundreds of times per second while idle.
                let has_decode_work = current_video.is_some()
                    && (desired_max_index.is_some() || pending_wrap_max.is_some());
                let command = if has_decode_work {
                    cmd_receiver.try_recv()
                } else {
                    cmd_receiver
                        .recv()
                        .map_err(|_| mpsc::TryRecvError::Disconnected)
                };

                // Drain at most one command per iteration to stay responsive.
                match command {
                    Ok(DecoderCommand::LoadVideo(path)) => {
                        // println!("🎬 Loading video: {}", path);
                        current_video = Self::load_video_file(&path);
                        scaler = None;
                        decode_mode_reported = false;
                        current_path = path;
                        if let Some((ref input_ctx, _)) = current_video {
                            // Compute FPS for time-based seeking
                            if let Some(stream) =
                                input_ctx.streams().best(ffmpeg::media::Type::Video)
                            {
                                let fr = stream.avg_frame_rate();
                                if fr.0 > 0 && fr.1 > 0 {
                                    fps = fr.0 as f64 / fr.1 as f64;
                                }
                                let tb = stream.time_base();
                                time_base_num = tb.0 as i64;
                                time_base_den = tb.1 as i64;
                            }
                        }
                        // Reset streaming state on new video
                        last_decoded_index = 0;
                        desired_max_index = None;
                        pending_wrap_max = None;
                        highest_decoded_index = None;

                        // Also reset reverse state
                        playback_mode = PlaybackMode::Forward;
                    }
                    Ok(DecoderCommand::ClearRequests) => {
                        desired_max_index = None;
                        pending_wrap_max = None;
                        skip_to_index_before_decoding = None;
                        // println!("🎬 Cleared all pending frame requests");
                    }
                    Ok(DecoderCommand::RequestFrame(index)) => {
                        // println!("🎬 Frame request received for index {}", index);
                        match playback_mode {
                            PlaybackMode::Forward => {
                                skip_to_index_before_decoding = None;
                                // Forward playback: backward requests mean wrap-around. Queue the
                                // rewind instead of seeking immediately: the playhead prefetches
                                // the next loop's opening frames while this pass's final frames
                                // are still decoding, and an immediate seek would abandon that
                                // tail, making every loop skip its ending.
                                if index < last_decoded_index {
                                    pending_wrap_max = Some(
                                        pending_wrap_max.map_or(index, |max: usize| max.max(index)),
                                    );
                                } else {
                                    if index > last_decoded_index + FORWARD_CATCH_UP_GAP {
                                        // Playback raced far ahead; fast-skip to just before the
                                        // request instead of fully decoding, converting, and
                                        // shipping every already-past frame in between.
                                        let safety_frames = 5;
                                        skip_to_index_before_decoding =
                                            Some(index.saturating_sub(safety_frames));
                                    }
                                    desired_max_index =
                                        Some(desired_max_index.map_or(index, |m| m.max(index)));
                                }
                            }
                            PlaybackMode::Reverse => {
                                if let Some((ref mut input_context, ref mut decoder)) =
                                    current_video
                                {
                                    // Seek close to the requested frame by time to reduce catch-up decoding
                                    let safety_frames = 5;
                                    if fps > 0.0 {
                                        let start_idx = index.saturating_sub(safety_frames);
                                        let secs = (start_idx as f64) / fps;
                                        let ts: i64 =
                                            (secs * ffmpeg::ffi::AV_TIME_BASE as f64) as i64;

                                        // println!("🎬 Decoder seeking (global) to {} ({}s) for frame {} with fps: {}",
                                        //         ts, secs, index, fps);

                                        let _ = input_context.seek(ts, i64::MIN..i64::MAX);
                                        decoder.flush();
                                        last_decoded_index = start_idx;
                                    } else {
                                        // Fallback: rewind if fps unknown
                                        let _ = input_context.seek(0, i64::MIN..i64::MAX);
                                        decoder.flush();
                                        last_decoded_index = 0;
                                    }
                                }
                                // Catch up to the requested index, dropping non-ref frames on the way
                                skip_to_index_before_decoding = Some(index);
                                desired_max_index = Some(index.saturating_add(40));
                                // println!(
                                //     "🎬 Decoder reverse request for frame {}, decoding up to {}",
                                //     index,
                                //     desired_max_index.unwrap()
                                // );
                            }
                        }
                    }
                    Ok(DecoderCommand::SetForward) => {
                        playback_mode = PlaybackMode::Forward;
                        if let Some((ref mut input_context, ref mut decoder)) = current_video {
                            // Seek to container start and flush decode state
                            let _ = input_context.seek(0, i64::MIN..i64::MAX);
                            decoder.flush();
                            last_decoded_index = 0;
                            desired_max_index = None;
                            pending_wrap_max = None;
                            // println!("🎬 Decoder rewound to start");
                        }
                        // println!("🎬 Switched to forward mode");
                    }
                    Ok(DecoderCommand::StartReverse) => {
                        playback_mode = PlaybackMode::Reverse;

                        desired_max_index = None;
                        pending_wrap_max = None;
                        // println!("🎬 Switched to reverse mode");
                    }
                    Ok(DecoderCommand::SeekToStart) => {
                        if let Some((ref mut input_context, ref mut decoder)) = current_video {
                            // Seek to container start and flush decode state
                            let _ = input_context.seek(0, i64::MIN..i64::MAX);
                            decoder.flush();
                            last_decoded_index = 0;
                            desired_max_index = None;
                            pending_wrap_max = None;
                            // println!("🎬 Decoder rewound to start");
                        }
                    }
                    Ok(DecoderCommand::Stop) => {
                        // println!("🎬 Decoder received stop command");
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                    Err(mpsc::TryRecvError::Disconnected) => {
                        // println!("🎬 Command channel disconnected");
                        break;
                    }
                }

                // If we have demand, decode forward toward desired_max_index
                if let Some((ref mut input_context, ref mut decoder)) = current_video.as_mut() {
                    // A queued wrap-around becomes actionable once the current pass has no
                    // remaining demand: rewind now so the next loop's opening frames decode.
                    if desired_max_index.is_none() {
                        if let Some(wrap_max) = pending_wrap_max.take() {
                            let _ = input_context.seek(0, i64::MIN..i64::MAX);
                            decoder.flush();
                            last_decoded_index = 0;
                            desired_max_index = Some(wrap_max);
                        }
                    }
                    if let Some(max_idx) = desired_max_index {
                        let mut reached_end = false;
                        while last_decoded_index <= max_idx {
                            if let Some(skip_index) = skip_to_index_before_decoding {
                                // Aggressive fast-skip in one tight loop
                                Self::set_skip_fast(decoder, true);
                                last_decoded_index = Self::fast_skip_to_index(
                                    input_context,
                                    decoder,
                                    skip_index,
                                    fps,
                                    time_base_num,
                                    time_base_den,
                                );
                                Self::set_skip_fast(decoder, false);
                                skip_to_index_before_decoding = None; // Important!
                                highest_decoded_index = Some(highest_decoded_index.map_or(
                                    last_decoded_index,
                                    |max: usize| max.max(last_decoded_index),
                                ));
                            }

                            if let Some((pts, hw_backend, frame)) = Self::decode_next_frame_sequential(
                                input_context,
                                decoder,
                                &mut scaler,
                                false,
                                &recycle_receiver,
                            ) {
                                if !decode_mode_reported {
                                    decode_mode_reported = true;
                                    match hw_backend {
                                        Some(backend) => log::info!(
                                            "🎬 '{}' decoding via {} (hardware)",
                                            current_path, backend
                                        ),
                                        None => {
                                            log::info!("🎬 '{}' decoding via software", current_path)
                                        }
                                    }
                                }
                                // Calculate frame index from its actual timestamp
                                let frame_time =
                                    pts as f64 * time_base_num as f64 / time_base_den as f64;
                                let frame_index = (frame_time * fps).round() as usize;
                                last_decoded_index = frame_index;
                                highest_decoded_index = Some(
                                    highest_decoded_index
                                        .map_or(frame_index, |max: usize| max.max(frame_index)),
                                );

                                let _ = resp_sender.send(DecoderResponse {
                                    frame_index,
                                    frame: frame.unwrap(),
                                });
                                // last_decoded_index is now accurate, but we need to handle the next iteration
                                // For simplicity, we just increment. A more robust solution might re-calculate every time.
                                // println!("✅ Decoded frame {} (pts {})", frame_index, pts);
                                last_decoded_index += 1;
                            } else {
                                reached_end = true;
                                break;
                            }
                        }

                        if reached_end {
                            // The container's true frame count (the decoder was drained at end
                            // of stream, so every frame really was delivered). Playback replaces
                            // its duration-based estimate with this, so the forward loop wraps
                            // exactly after the real final frame and ping-pong reverses from it.
                            if let Some(highest) = highest_decoded_index {
                                let _ = end_of_stream_sender.send(highest + 1);
                            }
                        }
                        if reached_end || last_decoded_index > max_idx {
                            desired_max_index = None;
                        }
                    }
                }
            }

            // println!("🎬 Decoder thread terminated");
        });

        VideoDecoderManager {
            command_sender: cmd_sender,
            response_receiver: resp_receiver,
            end_of_stream_receiver,
            recycle_sender,
            thread_handle,
            stop_signal,
        }
    }

    /// Latest true-frame-count report from the decoder, if one arrived since the last poll.
    fn try_get_end_of_stream(&self) -> Option<usize> {
        let mut latest = None;
        while let Ok(count) = self.end_of_stream_receiver.try_recv() {
            latest = Some(count);
        }
        latest
    }

    pub fn recycle_buffer(&self, buffer: Vec<u8>) {
        let _ = self.recycle_sender.send(buffer);
    }

    /// Return an RGBA scaler matching this frame's format, (re)creating it when the decoder's
    /// output format changes (software planar YUV vs. hardware NV12/P010 downloads).
    fn scaler_for_frame<'a>(
        slot: &'a mut Option<ScalerState>,
        frame: &ffmpeg::frame::Video,
    ) -> Option<&'a mut ffmpeg::software::scaling::Context> {
        let format = frame.format();
        let (width, height) = (frame.width(), frame.height());
        let needs_new = match slot {
            Some(state) => {
                state.input_format != format
                    || state.input_width != width
                    || state.input_height != height
            }
            None => true,
        };
        if needs_new {
            let context = match ffmpeg::software::scaling::Context::get(
                format,
                width,
                height,
                ffmpeg::format::pixel::Pixel::RGBA,
                width,
                height,
                // FAST_BILINEAR: we only convert color (no resizing), so this is significantly
                // faster than BILINEAR with negligible quality loss.
                ffmpeg::software::scaling::flag::Flags::FAST_BILINEAR,
            ) {
                Ok(context) => context,
                Err(error) => {
                    log::warn!("Failed to create video scaler for {:?}: {}", format, error);
                    return None;
                }
            };
            *slot = Some(ScalerState {
                input_format: format,
                input_width: width,
                input_height: height,
                context,
            });
        }
        slot.as_mut().map(|state| &mut state.context)
    }

    // Helper methods for the decoder thread
    fn load_video_file(
        path: &str,
    ) -> Option<(
        ffmpeg::format::context::Input,
        ffmpeg::codec::decoder::Video,
    )> {
        let resource_path = crate::paths::game_path(path);
        let full_path = resource_path
            .to_str()
            .expect("Failed to create video path string");

        // Open input context
        let input_context = match ffmpeg::format::input(full_path) {
            Ok(ctx) => ctx,
            Err(e) => {
                log::warn!("Failed to open video file '{}': {}", full_path, e);
                return None;
            }
        };

        // Find video stream
        let video_stream = match input_context
            .streams()
            .best(ffmpeg::media::Type::Video)
            .ok_or(ffmpeg::Error::StreamNotFound)
        {
            Ok(stream) => stream,
            Err(_) => {
                log::warn!("No video stream found in '{}'", full_path);
                return None;
            }
        };

        // Create decoder
        let mut codec_context =
            match ffmpeg::codec::context::Context::from_parameters(video_stream.parameters()) {
                Ok(ctx) => ctx,
                Err(e) => {
                    log::warn!("Failed to create codec context: {}", e);
                    return None;
                }
            };

        // Frame-threading (0 = auto) must be configured before the decoder is opened below;
        // avcodec ignores thread settings applied after avcodec_open2().
        {
            use ffmpeg::codec::threading::{Config, Type};
            codec_context.set_threading(Config {
                kind: Type::Frame,
                count: 0,
            });
        }

        // Prefer hardware decoding; format negotiation falls back to software transparently.
        try_attach_hw_decoder(&mut codec_context, video_stream.parameters().id());

        let decoder = match codec_context.decoder().video() {
            Ok(dec) => dec,
            Err(e) => {
                log::warn!("Failed to create video decoder: {}", e);
                return None;
            }
        };

        Some((input_context, decoder))
    }

    // Decode the next frame from the current demux/decoder state (no seeking). The returned
    // label names the hardware backend the frame came from, or None for software decoding.
    fn decode_next_frame_sequential(
        input_context: &mut ffmpeg::format::context::Input,
        decoder: &mut ffmpeg::codec::decoder::Video,
        scaler: &mut Option<ScalerState>,
        just_progress_without_decoding: bool,
        recycle_receiver: &mpsc::Receiver<Vec<u8>>, // Add argument
    ) -> Option<(i64, Option<&'static str>, Option<RawFrame>)> {
        // Find the best video stream index once per call (cheap); could be cached
        let video_stream_index = input_context
            .streams()
            .best(ffmpeg::media::Type::Video)?
            .index();

        for (stream, packet) in input_context.packets() {
            if stream.index() != video_stream_index {
                continue;
            }
            decoder.send_packet(&packet).ok()?;
            let mut decoded = ffmpeg::frame::Video::empty();
            while decoder.receive_frame(&mut decoded).is_ok() {
                if let Some(result) = Self::deliver_decoded_frame(
                    &decoded,
                    scaler,
                    just_progress_without_decoding,
                    recycle_receiver,
                ) {
                    return Some(result);
                }
            }
            // If we got here without returning, keep reading packets
        }

        // The container is exhausted, but a frame-threaded decoder still holds a pipeline's
        // worth of frames — roughly one per thread, a dozen on desktop CPUs. Signal end of
        // stream and drain them: without this the clip's final frames are never delivered,
        // its frame count comes out short, and every loop wraps early. send_eof errors once
        // end of stream was already signalled; ignore that and keep draining. The seek paths
        // call decoder.flush(), which resets this state for the next pass.
        let _ = decoder.send_eof();
        let mut decoded = ffmpeg::frame::Video::empty();
        while decoder.receive_frame(&mut decoded).is_ok() {
            if let Some(result) = Self::deliver_decoded_frame(
                &decoded,
                scaler,
                just_progress_without_decoding,
                recycle_receiver,
            ) {
                return Some(result);
            }
        }
        None
    }

    /// Convert one decoded frame (downloading it from the hardware surface when needed) into
    /// the packed RGBA payload playback consumes. Returns None when the frame cannot be
    /// converted and should be skipped.
    fn deliver_decoded_frame(
        decoded: &ffmpeg::frame::Video,
        scaler: &mut Option<ScalerState>,
        just_progress_without_decoding: bool,
        recycle_receiver: &mpsc::Receiver<Vec<u8>>,
    ) -> Option<(i64, Option<&'static str>, Option<RawFrame>)> {
        let pts = decoded.timestamp().unwrap_or(0);
        let hw_backend = hw_backend_label(decoded.format());

        if just_progress_without_decoding {
            // We successfully decoded a frame to get its PTS. Return the PTS but no frame data.
            return Some((pts, hw_backend, None));
        }

        // Hardware frames live in GPU memory (IOSurface, D3D11 texture, VA surface); download
        // to a CPU frame (NV12/P010) before color conversion.
        let mut downloaded = ffmpeg::frame::Video::empty();
        let sw_frame: &ffmpeg::frame::Video = if let Some(backend) = hw_backend {
            let transferred = unsafe {
                ffmpeg::ffi::av_hwframe_transfer_data(downloaded.as_mut_ptr(), decoded.as_ptr(), 0)
                    >= 0
            };
            if !transferred {
                log::warn!("Failed to download {} frame; skipping", backend);
                return None;
            }
            &downloaded
        } else {
            decoded
        };

        let scaler = Self::scaler_for_frame(scaler, sw_frame)?;
        let mut rgba_frame = ffmpeg::frame::Video::empty();
        if scaler.run(sw_frame, &mut rgba_frame).is_err() {
            return None;
        }
        let w = rgba_frame.width() as usize;
        let h = rgba_frame.height() as usize;
        let stride = rgba_frame.stride(0);
        let src_data = rgba_frame.data(0);

        let required_size = w * h * 4;

        let mut packed_pixels = match recycle_receiver.try_recv() {
            Ok(mut vec) => {
                if vec.capacity() < required_size {
                    vec![0u8; required_size] // Too small, make new
                } else {
                    vec.resize(required_size, 0); // Reuse
                    vec
                }
            }
            Err(_) => vec![0u8; required_size], // None available
        };

        if stride == w * 4 {
            packed_pixels.copy_from_slice(src_data);
        } else {
            for y in 0..h {
                let src_start = y * stride;
                let dst_start = y * w * 4;
                packed_pixels[dst_start..dst_start + w * 4]
                    .copy_from_slice(&src_data[src_start..src_start + w * 4]);
            }
        }
        Some((
            pts,
            hw_backend,
            Some(RawFrame {
                width: rgba_frame.width(),
                height: rgba_frame.height(),
                pixels: packed_pixels,
            }),
        ))
    }

    fn set_skip_fast(decoder: &mut ffmpeg::codec::decoder::Video, enable: bool) {
        unsafe {
            let ptr = decoder.as_mut_ptr();
            if enable {
                // Drop as much work as possible while skipping
                (*ptr).skip_frame = AVDiscard::AVDISCARD_NONREF;
                (*ptr).skip_loop_filter = AVDiscard::AVDISCARD_ALL;
                (*ptr).skip_idct = AVDiscard::AVDISCARD_ALL;
            } else {
                (*ptr).skip_frame = AVDiscard::AVDISCARD_DEFAULT;
                (*ptr).skip_loop_filter = AVDiscard::AVDISCARD_DEFAULT;
                (*ptr).skip_idct = AVDiscard::AVDISCARD_DEFAULT;
            }
        }
    }

    // Drain packets/frames in one tight loop until we reach target index.
    fn fast_skip_to_index(
        input_context: &mut ffmpeg::format::context::Input,
        decoder: &mut ffmpeg::codec::decoder::Video,
        target_index: usize,
        fps: f64,
        time_base_num: i64,
        time_base_den: i64,
    ) -> usize {
        let video_stream_index = match input_context.streams().best(ffmpeg::media::Type::Video) {
            Some(s) => s.index(),
            None => return 0,
        };

        let mut last_index = 0usize;

        'outer: for (stream, packet) in input_context.packets() {
            if stream.index() != video_stream_index {
                continue;
            }
            // Feed decoder; ignore transient errors to keep moving
            if decoder.send_packet(&packet).is_err() {
                continue;
            }

            let mut decoded = ffmpeg::frame::Video::empty();
            while decoder.receive_frame(&mut decoded).is_ok() {
                let pts = decoded.timestamp().unwrap_or(0);
                let frame_time = pts as f64 * time_base_num as f64 / time_base_den as f64;
                last_index = (frame_time * fps).round() as usize;
                // println!("🎬 Fast-skip decoded frame {} (pts {})", last_index, pts);
                if last_index >= target_index {
                    break 'outer;
                }
            }
        }

        last_index
    }

    // Public API
    pub fn load_video(&self, path: &str) {
        let _ = self
            .command_sender
            .send(DecoderCommand::LoadVideo(path.to_string()));
    }

    pub fn request_frame(&self, index: usize) {
        let _ = self
            .command_sender
            .send(DecoderCommand::RequestFrame(index));
    }

    fn try_get_frame(&self) -> Option<(usize, RawFrame)> {
        match self.response_receiver.try_recv() {
            Ok(response) => Some((response.frame_index, response.frame)),
            Err(_) => None,
        }
    }

    pub fn clear_requests(&self) {
        let _ = self.command_sender.send(DecoderCommand::ClearRequests);
    }

    pub fn seek_to_start(&self) {
        let _ = self.command_sender.send(DecoderCommand::SeekToStart);
    }
}

impl Drop for VideoDecoderManager {
    fn drop(&mut self) {
        self.stop_signal.store(true, Ordering::Relaxed);
        let _ = self.command_sender.send(DecoderCommand::Stop);
        let handle = std::mem::replace(&mut self.thread_handle, thread::spawn(|| {}));
        let _ = handle.join();
    }
}

// The manager owns channel receivers (Send but not Sync), so it is shared on the main thread only.
pub fn create_video_decoder() -> Rc<VideoDecoderManager> {
    Rc::new(VideoDecoderManager::new())
}

pub fn start_decoding_video_threaded(
    video_path: &str,
    decoder_manager: Rc<VideoDecoderManager>,
    double_loop: bool,
    max_limit: Option<f32>,
) -> DecodedVideo {
    // Tell the decoder thread to load this video
    decoder_manager.load_video(video_path);

    let resource_path = crate::paths::game_path(video_path);
    let full_video_path = resource_path
        .to_str()
        .expect("Failed to create video path string")
        .to_owned();

    // Audio extraction is serialized on a background worker. Movie construction never waits for
    // FFmpeg to scan or decode an embedded audio stream.
    let embedded_audio = start_embedded_audio_decode(full_video_path.clone(), max_limit);

    // Get video metadata
    let input_context =
        ffmpeg::format::input(&full_video_path).expect("Failed to open video file for metadata");
    let video_stream = input_context
        .streams()
        .best(ffmpeg::media::Type::Video)
        .unwrap();

    let frame_rate = video_stream.avg_frame_rate();

    // println!("DEBUG VIDEO INFO: Video has frame_rate: {} ", frame_rate);

    let frame_duration = (frame_rate.1 as f32) / (frame_rate.0 as f32);

    let total_frames = if video_stream.frames() > 0 {
        video_stream.frames() as usize
    } else {
        // Estimate total frames from duration and frame rate
        let duration = input_context.duration() as f64 / f64::from(ffmpeg::ffi::AV_TIME_BASE);
        let frame_rate_f64 = frame_rate.0 as f64 / frame_rate.1 as f64;

        // println!(
        //     "DEBUG VIDEO INFO: Video has frame_rate_f64: {} ",
        //     frame_rate
        // );

        (duration * frame_rate_f64).ceil() as usize
    };
    // println!(
    //     "DEBUG VIDEO INFO: Video has approximately {} frames",
    //     total_frames
    // );

    let actual_fps = 1.0 / frame_duration;
    let playback_total_frames = limited_frame_count(total_frames, actual_fps, max_limit);
    let index_to_start_fading = if playback_total_frames > 0 {
        playback_total_frames.saturating_sub(actual_fps as usize * 2)
    } else {
        0
    };

    // println!(
    //     "DEBUG VIDEO INFO: Video has approximately {} frames",
    //     total_frames
    // );

    let mut requested_frames = std::collections::HashSet::new();
    // Pre-load the first few frames (e.g., first 5 frames)
    for i in 0..10 {
        decoder_manager.request_frame(i);
        requested_frames.insert(i);
    }

    DecodedVideo {
        frames: std::collections::HashMap::new(),
        requested_frames,
        decoder_manager,
        current_frame_index: 0,
        frame_duration,
        interpolation_factor: 0.0,
        start_time: std::time::Instant::now(),
        total_frames: playback_total_frames,
        index_to_start_fading,
        frame_cache_size: 10, // Keep frames in memory
        reverse_frame_cache_size: 40,
        double_loop,
        all_frames_loaded: false,
        is_currently_reversing: false,
        waiting_to_start: false,
        total_duration_in_frames: total_frames,
        actual_fps,
        end_confirmed: false,
        playback_limit_seconds: max_limit,
        embedded_audio,
        texture_pool: Vec::new(),
    }
}

impl DecodedVideo {
    pub fn current_frame(&self) -> Option<&Image> {
        self.frames.get(&self.current_frame_index)
    }

    pub fn configure(&mut self, options: &MovieOptions) {
        self.double_loop = options.end_behavior == MovieEndBehavior::PingPong;
        self.set_playback_limit(options.max_duration_seconds);
    }

    pub fn play(&mut self, direction: PlaybackDirection) {
        match direction {
            PlaybackDirection::Forward => {
                self.is_currently_reversing = false;
                let _ = self
                    .decoder_manager
                    .command_sender
                    .send(DecoderCommand::SetForward);
                start_movie(self);
            }
            PlaybackDirection::Reverse => self.start_reversing(),
        }
    }

    pub fn restart(&mut self) {
        reset_movie(self);
    }

    pub fn update(&mut self) -> UpdateVideoResult {
        update_frame(self)
    }

    fn start_reversing(&mut self) {
        self.decoder_manager.clear_requests();
        self.current_frame_index = self.total_frames.saturating_sub(1);
        self.start_time = std::time::Instant::now();
        self.interpolation_factor = 0.0;
        self.waiting_to_start = false;
        self.is_currently_reversing = true;
        self.requested_frames.clear();
        let _ = self
            .decoder_manager
            .command_sender
            .send(DecoderCommand::StartReverse);
    }

    pub fn set_playback_limit(&mut self, max_limit: Option<f32>) {
        self.playback_limit_seconds = max_limit;
        self.total_frames =
            limited_frame_count(self.total_duration_in_frames, self.actual_fps, max_limit);
        self.index_to_start_fading = self
            .total_frames
            .saturating_sub((self.actual_fps as usize).saturating_mul(2));
    }

    /// Whether `total_frames` is a trustworthy wrap/reverse boundary: either the decoder has
    /// confirmed the true count at end of stream, or an authored `$limit` truncates playback
    /// below the estimated duration — a deliberate boundary that needs no confirmation.
    fn wrap_boundary_confirmed(&self) -> bool {
        self.end_confirmed || self.total_frames < self.total_duration_in_frames
    }

    pub fn poll_embedded_audio(&mut self) -> EmbeddedAudioStatus {
        let completed = match &self.embedded_audio {
            EmbeddedAudioState::Loading(receiver) => match receiver.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(
                    "movie audio decoder stopped before returning a result".to_string(),
                )),
            },
            EmbeddedAudioState::Ready(audio) => {
                return EmbeddedAudioStatus::Ready(audio.clone());
            }
        };

        let Some(result) = completed else {
            return EmbeddedAudioStatus::Loading;
        };

        let audio = match result {
            Ok(audio) => audio,
            Err(error) => {
                // Video playback remains usable when an audio stream is malformed or unsupported.
                log::warn!("{}", error);
                None
            }
        };
        self.embedded_audio = EmbeddedAudioState::Ready(audio.clone());
        EmbeddedAudioStatus::Ready(audio)
    }

    /// Upload new frame pixels into a recycled texture when one is available; only allocate a
    /// fresh GPU texture when the pool is empty (startup) or dimensions changed.
    fn image_for_frame(&mut self, ctx: &mut Context, raw_frame: &RawFrame) -> Image {
        while let Some(image) = self.texture_pool.pop() {
            if image.width() == raw_frame.width && image.height() == raw_frame.height {
                let wgpu_ctx = ctx.gfx.wgpu();
                let (texture, _view) = image.wgpu();
                wgpu_ctx.queue.write_texture(
                    wgpu::ImageCopyTexture {
                        texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    &raw_frame.pixels,
                    wgpu::ImageDataLayout {
                        offset: 0,
                        bytes_per_row: Some(4 * raw_frame.width),
                        rows_per_image: Some(raw_frame.height),
                    },
                    wgpu::Extent3d {
                        width: raw_frame.width,
                        height: raw_frame.height,
                        depth_or_array_layers: 1,
                    },
                );
                return image;
            }
            // A texture with different dimensions can never be reused for this clip; drop it.
        }
        Image::from_pixels(
            ctx,
            &raw_frame.pixels,
            graphics::ImageFormat::Rgba8UnormSrgb,
            raw_frame.width,
            raw_frame.height,
        )
    }

    /// Keep an evicted frame's texture for reuse. Bounded so reverse-playback bursts do not pin
    /// VRAM indefinitely.
    fn pool_texture(&mut self, image: Image) {
        if self.texture_pool.len() < self.frame_cache_size + 2 {
            self.texture_pool.push(image);
        }
    }

    /// Replace the duration-based frame-count estimate with the decoder's true count, then
    /// reapply any authored `$limit`. The forward loop then wraps exactly after the real final
    /// frame and ping-pong reverses from it — whether the estimate overshot or undershot.
    fn apply_actual_frame_count(&mut self, actual_frames: usize) {
        if actual_frames == 0 {
            return;
        }
        self.end_confirmed = true;
        self.total_duration_in_frames = actual_frames;
        self.total_frames =
            limited_frame_count(actual_frames, self.actual_fps, self.playback_limit_seconds);
        self.index_to_start_fading = self
            .total_frames
            .saturating_sub((self.actual_fps as usize).saturating_mul(2));
        if self.current_frame_index >= self.total_frames {
            self.current_frame_index = self.total_frames - 1;
        }
    }

    /// Checks for new frames from the decoder and converts them to images.
    pub fn update_texture_cache(&mut self, ctx: &mut Context) {
        if let Some(actual_frames) = self.decoder_manager.try_get_end_of_stream() {
            self.apply_actual_frame_count(actual_frames);
        }
        // Process any frames received from the decoder
        while let Some((index, raw_frame)) = self.decoder_manager.try_get_frame() {
            let image = self.image_for_frame(ctx, &raw_frame);

            self.decoder_manager.recycle_buffer(raw_frame.pixels);

            // println!("✅ Loaded frame {} into texture cache", index);
            if let Some(replaced) = self.frames.insert(index, image) {
                self.pool_texture(replaced);
            }
            self.requested_frames.remove(&index);
        }

        // don't release frames
        // if self.double_loop { return };

        // Clean up old frames using a circular window
        if self.total_frames > 0 && self.frames.len() > self.frame_cache_size {
            let mut to_remove: Vec<usize> = Vec::new();

            if self.is_currently_reversing {
                for &frame_idx in self.frames.keys() {
                    if frame_idx > self.current_frame_index && frame_idx > self.frame_cache_size {
                        to_remove.push(frame_idx);
                        // println!("🗑️ Released frame {} (reversing)", frame_idx);
                    } else {
                        //   println!("🎬 Did not release frame {} (reversing)", frame_idx);
                    }
                }
            } else {
                // The opening window (0..frame_cache_size) is never evicted: it is every
                // loop's landing zone, and keeping it cached makes the wrap itself entirely
                // decoder-independent — the first frames of the next pass are always on hand,
                // no matter how long the decoder's rewind takes (a hardware-decoder seek + flush
                // alone can cost hundreds of milliseconds).
                let min_allowed = self.frame_cache_size;

                let max_allowed = if self.double_loop
                    && self.current_frame_index
                        > self
                            .total_frames
                            .saturating_sub(self.reverse_frame_cache_size)
                {
                    self.current_frame_index
                        .saturating_sub(self.reverse_frame_cache_size)
                } else {
                    self.current_frame_index
                };

                for &frame_idx in self.frames.keys() {
                    if frame_idx > min_allowed && frame_idx < max_allowed {
                        to_remove.push(frame_idx);
                        // println!("🗑️ Released frame {}", frame_idx);
                    } else {
                        //   println!("🎬 Did not release frame {}", frame_idx);
                    }
                }
            }

            for frame_idx in to_remove {
                if let Some(image) = self.frames.remove(&frame_idx) {
                    self.pool_texture(image);
                }
            }
        }
        //  println!("Total frames loaded in cache: {}, total frames total: {}", self.frames.len(), self.total_frames);
    }
}

fn limited_frame_count(total_frames: usize, fps: f32, max_limit: Option<f32>) -> usize {
    max_limit
        .map(|seconds| ((seconds.max(0.0) * fps) as usize).min(total_frames))
        .unwrap_or(total_frames)
}

/// Decode the best embedded audio stream into a small, universally supported PCM WAV payload.
/// The movie frame decoder continues to own all video timing; this data is played independently
/// by AudioManager, which keeps it forward-only even during ping-pong reverse frames.
fn decode_embedded_audio(
    full_video_path: &str,
    max_limit: Option<f32>,
) -> Result<Option<SoundData>, String> {
    ffmpeg::init().map_err(|error| error.to_string())?;
    let mut input = ffmpeg::format::input(full_video_path).map_err(|error| error.to_string())?;
    let audio_stream = match input.streams().best(ffmpeg::media::Type::Audio) {
        Some(stream) => stream,
        None => return Ok(None),
    };
    let stream_index = audio_stream.index();
    let codec_context = ffmpeg::codec::context::Context::from_parameters(audio_stream.parameters())
        .map_err(|error| error.to_string())?;
    let mut decoder = codec_context
        .decoder()
        .audio()
        .map_err(|error| error.to_string())?;

    let sample_rate = decoder.rate().max(1);
    let input_channels = i32::from(decoder.channels()).max(1);
    let input_layout = if decoder.channel_layout().is_empty() {
        ffmpeg::ChannelLayout::default(input_channels)
    } else {
        decoder.channel_layout()
    };
    // Stereo PCM gives rodio one predictable format and downmixes surround tracks safely.
    let output_layout = ffmpeg::ChannelLayout::STEREO;
    let output_format = ffmpeg::format::Sample::I16(ffmpeg::format::sample::Type::Packed);
    let mut resampler = ffmpeg::software::resampling::Context::get(
        decoder.format(),
        input_layout,
        sample_rate,
        output_format,
        output_layout,
        sample_rate,
    )
    .map_err(|error| error.to_string())?;

    let max_pcm_bytes = max_limit.map(|seconds| {
        let sample_frames = (seconds.max(0.0) * sample_rate as f32).floor() as usize;
        sample_frames.saturating_mul(2).saturating_mul(2)
    });
    let mut pcm = Vec::new();

    for (stream, packet) in input.packets() {
        if stream.index() != stream_index {
            continue;
        }
        decoder
            .send_packet(&packet)
            .map_err(|error| error.to_string())?;
        drain_audio_frames(&mut decoder, &mut resampler, &mut pcm, max_pcm_bytes)?;
        if max_pcm_bytes.is_some_and(|limit| pcm.len() >= limit) {
            break;
        }
    }

    if max_pcm_bytes.is_none_or(|limit| pcm.len() < limit) {
        decoder.send_eof().map_err(|error| error.to_string())?;
        drain_audio_frames(&mut decoder, &mut resampler, &mut pcm, max_pcm_bytes)?;
    }

    if pcm.is_empty() {
        return Ok(None);
    }
    Ok(Some(SoundData::from_bytes(&pcm_to_wav(
        &pcm,
        sample_rate,
        2,
    ))))
}

fn drain_audio_frames(
    decoder: &mut ffmpeg::codec::decoder::Audio,
    resampler: &mut ffmpeg::software::resampling::Context,
    pcm: &mut Vec<u8>,
    max_pcm_bytes: Option<usize>,
) -> Result<(), String> {
    loop {
        let mut decoded = ffmpeg::frame::Audio::empty();
        if decoder.receive_frame(&mut decoded).is_err() {
            break;
        }

        let mut converted = ffmpeg::frame::Audio::empty();
        resampler
            .run(&decoded, &mut converted)
            .map_err(|error| error.to_string())?;
        let valid_bytes = converted.samples().saturating_mul(2).saturating_mul(2);
        let bytes = converted.data(0);
        let available = valid_bytes.min(bytes.len());
        let remaining = max_pcm_bytes
            .map(|limit| limit.saturating_sub(pcm.len()))
            .unwrap_or(available);
        let to_copy = available.min(remaining);
        pcm.extend_from_slice(&bytes[..to_copy]);

        if max_pcm_bytes.is_some_and(|limit| pcm.len() >= limit) {
            break;
        }
    }
    Ok(())
}

fn pcm_to_wav(pcm: &[u8], sample_rate: u32, channels: u16) -> Vec<u8> {
    let bits_per_sample = 16u16;
    let block_align = channels * (bits_per_sample / 8);
    let byte_rate = sample_rate * u32::from(block_align);
    let data_len = u32::try_from(pcm.len()).unwrap_or(u32::MAX);
    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36u32.saturating_add(data_len)).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&channels.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&block_align.to_le_bytes());
    wav.extend_from_slice(&bits_per_sample.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.extend_from_slice(&pcm[..pcm.len().min(data_len as usize)]);
    wav
}

// Diagnostic trace for loop-boundary investigations: run with GAME_MOVIE_TRACE=1 to log frame
// jumps, decoder waits, and wraps with timestamps.
fn movie_trace(message: impl FnOnce() -> String) {
    if std::env::var_os("GAME_MOVIE_TRACE").is_some() {
        eprintln!("🎬 trace {:?}: {}", std::time::Instant::now(), message());
    }
}

// Update update_frame function
pub fn update_frame(video: &mut DecodedVideo) -> UpdateVideoResult {
    if video.is_currently_reversing {
        return update_frame_reversing(video);
    }

    // Hold a freshly started movie at frame 0 until the first frames have been decoded. Without
    // this, skipping fast through dialogue starts the clock before the decoder has caught up and
    // playback then chases (and pointlessly decodes) frames that are already in the past.
    if video.waiting_to_start {
        let ready_frames = STARTUP_READY_FRAMES.min(video.total_frames);
        let ready = (0..ready_frames).all(|i| video.frames.contains_key(&i));
        if !ready && video.start_time.elapsed().as_secs_f32() < STARTUP_WAIT_TIMEOUT_SECONDS {
            video.interpolation_factor = 0.0;
            return UpdateVideoResult {
                dirty: false,
                end_video: false,
                pre_end_video_transition: None,
            };
        }
        video.waiting_to_start = false;
        // Start the clock only now so frame 0 plays on time instead of already being late.
        video.start_time = std::time::Instant::now();
    }

    // Drive playback from wall-clock time since start to avoid large initial delta
    let elapsed = video.start_time.elapsed().as_secs_f32();
    let frame_pos = elapsed / video.frame_duration; // e.g. 10.25 means frame 10 with 0.25 interp
    let new_index = frame_pos.floor() as usize;
    video.interpolation_factor = (frame_pos.fract()).clamp(0.0, 1.0);

    // End playback before prefetching so a zero-length or exhausted clip cannot wrap an index.
    if new_index >= video.total_frames {
        if !video.wrap_boundary_confirmed() {
            // total_frames is still a duration-based estimate, never a wrap boundary. The
            // probing prefetch below has already requested these frames, so if the estimate
            // undershot the real length, extend and keep playing the frames that arrive.
            // Otherwise hold until the decoder reports the true count at end of stream,
            // which clamps total_frames and lets the wrap below trigger normally.
            if video.frames.contains_key(&new_index) {
                video.total_frames = new_index + 1;
                video.index_to_start_fading = video
                    .total_frames
                    .saturating_sub((video.actual_fps as usize).saturating_mul(2));
            } else {
                video.start_time = std::time::Instant::now()
                    - std::time::Duration::from_secs_f32(new_index as f32 * video.frame_duration);
                video.interpolation_factor = 0.0;
                return UpdateVideoResult {
                    dirty: false,
                    end_video: false,
                    pre_end_video_transition: Some(new_index >= video.index_to_start_fading),
                };
            }
        } else if video.double_loop && video.total_frames > 0 {
            video.is_currently_reversing = true;
            video.start_time = std::time::Instant::now();
            video.all_frames_loaded = true;

            video.requested_frames.clear();
            video
                .decoder_manager
                .command_sender
                .send(DecoderCommand::StartReverse)
                .unwrap();
            // println!("🔄 Starting REVERSE");

            return UpdateVideoResult {
                dirty: false,
                end_video: false,
                pre_end_video_transition: None,
            };
        } else {
            // Seamless forward wrap: restart the clock, but keep showing the final frame until
            // frame 0 has been decoded — resetting to a missing index would draw a blank frame.
            video.start_time = std::time::Instant::now();
            if video.frames.contains_key(&0) {
                video.current_frame_index = 0;
            }
            movie_trace(|| {
                format!(
                    "wrap at total={} (frame 0 cached: {})",
                    video.total_frames,
                    video.frames.contains_key(&0)
                )
            });
            // Request the frames just past the never-evicted opening window right now: the
            // decoder performs its rewind while the cached opening frames are on screen, so
            // even a slow hardware seek finishes well inside that display time.
            for index in 0..video.frame_cache_size * 2 {
                if !video.frames.contains_key(&index) && !video.requested_frames.contains(&index) {
                    video.requested_frames.insert(index);
                    video.decoder_manager.request_frame(index);
                }
            }
            return UpdateVideoResult {
                dirty: true,
                end_video: true,
                pre_end_video_transition: Some(false),
            };
        }
    }

    // If we're about to show a new frame, request upcoming frames
    if new_index != video.current_frame_index {
        // Drop bookkeeping for requests the playhead has already passed. Once the decoder
        // fast-skips a catch-up gap those frames are never delivered, and a stale entry here
        // would block re-requesting the same index after a wrap-around.
        let total = video.total_frames;
        let window = video.frame_cache_size;
        video
            .requested_frames
            .retain(|&idx| (idx + total - new_index) % total <= window);

        // let ahead: usize = video.frame_cache_size; // ~1s at 30fps
        for i in 1..=video.frame_cache_size {
            let index_to_load = new_index + i;

            // Until the decoder has confirmed the true frame count, probe straight past the
            // estimated end instead of wrapping on it: the decoder then either delivers the
            // real tail frames (the estimate undershot) or reaches end of stream and reports
            // the exact count (it overshot). Confirmed playback wraps as usual.
            let target = if !video.wrap_boundary_confirmed() {
                index_to_load
            } else if video.double_loop && index_to_load >= video.total_frames {
                break;
            } else {
                index_to_load % video.total_frames
            };

            if !video.frames.contains_key(&target) && !video.requested_frames.contains(&target) {
                // println!("⬇️ Requesting frame  {}", target);

                video.requested_frames.insert(target);
                video.decoder_manager.request_frame(target);
            }
        }
    }

    // Keep displaying the previous valid frame while decoding catches up. Advancing to a missing
    // index causes a blank draw and is especially visible at an overestimated final frame.
    if !video.frames.contains_key(&new_index) {
        // Forward delivery is in order, so a present successor means this index will never
        // arrive: imprecise timestamps can merge two source frames into one index and leave a
        // permanent hole. Step over it instead of pinning the clock on it forever.
        if video.frames.contains_key(&(new_index + 1)) {
            video.current_frame_index = new_index + 1;
            return UpdateVideoResult {
                dirty: true,
                end_video: false,
                pre_end_video_transition: Some(new_index >= video.index_to_start_fading),
            };
        }
        movie_trace(|| format!("waiting for frame {new_index} (decoder behind)"));
        // Hold the playback clock at this frame while the decoder is behind, so playback never
        // skips frames: a free-running clock keeps moving the target, and a decoder that fell
        // behind once then stays behind for the whole playback. Estimated-but-nonexistent tail
        // frames cannot stall this hold forever, because the decoder reports the container's
        // true frame count at end of stream and total_frames is clamped to it, after which the
        // playhead wraps normally.
        video.start_time = std::time::Instant::now()
            - std::time::Duration::from_secs_f32(new_index as f32 * video.frame_duration);
        video.interpolation_factor = 0.0;
        return UpdateVideoResult {
            dirty: false,
            end_video: false,
            pre_end_video_transition: Some(new_index >= video.index_to_start_fading),
        };
    }

    if video.current_frame_index == new_index {
        return UpdateVideoResult {
            dirty: false,
            end_video: false,
            pre_end_video_transition: None,
        };
    }

    if new_index > video.current_frame_index + 1 {
        movie_trace(|| {
            format!(
                "frame jump {} -> {} (a game tick took over {:.0} ms)",
                video.current_frame_index,
                new_index,
                (new_index - video.current_frame_index) as f32 * video.frame_duration * 1000.0
            )
        });
    }
    video.current_frame_index = new_index;

    UpdateVideoResult {
        dirty: true,
        end_video: false,
        pre_end_video_transition: Some(video.current_frame_index >= video.index_to_start_fading),
    }
}

// pub fn update_frame_reversing(video: &mut DecodedVideo) -> UpdateVideoResult {
//     // Drive playback from wall-clock time since start to avoid large initial delta
//     let elapsed = video.start_time.elapsed().as_secs_f32();
//     let frame_pos = elapsed / video.frame_duration; // e.g. 10.25 means frame 10 with 0.25 interp
//     let new_index = video.total_frames - 1 - frame_pos.floor() as usize;
//     video.interpolation_factor = (frame_pos.fract()).clamp(0.0, 1.0);

//     let available = video.frames.contains_key(&new_index);

//     if !available {
//         println!("❌ double loop reversing Frame {} not yet available", new_index);
//     }

//     if new_index <= 0 {
//         println!("🔄 Ending REVERSE");

//         video.is_currently_reversing = false;
//         video.start_time = std::time::Instant::now();
//             return UpdateVideoResult {
//             dirty: false,
//             end_video: false,
//             pre_end_video_transition: None
//         };
//     }

//     if video.current_frame_index == new_index {
//         return UpdateVideoResult {
//             dirty: false,
//             end_video: false,
//             pre_end_video_transition: None
//         };
//     }

//     video.current_frame_index = new_index;
//         return UpdateVideoResult {
//             dirty: true,
//             end_video: false,
//             pre_end_video_transition: None
//         };
// }

pub fn update_frame_reversing(video: &mut DecodedVideo) -> UpdateVideoResult {
    // Drive playback from wall-clock time since start to avoid large initial delta
    let elapsed = video.start_time.elapsed().as_secs_f32();

    let frame_pos = (elapsed - 0.04) / video.frame_duration; // e.g. 10.25 means frame 10 with 0.25 interp
    let new_index = video
        .total_frames
        .saturating_sub(1)
        .saturating_sub(frame_pos.floor() as usize);
    video.interpolation_factor = (frame_pos.fract()).clamp(0.0, 1.0);

    // If we're about to show a new frame, request upcoming frames
    if new_index != video.current_frame_index && video.requested_frames.is_empty() {
        // let last_index_to_request = new_index - 3 * video.frame_cache_size;
        let mut current_index = new_index;
        let mut indexes_to_request = Vec::new();
        while current_index > 0 && indexes_to_request.len() < (video.reverse_frame_cache_size) {
            // && current_index >= last_index_to_request {

            if !video.frames.contains_key(&current_index)
                && !video.requested_frames.contains(&current_index)
            {
                indexes_to_request.push(current_index);
            }
            current_index -= 1;
        }

        if !indexes_to_request.is_empty() {
            indexes_to_request.reverse();

            // println!(
            //     "⬇️ CURRENT INDEX REQUEST single loop reversing  {}",
            //     current_index
            // );

            video.decoder_manager.request_frame(current_index);

            for index in indexes_to_request.iter() {
                // println!("⬇️ Requesting frame single loop reversing  {}", index);

                video.requested_frames.insert(*index);
            }
        }
    }

    if new_index == 0 {
        // Ping-pong returns to forward playback. A movie explicitly started in reverse instead
        // reports completion so its sequence can advance according to `MovieEndBehavior`.
        video.decoder_manager.seek_to_start();
        video.is_currently_reversing = false;
        video.start_time = std::time::Instant::now();
        video
            .decoder_manager
            .command_sender
            .send(DecoderCommand::SetForward)
            .unwrap();
        video.requested_frames.clear();
        video.current_frame_index = 0;
        return UpdateVideoResult {
            dirty: true,
            end_video: !video.double_loop,
            pre_end_video_transition: Some(false),
        };
    }

    if !video.frames.contains_key(&new_index) {
        // Hold the reverse clock on this frame while the decoder catches up, mirroring the
        // forward-playback hold: reverse decoding works in seek-and-burst batches, and a
        // free-running clock would skip over every frame a late batch delivers.
        let reverse_progress = video
            .total_frames
            .saturating_sub(1)
            .saturating_sub(new_index);
        video.start_time = std::time::Instant::now()
            - std::time::Duration::from_secs_f32(reverse_progress as f32 * video.frame_duration);
        video.interpolation_factor = 0.0;
        return UpdateVideoResult {
            dirty: false,
            end_video: false,
            pre_end_video_transition: None,
        };
    }

    if video.current_frame_index == new_index {
        return UpdateVideoResult {
            dirty: false,
            end_video: false,
            pre_end_video_transition: None,
        };
    }

    video.current_frame_index = new_index;

    UpdateVideoResult {
        dirty: true,
        end_video: false,
        pre_end_video_transition: None, // Some(video.current_frame_index >= video.index_to_start_fading)
    }
}

pub fn reset_movie(video: &mut DecodedVideo) {
    // Rewind decoder and prime initial frames
    video.decoder_manager.clear_requests();

    video
        .decoder_manager
        .command_sender
        .send(DecoderCommand::SetForward)
        .unwrap();

    video.decoder_manager.seek_to_start();

    video.current_frame_index = 0;
    video.start_time = std::time::Instant::now();
    video.interpolation_factor = 0.0;
    video.is_currently_reversing = false;
    video.waiting_to_start = false;
    video.requested_frames.clear();

    for i in 0..10 {
        if !video.frames.contains_key(&i) {
            // println!("⬇️ Requesting frame in reset_movie  {}", i);
            video.decoder_manager.request_frame(i);
            video.requested_frames.insert(i);
        }
    }
    // println!("🎬 Movie reset to start");
}

pub fn start_movie(video: &mut DecodedVideo) {
    // Same as reset for a fresh play

    video.current_frame_index = 0;
    video.start_time = std::time::Instant::now();
    video.interpolation_factor = 0.0;
    // Hold the playback clock until the first frames are decoded; update_frame() releases this
    // (start_time also serves as the wait timeout reference until then).
    video.waiting_to_start = true;

    let mut neeeds_seek_to_start = false;
    for i in 0..10 {
        if !video.requested_frames.contains(&i) && !video.frames.contains_key(&i) {
            // println!("⬇️ Requesting frame in start_movie  {}", i);
            video.decoder_manager.request_frame(i);
            video.requested_frames.insert(i);
            neeeds_seek_to_start = true;
        }
    }
    if neeeds_seek_to_start {
        video.decoder_manager.seek_to_start();
    }
    // println!("🎬 Movie started");
}

#[cfg(test)]
mod tests {
    use super::{
        decode_embedded_audio, limited_frame_count, movie_transform, pcm_to_wav,
        start_embedded_audio_decode, EmbeddedAudioState, MovieEndBehavior, MovieLayout,
        MovieOptions, MoviePlayer, MovieTransition, MovieViewport, PlaybackDirection,
    };
    use ggez::audio::SoundData;
    use std::time::Duration;

    #[test]
    fn embedded_pcm_is_wrapped_in_a_playable_wav() {
        // Four silent stereo sample frames at 48 kHz.
        let pcm = vec![0u8; 4 * 2 * 2];
        let wav = pcm_to_wav(&pcm, 48_000, 2);

        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(u32::from_le_bytes(wav[40..44].try_into().unwrap()), 16);
        assert_eq!(&wav[44..], pcm.as_slice());
        assert!(SoundData::from_bytes(&wav).can_play());
    }

    /// `hw_backend_label` is also the "download this frame from GPU memory" test, so software
    /// formats must map to None and every candidate backend's surface format must be labeled.
    #[test]
    fn hardware_surface_formats_are_labeled_and_software_formats_are_not() {
        use ffmpeg_next::format::Pixel;

        for software in [Pixel::YUV420P, Pixel::NV12, Pixel::P010LE, Pixel::RGBA] {
            assert_eq!(super::hw_backend_label(software), None);
        }
        for hardware in [Pixel::VIDEOTOOLBOX, Pixel::D3D11, Pixel::VAAPI, Pixel::VDPAU] {
            assert!(super::hw_backend_label(hardware).is_some());
        }
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        const _: () = assert!(!super::HW_DEVICE_CANDIDATES.is_empty());
    }

    #[test]
    fn playback_limit_never_extends_past_the_source() {
        assert_eq!(limited_frame_count(144, 30.0, Some(10.0)), 144);
        assert_eq!(limited_frame_count(300, 30.0, Some(4.0)), 120);
        assert_eq!(limited_frame_count(144, 30.0, None), 144);
    }

    #[test]
    fn legacy_options_preserve_ping_pong_and_forward_loop_behavior() {
        let ping_pong = MoviePlayer::legacy(vec!["one.webm".to_string()], true);
        assert_eq!(ping_pong.end_behavior(), MovieEndBehavior::PingPong);
        assert_eq!(ping_pong.next_index(), None);

        let forward_loop =
            MoviePlayer::legacy(vec!["one.webm".to_string(), "two.webm".to_string()], false);
        assert_eq!(forward_loop.end_behavior(), MovieEndBehavior::Loop);
        assert_eq!(forward_loop.next_index(), Some(1));
    }

    #[test]
    fn ordered_sequence_can_stop_or_wrap() {
        let paths = vec!["one.webm".to_string(), "two.webm".to_string()];
        let mut once = MoviePlayer::new(
            paths.clone(),
            MovieOptions {
                end_behavior: MovieEndBehavior::Stop,
                ..MovieOptions::default()
            },
        )
        .unwrap();
        once.advance_to(1);
        assert_eq!(once.next_index(), None);
        once.finish();
        assert!(once.is_finished());

        let mut looping = MoviePlayer::new(
            paths,
            MovieOptions {
                end_behavior: MovieEndBehavior::Loop,
                direction: PlaybackDirection::Reverse,
                ..MovieOptions::default()
            },
        )
        .unwrap();
        looping.advance_to(1);
        assert_eq!(looping.next_index(), Some(0));
        assert_eq!(looping.direction(), PlaybackDirection::Reverse);
    }

    #[test]
    fn custom_layout_uses_exact_destination_and_scale() {
        let layout = MovieLayout::Custom {
            dest: [24.0, 48.0],
            scale: [1.5, 0.75],
        };
        let transform = movie_transform(
            1920.0,
            1080.0,
            MovieViewport::new(800.0, 600.0, 100.0, 50.0),
            &layout,
        );
        assert_eq!(transform, ([24.0, 48.0], [1.5, 0.75]));
    }

    #[test]
    fn cross_fade_progress_uses_configured_duration() {
        let mut player = MoviePlayer::new(
            vec!["one.webm".to_string(), "two.webm".to_string()],
            MovieOptions {
                end_behavior: MovieEndBehavior::Loop,
                transition: MovieTransition::CrossFade {
                    duration_seconds: 2.0,
                },
                ..MovieOptions::default()
            },
        )
        .unwrap();
        player.begin_transition(1);
        player.update_transition(0.5);
        assert_eq!(player.fading_into_index(), Some(1));
        assert_eq!(player.fading_alpha(), 0.25);
        assert_eq!(player.complete_transition(), Some(1));
        assert_eq!(player.current_index(), 1);
    }

    #[test]
    fn embedded_movie_audio_is_detected_and_decoded() {
        let audio = decode_embedded_audio(&crate::paths::game_path_string("movies/_fixtures/with_audio.mp4"), Some(0.05))
            .expect("embedded AAC audio should decode")
            .expect("movie should contain an audio stream");
        assert!(audio.can_play());
    }

    #[test]
    fn embedded_movie_audio_can_be_extracted_on_the_worker() {
        let state = start_embedded_audio_decode(
            crate::paths::game_path_string("movies/_fixtures/with_audio.mp4"),
            Some(0.05),
        );
        let EmbeddedAudioState::Loading(receiver) = state else {
            panic!("audio extraction should be queued on the worker");
        };
        let audio = receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("audio worker should respond")
            .expect("embedded AAC audio should decode")
            .expect("movie should contain an audio stream");
        assert!(audio.can_play());
    }

    fn decode_leading_frames(path: &str, count: usize) -> Vec<(usize, super::RawFrame)> {
        let manager = super::VideoDecoderManager::new();
        manager.load_video(path);
        for i in 0..count {
            manager.request_frame(i);
        }
        let mut frames = Vec::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        while frames.len() < count && std::time::Instant::now() < deadline {
            if let Ok(response) = manager
                .response_receiver
                .recv_timeout(Duration::from_millis(250))
            {
                frames.push((response.frame_index, response.frame));
            }
        }
        frames.sort_by_key(|(index, _)| *index);
        frames.truncate(count);
        frames
    }

    /// Playback must look identical whether or not hardware decoding is active.
    /// Covers both codec families the game ships: HEVC 10-bit (mp4) and VP9 8-bit (webm).
    #[test]
    fn hardware_and_software_decoding_produce_matching_frames() {
        for path in [
            "movies/_fixtures/with_audio.mp4",
            "movies/_fixtures/silent.webm",
        ] {
            let default_frames = decode_leading_frames(path, 3);
            assert_eq!(default_frames.len(), 3, "no frames decoded for {path}");

            std::env::set_var("GAME_DISABLE_HW_DECODE", "1");
            let software_frames = decode_leading_frames(path, 3);
            std::env::remove_var("GAME_DISABLE_HW_DECODE");
            assert_eq!(
                software_frames.len(),
                3,
                "no software-decoded frames for {path}"
            );

            for ((default_index, default_frame), (software_index, software_frame)) in
                default_frames.iter().zip(&software_frames)
            {
                assert_eq!(default_index, software_index);
                assert_eq!(default_frame.width, software_frame.width);
                assert_eq!(default_frame.height, software_frame.height);
                let total_difference: u64 = default_frame
                    .pixels
                    .iter()
                    .zip(&software_frame.pixels)
                    .map(|(a, b)| u64::from(a.abs_diff(*b)))
                    .sum();
                let mean_difference =
                    total_difference as f64 / default_frame.pixels.len() as f64;
                assert!(
                    mean_difference < 3.0,
                    "hardware/software decode mismatch for {path} frame {default_index}: \
                     mean channel difference {mean_difference:.2}"
                );
            }
        }
    }

    /// The loop contract: decoding to end of stream reports the container's true frame count
    /// (so playback wraps exactly after the real final frame instead of a duration estimate),
    /// and a wrap-around request afterwards is served, delivering the opening frames again.
    #[test]
    fn decoder_reports_true_frame_count_then_serves_wrap_requests() {
        let manager = super::VideoDecoderManager::new();
        manager.load_video("movies/_fixtures/loop.webm");

        // Extend demand in small steps (inside the fast-skip catch-up gap) until the true
        // count is known AND every frame up to it was delivered. (The persistent frame-count
        // cache may report the count immediately at load, before decoding gets there.)
        let mut highest_requested = 8usize;
        manager.request_frame(highest_requested);
        let mut highest_received = 0usize;
        let mut actual_count: Option<usize> = None;
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        while std::time::Instant::now() < deadline {
            while let Some((index, _frame)) = manager.try_get_frame() {
                highest_received = highest_received.max(index);
            }
            if let Some(count) = manager.try_get_end_of_stream() {
                actual_count = Some(count);
            }
            if actual_count.is_some_and(|count| highest_received + 1 >= count) {
                break;
            }
            if highest_requested < highest_received + 20 {
                highest_requested = highest_received + 20;
                manager.request_frame(highest_requested);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let actual_count = actual_count.expect("decoder never reported its true frame count");
        assert!(actual_count > 0);
        assert_eq!(
            highest_received,
            actual_count - 1,
            "every frame up to the true final frame must have been delivered"
        );

        // The next loop's opening frames must arrive after the deferred wrap rewind.
        for index in 0..3 {
            manager.request_frame(index);
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        let mut delivered = [false; 3];
        while !delivered.iter().all(|&got| got) && std::time::Instant::now() < deadline {
            while let Some((index, _frame)) = manager.try_get_frame() {
                if index < 3 {
                    delivered[index] = true;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            delivered.iter().all(|&got| got),
            "wrapped opening frames were not delivered after end of stream"
        );
    }

    /// Until the decoder confirms the container's true frame count, the duration-based
    /// estimate must not act as a wrap boundary — but an authored `$limit` below the estimate
    /// is a deliberate boundary that needs no confirmation. Confirmation replaces the estimate
    /// in both directions (overshoot and undershoot) and then reapplies the limit.
    #[test]
    fn estimated_frame_count_is_never_a_boundary_until_confirmed() {
        let manager = std::rc::Rc::new(super::VideoDecoderManager::new());
        let mut video =
            super::start_decoding_video_threaded("movies/_fixtures/loop.webm", manager, false, None);
        let estimate = video.total_frames;
        assert!(estimate > 0);
        assert!(!video.wrap_boundary_confirmed());

        // Undershooting estimate: the true count grows the boundary.
        video.apply_actual_frame_count(estimate + 5);
        assert!(video.wrap_boundary_confirmed());
        assert_eq!(video.total_frames, estimate + 5);

        // Overshooting estimate: the true count shrinks it.
        video.apply_actual_frame_count(estimate.saturating_sub(5).max(1));
        assert_eq!(video.total_frames, estimate.saturating_sub(5).max(1));

        // A `$limit` below the duration estimate is trusted without confirmation, and stays
        // authoritative when the confirmed count exceeds it.
        let manager = std::rc::Rc::new(super::VideoDecoderManager::new());
        let mut limited = super::start_decoding_video_threaded(
            "movies/_fixtures/loop.webm",
            manager,
            false,
            Some(0.2),
        );
        let limit_frames = limited.total_frames;
        assert!(limit_frames < limited.total_duration_in_frames);
        assert!(limited.wrap_boundary_confirmed());
        limited.apply_actual_frame_count(limit_frames + 100);
        assert_eq!(limited.total_frames, limit_frames);
    }

    #[test]
    fn movie_without_audio_remains_silent() {
        let audio = decode_embedded_audio(
            &crate::paths::game_path_string("movies/_fixtures/silent.webm"),
            Some(0.05),
        )
        .expect("silent movie should still open");
        assert!(audio.is_none());
    }
}
