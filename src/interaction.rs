use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{LazyLock, Mutex};

use ggez::graphics::Rect;

// The interaction layer: every clickable thing on screen — glass button, shader-lit gateway
// image, phone icon, plain rect — registers a ButtonActionOwner each frame it is visible.
// The owner carries the identity ("settings:close", "gateway:school") and the hit region;
// what it LOOKS like stays entirely in the owning screen's draw code.
//
// This gives one shared hover source (update_hover / is_hovered), one hit-test for clicks,
// and lets the dev API (--dev-api, TCP on 127.0.0.1:7878) list every clickable thing and
// click it by id — the click is synthesized at the rect center and flows through the exact
// same event path as a real mouse press.
//
// Registration is immediate-mode: begin_frame() at the top of a rendered frame commits the
// previous frame's owners (queries always read the committed set) and starts collecting anew.
pub struct ButtonActionOwner {
    pub id: String,
    pub rect: Rect,
    // Where a synthesized dev-api click lands; defaults to the rect center. Owners with
    // pixel-accurate hit shapes (world gateways/characters) point this at an opaque pixel,
    // since their rect center can sit on transparent background.
    pub click_point: Option<(f32, f32)>,
}

struct Registry {
    current: Vec<ButtonActionOwner>,
    committed: Vec<ButtonActionOwner>,
    hovered: Option<String>,
    // Human-readable snapshot for the dev API `state` command (current screen, flags).
    state_label: String,
    frames_drawn: u64,
}

pub fn set_state_label(label: impl Into<String>) {
    REGISTRY.lock().unwrap().state_label = label.into();
}

static REGISTRY: LazyLock<Mutex<Registry>> = LazyLock::new(|| {
    Mutex::new(Registry {
        current: Vec::new(),
        committed: Vec::new(),
        hovered: None,
        state_label: String::new(),
        frames_drawn: 0,
    })
});

// Button ids queued by the dev API, drained by MainState::update on the main thread.
static DEV_CLICK_QUEUE: LazyLock<Mutex<VecDeque<String>>> =
    LazyLock::new(|| Mutex::new(VecDeque::new()));

// Text strings ("type <text>") and key names ("key <enter|escape|...>") queued by the dev API,
// drained by MainState::update and replayed through the same event handlers as real input.
static DEV_TEXT_QUEUE: LazyLock<Mutex<VecDeque<String>>> =
    LazyLock::new(|| Mutex::new(VecDeque::new()));
static DEV_KEY_QUEUE: LazyLock<Mutex<VecDeque<String>>> =
    LazyLock::new(|| Mutex::new(VecDeque::new()));
// (from, to) owner-id pairs for synthesized drag & drop ("drag <from> <to>"), drained by
// MainState::update: mouse-down at from's click point, mouse-up at to's.
static DEV_DRAG_QUEUE: LazyLock<Mutex<VecDeque<(String, String)>>> =
    LazyLock::new(|| Mutex::new(VecDeque::new()));
// Owner ids for synthesized mouse motion ("hover <id>"), drained by MainState::update and
// replayed as a mouse_motion_event at the owner's click point.
static DEV_HOVER_QUEUE: LazyLock<Mutex<VecDeque<String>>> =
    LazyLock::new(|| Mutex::new(VecDeque::new()));
// File paths for full-frame PNG captures ("screenshot <path>"), drained by MainState::update.
static DEV_SCREENSHOT_QUEUE: LazyLock<Mutex<VecDeque<String>>> =
    LazyLock::new(|| Mutex::new(VecDeque::new()));

// Call once at the END of each RENDERED frame (after canvas.finish), so the owners registered
// during that frame become the committed set queries read. Committing at the *start* of a frame
// would strand the last drawn frame's owners whenever the game goes idle (no next frame to commit
// them), which is exactly when clicks still need to resolve. When a frame isn't drawn the
// committed set stays as-is, so clicks keep working while idle.
pub fn commit_frame() {
    let mut registry = REGISTRY.lock().unwrap();
    registry.committed = std::mem::take(&mut registry.current);
    registry.frames_drawn += 1;
}

// Call at the top of a rendered frame, before any register() calls, to drop any owners left in
// `current` from a frame that started drawing but didn't reach commit_frame().
pub fn start_frame_registration() {
    REGISTRY.lock().unwrap().current.clear();
}

pub fn register(id: impl Into<String>, rect: Rect) {
    REGISTRY.lock().unwrap().current.push(ButtonActionOwner {
        id: id.into(),
        rect,
        click_point: None,
    });
}

pub fn register_with_click_point(id: impl Into<String>, rect: Rect, click_point: (f32, f32)) {
    REGISTRY.lock().unwrap().current.push(ButtonActionOwner {
        id: id.into(),
        rect,
        click_point: Some(click_point),
    });
}

// Recompute the hovered owner from the mouse position. Returns true when the hovered id
// changed (callers use that to mark the frame dirty). Later registrations win, matching
// draw order (later = on top).
pub fn update_hover(x: f32, y: f32) -> bool {
    let mut registry = REGISTRY.lock().unwrap();
    let hovered = registry
        .committed
        .iter()
        .rev()
        .find(|owner| owner.rect.contains([x, y]))
        .map(|owner| owner.id.clone());
    if hovered != registry.hovered {
        registry.hovered = hovered;
        true
    } else {
        false
    }
}

pub fn is_hovered(id: &str) -> bool {
    REGISTRY.lock().unwrap().hovered.as_deref() == Some(id)
}

pub fn hovered_id() -> Option<String> {
    REGISTRY.lock().unwrap().hovered.clone()
}

