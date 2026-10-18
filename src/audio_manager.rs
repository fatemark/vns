use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use ggez::audio::{SoundData, SoundSource, Source};
use ggez::{Context, GameError, GameResult};

use crate::game_config::{AmbiencePresentation, MovieMusicPresentation};
use crate::settings::GameSettings;

const DEFAULT_MUSIC_FADE_SECONDS: f32 = 0.6;
const VOICE_DUCK_LEVEL: f32 = 0.38;
const DUCK_RESPONSE_PER_SECOND: f32 = 8.0;

// Encoded audio kept in memory beyond what is playing. Music tracks are exempt (see SoundCache).
const SOUND_CACHE_BUDGET_BYTES: usize = 96 * 1024 * 1024;

// Every sound file the manager has loaded. Music tracks stay: they are a small, fixed set played
// again and again. Everything else (voice lines, effects, ambience) is evicted least recently
// used once the cache passes its byte budget, so a long voiced session does not keep every line
// it ever played. Eviction never cuts a sound off: a playing Source holds its own reference.
struct SoundCache {
    entries: HashMap<String, (SoundData, u64)>,
    pinned: HashSet<String>,
    bytes: usize,
    clock: u64,
    budget: usize,
}

impl SoundCache {
    fn new(budget: usize) -> Self {
        Self {
            entries: HashMap::new(),
            pinned: HashSet::new(),
            bytes: 0,
            clock: 0,
            budget,
        }
    }

    fn get(&mut self, path: &str) -> Option<SoundData> {
        self.clock += 1;
        let clock = self.clock;
        self.entries.get_mut(path).map(|(data, used)| {
            *used = clock;
            data.clone()
        })
    }

    fn insert(&mut self, path: &str, data: SoundData, pinned: bool) {
        self.clock += 1;
        if pinned {
            self.pinned.insert(path.to_string());
        }
        let size = data.as_ref().len();
        if let Some((old, _)) = self.entries.insert(path.to_string(), (data, self.clock)) {
            self.bytes -= old.as_ref().len();
        }
        self.bytes += size;
        while self.bytes > self.budget {
            let Some(oldest) = self
                .entries
                .iter()
                .filter(|(path, _)| !self.pinned.contains(*path))
                .min_by_key(|(_, (_, used))| *used)
                .map(|(path, _)| path.clone())
            else {
                break;
            };
            if let Some((evicted, _)) = self.entries.remove(&oldest) {
                self.bytes -= evicted.as_ref().len();
            }
        }
    }
}

// A music cue: an id from presentation.json `music.tracks`, or `none` for silence. Scripts pick
// cues with `$music <id>`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MusicType(String);

impl MusicType {
    pub const SILENCE: &'static str = "none";

    /// The cue for a configured track id (or `none`); `None` for an unknown id.
    pub fn from_config_id(id: &str) -> Option<Self> {
        let id = id.trim().to_ascii_lowercase();
        if id == Self::SILENCE
            || crate::game_config::get()
                .presentation
                .music
                .tracks
                .contains_key(&id)
        {
            Some(Self(id))
        } else {
            None
        }
    }

    pub fn silence() -> Self {
        Self(Self::SILENCE.to_string())
    }

    pub fn is_silence(&self) -> bool {
        self.0 == Self::SILENCE
    }

    pub fn id(&self) -> &str {
        &self.0
    }

