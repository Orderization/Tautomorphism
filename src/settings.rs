mod languages;

use super::{
    gtk, job, load_config,
    local::{self, Model, Preference},
    save_config, AppConfig, Engine, PopupPosition, TranslationMode, APP_ID_MAIN,
};
use gtk::prelude::*;
use languages::{Picker, Provider};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub(super) fn build_settings_ui(app: &gtk::Application) {
    if let Some(window) = app.active_window() {
        window.present();
        return;
    }
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Tautomorphism Settings")
        .default_width(520)
        .default_height(650)
        .build();

    match load_config() {
        Ok((file, config)) => {
            let state = Rc::new(EditorState {
                file,
                saved: RefCell::new(config.clone()),
                dirty: Cell::new(false),
            });
            show_editor(&window, &config, state.clone());
            confirm_discard(&window, state);
        }
        Err(err) => {
            let label =
                gtk::Label::new(Some(&format!("{err}\n\nFix the file and reopen Settings.")));
            label.set_wrap(true);
            label.set_selectable(true);
            label.set_margin_start(20);
            label.set_margin_end(20);
            window.set_child(Some(&label));
        }
    }
    window.present();
}

struct EditorState {
    file: std::path::PathBuf,
    saved: RefCell<AppConfig>,
    dirty: Cell<bool>,
}

fn confirm_discard(window: &gtk::ApplicationWindow, state: Rc<EditorState>) {
    window.connect_close_request(move |window| {
        if !state.dirty.get() {
            return gtk::glib::Propagation::Proceed;
        }
        let dialog = gtk::MessageDialog::builder()
            .transient_for(window)
            .modal(true)
            .text("Discard unsaved changes?")
            .build();
        dialog.add_button("Keep editing", gtk::ResponseType::Cancel);
        dialog.add_button("Discard", gtk::ResponseType::Reject);
        dialog.set_default_response(gtk::ResponseType::Cancel);
        let window = window.downgrade();
        dialog.connect_response(move |dialog, response| {
            dialog.destroy();
            if response == gtk::ResponseType::Reject {
                if let Some(window) = window.upgrade() {
                    window.destroy();
                }
            }
        });
        dialog.present();
        gtk::glib::Propagation::Stop
    });
}

fn validate_form(config: &AppConfig) -> anyhow::Result<()> {
    config.validate_engine()?;
    let target = match config.engine {
        Engine::Baidu => &config.baidu_target_lang,
        _ => &config.target_lang,
    };
    if config.translation_mode == TranslationMode::Remote
        && target.trim().eq_ignore_ascii_case("auto")
    {
        anyhow::bail!("Choose a target language. Only the source can be automatic.");
    }
    if config.popup_no_focus
        && config.auto_close_seconds == 0
        && !config.close_on_mouse_move
        && !config.close_on_mouse_leave
        && !config.close_when_pointer_away
    {
        anyhow::bail!("Enable a close rule or allow focus for Esc.");
    }
    Ok(())
}

fn notify_translator(window: &gtk::ApplicationWindow) {
    let Some(bus) = window.application().and_then(|app| app.dbus_connection()) else {
        return;
    };
    let path = format!("/{}", APP_ID_MAIN.replace('.', "/"));
    let translator = gtk::gio::DBusActionGroup::get(&bus, Some(APP_ID_MAIN), &path);
    translator.activate_action(super::SETTINGS_CHANGED, None);
}

