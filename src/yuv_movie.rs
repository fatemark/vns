use ggez::{
    conf::{WindowMode, WindowSetup},
    event::{self, EventHandler},
    graphics::{self, Color, DrawParam, Image},
    Context, ContextBuilder, GameResult,
};
use rand::seq::index;

use std::path::Path;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver},
    Arc,
};
use std::collections::VecDeque;

use std::thread::{self, JoinHandle};

// Import necessary modules from ffmpeg-next
use ffmpeg_next::{self as ffmpeg, ffi::EWOULDBLOCK};
use ffmpeg_next::ffi::AVDiscard;




struct RawFrame {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}



pub struct DecodedVideo {
    /// Frames that have been converted to `ggez::Image` and are ready for display.
    pub frames: std::collections::HashMap<usize, Image>,

    pub requested_frames : std::collections::HashSet<usize>,
    /// Decoder manager reference
    decoder_manager: Arc<VideoDecoderManager>,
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
}
pub struct UpdateVideoResult {
    pub dirty: bool,
    pub end_video: bool,
    pub pre_end_video_transition: Option<bool>,
}


enum DecoderCommand {
    LoadVideo(String),             // Load a specific video file
    RequestFrame(usize),           // Request a specific frame to be decoded
    ReleaseFrame(()),           // Release a frame from memory
    SeekToStart,
    SetForward,
    StartReverse,
    Stop,                          // Stop the decoder thread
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
    pts: i64,
}

// Manages the communication with the decoder thread
pub struct VideoDecoderManager {
    command_sender: mpsc::Sender<DecoderCommand>,
    response_receiver: mpsc::Receiver<DecoderResponse>,
    recycle_sender: mpsc::Sender<Vec<u8>>, 

    thread_handle: JoinHandle<()>,
    stop_signal: Arc<AtomicBool>,
}

