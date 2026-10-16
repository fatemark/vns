//! The optional startup splash sequence (`presentation.json` `splash.screens`), shown once
//! before the home page. Movies play through the shared `movie_playing_state` machinery — the
//! same decode/audio path as every other movie — while images, timing, and the black fade
//! overlay live here. While a sequence is active, `update_frame`/`draw_frame` hand the whole
//! tick to [`MainState::update_splash_frame`]/[`MainState::draw_splash_frame`] and the input
//! handlers route every event into [`MainState::splash_skip_requested`].

use super::*;
use crate::game_config::SplashScreenConfig;
use crate::MovieTransition;

// One screen's lifecycle. `Hold` covers the fade-free middle: an image's remaining display
// time, a looping movie's remaining loop time, or a play-once movie waiting for its clip end.
#[derive(Clone, Copy, Debug)]
enum SplashPhase {
    FadeIn { elapsed: f32 },
    Hold { elapsed: f32 },
    FadeOut { elapsed: f32 },
}

pub(crate) struct SplashPlayback {
    screens: Vec<SplashScreenConfig>,
    current: usize,
    phase: SplashPhase,
    // The first screen starts on the first update tick: starting a movie needs `&mut MainState`
    // for the audio path, which the constructor does not have.
    started: bool,
}

impl SplashPlayback {
    pub(crate) fn new(screens: Vec<SplashScreenConfig>) -> Option<Self> {
        if screens.is_empty() {
            return None;
        }
        Some(Self {
            screens,
            current: 0,
            phase: SplashPhase::Hold { elapsed: 0.0 },
            started: false,
        })
    }

    pub(crate) fn screens(&self) -> &[SplashScreenConfig] {
        &self.screens
    }

    fn current_screen(&self) -> &SplashScreenConfig {
        &self.screens[self.current]
    }

    // Alpha of the black overlay above the screen's content: 1 = fully black.
    fn overlay_alpha(&self) -> f32 {
        let screen = self.current_screen();
        match self.phase {
            SplashPhase::FadeIn { elapsed } => {
                let fade = screen.fade_in_seconds();
                if fade <= 0.0 {
                    0.0
                } else {
                    (1.0 - elapsed / fade).clamp(0.0, 1.0)
                }
            }
            SplashPhase::Hold { .. } => 0.0,
            SplashPhase::FadeOut { elapsed } => {
                let fade = screen.fade_out_seconds();
                if fade <= 0.0 {
                    1.0
                } else {
                    (elapsed / fade).clamp(0.0, 1.0)
                }
            }
        }
    }
}

// How long the Hold phase lasts; `None` means it ends on an event (a play-once movie's final
// frame) instead of a timer. Image/loop durations are totals, so both fades come out of them.
fn splash_hold_duration(screen: &SplashScreenConfig) -> Option<f32> {
    match screen {
        SplashScreenConfig::Image {
            duration_seconds, ..
        } => {
            Some((duration_seconds - screen.fade_in_seconds() - screen.fade_out_seconds()).max(0.0))
        }
        SplashScreenConfig::Movie {
            loop_seconds: Some(seconds),
            ..
        } => Some((seconds - screen.fade_in_seconds() - screen.fade_out_seconds()).max(0.0)),
        SplashScreenConfig::Movie {
            loop_seconds: None, ..
        } => None,
    }
}