fn show_editor(window: &gtk::ApplicationWindow, config: &AppConfig, state: Rc<EditorState>) {
    let outer = gtk::Box::new(gtk::Orientation::Vertical, 12);
    outer.set_margin_top(16);
    outer.set_margin_bottom(12);
    outer.set_margin_start(16);
    outer.set_margin_end(16);

    let (form, read_form) = build_form(config);
    let read_form = Rc::new(read_form);
    let scroll = gtk::ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&form)
        .build();
    outer.append(&scroll);
    outer.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

    let bottom = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let reset = gtk::Button::with_label("Reset");
    reset.set_tooltip_text(Some(
        "Preview default preferences. API credentials are kept.",
    ));
    let status = gtk::Label::new(None);
    status.set_wrap(true);
    status.set_width_chars(10);
    status.set_hexpand(true);
    let close = gtk::Button::with_label("Close");
    let save = gtk::Button::with_label("Save");
    save.add_css_class("suggested-action");

    let weak_window = window.downgrade();
    let reset_state = state.clone();
    let reset_read = read_form.clone();
    reset.connect_clicked(move |_| {
        if let Some(window) = weak_window.upgrade() {
            let current = reset_read();
            let defaults = AppConfig {
                google_api_key: current.google_api_key,
                baidu_appid: current.baidu_appid,
                baidu_secret: current.baidu_secret,
                ..AppConfig::default()
            };
            show_editor(&window, &defaults, reset_state.clone());
        }
    });
    let weak_window = window.downgrade();
    close.connect_clicked(move |_| {
        if let Some(window) = weak_window.upgrade() {
            window.close();
        }
    });

    let refresh = {
        let read = Rc::downgrade(&read_form);
        let save = save.downgrade();
        let state = state.clone();
        let status = status.clone();
        move || {
            let (Some(read), Some(save)) = (read.upgrade(), save.upgrade()) else {
                return;
            };
            let draft = read();
            let dirty = draft != *state.saved.borrow();
            state.dirty.set(dirty);
            let validation = validate_form(&draft);
            save.set_sensitive(validation.is_ok());
            match validation {
                Err(err) => status.set_text(&err.to_string()),
                Ok(()) if dirty => status.set_text("Unsaved changes"),
                Ok(()) => status.set_text(""),
            }
        }
    };
    refresh();
    watch_form(form.upcast_ref(), refresh);

    bottom.append(&reset);
    bottom.append(&status);
    bottom.append(&close);
    bottom.append(&save);
    let weak_window = window.downgrade();
    save.connect_clicked(move |save| {
        let config = read_form();
        match validate_form(&config).and_then(|()| save_config(&state.file, &config)) {
            Ok(()) => {
                let local = config.translation_mode == TranslationMode::Local;
                let model = config.local_model;
                if *state.saved.borrow() != config {
                    if let Some(window) = weak_window.upgrade() {
                        notify_translator(&window);
                    }
                }
                state.saved.replace(config);
                state.dirty.set(false);
                status.set_text("Saved");
                if local {
                    let Some(window) = weak_window.upgrade() else {
                        return;
                    };
                    let Some(app) = window.application() else {
                        return;
                    };
                    save.set_sensitive(false);
                    status.set_text("Saved · Checking model…");
                    let status = status.clone();
                    let save = save.clone();
                    let form = form.clone();
                    form.set_sensitive(false);
                    let reset = reset.clone();
                    reset.set_sensitive(false);
                    job::run(
                        &app,
                        Default::default(),
                        move |task| Some(job::Progress::dialog(&window, task)),
                        move |task| model.spec().prepare(&local::model_dir()?, task),
                        move |outcome| {
                            save.set_sensitive(true);
                            form.set_sensitive(true);
                            reset.set_sensitive(true);
                            match outcome {
                                Some(Ok(_)) => status.set_text("Saved · Model ready"),
                                Some(Err(err)) => {
                                    status.set_text(&format!("Saved · {err} Press Save to retry."))
                                }
                                None => status.set_text("Saved · Cancelled. Press Save to resume."),
                            }
                        },
                    );
                }
            }
            Err(err) => status.set_text(&format!("Save failed: {err}")),
        }
    });
    outer.append(&bottom);
    window.set_child(Some(&outer));
}

// Only descend into layout containers. GTK controls have private children of their own.
fn watch_form(widget: &gtk::Widget, refresh: impl Fn() + Clone + 'static) {
    if let Some(entry) = widget.downcast_ref::<gtk::Entry>() {
        entry.connect_changed(move |_| refresh());
    } else if let Some(spin) = widget.downcast_ref::<gtk::SpinButton>() {
        spin.connect_changed(move |_| refresh());
    } else if let Some(picker) = widget.downcast_ref::<gtk::DropDown>() {
        picker.connect_selected_notify(move |_| refresh());
    } else if let Some(combo) = widget.downcast_ref::<gtk::ComboBoxText>() {
        combo.connect_changed(move |_| refresh());
    } else if let Some(button) = widget.downcast_ref::<gtk::CheckButton>() {
        button.connect_toggled(move |_| refresh());
    } else if let Some(expander) = widget.downcast_ref::<gtk::Expander>() {
        if let Some(child) = expander.child() {
            watch_form(&child, refresh);
        }
    } else if widget.is::<gtk::Box>() || widget.is::<gtk::Frame>() {
        let mut child = widget.first_child();
        while let Some(current) = child {
            watch_form(&current, refresh.clone());
            child = current.next_sibling();
        }
    }
}

fn selected_model(combo: &gtk::ComboBoxText) -> Model {
    combo
        .active()
        .and_then(|i| Model::ALL.get(i as usize).copied())
        .unwrap_or_default()
}