impl VideoDecoderManager {
    pub fn new() -> Self {
        let (cmd_sender, cmd_receiver) = mpsc::channel::<DecoderCommand>();
        let (resp_sender, resp_receiver) = mpsc::channel::<DecoderResponse>();
        let stop_signal = Arc::new(AtomicBool::new(false));

        let (recycle_sender, recycle_receiver) = mpsc::channel::<Vec<u8>>();


        let stop_signal_clone = stop_signal.clone();
        
        let thread_handle = thread::spawn(move || {
            println!("🎬 Decoder thread started");
            let mut current_video: Option<(ffmpeg::format::context::Input, ffmpeg::codec::decoder::Video)> = None;
            let mut scaler: Option<ffmpeg::software::scaling::Context> = None;

            // Forward state, sequential decoding progress and demand
            let mut last_decoded_index: usize = 0;
            let mut desired_max_index: Option<usize> = None;


            // reverse state
            let mut playback_mode = PlaybackMode::Forward;
            let mut fps: f64 = 30.0;
            let mut skip_to_index_before_decoding: Option<usize> = None;

            let mut time_base_num: i64 = 1;
            let mut time_base_den: i64 = 30000;

            // Initialize FFmpeg
            if let Err(e) = ffmpeg::init() {
                eprintln!("Could not initialize FFmpeg: {}", e);
                return;
            }
            
            loop {
                if stop_signal_clone.load(Ordering::Relaxed) {
                    println!("🎬 Decoder thread stopping");
                    break;
                }
                
                // Drain at most one command per iteration to stay responsive
                match cmd_receiver.try_recv() {
                    Ok(DecoderCommand::LoadVideo(path)) => {
                        println!("🎬 Loading video: {}", path);
                        current_video = Self::load_video_file(&path);
                        if let Some((ref input_ctx, ref decoder)) = current_video {

                            // Compute FPS for time-based seeking
                            if let Some(stream) = input_ctx.streams().best(ffmpeg::media::Type::Video) {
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

                        // Also reset reverse state
                        playback_mode = PlaybackMode::Forward;

                    },
                    Ok(DecoderCommand::ClearRequests) => {
                        desired_max_index = None;
                        skip_to_index_before_decoding = None;
                        println!("🎬 Cleared all pending frame requests");
                    },
                    Ok(DecoderCommand::RequestFrame(index)) => {
                        println!("🎬 Frame request received for index {}", index);
                        match playback_mode {
                            PlaybackMode::Forward => {
                                skip_to_index_before_decoding = None;
                                // Forward playback: backward requests mean wrap-around -> rewind to start
                                if index < last_decoded_index {
                                    if let Some((ref mut input_context, ref mut decoder)) = current_video {
                                        let _ = input_context.seek(0, i64::MIN..i64::MAX);
                                        decoder.flush();
                                        last_decoded_index = 0;
                                        println!("🎬 Decoder rewound due to wrap request to {}", index);
                                    }
                                    desired_max_index = Some(index);
                                } else {
                                    desired_max_index = Some(desired_max_index.map_or(index, |m| m.max(index)));
                                }
                            }
                            PlaybackMode::Reverse => {
                                if let Some((ref mut input_context, ref mut decoder)) = current_video {
                                    // Seek close to the requested frame by time to reduce catch-up decoding
                                    let safety_frames = 5;
                                    if fps > 0.0 {
                                        let start_idx = index.saturating_sub(safety_frames);
                                        let secs = (start_idx as f64) / fps;
                                        let ts: i64 = (secs * ffmpeg::ffi::AV_TIME_BASE as f64) as i64;

                                        println!("🎬 Decoder seeking (global) to {} ({}s) for frame {} with fps: {}",
                                                ts, secs, index, fps);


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
                                println!("🎬 Decoder reverse request for frame {}, decoding up to {}", index, desired_max_index.unwrap());
                            }
                        }
                    },
                    Ok(DecoderCommand::SetForward) => {
                        playback_mode = PlaybackMode::Forward;
                        if let Some((ref mut input_context, ref mut decoder)) = current_video {
                            // Seek to container start and flush decode state
                            let _ = input_context.seek(0, i64::MIN..i64::MAX);
                            decoder.flush();
                            last_decoded_index = 0;
                            desired_max_index = None;
                            println!("🎬 Decoder rewound to start");
                        }
                        println!("🎬 Switched to forward mode");
                    },
                    Ok(DecoderCommand::StartReverse) => {
                        playback_mode = PlaybackMode::Reverse;

                        desired_max_index = None;
                        println!("🎬 Switched to reverse mode");
                    },
                    Ok(DecoderCommand::ReleaseFrame(_)) => {
                        // No-op here; memory is owned by receiver side
                    },
                    Ok(DecoderCommand::SeekToStart) => {
                        if let Some((ref mut input_context, ref mut decoder)) = current_video {
                            // Seek to container start and flush decode state
                            let _ = input_context.seek(0, i64::MIN..i64::MAX);
                            decoder.flush();
                            last_decoded_index = 0;
                            desired_max_index = None;
                            println!("🎬 Decoder rewound to start");
                        }
                    },
                    Ok(DecoderCommand::Stop) => {
                        println!("🎬 Decoder received stop command");
                        break;
                    },
                    Err(mpsc::TryRecvError::Empty) => {
                        // No immediate command; fall through to decoding work below
                    },
                    Err(mpsc::TryRecvError::Disconnected) => {
                        println!("🎬 Command channel disconnected");
                        break;
                    }
                }

                // If we have demand, decode forward toward desired_max_index
                if let Some((ref mut input_context, ref mut decoder)) = current_video.as_mut() {

  
                    if let Some(max_idx) = desired_max_index {
                        let mut progressed = false;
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
                            }
                            

                        if let Some((pts, frame)) = Self::decode_next_frame_sequential(input_context, decoder, false, &recycle_receiver) {
                            // Calculate frame index from its actual timestamp
                            let frame_time = pts as f64 * time_base_num as f64 / time_base_den as f64;
                            let frame_index = (frame_time * fps).round() as usize;
                            last_decoded_index = frame_index;

                            let _ = resp_sender.send(DecoderResponse {
                                frame_index,
                                pts,
                                frame: frame.unwrap(),
                            });
                            // last_decoded_index is now accurate, but we need to handle the next iteration
                            // For simplicity, we just increment. A more robust solution might re-calculate every time.
                            println!("✅ Decoded frame {} (pts {})", frame_index, pts);
                            last_decoded_index += 1; 
                            progressed = true;
                        } else {
                            break;
                        }
                            

                        }
                        if !progressed {
                            std::thread::sleep(std::time::Duration::from_millis(1));
                        }
                    } else {
                        std::thread::sleep(std::time::Duration::from_millis(2));
                    }
 
                } else {
                    // Nothing to do yet
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
            }
            
            println!("🎬 Decoder thread terminated");
        });
        
        VideoDecoderManager {
            command_sender: cmd_sender,
            response_receiver: resp_receiver,
            recycle_sender,
            thread_handle,
            stop_signal,
        }
    }

    pub fn recycle_buffer(&self, buffer: Vec<u8>) {
        let _ = self.recycle_sender.send(buffer);
    }




    
    // Helper methods for the decoder thread
    fn load_video_file(path: &str) -> Option<(ffmpeg::format::context::Input, ffmpeg::codec::decoder::Video)> {
        let resource_path = Path::new("resources/").join(path.trim_start_matches('/'));
        let full_path = resource_path.to_str().expect("Failed to create video path string");
        
        // Open input context
        let input_context = match ffmpeg::format::input(full_path) {
            Ok(ctx) => ctx,
            Err(e) => {
                eprintln!("Failed to open video file '{}': {}", full_path, e);
                return None;
            }
        };
        
        // Find video stream
        let video_stream = match input_context
            .streams()
            .best(ffmpeg::media::Type::Video)
            .ok_or_else(|| ffmpeg::Error::StreamNotFound) {
                Ok(stream) => stream,
                Err(_) => {
                    eprintln!("No video stream found in '{}'", full_path);
                    return None;
                }
            };
            
        // Create decoder
        let codec_context = match ffmpeg::codec::context::Context::from_parameters(video_stream.parameters()) {
            Ok(ctx) => ctx,
            Err(e) => {
                eprintln!("Failed to create codec context: {}", e);
                return None;
            }
        };
        
        let mut decoder = match codec_context.decoder().video() {
            Ok(dec) => dec,
            Err(e) => {
                eprintln!("Failed to create video decoder: {}", e);
                return None;
            }
        };

        // Enable frame-threading (0 = auto threads)
        #[allow(unused)]
        {
            use ffmpeg::codec::threading::{Config, Type};
            let _ = decoder.set_threading(Config { kind: Type::Frame, count: 0 });
        }
        
        Some((input_context, decoder))
    }
    

    // Decode the next frame from the current demux/decoder state (no seeking).
    fn decode_next_frame_sequential(
        input_context: &mut ffmpeg::format::context::Input,
        decoder: &mut ffmpeg::codec::decoder::Video,
        just_progress_without_decoding: bool,
        recycle_receiver: &mpsc::Receiver<Vec<u8>>, // Add argument
    ) -> Option<(i64, Option<RawFrame>)> {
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

                let pts = decoded.timestamp().unwrap_or(0);

                if just_progress_without_decoding {
                    // We successfully decoded a frame to get its PTS.
                    // Return the PTS but no frame data.
                    return Some((pts, None));
                }


                let mut rgba_frame = ffmpeg::frame::Video::empty();
                let w = decoded.width() as usize;
                let h = decoded.height() as usize;
                let required_size = w * h * 4;

                let mut packed_pixels = match recycle_receiver.try_recv() {
                    Ok(mut vec) => {
                        if vec.capacity() < required_size {
                            vec![0u8; required_size] 
                        } else {
                            vec.resize(required_size, 0); 
                            vec
                        }
                    },
                    Err(_) => vec![0u8; required_size], 
                };

                let y_plane = decoded.data(0);
                let u_plane = decoded.data(1);
                let v_plane = decoded.data(2);

                let y_stride = decoded.stride(0);
                let u_stride = decoded.stride(1);
                let v_stride = decoded.stride(2);
                
                // let is_10bit = y_stride >= w * 2;

                // // Pack YUV into RGBA (R=Y, G=U, B=V, A=255)
                // // OPTIMIZATION: Split loops to avoid "if" check per pixel and optimize indexing
                // if is_10bit {
                //     for row in 0..h {
                //         // Pre-calculate row slices to avoid multiplication in inner loop
                //         let y_row = &y_plane[row * y_stride..];
                //         let u_row = &u_plane[(row / 2) * u_stride..];
                //         let v_row = &v_plane[(row / 2) * v_stride..];
                        
                //         // Get direct mutable slice to destination row
                //         let dest_row = &mut packed_pixels[row * w * 4..];

                //         for x in 0..w {
                //             // 10-bit data is 2 bytes per component (u16)
                //             // Y is full resolution
                //             let y_idx = x * 2;
                //             let y_val = u16::from_le_bytes([y_row[y_idx], y_row[y_idx + 1]]);

                //             // U and V are half resolution (4:2:0), so we divide x by 2
                //             // (x >> 1) * 2 is the byte offset
                //             let uv_idx = (x >> 1) * 2;
                //             let u_val = u16::from_le_bytes([u_row[uv_idx], u_row[uv_idx + 1]]);
                //             let v_val = u16::from_le_bytes([v_row[uv_idx], v_row[uv_idx + 1]]);

                //             // Bit-shift 10-bit (0-1023) down to 8-bit (0-255)
                //             // Write directly to destination slice
                //             let dest_idx = x * 4;
                //             dest_row[dest_idx]     = (y_val >> 2) as u8;
                //             dest_row[dest_idx + 1] = (u_val >> 2) as u8;
                //             dest_row[dest_idx + 2] = (v_val >> 2) as u8;
                //             dest_row[dest_idx + 3] = 255;
                //         }
                //     }
                // } else {
                    // 8-bit Optimized Path
                    for row in 0..h {
                        let y_offset = row * y_stride;
                        let uv_offset = (row / 2) * u_stride;
                        let dest_offset = row * w * 4;

                        // Create slices for the active width to help the optimizer
                        // U/V width is half of Y width (rounded up)
                        let uv_w = (w + 1) / 2;

                        let y_row = &y_plane[y_offset..y_offset + w];
                        let u_row = &u_plane[uv_offset..uv_offset + uv_w];
                        let v_row = &v_plane[uv_offset..uv_offset + uv_w];
                        let dest_row = &mut packed_pixels[dest_offset..dest_offset + w * 4];

                        let mut dest_chunks = dest_row.chunks_exact_mut(8); // 2 pixels * 4 bytes
                        let mut y_chunks = y_row.chunks_exact(2);           // 2 Y samples
                        let mut u_iter = u_row.iter();
                        let mut v_iter = v_row.iter();

                        // Process 2 pixels at a time to reduce U/V reads and loop overhead
                        while let (Some(dest), Some(y_pair), Some(&u), Some(&v)) = (
                            dest_chunks.next(),
                            y_chunks.next(),
                            u_iter.next(),
                            v_iter.next(),
                        ) {
                            // Pixel 1
                            dest[0] = y_pair[0];
                            dest[1] = u;
                            dest[2] = v;
                            dest[3] = 255;

                            // Pixel 2
                            dest[4] = y_pair[1];
                            dest[5] = u;
                            dest[6] = v;
                            dest[7] = 255;
                        }

                        // Handle remaining pixel if width is odd
                        let dest_rem = dest_chunks.into_remainder();
                        if !dest_rem.is_empty() {
                            if let (Some(&y), Some(&u), Some(&v)) = (
                                y_chunks.remainder().first(),
                                u_iter.next(),
                                v_iter.next(),
                            ) {
                                dest_rem[0] = y;
                                dest_rem[1] = u;
                                dest_rem[2] = v;
                                dest_rem[3] = 255;
                            }
                        }
                    }
                //}

                return Some((pts, Some(RawFrame {
                    width: w as u32,
                    height: h as u32,
                    pixels: packed_pixels,
                })));
            }
            // If we got here without returning, keep reading packets
        }
        None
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
                println!("🎬 Fast-skip decoded frame {} (pts {})", last_index, pts);
                if last_index >= target_index {
                    break 'outer;
                }
            }
        }

