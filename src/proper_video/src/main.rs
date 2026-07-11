use ggez::{
    conf::{WindowMode, WindowSetup},
    event::{self, EventHandler},
    graphics::{self, Color, DrawParam, Image},
    Context, ContextBuilder, GameResult,
};

// Import necessary modules from ffmpeg-next
use ffmpeg_next as ffmpeg;

// The path to your video file within the `resources` directory.
// CHANGE THIS to your video's filename.
const VIDEO_PATH: &str = "/Users/esse/Desktop/game/src/proper_video/resources/Susie_00035.webm";

struct VideoPlayerState {
    /// All preloaded video frames
    frames: Vec<Image>,
    /// Current frame index
    current_frame_index: usize,
    /// The target time for one frame (e.g., 1.0 / 30.0 for 30 FPS).
    frame_duration: f32,
    /// Frame interpolation factor (0.0 = previous frame, 1.0 = current frame)
    interpolation_factor: f32,
    /// Start time of video playback
    start_time: std::time::Instant,
    /// Total number of frames
    total_frames: usize,
    /// Whether video is playing
    is_playing: bool,
}

impl VideoPlayerState {
    fn new(ctx: &mut Context, video_path: &str) -> GameResult<Self> {
        println!("🎬 Starting video preload...");
        
        // --- 1. Initialize FFmpeg and open the video file ---
        ffmpeg::init().expect("Failed to initialize FFmpeg");

        let mut input_context =
            ffmpeg::format::input(video_path).expect("Failed to open video file");

        // --- 2. Find the best video stream in the file ---
        let video_stream = input_context
            .streams()
            .best(ffmpeg::media::Type::Video)
            .ok_or_else(|| ffmpeg::Error::StreamNotFound)
            .expect("No video stream found");

        let stream_index = video_stream.index();

        // --- 3. Calculate frame duration from the stream's frame rate ---
        let frame_rate = video_stream.avg_frame_rate();
        let frame_duration = if frame_rate.0 > 0 && frame_rate.1 > 0 {
            (frame_rate.1 as f32) / (frame_rate.0 as f32) // This gives us seconds per frame
        } else {
            1.0 / 30.0 // Default to 30 FPS if not specified
        };
        
        let actual_fps = 1.0 / frame_duration;
        println!("📊 Video frame rate: {}/{} = {:.2} FPS", frame_rate.0, frame_rate.1, actual_fps);
        println!("⏱️  Frame duration: {:.4} seconds", frame_duration);

        // --- 4. Set up the decoder for the video stream ---
        let codec_context =
            ffmpeg::codec::context::Context::from_parameters(video_stream.parameters())
                .expect("Failed to create codec context");
        let mut decoder = codec_context
            .decoder()
            .video()
            .expect("Failed to create video decoder");

        // --- 5. Set up the scaler to convert frames to RGBA format ---
        let mut scaler = ffmpeg::software::scaling::Context::get(
            decoder.format(),
            decoder.width(),
            decoder.height(),
            ffmpeg::format::Pixel::RGBA,
            decoder.width(),
            decoder.height(),
            ffmpeg::software::scaling::Flags::LANCZOS | 
            ffmpeg::software::scaling::Flags::ACCURATE_RND,
        )
        .expect("Failed to create scaling context");

        // --- 6. Preload ALL frames into memory ---
        println!("🔄 Preloading frames...");
        let mut frames = Vec::new();
        let mut frame_count = 0;
        
        // Read all packets and decode all frames
        for (stream, packet) in input_context.packets() {
            if stream.index() == stream_index {
                decoder.send_packet(&packet).expect("Failed to send packet to decoder");
                
                // Decode all available frames from this packet
                loop {
                    let mut decoded_frame = ffmpeg::frame::Video::empty();
                    match decoder.receive_frame(&mut decoded_frame) {
                        Ok(()) => {
                            // Convert frame to RGBA
                            let mut rgba_frame = ffmpeg::frame::Video::empty();
                            scaler.run(&decoded_frame, &mut rgba_frame)
                                .expect("Scaler failed");

                            // Pack RGBA data tightly (remove stride) before creating ggez Image
                            let w = rgba_frame.width() as usize;
                            let h = rgba_frame.height() as usize;
                            let stride = rgba_frame.stride(0) as usize; // bytes per row in source
                            let src = rgba_frame.data(0);
                            let mut packed = vec![0u8; w * h * 4];
                            for y in 0..h {
                                let src_start = y * stride;
                                let dst_start = y * w * 4;
                                packed[dst_start..dst_start + w * 4]
                                    .copy_from_slice(&src[src_start..src_start + w * 4]);
                            }

                            // Create ggez Image from tightly-packed pixels
                            let image = Image::from_pixels(
                                ctx,
                                &packed,
                                graphics::ImageFormat::Rgba8UnormSrgb,
                                w as u32,
                                h as u32,
                            );
                            
                            frames.push(image);
                            frame_count += 1;
                            
                            if frame_count % 100 == 0 {
                                println!("📦 Loaded {} frames...", frame_count);
                            }
                        }
                        Err(ffmpeg::Error::Other { errno: -541478725 }) => { // AVERROR_EOF
                            // End of stream
                            break;
                        }
                        Err(ffmpeg::Error::Other { errno: -11 }) => { // AVERROR_EAGAIN
                            // Need more data - this is normal, continue to next packet
                            break;
                        }
                        Err(ffmpeg::Error::Other { errno: 35 }) => { // EAGAIN on some systems
                            // Resource temporarily unavailable - this is normal, continue to next packet
                            break;
                        }
                        Err(e) => {
                            // For any other error, just continue to next packet
                            // This handles various system-specific error codes
                            break;
                        }
                    }
                }
            }
        }
        
        // Flush any remaining frames from the decoder
        decoder.send_eof().expect("Failed to send EOF to decoder");
        loop {
            let mut decoded_frame = ffmpeg::frame::Video::empty();
            match decoder.receive_frame(&mut decoded_frame) {
                Ok(()) => {
                    // Convert frame to RGBA
                    let mut rgba_frame = ffmpeg::frame::Video::empty();
                    scaler.run(&decoded_frame, &mut rgba_frame)
                        .expect("Scaler failed");

                    // Pack RGBA data tightly (remove stride) before creating ggez Image
                    let w = rgba_frame.width() as usize;
                    let h = rgba_frame.height() as usize;
                    let stride = rgba_frame.stride(0) as usize; // bytes per row in source
                    let src = rgba_frame.data(0);
                    let mut packed = vec![0u8; w * h * 4];
                    for y in 0..h {
                        let src_start = y * stride;
                        let dst_start = y * w * 4;
                        packed[dst_start..dst_start + w * 4]
                            .copy_from_slice(&src[src_start..src_start + w * 4]);
                    }

                    // Create ggez Image from tightly-packed pixels
                    let image = Image::from_pixels(
                        ctx,
                        &packed,
                        graphics::ImageFormat::Rgba8UnormSrgb,
                        w as u32,
                        h as u32,
                    );
                    
                    frames.push(image);
                    frame_count += 1;
                    
                    if frame_count % 100 == 0 {
                        println!("📦 Loaded {} frames...", frame_count);
                    }
                }
                Err(ffmpeg::Error::Other { errno: -541478725 }) => { // AVERROR_EOF
                    // End of stream
                    break;
                }
                Err(_) => {
                    // Any other error means no more frames
                    break;
                }
            }
        }
        
        println!("✅ Preload complete! Loaded {} frames", frame_count);
        println!("🎬 Starting video playback...");

        Ok(Self {
            frames,
            current_frame_index: 0,
            frame_duration,
            interpolation_factor: 0.0,
            start_time: std::time::Instant::now(),
            total_frames: frame_count,
            is_playing: true,
        })
    }