fn build_form(config: &AppConfig) -> (gtk::Box, impl Fn() -> AppConfig) {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 14);
    let translation = add_section(&root, "Translation");
    let mode = gtk::ComboBoxText::new();
    keep_scroll_on_page(&mode);
    mode.append(Some("remote"), "Remote API");
    mode.append(Some("local"), "Local AI");
    mode.set_active_id(Some(if config.translation_mode == TranslationMode::Local {
        "local"
    } else {
        "remote"
    }));
    add_row(&translation, "Mode", &mode);
    let engine = gtk::ComboBoxText::new();
    keep_scroll_on_page(&engine);
    engine.append(Some("google_free"), "Google Free");
    engine.append(Some("google_cloud"), "Google Cloud");
    engine.append(Some("baidu"), "Baidu");
    engine.set_active_id(Some(match config.engine {
        Engine::GoogleFree => "google_free",
        Engine::GoogleCloud => "google_cloud",
        Engine::Baidu => "baidu",
    }));
    add_row(&translation, "Engine", &engine);
    let model = gtk::ComboBoxText::new();
    keep_scroll_on_page(&model);
    for (index, choice) in Model::ALL.iter().enumerate() {
        model.append_text(choice.spec().label);
        if *choice == config.local_model {
            model.set_active(Some(index as u32));
        }
    }
    let model_row = add_row(&translation, "Model", &model);
    let model_hint = gtk::Label::new(None);
    model_hint.set_xalign(0.);
    model_hint.set_wrap(true);
    model_hint.add_css_class("caption");
    model_hint.add_css_class("dim-label");
    translation.append(&model_hint);
    let update_hint = {
        let hint = model_hint.clone();
        move |model: &gtk::ComboBoxText| {
            let spec = selected_model(model).spec();
            let found = local::model_dir().is_ok_and(|dir| spec.present(&dir));
            hint.set_text(if found {
                "Model found. Save to verify it. Translations stay on this computer."
            } else {
                "Save downloads missing model files. Translations stay on this computer."
            });
        }
    };
    update_hint(&model);
    model.connect_changed(update_hint);
    let device = gtk::ComboBoxText::new();
    keep_scroll_on_page(&device);
    device.append(Some("gpu"), "GPU first (CUDA), then CPU");
    device.append(Some("cpu"), "CPU only");
    device.set_active_id(Some(if config.local_device == Preference::Cpu {
        "cpu"
    } else {
        "gpu"
    }));
    let device_row = add_row(&translation, "Device", &device);
    let cpu_hint = gtk::Label::new(Some(
        "CPU build · Rebuild with CUDA to enable GPU acceleration.",
    ));
    cpu_hint.set_xalign(0.);
    cpu_hint.set_wrap(true);
    cpu_hint.add_css_class("caption");
    translation.append(&cpu_hint);
    let local_source = Picker::source(Provider::Local, Provider::Local, &config.local_source_lang);
    let local_target = Picker::target(Provider::Local, &config.local_target_lang);
    let local_source_row = add_row(&translation, "Translate from", &local_source.widget);
    let local_target_row = add_row(&translation, "Translate to", &local_target.widget);

    let provider = if config.engine == Engine::Baidu {
        Provider::Baidu
    } else {
        Provider::Google
    };
    let google_source = Picker::source(Provider::Google, provider, &config.source_lang);
    let baidu_source = Picker::source(Provider::Baidu, provider, &config.source_lang);
    let google_source_row = add_row(&translation, "Translate from", &google_source.widget);
    let baidu_source_row = add_row(&translation, "Translate from", &baidu_source.widget);
    google_source.sync_source_to(&baidu_source);
    baidu_source.sync_source_to(&google_source);
    let google_target = Picker::target(Provider::Google, &config.target_lang);
    let baidu_target = Picker::target(Provider::Baidu, &config.baidu_target_lang);
    let google_target_row = add_row(&translation, "Translate to", &google_target.widget);
    let baidu_target_row = add_row(&translation, "Translate to", &baidu_target.widget);

    let google_key = gtk::Entry::builder()
        .text(&config.google_api_key)
        .visibility(false)
        .build();
    let google_key_row = add_row(&translation, "Google API key", &google_key);
    let baidu_appid = gtk::Entry::builder().text(&config.baidu_appid).build();
    let baidu_id_row = add_row(&translation, "Baidu app ID", &baidu_appid);
    let baidu_secret = gtk::Entry::builder()
        .text(&config.baidu_secret)
        .visibility(false)
        .build();
    let baidu_secret_row = add_row(&translation, "Baidu secret", &baidu_secret);
    let auto_copy = check(
        &translation,
        "Copy translation to clipboard",
        config.auto_copy_result,
    );
    let popup = add_section(&root, "Popup");
    let position = gtk::ComboBoxText::new();
    keep_scroll_on_page(&position);
    position.append(Some("near_pointer"), "Near pointer");
    position.append(Some("center"), "Center");
    position.append(Some("none"), "Let Hyprland decide");
    position.set_active_id(Some(match config.popup_position {
        PopupPosition::NearPointer => "near_pointer",
        PopupPosition::Center => "center",
        PopupPosition::None => "none",
    }));
    add_row(&popup, "Position", &position);

    let seconds = if config.auto_close_seconds == 0 {
        AppConfig::default().auto_close_seconds
    } else {
        config.auto_close_seconds
    };
    let auto_close = spin(1, 120, 1, seconds as i32);
    let timer_enabled = optional_number(
        &popup,
        "Auto-close after",
        config.auto_close_seconds != 0,
        &auto_close,
        "seconds",
    );
    let radius = spin(32, 1200, 10, config.pointer_away_radius);
    let close_away = optional_number(
        &popup,
        "Close when pointer moves away",
        config.close_when_pointer_away,
        &radius,
        "px",
    );
    close_away.set_tooltip_text(Some(
        "Distance from the pointer’s position when the popup opened.",
    ));
    let hint = gtk::Label::new(Some("The popup closes as soon as any enabled rule is met."));
    hint.set_xalign(0.0);
    hint.set_wrap(true);
    hint.add_css_class("dim-label");
    hint.add_css_class("caption");
    popup.append(&hint);

    let expander = gtk::Expander::new(Some("Advanced settings"));
    let advanced = gtk::Box::new(gtk::Orientation::Vertical, 14);
    advanced.set_margin_top(12);
    expander.set_child(Some(&advanced));
    root.append(&expander);

    let input = add_section(&advanced, "Input");
    let max_chars = spin(80, 5000, 20, config.max_chars as i32);
    add_row(&input, "Character limit", &max_chars)
        .set_tooltip_text(Some("Longer selections are shortened before translation."));
    let copy_delay = spin(0, 1000, 10, config.copy_delay_ms as i32);
    add_row(&input, "Copy delay (ms)", &copy_delay).set_tooltip_text(Some(
        "Wait after Ctrl+C before reading the clipboard. Increase if old text is translated.",
    ));
    let timeout = spin(2, 60, 1, config.timeout_seconds as i32);
    let timeout_row = add_row(&input, "Request timeout (seconds)", &timeout);
    let update_engine = {
        let mode = mode.downgrade();
        let engine = engine.downgrade();
        move |_: &gtk::ComboBoxText| {
            let (Some(mode), Some(engine)) = (mode.upgrade(), engine.upgrade()) else {
                return;
            };
            let local = mode.active_id().as_deref() == Some("local");
            let id = engine.active_id();
            let baidu = id.as_deref() == Some("baidu");
            engine.parent().unwrap().set_visible(!local);
            timeout_row.set_visible(!local);
            model_row.set_visible(local);
            device_row.set_visible(local && cfg!(feature = "cuda"));
            cpu_hint.set_visible(local && !cfg!(feature = "cuda"));
            model_hint.set_visible(local);
            local_source_row.set_visible(local);
            local_target_row.set_visible(local);
            google_source_row.set_visible(!local && !baidu);
            google_target_row.set_visible(!local && !baidu);
            google_key_row.set_visible(!local && id.as_deref() == Some("google_cloud"));
            baidu_source_row.set_visible(!local && baidu);
            baidu_target_row.set_visible(!local && baidu);
            baidu_id_row.set_visible(!local && baidu);
            baidu_secret_row.set_visible(!local && baidu);
        }
    };
    update_engine(&mode);
    mode.connect_changed(update_engine.clone());
    engine.connect_changed(update_engine);
    let restore = check(
        &input,
        "Restore clipboard after reading the selection",
        config.restore_clipboard,
    );
    let restore_label = restore.clone();
    let update_clipboard = move |copy: &gtk::CheckButton| {
        restore_label.set_label(Some(if copy.is_active() {
            "Restore previous text until translation succeeds"
        } else {
            "Restore previous clipboard text after selection"
        }));
    };
    update_clipboard(&auto_copy);
    auto_copy.connect_toggled(update_clipboard);

    let layout = add_section(&advanced, "Popup layout");
    let x = spin(-300, 300, 1, config.pointer_offset_x);
    let y = spin(-300, 300, 1, config.pointer_offset_y);
    let x_row = add_row(&layout, "Horizontal offset (px)", &x);
    let y_row = add_row(&layout, "Vertical offset (px)", &y);
    let floating = check(&layout, "Force floating window", config.force_floating);
    let floating_visibility = floating.clone();
    let update_position = move |position: &gtk::ComboBoxText| {
        let id = position.active_id();
        let near = id.as_deref() == Some("near_pointer");
        x_row.set_visible(near);
        y_row.set_visible(near);
        // Explicit placement already requires a floating window.
        floating_visibility.set_visible(id.as_deref() == Some("none"));
    };
    update_position(&position);
    position.connect_changed(update_position);

    let min_width = spin(60, 600, 10, config.popup_min_width);
    let max_width = spin(120, 1400, 10, config.popup_max_width);
    add_row(&layout, "Minimum width (px)", &min_width);
    add_row(&layout, "Maximum width (px)", &max_width);
    let max_adjustment = max_width.adjustment();
    let update_min = move |min: &gtk::SpinButton| {
        max_adjustment.set_lower(min.value().max(120.0));
        if max_adjustment.value() < max_adjustment.lower() {
            max_adjustment.set_value(max_adjustment.lower());
        }
    };
    update_min(&min_width);
    min_width.connect_value_changed(update_min);
    let no_focus = check(
        &layout,
        "Keep focus in the original app",
        config.popup_no_focus,
    );

    let close_focus = check(
        &layout,
        "Close when the popup loses focus",
        config.close_on_focus_lost,
    );
    no_focus.set_tooltip_text(Some("Turn off to allow closing the popup on focus loss."));
    no_focus
        .bind_property("active", &close_focus, "visible")
        .invert_boolean()
        .sync_create()
        .build();

    let close = add_section(&advanced, "Pointer interaction");
    let close_leave = check(
        &close,
        "Close when the pointer leaves the popup",
        config.close_on_mouse_leave,
    );
    let close_move = check(
        &close,
        "Close on any movement inside the popup",
        config.close_on_mouse_move,
    );
    let selectable = check(
        &close,
        "Allow selecting the translation",
        config.selectable_text,
    );
    close_move.set_tooltip_text(Some("This prevents selecting text in the popup."));
    close_move
        .bind_property("active", &selectable, "visible")
        .invert_boolean()
        .sync_create()
        .build();
    (root, move || AppConfig {
        translation_mode: if mode.active_id().as_deref() == Some("local") {
            TranslationMode::Local
        } else {
            TranslationMode::Remote
        },
        local_model: selected_model(&model),
        local_device: if device.active_id().as_deref() == Some("cpu") {
            Preference::Cpu
        } else {
            Preference::GpuFirst
        },
        local_source_lang: local_source.code(),
        local_target_lang: local_target.code(),
        engine: match engine.active_id().as_deref() {
            Some("google_cloud") => Engine::GoogleCloud,
            Some("baidu") => Engine::Baidu,
            _ => Engine::GoogleFree,
        },
        source_lang: if engine.active_id().as_deref() == Some("baidu") {
            baidu_source.code()
        } else {
            google_source.code()
        },
        target_lang: google_target.code(),
        baidu_target_lang: baidu_target.code(),
        google_api_key: google_key.text().to_string(),
        baidu_appid: baidu_appid.text().to_string(),
        baidu_secret: baidu_secret.text().to_string(),
        copy_delay_ms: number(&copy_delay) as u64,
        max_chars: number(&max_chars) as usize,
        auto_close_seconds: if timer_enabled.is_active() {
            number(&auto_close) as u32
        } else {
            0
        },
        close_on_mouse_leave: close_leave.is_active(),
        close_on_mouse_move: close_move.is_active(),
        close_when_pointer_away: close_away.is_active(),
        pointer_away_radius: number(&radius),
        close_on_focus_lost: close_focus.is_active(),
        restore_clipboard: restore.is_active(),
        selectable_text: selectable.is_active(),
        auto_copy_result: auto_copy.is_active(),
        timeout_seconds: number(&timeout) as u64,
        force_floating: floating.is_active(),
        popup_no_focus: no_focus.is_active(),
        popup_position: match position.active_id().as_deref() {
            Some("center") => PopupPosition::Center,
            Some("none") => PopupPosition::None,
            _ => PopupPosition::NearPointer,
        },
        pointer_offset_x: number(&x),
        pointer_offset_y: number(&y),
        popup_min_width: number(&min_width),
        popup_max_width: number(&max_width).max(number(&min_width)),
    })
}

