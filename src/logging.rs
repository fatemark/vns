//! A minimal stderr logger for the `log` facade. The engine's own level comes from `VNS_LOG`
//! (`error`, `warn`, `info`, `debug`, `trace` or `off`) and defaults to `info`; libraries
//! (graphics, audio, ...) only report warnings and errors unless `VNS_LOG_ALL` is set.

use log::{Level, LevelFilter, Metadata, Record};

struct StderrLogger;

const ENGINE_CRATE: &str = env!("CARGO_CRATE_NAME");

impl log::Log for StderrLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        let own = metadata.target().split("::").next() == Some(ENGINE_CRATE);
        let limit = if own || std::env::var_os("VNS_LOG_ALL").is_some() {
            log::max_level()
        } else {
            log::max_level().min(LevelFilter::Warn)
        };
        metadata.level() <= limit
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let level = match record.level() {
            Level::Error => "error",
            Level::Warn => "warning",
            Level::Info => "info",
            Level::Debug => "debug",
            Level::Trace => "trace",
        };
        eprintln!("[{}] {}", level, record.args());
    }

    fn flush(&self) {}
}

static LOGGER: StderrLogger = StderrLogger;

pub fn init() {
    let level = std::env::var("VNS_LOG")
        .ok()
        .and_then(|value| value.parse::<LevelFilter>().ok())
        .unwrap_or(LevelFilter::Info);
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(level);
    }
}