        last_index
    }


    
    // Public API
    pub fn load_video(&self, path: &str) {
        let _ = self.command_sender.send(DecoderCommand::LoadVideo(path.to_string()));
    }
    
    pub fn request_frame(&self, index: usize) {
        let _ = self.command_sender.send(DecoderCommand::RequestFrame(index));
    }
    
    pub fn release_frame(&self, index: usize) {
        let _ = self.command_sender.send(DecoderCommand::ReleaseFrame(()));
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





pub fn create_video_decoder() -> Arc<VideoDecoderManager> {
    Arc::new(VideoDecoderManager::new())
}

pub fn start_decoding_video_threaded(
    video_path: &str, 
    decoder_manager: Arc<VideoDecoderManager>,
    double_loop: bool
) -> DecodedVideo {
    // Tell the decoder thread to load this video
    decoder_manager.load_video(video_path);
    
    let resource_path = Path::new("resources/").join(video_path.trim_start_matches('/'));
    let full_video_path = resource_path.to_str()
        .expect("Failed to create video path string")
        .to_owned();
        
    // Get video metadata
    let input_context = ffmpeg::format::input(&full_video_path)
        .expect("Failed to open video file for metadata");
    let video_stream = input_context.streams().best(ffmpeg::media::Type::Video).unwrap();
    
    let frame_rate = video_stream.avg_frame_rate();

    println!("DEBUG VIDEO INFO: Video has frame_rate: {} ", frame_rate);


    let frame_duration = (frame_rate.1 as f32) / (frame_rate.0 as f32);
    
    let total_frames = if video_stream.frames() > 0 { 
        video_stream.frames() as usize 
    } else { 
        // Estimate total frames from duration and frame rate
        let duration = input_context.duration() as f64 / f64::from(ffmpeg::ffi::AV_TIME_BASE);
        let frame_rate_f64 = frame_rate.0 as f64 / frame_rate.1 as f64;

        println!("DEBUG VIDEO INFO: Video has frame_rate_f64: {} ", frame_rate);

        (duration * frame_rate_f64).ceil() as usize
    };
    println!("DEBUG VIDEO INFO: Video has approximately {} frames", total_frames);
    
    let actual_fps = 1.0 / frame_duration;
    let index_to_start_fading = if total_frames > 0 {
        total_frames.saturating_sub(actual_fps as usize * 2) // Start fading 2 seconds before end
    } else {
        0
    };
        
    println!("DEBUG VIDEO INFO: Video has approximately {} frames", total_frames);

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
        total_frames,
        index_to_start_fading,
        frame_cache_size: 10,  // Keep frames in memory
        reverse_frame_cache_size: 40,
        double_loop,
        all_frames_loaded: false,
        is_currently_reversing: false,
    }
}