fn add_section(root: &gtk::Box, title: &str) -> gtk::Box {
    let frame = gtk::Frame::new(Some(title));
    frame.set_hexpand(true);

    let body = gtk::Box::new(gtk::Orientation::Vertical, 8);
    body.set_margin_top(10);
    body.set_margin_bottom(10);
    body.set_margin_start(10);
    body.set_margin_end(10);

    frame.set_child(Some(&body));
    root.append(&frame);
    body
}

fn add_row(root: &gtk::Box, label: &str, widget: &impl IsA<gtk::Widget>) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let lab = gtk::Label::new(Some(label));
    lab.set_xalign(0.0);
    lab.set_width_chars(18);
    lab.set_mnemonic_widget(Some(widget));
    if widget.is::<gtk::SpinButton>() {
        lab.set_hexpand(true);
    } else {
        widget.set_hexpand(true);
    }
    row.append(&lab);
    row.append(widget);
    root.append(&row);
    row
}

fn check(root: &gtk::Box, label: &str, value: bool) -> gtk::CheckButton {
    let button = gtk::CheckButton::with_label(label);
    button.set_active(value);
    root.append(&button);
    button
}

fn optional_number(
    root: &gtk::Box,
    label: &str,
    active: bool,
    spin: &gtk::SpinButton,
    unit: &str,
) -> gtk::CheckButton {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let toggle = check(&row, label, active);
    toggle.set_hexpand(true);
    let value = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    value.append(spin);
    value.append(&gtk::Label::new(Some(unit)));
    toggle
        .bind_property("active", &value, "visible")
        .sync_create()
        .build();
    row.append(&value);
    root.append(&row);
    toggle
}