impl MainState {
    // The whole update tick while a splash sequence is active. The shared per-frame services
    // (image cache, audio manager, pending movie audio, dev-api queues) have already run.
    pub(crate) fn update_splash_frame(&mut self, ctx: &mut Context) -> GameResult {
        // The first tick's delta contains all of MainState::new (decoder spawns, font/image
        // loading — easily over a second); unclamped it would swallow a short image screen
        // before anything was ever drawn. Hitches mid-sequence get the same protection.
        let delta = ctx.time.delta().as_secs_f32().min(0.25);

        if let Some(splash) = &mut self.splash {
            if !splash.started {
                splash.started = true;
                self.start_splash_screen(ctx)?;
            }
        }

        // Advance the active movie exactly like the standard movie block in update_frame.
        if self.movie_playing_state.playing_movie {
            let movie_update = self
                .movie_playing_state
                .current_movie
                .as_mut()
                .map(|movie| movie.update(ctx, &mut self.movie_playing_state.movies));

            if movie_update.as_ref().is_some_and(|update| update.dirty) {
                self.dirty = true;
            }
            if let Some((path, looped)) = movie_update
                .as_ref()
                .and_then(|update| update.embedded_audio_boundary.clone())
            {
                self.start_embedded_movie_audio(ctx, &path, looped);
            }

            // A play-once movie reached its final frame: that is the Hold phase's exit event.
            if movie_update.is_some_and(|update| update.finished) {
                self.movie_playing_state.playing_movie = false;
                self.pending_movie_audio = None;
                self.audio_manager.end_movie_music_mix();
                if let Err(error) = self.audio_manager.stop_video_audio(ctx) {
                    log::warn!("could not stop splash movie audio: {}", error);
                }
                self.hold_splash_movie_last_frame();
                let fading_out = matches!(
                    self.splash.as_ref().map(|splash| splash.phase),
                    Some(SplashPhase::FadeOut { .. })
                );
                if fading_out {
                    // Already leaving (skip); keep fading over the held last frame.
                } else {
                    self.enter_splash_fade_out(ctx)?;
                }
            }
        }

        // Tick the phase timer inside the borrow, then act on the outcome once it is released.
        enum PhaseOutcome {
            Stay,
            Fading,
            EnterFadeOut,
            Advance,
        }
        let outcome = {
            let Some(splash) = &mut self.splash else {
                return Ok(());
            };
            let screen = splash.current_screen().clone();
            match &mut splash.phase {
                SplashPhase::FadeIn { elapsed } => {
                    *elapsed += delta;
                    if *elapsed >= screen.fade_in_seconds() {
                        splash.phase = SplashPhase::Hold { elapsed: 0.0 };
                    }
                    PhaseOutcome::Fading
                }
                SplashPhase::Hold { elapsed } => {
                    *elapsed += delta;
                    // No dirty: images are static here, movies mark dirty per decoded frame.
                    match splash_hold_duration(&screen) {
                        Some(hold) if *elapsed >= hold => PhaseOutcome::EnterFadeOut,
                        _ => PhaseOutcome::Stay,
                    }
                }
                SplashPhase::FadeOut { elapsed } => {
                    *elapsed += delta;
                    if *elapsed >= screen.fade_out_seconds() {
                        PhaseOutcome::Advance
                    } else {
                        PhaseOutcome::Fading
                    }
                }
            }
        };
        match outcome {
            PhaseOutcome::Stay => {}
            PhaseOutcome::Fading => self.dirty = true,
            PhaseOutcome::EnterFadeOut => self.enter_splash_fade_out(ctx)?,
            PhaseOutcome::Advance => {
                self.dirty = true;
                self.advance_splash(ctx)?;
            }
        }

        Ok(())
    }

    // Begin the screen at `splash.current`: images warm the cache, movies start playing
    // (fullscreen, Stop for play-once / Loop for timed loops) with their embedded audio.
    fn start_splash_screen(&mut self, ctx: &mut Context) -> GameResult {
        let Some(splash) = &mut self.splash else {
            return Ok(());
        };
        let screen = splash.current_screen().clone();
        splash.phase = if screen.fade_in_seconds() > 0.0 {
            SplashPhase::FadeIn { elapsed: 0.0 }
        } else {
            SplashPhase::Hold { elapsed: 0.0 }
        };
        self.dirty = true;

        match &screen {
            SplashScreenConfig::Image { path, .. } => {
                self.image_cache.request(path);
            }
            SplashScreenConfig::Movie {
                path, loop_seconds, ..
            } => {
                let mut movie = MoviePlayer::new(
                    [path.clone()],
                    MovieOptions {
                        layout: MovieLayout::Fullscreen,
                        end_behavior: if loop_seconds.is_some() {
                            MovieEndBehavior::Loop
                        } else {
                            MovieEndBehavior::Stop
                        },
                        transition: MovieTransition::None,
                        ..MovieOptions::default()
                    },
                )
                .map_err(ggez::GameError::CustomError)?;

                let embedded_audio = movie.embedded_audio_boundary(0);
                if !movie.start(&mut self.movie_playing_state.movies) {
                    // No decoder for this path (should be impossible after config validation):
                    // drop the screen rather than the whole game.
                    log::warn!(
                        "splash movie '{}' has no decoder; skipping the screen",
                        path
                    );
                    return self.advance_splash(ctx);
                }
                self.movie_playing_state.current_movie = Some(movie);
                self.movie_playing_state.playing_movie = true;
                self.movie_playing_state.movie_playback_speed = 1.0;
                self.movie_playing_state.update_movie_after_reverse_flag = false;
                if let Some((audio_path, looped)) = embedded_audio {
                    self.start_embedded_movie_audio(ctx, &audio_path, looped);
                }
            }
        }

        Ok(())
    }

    fn enter_splash_fade_out(&mut self, ctx: &mut Context) -> GameResult {
        let Some(splash) = &mut self.splash else {
            return Ok(());
        };
        if splash.current_screen().fade_out_seconds() > 0.0 {
            splash.phase = SplashPhase::FadeOut { elapsed: 0.0 };
            self.dirty = true;
            Ok(())
        } else {
            self.advance_splash(ctx)
        }
    }

    // Player input during a skippable screen begins its fade-out; a second input during the
    // fade-out hard-cuts to the next screen. Non-skippable screens consume the input.
    pub(crate) fn splash_skip_requested(&mut self, ctx: &mut Context) -> GameResult {
        let Some(splash) = &self.splash else {
            return Ok(());
        };
        if !splash.started || !splash.current_screen().skippable() {
            return Ok(());
        }
        match splash.phase {
            SplashPhase::FadeOut { .. } => self.advance_splash(ctx),
            _ => self.enter_splash_fade_out(ctx),
        }
    }