impl DecodedVideo {
    /// Checks for new frames from the decoder and converts them to images.
    pub fn update_texture_cache(&mut self, ctx: &mut Context) {
        // Process any frames received from the decoder
        while let Some((index, raw_frame)) = self.decoder_manager.try_get_frame() {
            let image = Image::from_pixels(
                ctx,
                &raw_frame.pixels,
                graphics::ImageFormat::Rgba8Unorm, 
                raw_frame.width,
                raw_frame.height,
            );

            self.decoder_manager.recycle_buffer(raw_frame.pixels);

            println!("✅ Loaded frame {} into texture cache", index);
            self.frames.insert(index, image);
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
                        println!("🗑️ Released frame {} (reversing)", frame_idx);
                    } else {
                     //   println!("🎬 Did not release frame {} (reversing)", frame_idx);
                    }
                }

            } else {

                let total = self.total_frames;
                let max_index_fake = self.current_frame_index + self.frame_cache_size;
                let min_allowed = if max_index_fake > total { max_index_fake % total } else { 0 };

                
                
                let max_allowed = if self.double_loop && self.current_frame_index > self.total_frames.saturating_sub(self.reverse_frame_cache_size) {
                        self.current_frame_index.saturating_sub(self.reverse_frame_cache_size)
                    }  else { self.current_frame_index };
                
                

                for &frame_idx in self.frames.keys() {
                    if frame_idx > min_allowed && frame_idx < max_allowed {
                        to_remove.push(frame_idx);
                        println!("🗑️ Released frame {}", frame_idx);

                    } else {
                    //   println!("🎬 Did not release frame {}", frame_idx);
                    }
                }
            }

            for frame_idx in to_remove {
                self.frames.remove(&frame_idx);
            //    self.decoder_manager.release_frame(frame_idx);
            }
        }
        println!("Total frames loaded in cache: {}, total frames total: {}", self.frames.len(), self.total_frames);
    }



}