// Let scroll events bubble to the scrolled window, even over a focused control.
fn keep_scroll_on_page(widget: &impl IsA<gtk::Widget>) {
    let controllers = widget.observe_controllers();
    for i in 0..controllers.n_items() {
        if let Some(scroll) = controllers
            .item(i)
            .and_then(|item| item.downcast::<gtk::EventControllerScroll>().ok())
        {
            scroll.set_propagation_phase(gtk::PropagationPhase::None);
        }
    }
}

// A typed value can still be pending when the user presses Save or closes the window.
fn number(spin: &gtk::SpinButton) -> i32 {
    let (min, max) = spin.range();
    spin.text()
        .parse::<i32>()
        .unwrap_or_else(|_| spin.value_as_int())
        .clamp(min as i32, max as i32)
}

fn spin(min: i32, max: i32, step: i32, value: i32) -> gtk::SpinButton {
    let spin = gtk::SpinButton::with_range(min.into(), max.into(), step.into());
    spin.set_value(value.into());
    spin.set_numeric(true);
    keep_scroll_on_page(&spin);
    spin
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfocused_popups_need_a_working_close_rule() {
        let mut config = AppConfig {
            auto_close_seconds: 0,
            close_when_pointer_away: false,
            close_on_mouse_leave: false,
            close_on_focus_lost: true,
            ..AppConfig::default()
        };
        assert!(validate_form(&config).is_err());
        config.popup_no_focus = false;
        assert!(validate_form(&config).is_ok());
        config.popup_no_focus = true;
        config.close_on_mouse_move = true;
        assert!(validate_form(&config).is_ok());
    }

    fn find(root: &gtk::Widget, label: &str) -> Option<gtk::Widget> {
        if let Some(item) = root.downcast_ref::<gtk::Label>() {
            if item.text() == label
                && item.mnemonic_widget().is_some()
                && (!item.mnemonic_widget().unwrap().is::<gtk::DropDown>()
                    || item.parent().unwrap().get_visible())
            {
                return item.mnemonic_widget();
            }
        }
        if let Some(item) = root.downcast_ref::<gtk::CheckButton>() {
            if item.label().as_deref() == Some(label) {
                return Some(root.clone());
            }
        }
        if let Some(item) = root.downcast_ref::<gtk::Button>() {
            if item.label().as_deref() == Some(label) {
                return Some(root.clone());
            }
        }
        let mut child = root.first_child();
        while let Some(widget) = child {
            if let Some(found) = find(&widget, label) {
                return Some(found);
            }
            child = widget.next_sibling();
        }
        None
    }

    fn choose(picker: &gtk::DropDown, name: &str) {
        let options = picker.model().and_downcast::<gtk::StringList>().unwrap();
        let index = (0..options.n_items())
            .find(|&i| options.string(i).as_deref() == Some(name))
            .unwrap();
        picker.set_selected(index);
    }

    fn check_languages() {
        let config = AppConfig::default();
        let (form, read) = build_form(&config);
        let widget = |label| find(form.upcast_ref(), label).unwrap();
        let dropdown = |label| widget(label).downcast::<gtk::DropDown>().unwrap();
        let engine = widget("Engine").downcast::<gtk::ComboBoxText>().unwrap();
        assert_eq!(read(), config);
        let source = dropdown("Translate from");
        let target = dropdown("Translate to");
        assert!(source.enables_search() && target.enables_search());
        assert!(source.expression().is_some() && target.expression().is_some());
        assert_eq!(
            source
                .selected_item()
                .and_downcast::<gtk::StringObject>()
                .unwrap()
                .string(),
            "Detect language"
        );
        let options = target.model().and_downcast::<gtk::StringList>().unwrap();
        assert!(
            (0..options.n_items()).all(|i| options.string(i).as_deref() != Some("Detect language"))
        );
        choose(&source, "French");
        choose(&target, "Chinese (Traditional)");
        assert_eq!(read().source_lang, "fr");
        assert_eq!(read().target_lang, "zh-TW");
        engine.set_active_id(Some("baidu"));
        assert_eq!(read().source_lang, "fra");
        assert_ne!(target, dropdown("Translate to"));
        choose(&dropdown("Translate from"), "Korean");
        choose(&dropdown("Translate to"), "Spanish");
        assert_eq!(read().source_lang, "kor");
        assert_eq!(read().baidu_target_lang, "spa");
        let (_, reopened) = build_form(&read());
        assert_eq!(reopened(), read());
        engine.set_active_id(Some("google_cloud"));
        assert_eq!(read().source_lang, "ko");
        assert_eq!(read().target_lang, "zh-TW");
        choose(&source, "Ukrainian");
        engine.set_active_id(Some("baidu"));
        assert_eq!(read().source_lang, "auto");
        engine.set_active_id(Some("google_free"));
        assert_eq!(read().source_lang, "uk");
        choose(&source, "Detect language");
        assert_eq!(read().source_lang, "auto");

        let legacy = AppConfig {
            source_lang: "x-legacy".into(),
            target_lang: "zh".into(),
            baidu_target_lang: "old".into(),
            ..config
        };
        let (_, read) = build_form(&legacy);
        assert_eq!(read(), legacy);
        let invalid = AppConfig {
            target_lang: "auto".into(),
            ..legacy
        };
        let (_, read) = build_form(&invalid);
        assert_eq!(read().target_lang, "zh-CN");
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn settings_dependencies_and_round_trip() {
        gtk::init().unwrap();
        check_languages();
        let config = AppConfig {
            source_lang: "ja".into(),
            google_api_key: "test".into(),
            baidu_appid: "id".into(),
            baidu_secret: "secret".into(),
            baidu_target_lang: "jp".into(),
            pointer_away_radius: 32,
            close_on_focus_lost: true,
            auto_close_seconds: 100,
            max_chars: 5000,
            ..AppConfig::default()
        };
        let (form, read) = build_form(&config);
        form.last_child()
            .unwrap()
            .downcast::<gtk::Expander>()
            .unwrap()
            .set_expanded(true);
        let widget =
            |label| find(form.upcast_ref(), label).unwrap_or_else(|| panic!("missing {label}"));
        let check = |label| widget(label).downcast::<gtk::CheckButton>().unwrap();
        let visible = |label| widget(label).parent().unwrap().is_visible();

        for control in [
            widget("Mode"),
            widget("Device"),
            widget("Model"),
            widget("Engine"),
            widget("Translate from"),
            widget("Translate to"),
            widget("Position"),
            widget("Minimum width (px)"),
            widget("Character limit"),
        ] {
            let controllers = control.observe_controllers();
            for i in 0..controllers.n_items() {
                if let Ok(scroll) = controllers
                    .item(i)
                    .unwrap()
                    .downcast::<gtk::EventControllerScroll>()
                {
                    assert_eq!(scroll.propagation_phase(), gtk::PropagationPhase::None);
                }
            }
        }

        let engine = widget("Engine").downcast::<gtk::ComboBoxText>().unwrap();
        assert!(!visible("Google API key") && !visible("Baidu secret"));
        engine.set_active_id(Some("google_cloud"));
        assert!(visible("Google API key") && !visible("Baidu secret"));
        engine.set_active_id(Some("baidu"));
        assert!(!visible("Google API key") && visible("Baidu secret") && visible("Baidu app ID"));
        assert_eq!(read().engine, Engine::Baidu);
        assert_eq!(read().source_lang, "jp");
        let mode = widget("Mode").downcast::<gtk::ComboBoxText>().unwrap();
        assert!(!visible("Model"));
        mode.set_active_id(Some("local"));
        assert!(!visible("Engine") && visible("Model"));
        assert!(!visible("Baidu secret") && !visible("Baidu app ID"));
        assert!(!visible("Request timeout (seconds)"));
        assert_eq!(read().local_device, Preference::GpuFirst);
        assert_eq!(visible("Device"), cfg!(feature = "cuda"));
        let device = widget("Device").downcast::<gtk::ComboBoxText>().unwrap();
        device.set_active_id(Some("cpu"));
        assert_eq!(read().local_device, Preference::Cpu);
        device.set_active_id(Some("gpu"));
        assert_eq!(read().local_source_lang, "auto");
        assert_eq!(read().local_target_lang, "zh-CN");
        let from = widget("Translate from")
            .downcast::<gtk::DropDown>()
            .unwrap();
        let to = widget("Translate to").downcast::<gtk::DropDown>().unwrap();
        assert!(from.enables_search() && to.enables_search());
        assert_eq!(
            to.model().unwrap().n_items() as usize,
            local::LANGUAGES.len()
        );
        choose(&from, "German");
        choose(&to, "English");
        let model = widget("Model").downcast::<gtk::ComboBoxText>().unwrap();
        model.set_active(Some(2));
        let saved = read();
        assert_eq!(saved.local_model, Model::Quality);
        assert_eq!(saved.local_source_lang, "de");
        assert_eq!(saved.local_target_lang, "en");
        assert_eq!(saved.source_lang, "jp");
        let (_, reopened) = build_form(&saved);
        assert_eq!(reopened(), saved);
        mode.set_active_id(Some("remote"));
        assert!(visible("Baidu secret") && visible("Request timeout (seconds)"));
        assert!(!visible("Model"));
        mode.set_active_id(Some("local"));
        assert_eq!(read(), saved);
        choose(&from, "Detect language");
        choose(&to, "Simplified Chinese");
        model.set_active(Some(1));
        mode.set_active_id(Some("remote"));
        engine.set_active_id(Some("google_free"));

        let position = widget("Position").downcast::<gtk::ComboBoxText>().unwrap();
        let floating = check("Force floating window");
        assert!(visible("Horizontal offset (px)") && !floating.is_visible());
        position.set_active_id(Some("center"));
        assert!(!visible("Horizontal offset (px)") && !floating.is_visible());
        position.set_active_id(Some("none"));
        assert!(!visible("Vertical offset (px)") && floating.is_visible());
        position.set_active_id(Some("near_pointer"));

        let timer = check("Auto-close after");
        let seconds = timer.next_sibling().unwrap();
        assert!(seconds.is_visible());
        timer.set_active(false);
        assert!(!seconds.is_visible());
        assert_eq!(read().auto_close_seconds, 0);
        let (disabled, _) = build_form(&read());
        let disabled_timer = find(disabled.upcast_ref(), "Auto-close after").unwrap();
        assert!(!disabled_timer.next_sibling().unwrap().is_visible());
        timer.set_active(true);
        assert!(seconds.is_visible());
        assert_eq!(read().auto_close_seconds, 100);

        let away = check("Close when pointer moves away");
        let radius = away.next_sibling().unwrap();
        away.set_active(false);
        assert!(!radius.is_visible());
        away.set_active(true);
        assert!(radius.is_visible());
        let focus = check("Keep focus in the original app");
        let lost = check("Close when the popup loses focus");
        assert!(!lost.is_visible());
        focus.set_active(false);
        assert!(lost.is_visible());
        focus.set_active(true);
        let close_move = check("Close on any movement inside the popup");
        let selectable = check("Allow selecting the translation");
        close_move.set_active(true);
        assert!(!selectable.is_visible());
        close_move.set_active(false);
        assert!(selectable.is_visible());
        assert_eq!(read(), config);

        widget("Minimum width (px)")
            .downcast::<gtk::SpinButton>()
            .unwrap()
            .set_value(600.0);
        assert_eq!(read().popup_max_width, 600);

        check_editor_actions(config);
    }

    fn check_editor_actions(config: AppConfig) {
        let dir = std::env::temp_dir().join(format!("tautomorphism-editor-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("config.json");
        save_config(&file, &config).unwrap();
        let state = Rc::new(EditorState {
            file: file.clone(),
            saved: RefCell::new(config.clone()),
            dirty: Cell::new(false),
        });
        let window = gtk::ApplicationWindow::builder().build();
        show_editor(&window, &config, state.clone());
        let widget =
            |label| find(window.upcast_ref(), label).unwrap_or_else(|| panic!("missing {label}"));
        let click = |label| {
            widget(label)
                .downcast::<gtk::Button>()
                .unwrap()
                .emit_clicked()
        };
        assert!(!state.dirty.get());
        let engine = widget("Engine").downcast::<gtk::ComboBoxText>().unwrap();
        engine.set_active_id(Some("google_cloud"));
        let key = widget("Google API key").downcast::<gtk::Entry>().unwrap();
        key.set_text("");
        assert!(state.dirty.get());
        assert!(!widget("Save").is_sensitive());
        key.set_text("changed");
        assert!(widget("Save").is_sensitive());
        choose(
            &widget("Translate to").downcast::<gtk::DropDown>().unwrap(),
            "English",
        );
        assert!(widget("Save").is_sensitive());
        widget("Auto-close after")
            .next_sibling()
            .unwrap()
            .first_child()
            .unwrap()
            .downcast::<gtk::SpinButton>()
            .unwrap()
            .set_text("42");
        click("Save");
        assert!(!state.dirty.get());
        let saved = crate::read_config(&file).unwrap().unwrap();
        assert_eq!(saved.google_api_key, "changed");
        assert_eq!(saved.auto_close_seconds, 42);
        assert_eq!(saved.engine, Engine::GoogleCloud);
        assert_eq!(saved.target_lang, "en");

        click("Reset");
        assert!(state.dirty.get());
        assert_eq!(crate::read_config(&file).unwrap().unwrap(), saved);
        click("Save");
        let reset = crate::read_config(&file).unwrap().unwrap();
        assert_eq!(reset.engine, Engine::GoogleFree);
        assert_eq!(
            reset.auto_close_seconds,
            AppConfig::default().auto_close_seconds
        );
        assert_eq!(reset.google_api_key, "changed");
        assert_eq!(reset.baidu_secret, config.baidu_secret);
        assert!(!state.dirty.get());
        show_editor(&window, &reset, state.clone());
        assert!(!state.dirty.get());
        assert_eq!(
            widget("Google API key")
                .downcast::<gtk::Entry>()
                .unwrap()
                .text(),
            "changed"
        );
        confirm_discard(&window, state.clone());
        window.present();
        choose(
            &widget("Translate from")
                .downcast::<gtk::DropDown>()
                .unwrap(),
            "English",
        );
        assert!(state.dirty.get());
        for response in [gtk::ResponseType::Cancel, gtk::ResponseType::Reject] {
            click("Close");
            let dialog = gtk::Window::list_toplevels()
                .into_iter()
                .find_map(|item| item.downcast::<gtk::MessageDialog>().ok())
                .unwrap();
            dialog.response(response);
            assert_eq!(window.is_visible(), response == gtk::ResponseType::Cancel);
            assert_eq!(crate::read_config(&file).unwrap().unwrap(), reset);
        }
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