    #[cfg(test)]
    pub fn named(id: &str) -> Self {
        Self(id.to_string())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AudioCommand {
    PlayVoice {
        path: String,
        looped: bool,
        persistent: bool,
    },
    PlaySfx {
        path: String,
        looped: bool,
        persistent: bool,
    },
    StopSfx,
}

struct VoicePlayback {
    source: Source,
    path: String,
    persistent: bool,
}

struct SfxPlayback {
    source: Source,
    path: String,
    persistent: bool,
}

struct VideoAudioPlayback {
    source: Source,
    looped: bool,
}

struct AmbiencePlayback {
    source: Source,
    runtime_path: String,
}

struct PendingAmbience {
    runtime_path: String,
    receiver: Receiver<Result<Vec<u8>, String>>,
}

struct MusicFade {
    elapsed: f32,
    duration: f32,
}

struct VolumeTransition {
    from: f32,
    to: f32,
    elapsed: f32,
    duration: f32,
}

fn resolved_ambience_runtime_path(
    building: Option<&str>,
    location: Option<&str>,
    time: u8,
    manual_sound: Option<&str>,
) -> Option<String> {
    manual_sound
        .map(|sound| format!("/sounds/ambient/{}", sound))
        .or_else(|| {
            building
                .zip(location)
                .and_then(|(building, location)| {
                    crate::game_config::ambience_sound(building, location, time)
                })
                .map(|sound| format!("/sounds/{}", sound))
        })
}

/// Owns every live audio source and the shared in-memory sound-data cache.
///
/// Music is cross-faded, voice playback ducks music, and SFX are allowed to overlap. Dialogue
/// and other game states issue logical commands instead of constructing ggez sources themselves.
pub struct AudioManager {
    cache: SoundCache,
    music_paths: HashMap<MusicType, String>,
    music: Option<Source>,
    outgoing_music: Option<Source>,
    music_fade: Option<MusicFade>,
    active_music: Option<MusicType>,
    voice: Option<VoicePlayback>,
    controlled_sfx: Option<SfxPlayback>,
    transient_sfx: Vec<Source>,
    video_audio: Option<VideoAudioPlayback>,
    ambience: Option<AmbiencePlayback>,
    outgoing_ambience: Option<AmbiencePlayback>,
    ambience_fade: Option<MusicFade>,
    pending_ambience: Option<PendingAmbience>,
    desired_ambience_path: Option<String>,
    location_has_ambience: bool,
    automatic_music_enabled: bool,
    dialogue_active: bool,
    dialogue_music_override: Option<MusicType>,
    base_music: MusicType,
    master_volume: f32,
    music_volume: f32,
    voice_volume: f32,
    sfx_volume: f32,
    voice_duck: f32,
    movie_music_volume: f32,
    movie_music_transition: Option<VolumeTransition>,
    movie_fade_out_seconds: f32,
    movie_fade_in_seconds: f32,
    ambience_volume: f32,
    ambience_fade_seconds: f32,
    fade_music_when_ambience_present: bool,
    music_policy_fade_seconds: f32,
    ambience_under_dialogue_music: f32,
    location_music_volume: f32,
    location_music_transition: Option<VolumeTransition>,
    ambience_music_mix_volume: f32,
    ambience_music_mix_transition: Option<VolumeTransition>,
}

impl AudioManager {
    /// `automatic_music_enabled` is the policy's starting value. Pass `false` when something
    /// else owns the soundscape at boot (the startup splash, whose movies carry their own
    /// audio): the default track then never starts, instead fading in when the first
    /// music-enabled state calls `set_automatic_music_enabled(true)`.
    pub fn new(
        ctx: &mut Context,
        music_paths: HashMap<MusicType, String>,
        default_music: MusicType,
        settings: &GameSettings,
        movie_music: &MovieMusicPresentation,
        ambience: &AmbiencePresentation,
        automatic_music_enabled: bool,
    ) -> GameResult<Self> {
        let mut manager = Self {
            cache: SoundCache::new(SOUND_CACHE_BUDGET_BYTES),
            music_paths,
            music: None,
            outgoing_music: None,
            music_fade: None,
            active_music: None,
            voice: None,
            controlled_sfx: None,
            transient_sfx: Vec::new(),
            video_audio: None,
            ambience: None,
            outgoing_ambience: None,
            ambience_fade: None,
            pending_ambience: None,
            desired_ambience_path: None,
            location_has_ambience: false,
            automatic_music_enabled,
            dialogue_active: false,
            dialogue_music_override: None,
            base_music: default_music.clone(),
            master_volume: clamp_volume(settings.master_volume),
            music_volume: clamp_volume(settings.music_volume),
            voice_volume: clamp_volume(settings.voice_volume),
            sfx_volume: clamp_volume(settings.sfx_volume),
            voice_duck: 1.0,
            movie_music_volume: 1.0,
            movie_music_transition: None,
            movie_fade_out_seconds: movie_music.fade_out_seconds.max(0.0),
            movie_fade_in_seconds: movie_music.fade_in_seconds.max(0.0),
            ambience_volume: clamp_volume(ambience.volume),
            ambience_fade_seconds: ambience.fade_seconds.max(0.0),
            fade_music_when_ambience_present: ambience.fade_music_when_present,
            music_policy_fade_seconds: ambience.music_fade_seconds.max(0.0),
            ambience_under_dialogue_music: clamp_volume(ambience.volume_under_dialogue_music),
            location_music_volume: 1.0,
            location_music_transition: None,
            ambience_music_mix_volume: 1.0,
            ambience_music_mix_transition: None,
        };

        // Music is a small, fixed set and is always worth preloading. Dialogue audio is loaded
        // into the same cache on demand or through `preload()`.
        let paths: Vec<String> = manager.music_paths.values().cloned().collect();
        for path in paths {
            manager.load_data(ctx, &path)?;
        }
        if automatic_music_enabled {
            manager.start_initial_music(ctx, default_music)?;
        }
        Ok(manager)
    }

    pub fn update(&mut self, ctx: &mut Context, delta_seconds: f32) {
        self.finish_pending_ambience(ctx);
        if self
            .voice
            .as_ref()
            .is_some_and(|voice| voice.source.stopped())
        {
            self.voice = None;
        }
        if self
            .controlled_sfx
            .as_ref()
            .is_some_and(|sfx| sfx.source.stopped())
        {
            self.controlled_sfx = None;
        }
        self.transient_sfx.retain(|source| !source.stopped());
        // `set_repeat()` only affects the next `play()` in ggez. Keep the logical loop flag with
        // the source and recover if the backend nevertheless reaches a stopped state at EOF.
        if let Some(video) = &mut self.video_audio {
            if video.source.stopped() {
                if video.looped {
                    if let Err(error) = video.source.play(ctx) {
                        log::warn!("failed to restart looping movie audio: {}", error);
                        self.video_audio = None;
                    }
                } else {
                    self.video_audio = None;
                }
            }
        }

        let voice_playing = self
            .voice
            .as_ref()
            .is_some_and(|voice| voice.source.playing());
        let duck_target = if voice_playing { VOICE_DUCK_LEVEL } else { 1.0 };
        let duck_step = (DUCK_RESPONSE_PER_SECOND * delta_seconds.max(0.0)).clamp(0.0, 1.0);
        self.voice_duck += (duck_target - self.voice_duck) * duck_step;

        let mut movie_transition_finished = false;
        if let Some(transition) = &mut self.movie_music_transition {
            transition.elapsed += delta_seconds.max(0.0);
            let progress =
                (transition.elapsed / transition.duration.max(f32::EPSILON)).clamp(0.0, 1.0);
            self.movie_music_volume =
                transition.from + (transition.to - transition.from) * progress;
            movie_transition_finished = progress >= 1.0;
        }
        if movie_transition_finished {
            self.movie_music_transition = None;
        }
        update_volume_transition(
            &mut self.location_music_volume,
            &mut self.location_music_transition,
            delta_seconds,
        );
        update_volume_transition(
            &mut self.ambience_music_mix_volume,
            &mut self.ambience_music_mix_transition,
            delta_seconds,
        );

        if let Some(fade) = &mut self.music_fade {
            fade.elapsed += delta_seconds.max(0.0);
            if fade.elapsed >= fade.duration {
                if let Some(mut outgoing) = self.outgoing_music.take() {
                    if let Err(error) = outgoing.stop(ctx) {
                        log::warn!("failed to stop faded music: {}", error);
                    }
                }
                self.music_fade = None;
            }
        }
        if let Some(fade) = &mut self.ambience_fade {
            fade.elapsed += delta_seconds.max(0.0);
            if fade.elapsed >= fade.duration {
                if let Some(mut outgoing) = self.outgoing_ambience.take() {
                    if let Err(error) = outgoing.source.stop(ctx) {
                        log::warn!("failed to stop faded ambience: {}", error);
                    }
                }
                self.ambience_fade = None;
            }
        }
        self.apply_live_volumes();
    }

    /// Follow a manual dialogue sound when present, otherwise the building, location, and time
    /// currently shown on screen. The central ambience config resolves time-specific and base
    /// sounds by specificity. Loading happens on a worker so changes never block rendering/input.
    pub fn set_location_ambience(
        &mut self,
        ctx: &mut Context,
        building: Option<&str>,
        location: Option<&str>,
        time: u8,
        manual_sound: Option<&str>,
    ) -> GameResult {
        let runtime_path = resolved_ambience_runtime_path(building, location, time, manual_sound);
        if self.desired_ambience_path == runtime_path {
            return Ok(());
        }

        self.desired_ambience_path = runtime_path.clone();
        self.pending_ambience = None;
        self.location_has_ambience = runtime_path.is_some();
        self.update_music_policy();

        let Some(runtime_path) = runtime_path else {
            self.fade_to_ambience(None);
            self.restore_base_music_if_automatic(ctx)?;
            return Ok(());
        };
        if self
            .ambience
            .as_ref()
            .is_some_and(|ambience| ambience.runtime_path == runtime_path)
        {
            return Ok(());
        }

        if let Some(data) = self.cache.get(&runtime_path) {
            if let Err(error) = self.start_ambience(ctx, runtime_path, data) {
                self.fail_ambience(ctx);
                return Err(error);
            }
            return Ok(());
        }

        let disk_path = crate::paths::game_path(&runtime_path);
        let (sender, receiver) = mpsc::channel();
        let worker_path = disk_path.clone();
        let worker = std::thread::Builder::new()
            .name("ambience-load".to_string())
            .spawn(move || {
                let result = std::fs::read(&worker_path)
                    .map_err(|error| format!("{}: {}", worker_path.display(), error));
                let _ = sender.send(result);
            });
        if let Err(error) = worker {
            self.fail_ambience(ctx);
            return Err(GameError::AudioError(format!(
                "could not start ambience loader for '{}': {}",
                disk_path.display(),
                error
            )));
        }
        self.pending_ambience = Some(PendingAmbience {
            runtime_path,
            receiver,
        });
        Ok(())
    }

    fn finish_pending_ambience(&mut self, ctx: &mut Context) {
        let result =
            self.pending_ambience
                .as_ref()
                .and_then(|pending| match pending.receiver.try_recv() {
                    Ok(bytes) => Some(bytes),
                    Err(TryRecvError::Disconnected) => Some(Err(format!(
                        "ambience loader for '{}' disconnected",
                        pending.runtime_path
                    ))),
                    Err(TryRecvError::Empty) => None,
                });
        let Some(result) = result else {
            return;
        };
        let pending = self.pending_ambience.take().unwrap();
        if self.desired_ambience_path.as_deref() != Some(pending.runtime_path.as_str()) {
            return;
        }
        match result {
            Ok(bytes) => {
                let data = SoundData::from_bytes(&bytes);
                if !data.can_play() {
                    log::warn!(
                        "ambient audio '{}' could not be decoded",
                        pending.runtime_path
                    );
                    self.fail_ambience(ctx);
                    return;
                }
                self.cache
                    .insert(&pending.runtime_path, data.clone(), false);
                if let Err(error) = self.start_ambience(ctx, pending.runtime_path, data) {
                    log::warn!("could not start location ambience: {}", error);
                    self.fail_ambience(ctx);
                }
            }
            Err(error) => {
                log::warn!("could not load location ambience: {}", error);
                self.fail_ambience(ctx);
            }
        }
    }

    fn fail_ambience(&mut self, ctx: &mut Context) {
        self.location_has_ambience = false;
        self.update_music_policy();
        self.fade_to_ambience(None);
        if let Err(error) = self.restore_base_music_if_automatic(ctx) {
            log::warn!("could not restore music after ambience failure: {}", error);
        }
    }

    fn start_ambience(
        &mut self,
        ctx: &mut Context,
        runtime_path: String,
        data: SoundData,
    ) -> GameResult {
        let mut source = Source::from_data(ctx, data)?;
        source.set_repeat(true);
        source.set_volume(0.0);
        source.play(ctx)?;
        self.fade_to_ambience(Some(AmbiencePlayback {
            source,
            runtime_path,
        }));
        Ok(())
    }

    fn fade_to_ambience(&mut self, incoming: Option<AmbiencePlayback>) {
        self.outgoing_ambience = self.ambience.take();
        self.ambience = incoming;
        self.ambience_fade =
            (self.outgoing_ambience.is_some() || self.ambience.is_some()).then_some(MusicFade {
                elapsed: 0.0,
                duration: self.ambience_fade_seconds,
            });
    }

    pub fn begin_movie_music_mix(&mut self, target_volume: f32) {
        self.transition_movie_music(target_volume, self.movie_fade_out_seconds);
    }

    pub fn end_movie_music_mix(&mut self) {
        self.transition_movie_music(1.0, self.movie_fade_in_seconds);
    }

    fn transition_movie_music(&mut self, target_volume: f32, duration: f32) {
        let target_volume = clamp_volume(target_volume);
        let current_target = self
            .movie_music_transition
            .as_ref()
            .map(|transition| transition.to)
            .unwrap_or(self.movie_music_volume);
        if (current_target - target_volume).abs() <= f32::EPSILON {
            return;
        }
        if duration <= f32::EPSILON {
            self.movie_music_volume = target_volume;
            self.movie_music_transition = None;
            self.apply_live_volumes();
            return;
        }
        self.movie_music_transition = Some(VolumeTransition {
            from: self.movie_music_volume,
            to: target_volume,
            elapsed: 0.0,
            duration,
        });
    }

    pub fn set_music(&mut self, ctx: &mut Context, cue: MusicType) -> GameResult {
        self.base_music = cue.clone();
        self.set_music_source(ctx, cue)
    }

    /// `$music` is a dialogue-scoped override of the building's automatic ambience policy.
    pub fn set_dialogue_music(&mut self, ctx: &mut Context, cue: MusicType) -> GameResult {
        self.sync_dialogue_music(ctx, Some(cue))
    }

    pub fn sync_dialogue_music(&mut self, ctx: &mut Context, cue: Option<MusicType>) -> GameResult {
        if self.dialogue_music_override == cue {
            return Ok(());
        }
        self.dialogue_music_override = cue.clone();
        self.update_music_policy();
        if let Some(cue) = cue {
            self.set_music_source(ctx, cue)?;
        } else {
            self.restore_base_music_if_automatic(ctx)?;
        }
        Ok(())
    }

    pub fn set_dialogue_active(&mut self, ctx: &mut Context, active: bool) -> GameResult {
        if self.dialogue_active == active {
            return Ok(());
        }
        self.dialogue_active = active;
        if active {
            self.dialogue_music_override = None;
            self.update_music_policy();
            return Ok(());
        }

        let had_override = self.dialogue_music_override.take().is_some();
        self.update_music_policy();
        if had_override && !self.automatic_music_is_suppressed() {
            self.set_music_source(ctx, self.base_music.clone())?;
        }
        Ok(())
    }

    pub fn set_automatic_music_enabled(&mut self, ctx: &mut Context, enabled: bool) -> GameResult {
        if self.automatic_music_enabled == enabled {
            return Ok(());
        }
        self.automatic_music_enabled = enabled;
        self.update_music_policy();
        self.restore_base_music_if_automatic(ctx)
    }

    fn set_music_source(&mut self, ctx: &mut Context, cue: MusicType) -> GameResult {
        if cue.is_silence() {
            return self.stop_music_with_fade();
        }
        if self.active_music.as_ref() == Some(&cue)
            && self.music.as_ref().is_some_and(|source| source.playing())
        {
            return Ok(());
        }

        let path = self.music_paths.get(&cue).cloned().ok_or_else(|| {
            GameError::AudioError(format!("music cue {:?} has no configured track", cue))
        })?;
        let data = self.load_data(ctx, &path)?;
        let mut incoming = Source::from_data(ctx, data)?;
        incoming.set_repeat(true);
        incoming.set_volume(0.0);
        incoming.play(ctx)?;

        self.outgoing_music = self.music.take();
        self.music = Some(incoming);
        self.active_music = Some(cue);
        self.music_fade = Some(MusicFade {
            elapsed: 0.0,
            duration: DEFAULT_MUSIC_FADE_SECONDS,
        });
        Ok(())
    }

    fn update_music_policy(&mut self) {
        let override_cue = self
            .dialogue_active
            .then_some(self.dialogue_music_override.as_ref())
            .flatten();
        let (music_target, ambience_target) = music_policy_targets(
            self.automatic_music_enabled,
            self.location_has_ambience,
            override_cue,
            self.fade_music_when_ambience_present,
            self.ambience_under_dialogue_music,
        );
        begin_volume_transition(
            &mut self.location_music_volume,
            &mut self.location_music_transition,
            music_target,
            self.music_policy_fade_seconds,
        );
        begin_volume_transition(
            &mut self.ambience_music_mix_volume,
            &mut self.ambience_music_mix_transition,
            ambience_target,
            self.music_policy_fade_seconds,
        );
        self.apply_live_volumes();
    }

    fn automatic_music_is_suppressed(&self) -> bool {
        (!self.automatic_music_enabled
            || (self.location_has_ambience && self.fade_music_when_ambience_present))
            && !(self.dialogue_active && self.dialogue_music_override.is_some())
    }

    fn restore_base_music_if_automatic(&mut self, ctx: &mut Context) -> GameResult {
        if self.dialogue_music_override.is_none()
            && !self.automatic_music_is_suppressed()
            && self.active_music.as_ref() != Some(&self.base_music)
        {
            self.set_music_source(ctx, self.base_music.clone())?;
        }
        Ok(())
    }

    pub fn process_command(&mut self, ctx: &mut Context, command: AudioCommand) -> GameResult {
        match command {
            AudioCommand::PlayVoice {
                path,
                looped,
                persistent,
            } => self.play_voice(ctx, &path, looped, persistent),
            AudioCommand::PlaySfx {
                path,
                looped,
                persistent,
            } => self.play_sfx(ctx, &path, looped, persistent),
            AudioCommand::StopSfx => self.stop_sfx(ctx),
        }
    }

    pub fn play_voice(
        &mut self,
        ctx: &mut Context,
        path: &str,
        looped: bool,
        persistent: bool,
    ) -> GameResult {
        // Persistent directives are copied onto later compiled dialogue lines. Treat repeated
        // copies as "still playing", not as instructions to restart the decoder.
        if persistent
            && self.voice.as_ref().is_some_and(|voice| {
                voice.persistent && voice.path == path && voice.source.playing()
            })
        {
            return Ok(());
        }

        self.stop_voice(ctx)?;
        let data = self.load_data(ctx, path)?;
        let mut source = Source::from_data(ctx, data)?;
        source.set_repeat(looped);
        source.set_volume(self.master_volume * self.voice_volume);
        source.play(ctx)?;
        self.voice = Some(VoicePlayback {
            source,
            path: path.to_string(),
            persistent,
        });
        Ok(())
    }

    pub fn stop_voice(&mut self, ctx: &mut Context) -> GameResult {
        if let Some(mut voice) = self.voice.take() {
            voice.source.stop(ctx)?;
        }
        Ok(())
    }

    pub fn play_sfx(
        &mut self,
        ctx: &mut Context,
        path: &str,
        looped: bool,
        persistent: bool,
    ) -> GameResult {
        if persistent
            && self
                .controlled_sfx
                .as_ref()
                .is_some_and(|sfx| sfx.persistent && sfx.path == path && sfx.source.playing())
        {
            return Ok(());
        }

        let data = self.load_data(ctx, path)?;
        let mut source = Source::from_data(ctx, data)?;
        source.set_repeat(looped);
        source.set_volume(self.master_volume * self.sfx_volume);
        source.play(ctx)?;
        if looped || persistent {
            self.stop_sfx(ctx)?;
            self.controlled_sfx = Some(SfxPlayback {
                source,
                path: path.to_string(),
                persistent,
            });
        } else {
            self.transient_sfx.push(source);
        }
        Ok(())
    }

    pub fn stop_sfx(&mut self, ctx: &mut Context) -> GameResult {
        if let Some(mut sfx) = self.controlled_sfx.take() {
            sfx.source.stop(ctx)?;
        }
        Ok(())
    }

    /// Start the forward-only audio track embedded in a movie. `None` represents a valid silent
    /// movie and stops audio left over from the previous clip. Repeat is tied only to the movie's
    /// loop setting; reverse frame playback never changes source direction or position.
    pub fn play_video_audio(
        &mut self,
        ctx: &mut Context,
        path: &str,
        data: Option<SoundData>,
        looped: bool,
        start_offset: Duration,
    ) -> GameResult {
        self.stop_video_audio(ctx)?;
        let Some(data) = data else {
            return Ok(());
        };
        if !data.can_play() {
            return Err(GameError::AudioError(format!(
                "embedded audio for video '{}' could not be decoded",
                path
            )));
        }

        let mut source = Source::from_data(ctx, data)?;
        source.set_repeat(looped);
        source.set_start(start_offset);
        source.set_volume(self.master_volume * self.sfx_volume);
        source.play(ctx)?;
        self.video_audio = Some(VideoAudioPlayback { source, looped });
        Ok(())
    }

    /// Start an external track owned by the current movie scene. Unlike embedded tracks, its
    /// repeat setting is authored independently from the video's loop and timeline.
    pub fn play_external_video_audio(
        &mut self,
        ctx: &mut Context,
        path: &str,
        looped: bool,
    ) -> GameResult {
        self.stop_video_audio(ctx)?;
        let data = self.load_data(ctx, path)?;
        let mut source = Source::from_data(ctx, data)?;
        source.set_repeat(looped);
        source.set_volume(self.master_volume * self.sfx_volume);
        source.play(ctx)?;
        self.video_audio = Some(VideoAudioPlayback { source, looped });
        Ok(())
    }

    pub fn set_video_audio_looped(&mut self, ctx: &mut Context, looped: bool) -> GameResult {
        if let Some(video) = &mut self.video_audio {
            if video.looped == looped {
                return Ok(());
            }
            video.looped = looped;
            video.source.set_repeat(looped);
            // ggez builds the repeated/non-repeated decoder when play() is called, so changing
            // the flag on a source that is already queued cannot affect that playback in place.
            video.source.play(ctx)?;
        }
        Ok(())
    }

    pub fn stop_video_audio(&mut self, ctx: &mut Context) -> GameResult {
        if let Some(mut video) = self.video_audio.take() {
            video.source.stop(ctx)?;
        }
        Ok(())
    }

    pub fn stop_dialogue_audio(&mut self, ctx: &mut Context) -> GameResult {
        self.stop_voice(ctx)?;
        self.stop_sfx(ctx)?;
        for source in &mut self.transient_sfx {
            source.stop(ctx)?;
        }
        self.transient_sfx.clear();
        Ok(())
    }

    /// Whether a dialogue voice line is still playing.
    pub fn voice_playing(&self) -> bool {
        self.voice
            .as_ref()
            .is_some_and(|voice| voice.source.playing())
    }

    pub fn preload<'a>(&mut self, ctx: &mut Context, paths: impl IntoIterator<Item = &'a str>) {
        for path in paths {
            if let Err(error) = self.load_data(ctx, path) {
                log::warn!("failed to preload audio '{}': {}", path, error);
            }
        }
    }

    pub fn set_volumes(&mut self, settings: &GameSettings) {
        self.master_volume = clamp_volume(settings.master_volume);
        self.music_volume = clamp_volume(settings.music_volume);
        self.voice_volume = clamp_volume(settings.voice_volume);
        self.sfx_volume = clamp_volume(settings.sfx_volume);
        self.apply_live_volumes();
    }

    fn start_initial_music(&mut self, ctx: &mut Context, cue: MusicType) -> GameResult {
        if cue.is_silence() {
            return Ok(());
        }
        let path = self.music_paths.get(&cue).cloned().ok_or_else(|| {
            GameError::AudioError(format!(
                "default music cue {:?} has no configured track",
                cue
            ))
        })?;
        let data = self.load_data(ctx, &path)?;
        let mut source = Source::from_data(ctx, data)?;
        source.set_repeat(true);
        // Set volume before play so startup cannot emit a full-volume transient.
        source.set_volume(self.effective_music_volume());
        source.play(ctx)?;
        self.music = Some(source);
        self.active_music = Some(cue);
        Ok(())
    }

    fn stop_music_with_fade(&mut self) -> GameResult {
        self.outgoing_music = self.music.take();
        self.active_music = None;
        self.music_fade = self.outgoing_music.as_ref().map(|_| MusicFade {
            elapsed: 0.0,
            duration: DEFAULT_MUSIC_FADE_SECONDS,
        });
        Ok(())
    }

    fn load_data(&mut self, ctx: &mut Context, path: &str) -> GameResult<SoundData> {
        if let Some(data) = self.cache.get(path) {
            return Ok(data);
        }
        let data = SoundData::new(ctx, path)?;
        if !data.can_play() {
            return Err(GameError::AudioError(format!(
                "audio file '{}' could not be decoded",
                path
            )));
        }
        let music = self.music_paths.values().any(|track| track == path);
        self.cache.insert(path, data.clone(), music);
        Ok(data)
    }

    fn effective_music_volume(&self) -> f32 {
        self.master_volume
            * self.music_volume
            * self.voice_duck
            * self.movie_music_volume
            * self.location_music_volume
    }

    fn apply_live_volumes(&mut self) {
        let base_music = self.effective_music_volume();
        let progress = self
            .music_fade
            .as_ref()
            .map(|fade| (fade.elapsed / fade.duration.max(f32::EPSILON)).clamp(0.0, 1.0))
            .unwrap_or(1.0);
        if let Some(music) = &mut self.music {
            music.set_volume(base_music * progress);
        }
        if let Some(outgoing) = &mut self.outgoing_music {
            outgoing.set_volume(base_music * (1.0 - progress));
        }
        if let Some(voice) = &mut self.voice {
            voice
                .source
                .set_volume(self.master_volume * self.voice_volume);
        }
        let sfx_volume = self.master_volume * self.sfx_volume;
        if let Some(sfx) = &mut self.controlled_sfx {
            sfx.source.set_volume(sfx_volume);
        }
        for source in &mut self.transient_sfx {
            source.set_volume(sfx_volume);
        }
        if let Some(video) = &mut self.video_audio {
            video.source.set_volume(sfx_volume);
        }
        let ambience_base = sfx_volume * self.ambience_volume * self.ambience_music_mix_volume;
        let ambience_progress = self
            .ambience_fade
            .as_ref()
            .map(|fade| (fade.elapsed / fade.duration.max(f32::EPSILON)).clamp(0.0, 1.0))
            .unwrap_or(1.0);
        if let Some(ambience) = &mut self.ambience {
            ambience
                .source
                .set_volume(ambience_base * ambience_progress);
        }
        if let Some(outgoing) = &mut self.outgoing_ambience {
            outgoing
                .source
                .set_volume(ambience_base * (1.0 - ambience_progress));
        }
    }
}

fn begin_volume_transition(
    value: &mut f32,
    transition: &mut Option<VolumeTransition>,
    target: f32,
    duration: f32,
) {
    let target = clamp_volume(target);
    if transition
        .as_ref()
        .is_some_and(|transition| (transition.to - target).abs() <= f32::EPSILON)
        || (transition.is_none() && (*value - target).abs() <= f32::EPSILON)
    {
        return;
    }
    if duration <= f32::EPSILON {
        *value = target;
        *transition = None;
    } else {
        *transition = Some(VolumeTransition {
            from: *value,
            to: target,
            elapsed: 0.0,
            duration,
        });
    }
}

fn update_volume_transition(
    value: &mut f32,
    transition: &mut Option<VolumeTransition>,
    delta_seconds: f32,
) {
    let Some(active) = transition.as_mut() else {
        return;
    };
    active.elapsed += delta_seconds.max(0.0);
    let progress = (active.elapsed / active.duration.max(f32::EPSILON)).clamp(0.0, 1.0);
    *value = active.from + (active.to - active.from) * progress;
    if progress >= 1.0 {
        *transition = None;
    }
}

fn music_policy_targets(
    automatic_music_enabled: bool,
    location_has_ambience: bool,
    dialogue_override: Option<&MusicType>,
    fade_music_when_ambience_present: bool,
    ambience_under_dialogue_music: f32,
) -> (f32, f32) {
    let automatic_music_suppressed =
        !automatic_music_enabled || (location_has_ambience && fade_music_when_ambience_present);
    let music_volume = if automatic_music_suppressed && dialogue_override.is_none() {
        0.0
    } else {
        1.0
    };
    let ambience_volume = if dialogue_override.is_some_and(|cue| !cue.is_silence()) {
        clamp_volume(ambience_under_dialogue_music)
    } else {
        1.0
    };
    (music_volume, ambience_volume)
}

fn clamp_volume(volume: f32) -> f32 {
    if volume.is_finite() {
        volume.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::{
        clamp_volume, music_policy_targets, resolved_ambience_runtime_path, MusicType, SoundCache,
        SoundData,
    };

    #[test]
    fn sound_cache_evicts_least_recently_used_but_keeps_pinned_tracks() {
        let sound = |bytes: usize| SoundData::from_bytes(&vec![0u8; bytes]);
        let mut cache = SoundCache::new(340);
        cache.insert("music", sound(200), true);
        cache.insert("voice_a", sound(60), false);
        cache.insert("voice_b", sound(60), false);
        assert!(cache.get("voice_a").is_some());
        cache.insert("voice_c", sound(60), false);
        assert!(
            cache.get("voice_b").is_none(),
            "least recently used goes first"
        );
        assert!(cache.get("voice_a").is_some() && cache.get("voice_c").is_some());
        cache.insert("voice_d", sound(400), false);
        assert!(
            cache.get("music").is_some(),
            "music tracks are never evicted"
        );
        assert!(cache.bytes <= 340);
    }

    #[test]
    fn volumes_are_safely_clamped() {
        assert_eq!(clamp_volume(-1.0), 0.0);
        assert_eq!(clamp_volume(0.4), 0.4);
        assert_eq!(clamp_volume(2.0), 1.0);
        assert_eq!(clamp_volume(f32::NAN), 1.0);
    }

    #[test]
    fn location_ambience_yields_to_explicit_dialogue_music() {
        assert_eq!(
            music_policy_targets(true, true, None, true, 0.35),
            (0.0, 1.0)
        );
        assert_eq!(
            music_policy_targets(true, true, Some(&MusicType::named("happy")), true, 0.35),
            (1.0, 0.35)
        );
        assert_eq!(
            music_policy_targets(true, true, Some(&MusicType::silence()), true, 0.35),
            (1.0, 1.0)
        );
        assert_eq!(
            music_policy_targets(true, false, None, true, 0.35),
            (1.0, 1.0)
        );
    }

    #[test]
    fn manual_ambience_overrides_and_then_restores_location_resolution() {
        assert_eq!(
            resolved_ambience_runtime_path(
                Some("cottage"),
                Some("den"),
                0,
                Some("harbor/gulls.wav"),
            )
            .as_deref(),
            Some("/sounds/ambient/harbor/gulls.wav")
        );
        assert_eq!(
            resolved_ambience_runtime_path(Some("cottage"), Some("den"), 0, None)
                .as_deref(),
            Some("/sounds/ambient/room.wav")
        );
    }

    #[test]
    fn automatic_music_is_limited_to_music_enabled_states() {
        assert_eq!(
            music_policy_targets(false, false, None, true, 0.35),
            (0.0, 1.0)
        );
        assert_eq!(
            music_policy_targets(false, false, Some(&MusicType::named("happy")), true, 0.35),
            (1.0, 0.35)
        );
        assert_eq!(
            music_policy_targets(true, false, None, true, 0.35),
            (1.0, 1.0)
        );
    }
}
