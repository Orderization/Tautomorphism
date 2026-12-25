use anyhow::{anyhow, Context, Result};
use gtk::glib;
use gtk::prelude::*;
use gtk4 as gtk;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

mod job;
mod local;
mod placement;
mod settings;

const APP_ID_MAIN: &str = "dev.orderization.Tautomorphism";
const SETTINGS_CHANGED: &str = "settings-changed";
const APP_ID_CONFIG: &str = "dev.orderization.Tautomorphism.Config";
const PRODUCT_NAME: &str = "Tautomorphism";
const GOOGLE_FREE_ENDPOINTS: [(&str, &str, bool); 2] = [
    (
        "Chrome translation endpoint",
        "https://clients5.google.com/translate_a/t",
        false,
    ),
    (
        "legacy translation endpoint",
        "https://translate.googleapis.com/translate_a/single",
        true,
    ),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct AppConfig {
    translation_mode: TranslationMode,
    local_model: local::Model,
    local_device: local::Preference,
    local_source_lang: String,
    local_target_lang: String,
    engine: Engine,
    source_lang: String,
    target_lang: String,
    baidu_target_lang: String,
    google_api_key: String,
    baidu_appid: String,
    baidu_secret: String,
    copy_delay_ms: u64,
    max_chars: usize,
    auto_close_seconds: u32,
    close_on_mouse_leave: bool,
    close_on_mouse_move: bool,
    close_when_pointer_away: bool,
    pointer_away_radius: i32,
    close_on_focus_lost: bool,
    restore_clipboard: bool,
    selectable_text: bool,
    auto_copy_result: bool,
    timeout_seconds: u64,
    force_floating: bool,
    popup_no_focus: bool,
    popup_position: PopupPosition,
    pointer_offset_x: i32,
    pointer_offset_y: i32,
    popup_min_width: i32,
    popup_max_width: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
enum TranslationMode {
    #[default]
    Remote,
    Local,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
enum Engine {
    #[default]
    GoogleFree,
    GoogleCloud,
    Baidu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
enum PopupPosition {
    #[default]
    NearPointer,
    Center,
    None,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            translation_mode: TranslationMode::Remote,
            local_model: local::Model::default(),
            local_device: local::Preference::default(),
            local_source_lang: "auto".into(),
            local_target_lang: "zh-CN".into(),
            engine: Engine::GoogleFree,
            source_lang: "auto".to_string(),
            target_lang: "zh-CN".to_string(),
            baidu_target_lang: "zh".to_string(),
            google_api_key: String::new(),
            baidu_appid: String::new(),
            baidu_secret: String::new(),
            copy_delay_ms: 120,
            max_chars: 800,
            auto_close_seconds: 8,
            close_on_mouse_leave: true,
            close_on_mouse_move: false,
            close_when_pointer_away: true,
            pointer_away_radius: 240,
            close_on_focus_lost: false,
            restore_clipboard: true,
            selectable_text: true,
            auto_copy_result: false,
            timeout_seconds: 8,
            force_floating: true,
            popup_no_focus: true,
            popup_position: PopupPosition::NearPointer,
            pointer_offset_x: 18,
            pointer_offset_y: 18,
            popup_min_width: 90,
            popup_max_width: 560,
        }
    }
}

impl AppConfig {
    fn validate_engine(&self) -> Result<()> {
        if self.translation_mode == TranslationMode::Local {
            return local::languages(self).map(|_| ());
        }
        match self.engine {
            Engine::GoogleCloud if self.google_api_key.trim().is_empty() => {
                Err(anyhow!("Enter a Google Cloud API key."))
            }
            Engine::Baidu
                if self.baidu_appid.trim().is_empty() || self.baidu_secret.trim().is_empty() =>
            {
                Err(anyhow!("Enter the Baidu app ID and secret."))
            }
            _ => Ok(()),
        }
    }
}

pub fn run_popup() {
    let app = gtk::Application::builder()
        .application_id(APP_ID_MAIN)
        .build();

    // End the resident process without activating it (activation sends Ctrl+C).
    // The next hotkey starts a fresh process with the saved configuration.
    let reload = gtk::gio::SimpleAction::new(SETTINGS_CHANGED, None);
    let weak_app = app.downgrade();
    reload.connect_activate(move |_, _| {
        if let Some(app) = weak_app.upgrade() {
            app.quit();
        }
    });
    app.add_action(&reload);

    let current = std::cell::RefCell::new(None::<Arc<local::Task>>);
    app.connect_activate(move |app| {
        let task = Arc::new(local::Task::default());
        if let Some(old) = current.replace(Some(task.clone())) {
            old.cancel();
        }
        for window in app.windows() {
            window.destroy();
        }
        build_popup_flow(app, task);
    });
    app.run();
}

pub fn run_config() {
    let app = gtk::Application::builder()
        .application_id(APP_ID_CONFIG)
        .build();

    app.connect_activate(settings::build_settings_ui);
    app.run();
}

fn config_path() -> Result<PathBuf> {
    let dir = dirs::config_dir()
        .ok_or_else(|| anyhow!("cannot find XDG config dir"))?
        .join("tautomorphism");
    fs::create_dir_all(&dir)?;
    Ok(dir.join("config.json"))
}

fn legacy_config_paths() -> Vec<PathBuf> {
    match dirs::config_dir() {
        Some(dir) => vec![
            dir.join("tautologist-ran").join("config.json"),
            dir.join("seltrans").join("config.json"),
        ],
        None => Vec::new(),
    }
}

fn read_config(path: &std::path::Path) -> Result<Option<AppConfig>> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(anyhow!("Cannot read {}: {err}", path.display())),
    };
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|err| anyhow!("Invalid settings in {}: {err}", path.display()))
}