// Topmost owner containing the point — for click handlers that dispatch by id.
pub fn hit_test(x: f32, y: f32) -> Option<String> {
    REGISTRY
        .lock()
        .unwrap()
        .committed
        .iter()
        .rev()
        .find(|owner| owner.rect.contains([x, y]))
        .map(|owner| owner.id.clone())
}

// Where the dev API synthesizes the owner's click: its click_point if set, else the rect center.
pub fn click_target(id: &str) -> Option<(f32, f32)> {
    REGISTRY
        .lock()
        .unwrap()
        .committed
        .iter()
        .rev()
        .find(|owner| owner.id == id)
        .map(|owner| {
            owner.click_point.unwrap_or((
                owner.rect.x + owner.rect.w * 0.5,
                owner.rect.y + owner.rect.h * 0.5,
            ))
        })
}

pub fn take_dev_clicks() -> Vec<String> {
    DEV_CLICK_QUEUE.lock().unwrap().drain(..).collect()
}

pub fn take_dev_text() -> Vec<String> {
    DEV_TEXT_QUEUE.lock().unwrap().drain(..).collect()
}

pub fn take_dev_keys() -> Vec<String> {
    DEV_KEY_QUEUE.lock().unwrap().drain(..).collect()
}

pub fn take_dev_drags() -> Vec<(String, String)> {
    DEV_DRAG_QUEUE.lock().unwrap().drain(..).collect()
}

pub fn take_dev_hovers() -> Vec<String> {
    DEV_HOVER_QUEUE.lock().unwrap().drain(..).collect()
}

pub fn take_dev_screenshots() -> Vec<String> {
    DEV_SCREENSHOT_QUEUE.lock().unwrap().drain(..).collect()
}

// Dev automation server, enabled with --dev-api. Plain line protocol for nc/scripts/agents:
//   list            -> one "id x y w h" line per registered owner, then "ok"
//   click <id>      -> queues a synthesized click at the owner's center, "ok"
//   drag <id> <id>  -> queues mouse-down at the first owner and mouse-up at the second,
//                      for drag & drop UIs (e.g. crown court: "drag cc:hand_0 cc:row_inner")
//   hover <id>      -> queues a synthesized mouse motion to the owner's click point
//   type <text>     -> queues text typed through text_input_event (one char at a time)
//   key <name>      -> queues a key press (enter, escape, space, backspace, f5, f9, up, down,
//                      left, right, l, 1-3, ...)
//   hover           -> currently hovered id or "none"
//   state           -> current screen label + owner/frame counts
// Binds localhost only; never enable in shipped builds.
pub fn start_dev_api() {
    std::thread::spawn(|| {
        let listener = match TcpListener::bind("127.0.0.1:7878") {
            Ok(listener) => {
                log::info!("dev api listening on 127.0.0.1:7878");
                listener
            }
            Err(err) => {
                log::warn!("dev api failed to bind: {}", err);
                return;
            }
        };
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let mut reader = BufReader::new(match stream.try_clone() {
                Ok(clone) => clone,
                Err(_) => continue,
            });
            let mut stream = stream;
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                let command = line.trim();
                let response = if command == "list" {
                    let registry = REGISTRY.lock().unwrap();
                    let mut out = String::new();
                    for owner in &registry.committed {
                        out.push_str(&format!(
                            "{} {:.0} {:.0} {:.0} {:.0}\n",
                            owner.id, owner.rect.x, owner.rect.y, owner.rect.w, owner.rect.h
                        ));
                    }
                    out.push_str("ok\n");
                    out
                } else if let Some(id) = command.strip_prefix("click ") {
                    DEV_CLICK_QUEUE.lock().unwrap().push_back(id.to_string());
                    "ok\n".to_string()
                } else if let Some(pair) = command.strip_prefix("drag ") {
                    match pair.split_once(' ') {
                        Some((from, to)) => {
                            DEV_DRAG_QUEUE
                                .lock()
                                .unwrap()
                                .push_back((from.to_string(), to.trim().to_string()));
                            "ok\n".to_string()
                        }
                        None => "err drag needs two owner ids\n".to_string(),
                    }
                } else if let Some(text) = command.strip_prefix("type ") {
                    DEV_TEXT_QUEUE.lock().unwrap().push_back(text.to_string());
                    "ok\n".to_string()
                } else if let Some(key) = command.strip_prefix("key ") {
                    DEV_KEY_QUEUE.lock().unwrap().push_back(key.to_lowercase());
                    "ok\n".to_string()
                } else if let Some(id) = command.strip_prefix("hover ") {
                    DEV_HOVER_QUEUE.lock().unwrap().push_back(id.to_string());
                    "ok\n".to_string()
                } else if command == "hover" {
                    format!("{}\n", hovered_id().unwrap_or_else(|| "none".to_string()))
                } else if let Some(path) = command.strip_prefix("screenshot ") {
                    let trimmed = path.trim();
                    if trimmed.is_empty() {
                        "err screenshot needs a destination path\n".to_string()
                    } else {
                        DEV_SCREENSHOT_QUEUE
                            .lock()
                            .unwrap()
                            .push_back(trimmed.to_string());
                        "ok\n".to_string()
                    }
                } else if command == "state" {
                    let registry = REGISTRY.lock().unwrap();
                    format!(
                        "state={} owners={} frames={}\n",
                        registry.state_label,
                        registry.committed.len(),
                        registry.frames_drawn
                    )
                } else {
                    "err unknown command (list | click <id> | drag <id> <id> | hover <id> | type <text> | key <name> | hover | state | screenshot <path>)\n".to_string()
                };
                if stream.write_all(response.as_bytes()).is_err() {
                    break;
                }
            }
        }
    });
}