// Update update_frame function
pub fn update_frame(video: &mut DecodedVideo) -> UpdateVideoResult {

    if video.is_currently_reversing {
        return update_frame_reversing(video);
    }

    // Drive playback from wall-clock time since start to avoid large initial delta
    let elapsed = video.start_time.elapsed().as_secs_f32();
    let frame_pos = elapsed / video.frame_duration; // e.g. 10.25 means frame 10 with 0.25 interp
    let new_index = frame_pos.floor() as usize;
    video.interpolation_factor = (frame_pos.fract()).clamp(0.0, 1.0);
    
    let available = video.frames.contains_key(&new_index);
    
    // If we're about to show a new frame, request upcoming frames
    if new_index != video.current_frame_index {



       // let ahead: usize = video.frame_cache_size; // ~1s at 30fps
        for i in 1..=video.frame_cache_size {

            // if video.double_loop && video.all_frames_loaded {
            //     break;
            // }

            let index_to_load = new_index + i;
            
            if video.double_loop && index_to_load >= video.total_frames {
                break;
            }


            let wrapped = index_to_load % video.total_frames;

            if !video.frames.contains_key(&wrapped)
                && !video.requested_frames.contains(&wrapped)
            {
                println!("⬇️ Requesting frame  {}", wrapped);

                video.requested_frames.insert(wrapped);
                video.decoder_manager.request_frame(wrapped);
            }
        }
    }
    
    
    if new_index >= video.total_frames {
        if video.double_loop {
            video.is_currently_reversing = true;
            video.start_time = std::time::Instant::now();
            video.all_frames_loaded = true;

            video.requested_frames.clear();
            video.decoder_manager.command_sender.send(DecoderCommand::StartReverse).unwrap();
            println!("🔄 Starting REVERSE");

            //  video.requested_frames.clear();
            return UpdateVideoResult { 
            dirty: false, 
            end_video: false, 
            pre_end_video_transition: None 
            };
        }


        video.current_frame_index = 0;
        video.start_time = std::time::Instant::now();
        return UpdateVideoResult { 
            dirty: true, 
            end_video: true, 
            pre_end_video_transition: Some(false) 
        };
    }
    
    if !available {
        println!("❌ Frame {} not yet available", new_index);
    }

    if video.current_frame_index == new_index {
        return UpdateVideoResult { 
            dirty: false, 
            end_video: false, 
            pre_end_video_transition: None
        };
    }
    
    video.current_frame_index = new_index;
    

    
    UpdateVideoResult { 
        dirty: true, 
        end_video: false, 
        pre_end_video_transition: Some(video.current_frame_index >= video.index_to_start_fading) 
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
    let new_index = video.total_frames - 1 - frame_pos.floor() as usize;
    video.interpolation_factor = (frame_pos.fract()).clamp(0.0, 1.0);
    
    let available = video.frames.contains_key(&new_index);
    
    // If we're about to show a new frame, request upcoming frames
    if new_index != video.current_frame_index && video.requested_frames.is_empty() {
       // let last_index_to_request = new_index - 3 * video.frame_cache_size;
        let mut current_index = new_index;
        let mut indexes_to_request = Vec::new();
        while current_index > 0 && indexes_to_request.len() < (video.reverse_frame_cache_size ) { // && current_index >= last_index_to_request {

            if !video.frames.contains_key(&current_index)
                && !video.requested_frames.contains(&current_index)
            {
                indexes_to_request.push(current_index);
            }
            current_index -=1;
        }

        if !indexes_to_request.is_empty() {

            indexes_to_request.reverse();

            println!("⬇️ CURRENT INDEX REQUEST single loop reversing  {}", current_index);

            video.decoder_manager.request_frame(current_index);

            for index in indexes_to_request.iter() {
                println!("⬇️ Requesting frame single loop reversing  {}", index);

                video.requested_frames.insert(*index);
            }
        }
    }



    if new_index <= 0 {
        println!("🔄 Ending REVERSE");

        video.decoder_manager.seek_to_start();
        video.is_currently_reversing = false;
        video.start_time = std::time::Instant::now();
        video.decoder_manager.command_sender.send(DecoderCommand::SetForward).unwrap();
        video.requested_frames.clear();
            return UpdateVideoResult { 
            dirty: false, 
            end_video: false, 
            pre_end_video_transition: None
        };
    }

    
    if !available {
        println!("❌ double loop reversing Frame {} not yet available", new_index);
    }

    if video.current_frame_index == new_index {
        return UpdateVideoResult { 
            dirty: false, 
            end_video: false, 
            pre_end_video_transition: None
        };
    }
    
    video.current_frame_index = new_index;
    

    
    UpdateVideoResult { 
        dirty: true, 
        end_video: false, 
        pre_end_video_transition: None // Some(video.current_frame_index >= video.index_to_start_fading) 
    }
}


pub fn reset_movie(video: &mut DecodedVideo) {
    // Rewind decoder and prime initial frames
    video.decoder_manager.clear_requests();

    video.decoder_manager.command_sender.send(DecoderCommand::SetForward).unwrap();

    video.decoder_manager.seek_to_start();

    video.current_frame_index = 0;
    video.start_time = std::time::Instant::now();
    video.interpolation_factor = 0.0;
    video.is_currently_reversing = false;
    video.requested_frames.clear();


    for i in 0..10 {
        if !video.frames.contains_key(&i) {
            println!("⬇️ Requesting frame in reset_movie  {}", i);
            video.decoder_manager.request_frame(i);
            video.requested_frames.insert(i);
        }
    }
    println!("🎬 Movie reset to start");
}


pub fn start_movie(video: &mut DecodedVideo) {
    // Same as reset for a fresh play

    video.current_frame_index = 0;
    video.start_time = std::time::Instant::now();
    video.interpolation_factor = 0.0;

    let mut neeeds_seek_to_start = false;
    for i in 0..10 {
        if !video.requested_frames.contains(&i) && !video.frames.contains_key(&i) {
            println!("⬇️ Requesting frame in start_movie  {}", i);
            video.decoder_manager.request_frame(i);
            video.requested_frames.insert(i);
            neeeds_seek_to_start = true;
        }
    }
    if (neeeds_seek_to_start) {
        video.decoder_manager.seek_to_start();

    }
    println!("🎬 Movie started");
}