fn load_config() -> Result<(PathBuf, AppConfig)> {
    let file = config_path()?;
    // Only a missing file should trigger migration or the first-run defaults.
    if let Some(config) = read_config(&file)? {
        return Ok((file, config));
    }
    for path in legacy_config_paths() {
        if let Some(config) = read_config(&path)? {
            save_config(&file, &config)?;
            return Ok((file, config));
        }
    }
    Ok((file, AppConfig::default()))
}

fn save_config(path: &std::path::Path, config: &AppConfig) -> Result<()> {
    let text = serde_json::to_string_pretty(config)?;
    fs::write(path, text)?;
    Ok(())
}

fn build_popup_flow(app: &gtk::Application, task: Arc<local::Task>) {
    let config = match load_config() {
        Ok((_, config)) => config,
        Err(err) => {
            let defaults = AppConfig::default();
            show_result_popup(
                &new_popup(app, &defaults),
                &defaults,
                &err.to_string(),
                None,
            );
            return;
        }
    };
    let is_local = config.translation_mode == TranslationMode::Local;
    // With a session bus, subsequent hotkeys activate this process and reuse its model.
    app.set_inactivity_timeout(if is_local { 300_000 } else { 0 });
    if !is_local {
        local::release();
    }
    let old_clipboard = if config.restore_clipboard {
        read_clipboard().ok()
    } else {
        None
    };

    let selected_text = match acquire_selected_text(&config) {
        Ok(text) if !text.trim().is_empty() => Ok(normalize_clip(text, config.max_chars)),
        Ok(_) => Err("No selected text".to_string()),
        Err(err) => Err(format!("Selection error: {err}")),
    };

    if config.restore_clipboard {
        if let Some(old) = old_clipboard {
            let _ = set_clipboard(&old);
        }
    }

    let window = new_popup(app, &config);
    let text_for_thread = match selected_text {
        Ok(text) => text,
        Err(message) => {
            show_result_popup(&window, &config, &message, None);
            return;
        }
    };
    let worker_config = config.clone();
    let progress_window = window.clone();
    let progress_config = config.clone();
    job::run(
        app,
        task.clone(),
        move |task| {
            if !is_local {
                return None;
            }
            let progress = job::Progress::new(task);
            let task = task.clone();
            progress_window.connect_close_request(move |_| {
                task.cancel();
                glib::Propagation::Proceed
            });
            progress_window.set_default_size(clamp_popup_width(310, &progress_config), -1);
            progress_window.set_child(Some(&progress.root));
            present_popup(&progress_window, &progress_config);
            Some(progress)
        },
        move |task| translate(&text_for_thread, &worker_config, task),
        move |message| {
            let (text, source) = match message {
                Some(Ok(text)) => {
                    if config.auto_copy_result {
                        let _ = set_clipboard(&text);
                    }
                    (text, Some(translation_source(&config, task.used_gpu())))
                }
                Some(Err(err)) => (format!("Translation failed: {err}"), None),
                None => {
                    window.destroy();
                    return;
                }
            };
            show_result_popup(&window, &config, &text, source);
        },
    );
}