    fn advance_splash(&mut self, ctx: &mut Context) -> GameResult {
        self.stop_splash_movie(ctx);
        let Some(splash) = &mut self.splash else {
            return Ok(());
        };
        splash.current += 1;
        self.dirty = true;
        if splash.current >= splash.screens.len() {
            self.finish_splash(ctx)
        } else {
            self.start_splash_screen(ctx)
        }
    }

    // The sequence is over: drop the splash decoders and start the home page exactly as a
    // transition into HomePageState would.
    fn finish_splash(&mut self, ctx: &mut Context) -> GameResult {
        self.splash = None;
        self.movie_playing_state.movies.clear();
        self.start_home_page_movies(ctx)?;
        self.dirty = true;
        Ok(())
    }

    // Mirror of the `stop_playing_movie` UIChange handling.
    fn stop_splash_movie(&mut self, ctx: &mut Context) {
        if self.movie_playing_state.current_movie.is_none() {
            return;
        }
        self.movie_playing_state.playing_movie = false;
        self.pending_movie_audio = None;
        self.audio_manager.end_movie_music_mix();
        if let Err(error) = self.audio_manager.stop_video_audio(ctx) {
            log::warn!("could not stop splash movie audio: {}", error);
        }
        if let Some(current) = &mut self.movie_playing_state.current_movie {
            current.stop(&mut self.movie_playing_state.movies);
        }
        self.movie_playing_state.current_movie = None;
    }

    // The decoder's seamless wrap rewinds a finished clip to frame 0; put the playhead back on
    // the real last frame so a fade-out holds the clip's ending instead of its beginning.
    fn hold_splash_movie_last_frame(&mut self) {
        let Some(current) = &self.movie_playing_state.current_movie else {
            return;
        };
        if let Some(video) = self
            .movie_playing_state
            .movies
            .get_mut(current.current_path())
        {
            let last = video.total_frames.saturating_sub(1);
            if video.frames.contains_key(&last) {
                video.current_frame_index = last;
            }
        }
    }

    // The whole draw pass while a splash sequence is active: black frame, the screen's content,
    // then the fade overlay. Mirrors draw_frame's dirty gating and interaction bookkeeping.
    pub(crate) fn draw_splash_frame(&mut self, ctx: &mut Context) -> GameResult {
        if !self.dirty && !self.player.dev_mode {
            return Ok(());
        }
        self.dirty = false;
        self.image_cache.mark_frame_drawn();
        interaction::start_frame_registration();

        let mut canvas = graphics::Canvas::from_frame(ctx, Color::BLACK);

        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;

        let (screen, overlay_alpha, label, skippable) = match &self.splash {
            Some(splash) => (
                splash.current_screen().clone(),
                splash.overlay_alpha(),
                format!(
                    "splash {}/{} {}",
                    splash.current + 1,
                    splash.screens.len(),
                    match splash.current_screen() {
                        SplashScreenConfig::Image { .. } => "image",
                        SplashScreenConfig::Movie { .. } => "movie",
                    }
                ),
                splash.current_screen().skippable(),
            ),
            None => {
                canvas.finish(ctx)?;
                interaction::commit_frame();
                return Ok(());
            }
        };
        interaction::set_state_label(label);

        match &screen {
            SplashScreenConfig::Image { path, .. } => {
                let (viewport_width, viewport_height, offset_x, offset_y) = self
                    .current_state
                    .get_scaled_dimensions(window_width, window_height);
                match check_image_cache(&mut self.image_cache, ctx, path) {
                    Ok(image) => {
                        // Contain-fit: the whole image stays visible, letterboxed on black.
                        let scale = (viewport_width / image.width().max(1) as f32)
                            .min(viewport_height / image.height().max(1) as f32);
                        let dest = [
                            offset_x + (viewport_width - image.width() as f32 * scale) / 2.0,
                            offset_y + (viewport_height - image.height() as f32 * scale) / 2.0,
                        ];
                        canvas.draw(image, DrawParam::default().scale([scale, scale]).dest(dest));
                    }
                    Err(error) => {
                        // Validated at startup; if the file vanished mid-run the timers still
                        // move the sequence past the black screen.
                        log::warn!("splash image '{}' failed to load: {}", path, error);
                    }
                }
            }
            SplashScreenConfig::Movie { .. } => {
                // Draws current_movie when set — including the held last frame of a finished
                // play-once clip while its fade-out runs.
                self.draw_movie(ctx, &mut canvas)?;
            }
        }

        if overlay_alpha > 0.0 {
            let overlay = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(0.0, 0.0, window_width, window_height),
                Color::new(0.0, 0.0, 0.0, overlay_alpha),
            )?;
            canvas.draw(&overlay, DrawParam::default());
        }

        if skippable {
            interaction::register(
                "splash:skip",
                graphics::Rect::new(0.0, 0.0, window_width, window_height),
            );
        }

        canvas.finish(ctx)?;
        interaction::commit_frame();
        Ok(())
    }
}