    /// Get the current frame for display
    fn get_current_frame(&self) -> Option<&Image> {
        self.frames.get(self.current_frame_index)
    }
}

impl EventHandler for VideoPlayerState {
    fn update(&mut self, _ctx: &mut Context) -> GameResult {
        if !self.is_playing || self.frames.is_empty() {
            return Ok(());
        }

        // Drive playback from wall-clock time since start to avoid large initial delta
        let elapsed = self.start_time.elapsed().as_secs_f32();
        let frame_pos = elapsed / self.frame_duration; // e.g. 10.25 means frame 10 with 0.25 interp
        let new_index = (frame_pos.floor() as usize) % self.total_frames;
        self.interpolation_factor = (frame_pos.fract()).clamp(0.0, 1.0);
        self.current_frame_index = new_index;

        // Debug timing information (only print occasionally to avoid spam)
        static mut DEBUG_COUNTER: u32 = 0;
        unsafe {
            DEBUG_COUNTER += 1;
            if DEBUG_COUNTER % 60 == 0 {
                println!(
                    "🎬 Frame: {}/{} | Elapsed: {:.2}s | Interp: {:.2} | FPS: {:.1}",
                    self.current_frame_index,
                    self.total_frames,
                    elapsed,
                    self.interpolation_factor,
                    1.0 / self.frame_duration
                );
            }
        }

        Ok(())
    }

    fn draw(&mut self, ctx: &mut Context) -> GameResult {
        let mut canvas = graphics::Canvas::from_frame(ctx, Color::BLACK);

        if let Some(frame) = self.get_current_frame() {
            let (win_width, win_height) = ctx.gfx.drawable_size();

            // Calculate scale to fit the video frame within the window while maintaining aspect ratio
            let scale_x = win_width / frame.width() as f32;
            let scale_y = win_height / frame.height() as f32;
            let scale = scale_x.min(scale_y); // Use the smaller scale factor to fit

            // Center the video
            let dest_x = (win_width - frame.width() as f32 * scale) / 2.0;
            let dest_y = (win_height - frame.height() as f32 * scale) / 2.0;

            // Draw only the current frame to avoid blending artifacts/flicker
            canvas.draw(
                frame,
                DrawParam::new().dest([dest_x, dest_y]).scale([scale, scale]),
            );
        }

        canvas.finish(ctx)
    }
}

pub fn main() -> GameResult {
    let (mut ctx, event_loop) = ContextBuilder::new("video_test", "ggez")
        .window_setup(WindowSetup::default().title("GGEZ Video Test"))
        .window_mode(WindowMode::default().dimensions(1280.0, 720.0).resizable(true))
        .add_resource_path("./resources")
        .build()?;

    let state = VideoPlayerState::new(&mut ctx, VIDEO_PATH)?;
    event::run(ctx, event_loop, state)
}