fn translation_source(config: &AppConfig, gpu: bool) -> (&'static str, &'static str) {
    if config.translation_mode == TranslationMode::Remote {
        let engine = match config.engine {
            Engine::GoogleFree => "Google Free",
            Engine::GoogleCloud => "Google Cloud",
            Engine::Baidu => "Baidu",
        };
        ("API", engine)
    } else if gpu {
        ("GPU", "Hy-MT2 · CUDA")
    } else if config.local_device == local::Preference::GpuFirst {
        ("CPU", "Hy-MT2 · GPU unavailable")
    } else {
        ("CPU", "Hy-MT2 · CPU only")
    }
}

fn new_popup(app: &gtk::Application, config: &AppConfig) -> gtk::ApplicationWindow {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title(PRODUCT_NAME)
        .resizable(false)
        .decorated(false)
        .build();

    placement::install(&window, config);
    window.set_focusable(!config.popup_no_focus);
    window.set_can_focus(!config.popup_no_focus);

    let key = gtk::EventControllerKey::new();
    let popup = window.downgrade();
    key.connect_key_pressed(move |_, keyval, _, _| {
        if keyval == gtk::gdk::Key::Escape {
            if let Some(window) = popup.upgrade() {
                window.close();
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    window.add_controller(key);

    window
}

fn present_popup(window: &gtk::ApplicationWindow, config: &AppConfig) {
    if window.get_visible() {
        return;
    }
    if config.popup_no_focus {
        window.set_visible(true);
    } else {
        window.present();
    }
}

fn show_result_popup(
    window: &gtk::ApplicationWindow,
    config: &AppConfig,
    text: &str,
    source: Option<(&str, &str)>,
) {
    let width = popup_width_for_text(text, config);
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.set_margin_top(7);
    root.set_margin_bottom(7);
    let margin = 9;
    let content_width = width - 2 * margin;
    root.set_margin_start(margin);
    root.set_margin_end(margin);
    root.set_size_request(content_width, -1);

    let label = gtk::Label::new(Some(text.trim()));
    label.set_xalign(0.0);
    label.set_wrap(true);
    label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    label.set_max_width_chars((content_width / 8).clamp(8, 140));
    label.set_selectable(config.selectable_text && !config.close_on_mouse_move);
    label.set_hexpand(false);
    root.append(&label);
    if let Some((name, detail)) = source {
        let info = gtk::Label::new(None);
        info.set_markup(&format!("<span size='70%'>{name}</span>"));
        info.set_opacity(0.5);
        info.set_halign(gtk::Align::Start);
        info.set_tooltip_text(Some(detail));
        root.append(&info);
    }

    window.set_child(Some(&root));
    window.set_default_size(width, -1);
    // Progress can outlast the configured reading time. Arm dismissal only now.
    install_close_behaviour(window, config);
    install_auto_close(window, config.auto_close_seconds);
    install_pointer_away_close(window, config);
    present_popup(window, config);
}

fn clamp_popup_width(width: i32, config: &AppConfig) -> i32 {
    let min_width = config.popup_min_width.clamp(60, 600);
    let max_width = config.popup_max_width.clamp(min_width, 1400);
    width.clamp(min_width, max_width)
}

fn popup_width_for_text(text: &str, config: &AppConfig) -> i32 {
    let mut max_line_px = 0;

    for line in text.lines() {
        let mut px = 0;
        for ch in line.chars().take(120) {
            px += if ch.is_ascii() { 8 } else { 15 };
        }
        max_line_px = max_line_px.max(px);
    }

    clamp_popup_width(max_line_px + 32, config)
}

fn install_close_behaviour(window: &gtk::ApplicationWindow, config: &AppConfig) {
    if config.close_on_mouse_leave || config.close_on_mouse_move {
        let motion = gtk::EventControllerMotion::new();

        if config.close_on_mouse_leave {
            let popup = window.downgrade();
            motion.connect_leave(move |_| {
                if let Some(window) = popup.upgrade() {
                    window.close();
                }
            });
        }

        if config.close_on_mouse_move {
            let popup = window.downgrade();
            motion.connect_motion(move |_, _, _| {
                if let Some(window) = popup.upgrade() {
                    window.close();
                }
            });
        }

        window.add_controller(motion);
    }

    if config.close_on_focus_lost && !config.popup_no_focus {
        window.connect_is_active_notify(move |window| {
            if !window.is_active() {
                window.close();
            }
        });
    }
}

fn install_auto_close(window: &gtk::ApplicationWindow, seconds: u32) {
    if seconds == 0 {
        return;
    }
    let popup = window.downgrade();
    glib::timeout_add_local_once(Duration::from_secs(seconds as u64), move || {
        if let Some(window) = popup.upgrade() {
            window.close();
        }
    });
}

fn install_pointer_away_close(window: &gtk::ApplicationWindow, config: &AppConfig) {
    if !config.close_when_pointer_away {
        return;
    }

    let Some((origin_x, origin_y)) = hyprland_cursor_pos() else {
        return;
    };

    let radius = config.pointer_away_radius.max(32);
    let popup = window.downgrade();
    glib::timeout_add_local(Duration::from_millis(120), move || {
        let Some(window) = popup.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if let Some((x, y)) = hyprland_cursor_pos() {
            let dx = x - origin_x;
            let dy = y - origin_y;
            if dx * dx + dy * dy > radius * radius {
                window.close();
                return glib::ControlFlow::Break;
            }
        }
        glib::ControlFlow::Continue
    });
}

fn run_hypr_dispatch(dispatcher: &str, arg: &str) {
    let _ = Command::new("hyprctl")
        .args(["dispatch", dispatcher, arg])
        .status();
}

fn own_hypr_window_selector() -> Option<String> {
    let output = Command::new("hyprctl")
        .args(["clients", "-j"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }

    let value: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    let clients = value.as_array()?;
    let pid = std::process::id() as u64;
    let mut fallback: Option<String> = None;

    for client in clients {
        if client.get("pid").and_then(|v| v.as_u64()) != Some(pid) {
            continue;
        }

        let address = client.get("address").and_then(|v| v.as_str())?;
        let selector = format!("address:{address}");
        let class = client
            .get("class")
            .and_then(|v| v.as_str())
            .unwrap_or_default();

        if class == APP_ID_MAIN || class.contains("Tautomorphism") {
            return Some(selector);
        }

        if fallback.is_none() {
            fallback = Some(selector);
        }
    }

    fallback
}

fn hyprland_cursor_pos() -> Option<(i32, i32)> {
    let output = Command::new("hyprctl").arg("cursorpos").output().ok()?;
    if !output.status.success() {
        return None;
    }

    let text = String::from_utf8_lossy(&output.stdout);
    let cleaned = text.trim().replace(',', " ");
    let mut parts = cleaned.split_whitespace();
    let x = parts.next()?.parse::<i32>().ok()?;
    let y = parts.next()?.parse::<i32>().ok()?;
    Some((x, y))
}

fn acquire_selected_text(config: &AppConfig) -> Result<String> {
    send_copy_hyprctl()?;
    thread::sleep(Duration::from_millis(config.copy_delay_ms));
    read_clipboard()
}

fn send_copy_hyprctl() -> Result<()> {
    let status = Command::new("hyprctl")
        .args(["dispatch", "sendshortcut", "CTRL, C, activewindow"])
        .status()
        .context("failed to run hyprctl")?;
    if status.success() {
        Ok(())
    } else {
        Err(anyhow!("hyprctl sendshortcut failed"))
    }
}

fn read_clipboard() -> Result<String> {
    let output = Command::new("wl-paste")
        .args(["--no-newline"])
        .output()
        .context("failed to run wl-paste")?;
    if !output.status.success() {
        return Err(anyhow!("wl-paste failed"));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

fn set_clipboard(text: &str) -> Result<()> {
    let mut child = Command::new("wl-copy")
        .stdin(std::process::Stdio::piped())
        .spawn()
        .context("failed to run wl-copy")?;
    if let Some(stdin) = child.stdin.as_mut() {
        use std::io::Write;
        stdin.write_all(text.as_bytes())?;
    }
    let status = child.wait()?;
    if status.success() {
        Ok(())
    } else {
        Err(anyhow!("wl-copy failed"))
    }
}

fn normalize_clip(text: String, max_chars: usize) -> String {
    let text = join_single_line_breaks(&text);
    if text.chars().count() > max_chars {
        let mut clipped: String = text.chars().take(max_chars).collect();
        clipped.push('…');
        clipped
    } else {
        text
    }
}

fn join_single_line_breaks(text: &str) -> String {
    let normalized_newlines = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut joined = String::with_capacity(normalized_newlines.len());
    let mut has_content = false;
    let mut paragraph_break_pending = false;

    for line in normalized_newlines.split('\n') {
        let line = line.trim();
        if line.is_empty() {
            if has_content {
                paragraph_break_pending = true;
            }
            continue;
        }

        if has_content {
            if paragraph_break_pending {
                joined.push_str("\n\n");
            } else {
                joined.push(' ');
            }
        }
        joined.push_str(line);
        has_content = true;
        paragraph_break_pending = false;
    }

    joined
}

fn translate(text: &str, config: &AppConfig, task: &local::Task) -> Result<String> {
    if config.translation_mode == TranslationMode::Local {
        return local::translate(text, config, task);
    }
    config.validate_engine()?;
    match config.engine {
        Engine::GoogleFree => translate_google_free(text, config),
        Engine::GoogleCloud => translate_google_cloud(text, config),
        Engine::Baidu => translate_baidu(text, config),
    }
}

#[derive(Debug, Deserialize)]
struct GoogleCloudResponse {
    data: GoogleCloudData,
}

#[derive(Debug, Deserialize)]
struct GoogleCloudData {
    translations: Vec<GoogleCloudTranslation>,
}

#[derive(Debug, Deserialize)]
struct GoogleCloudTranslation {
    #[serde(rename = "translatedText")]
    translated_text: String,
}

fn client(config: &AppConfig) -> Result<reqwest::blocking::Client> {
    Ok(reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(config.timeout_seconds.max(1)))
        .user_agent("Mozilla/5.0 Tautomorphism/0.7.1")
        .build()?)
}

fn translate_google_free(text: &str, config: &AppConfig) -> Result<String> {
    let sl = if config.source_lang.trim().is_empty() {
        "auto"
    } else {
        config.source_lang.trim()
    };
    let tl = if config.target_lang.trim().is_empty() {
        "zh-CN"
    } else {
        config.target_lang.trim()
    };
    let http_client = client(config)?;
    let mut failures = Vec::new();

    for (name, url, is_legacy) in GOOGLE_FREE_ENDPOINTS {
        let endpoint_client = if is_legacy { "gtx" } else { "dict-chrome-ex" };
        let mut query = vec![
            ("client", endpoint_client),
            ("sl", sl),
            ("tl", tl),
            ("q", text),
        ];
        if is_legacy {
            query.push(("dt", "t"));
        }

        let response = match http_client.get(url).query(&query).send() {
            Ok(response) => response,
            Err(err) => {
                let reason = if err.is_timeout() {
                    "timed out"
                } else if err.is_connect() {
                    "connection failed"
                } else {
                    "request failed"
                };
                failures.push(format!("{name}: {reason}"));
                continue;
            }
        };

        if !response.status().is_success() {
            failures.push(format!("{name}: HTTP {}", response.status().as_u16()));
            continue;
        }

        let body = match response.text() {
            Ok(body) => body,
            Err(_) => {
                failures.push(format!("{name}: unreadable response"));
                continue;
            }
        };
        let value = match serde_json::from_str::<serde_json::Value>(&body) {
            Ok(value) => value,
            Err(_) => {
                failures.push(format!("{name}: invalid response"));
                continue;
            }
        };

        match parse_google_free_response(&value) {
            Ok(translation) => return Ok(translation),
            Err(_) => failures.push(format!("{name}: empty result")),
        }
    }

    Err(anyhow!(
        "Google Free unavailable ({}). Try again later or select Google Cloud/Baidu",
        failures.join("; ")
    ))
}

fn parse_google_free_response(value: &serde_json::Value) -> Result<String> {
    let items = value
        .get(0)
        .and_then(|value| value.as_array())
        .ok_or_else(|| anyhow!("unexpected result"))?;

    // The Chrome endpoint returns [["translation", "detected-language"]].
    if let Some(translation) = items.first().and_then(|value| value.as_str()) {
        if !translation.trim().is_empty() {
            return Ok(translation.to_string());
        }
    }

    // The legacy endpoint returns [[["segment", ...], ...], ...].
    let translation = items
        .iter()
        .filter_map(|item| item.get(0).and_then(|value| value.as_str()))
        .collect::<String>();
    if translation.trim().is_empty() {
        Err(anyhow!("empty result"))
    } else {
        Ok(translation)
    }
}

fn translate_google_cloud(text: &str, config: &AppConfig) -> Result<String> {
    let key = config.google_api_key.trim();
    let target = if config.target_lang.trim().is_empty() {
        "zh-CN"
    } else {
        config.target_lang.trim()
    };
    let url = format!(
        "https://translation.googleapis.com/language/translate/v2?key={}",
        urlencoding::encode(key)
    );
    let mut params = vec![
        ("q", text.to_string()),
        ("target", target.to_string()),
        ("format", "text".to_string()),
    ];
    if config.source_lang.trim() != "auto" && !config.source_lang.trim().is_empty() {
        params.push(("source", config.source_lang.trim().to_string()));
    }
    let parsed: GoogleCloudResponse = client(config)?
        .post(url)
        .form(&params)
        .send()?
        .error_for_status()?
        .json()?;
    parsed
        .data
        .translations
        .first()
        .map(|t| html_escape::decode_html_entities(&t.translated_text).to_string())
        .ok_or_else(|| anyhow!("no translation"))
}

#[derive(Debug, Deserialize)]
struct BaiduResponse {
    trans_result: Option<Vec<BaiduItem>>,
    error_code: Option<String>,
    error_msg: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BaiduItem {
    dst: String,
}

fn translate_baidu(text: &str, config: &AppConfig) -> Result<String> {
    let appid = config.baidu_appid.trim();
    let secret = config.baidu_secret.trim();
    let from = if config.source_lang.trim().is_empty() || config.source_lang.trim() == "auto" {
        "auto"
    } else {
        config.source_lang.trim()
    };
    let to = if config.baidu_target_lang.trim().is_empty() {
        "zh"
    } else {
        config.baidu_target_lang.trim()
    };
    let salt = SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_millis()
        .to_string();
    let sign_raw = format!("{appid}{text}{salt}{secret}");
    let sign = format!("{:x}", md5::compute(sign_raw));
    let params = [
        ("q", text),
        ("from", from),
        ("to", to),
        ("appid", appid),
        ("salt", &salt),
        ("sign", &sign),
    ];
    let parsed: BaiduResponse = client(config)?
        .post("https://fanyi-api.baidu.com/api/trans/vip/translate")
        .form(&params)
        .send()?
        .error_for_status()?
        .json()?;
    if let Some(items) = parsed.trans_result {
        let out = items
            .into_iter()
            .map(|x| x.dst)
            .collect::<Vec<_>>()
            .join("\n");
        if !out.trim().is_empty() {
            return Ok(out);
        }
    }
    Err(anyhow!(
        "Baidu error {} {}",
        parsed.error_code.unwrap_or_else(|| "unknown".to_string()),
        parsed
            .error_msg
            .unwrap_or_else(|| "empty result".to_string())
    ))
}

#[cfg(test)]
mod tests {
    use super::{join_single_line_breaks, normalize_clip, parse_google_free_response};
    use serde_json::json;

    #[test]
    fn popup_identifies_the_actual_translation_source() {
        let mut config = super::AppConfig::default();
        assert_eq!(
            super::translation_source(&config, false),
            ("API", "Google Free")
        );
        config.engine = super::Engine::Baidu;
        assert_eq!(super::translation_source(&config, false), ("API", "Baidu"));
        config.translation_mode = super::TranslationMode::Local;
        assert_eq!(super::translation_source(&config, true).0, "GPU");
        assert_eq!(super::translation_source(&config, false).0, "CPU");
        config.local_device = super::local::Preference::Cpu;
        assert_eq!(super::translation_source(&config, false).0, "CPU");
    }

    #[test]
    fn old_settings_default_only_missing_fields() {
        let config: super::AppConfig = serde_json::from_value(json!({
            "engine": "Baidu", "baidu_target_lang": "jp", "popup_position": "None"
        }))
        .unwrap();
        assert_eq!(config.engine, super::Engine::Baidu);
        assert_eq!(config.translation_mode, super::TranslationMode::Remote);
        assert_eq!(config.local_model, super::local::Model::Balanced);
        assert_eq!(config.local_device, super::local::Preference::GpuFirst);
        assert_eq!(config.baidu_target_lang, "jp");
        assert_eq!(config.popup_position, super::PopupPosition::None);
        assert_eq!(config.timeout_seconds, 8);
    }

    #[test]
    fn local_translation_ignores_remote_credentials_and_never_falls_back() {
        let mut config = super::AppConfig {
            engine: super::Engine::GoogleCloud,
            translation_mode: super::TranslationMode::Local,
            ..Default::default()
        };
        assert!(config.validate_engine().is_ok());
        let task = super::local::Task::default();
        task.cancel();
        assert_eq!(
            super::translate("test", &config, &task)
                .unwrap_err()
                .to_string(),
            "Cancelled"
        );
        config.local_target_lang = "auto".into();
        assert!(config.validate_engine().is_err());
    }

    #[test]
    fn missing_and_broken_settings_are_distinct() {
        let path =
            std::env::temp_dir().join(format!("tautomorphism-{}-test.json", std::process::id()));
        assert!(super::read_config(&path).unwrap().is_none());
        std::fs::write(&path, "{").unwrap();
        let result = super::read_config(&path);
        std::fs::remove_file(path).unwrap();
        assert!(result.is_err());
    }

    #[test]
    fn credentials_are_required_only_for_the_selected_engine() {
        let mut config = super::AppConfig::default();
        assert!(config.validate_engine().is_ok());
        config.engine = super::Engine::GoogleCloud;
        assert!(config.validate_engine().is_err());
        config.google_api_key = "test".into();
        assert!(config.validate_engine().is_ok());
        config.engine = super::Engine::Baidu;
        config.baidu_appid = "id".into();
        assert!(config.validate_engine().is_err());
        config.baidu_secret = "secret".into();
        assert!(config.validate_engine().is_ok());
    }

    #[test]
    fn joins_single_pdf_line_breaks() {
        let text = "A sentence wrapped by a PDF\ncontinues on the next visual line.";

        assert_eq!(
            join_single_line_breaks(text),
            "A sentence wrapped by a PDF continues on the next visual line."
        );
    }

    #[test]
    fn preserves_paragraph_breaks_while_joining_wrapped_lines() {
        let text = "First\r\nwrapped\r\n\r\n  Second paragraph\rthird line  ";

        assert_eq!(
            join_single_line_breaks(text),
            "First wrapped\n\nSecond paragraph third line"
        );
    }

    #[test]
    fn applies_character_limit_after_joining_lines() {
        assert_eq!(normalize_clip("ab\ncd".to_string(), 4), "ab c…");
    }

    #[test]
    fn parses_chrome_google_free_response() {
        let response = json!([["你好，世界。", "en"]]);

        assert_eq!(
            parse_google_free_response(&response).unwrap(),
            "你好，世界。"
        );
    }

    #[test]
    fn parses_segmented_legacy_google_free_response() {
        let response = json!([
            [
                ["你好，", "Hello,", null, null, 10],
                ["世界。", "world.", null, null, 10]
            ],
            null,
            "en"
        ]);

        assert_eq!(
            parse_google_free_response(&response).unwrap(),
            "你好，世界。"
        );
    }

    #[test]
    fn rejects_empty_google_free_response() {
        let response = json!([["", "en"]]);

        assert!(parse_google_free_response(&response).is_err());
    }
}
