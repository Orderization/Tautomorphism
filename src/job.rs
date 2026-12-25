//! Keep GTK responsive during model setup and translation.
use crate::{gtk, local::Task};
use gtk::{glib, prelude::*};
use std::{
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};

pub fn run<T: Send + 'static>(
    app: &gtk::Application,
    task: Arc<Task>,
    show_progress: impl FnOnce(&Arc<Task>) -> Option<Progress> + 'static,
    work: impl FnOnce(&Task) -> anyhow::Result<T> + Send + 'static,
    finish: impl FnOnce(Option<Result<T, String>>) + 'static,
) {
    let hold = app.hold();
    let (sender, receiver) = mpsc::channel();
    let worker = task.clone();
    std::thread::spawn(move || {
        let _ = sender.send(work(&worker).map_err(|error| error.to_string()));
    });
    let start = Instant::now();
    let mut show_progress = Some(show_progress);
    let mut progress = None;
    let mut finish = Some(finish);
    glib::timeout_add_local(Duration::from_millis(50), move || {
        let _hold = &hold;
        let outcome = if task.cancelled() {
            None
        } else {
            match receiver.try_recv() {
                Ok(output) => Some(output),
                Err(mpsc::TryRecvError::Disconnected) => Some(Err("Worker stopped".into())),
                Err(mpsc::TryRecvError::Empty) => {
                    if start.elapsed() >= Duration::from_millis(350) {
                        if let Some(show) = show_progress.take() {
                            progress = show(&task);
                        }
                    }
                    if let Some(panel) = &progress {
                        let (label, fraction) = task.snapshot();
                        panel.label.set_text(&label);
                        match fraction {
                            Some(f) => panel.bar.set_fraction(f),
                            None => panel.bar.pulse(),
                        }
                    }
                    return glib::ControlFlow::Continue;
                }
            }
        };
        if let Some(dialog) = progress.take().and_then(|panel| panel.dialog) {
            dialog.destroy();
        }
        finish.take().unwrap()(outcome);
        glib::ControlFlow::Break
    });
}

pub struct Progress {
    pub root: gtk::Box,
    dialog: Option<gtk::ApplicationWindow>,
    label: gtk::Label,
    bar: gtk::ProgressBar,
}

impl Progress {
    pub fn new(task: &Arc<Task>) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 6);
        root.set_margin_top(9);
        root.set_margin_bottom(9);
        root.set_margin_start(10);
        root.set_margin_end(10);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let label = gtk::Label::new(None);
        label.set_wrap(true);
        label.set_xalign(0.);
        label.set_hexpand(true);
        let cancel = gtk::Button::from_icon_name("window-close-symbolic");
        cancel.add_css_class("flat");
        cancel.set_tooltip_text(Some("Cancel"));
        let task = task.clone();
        cancel.connect_clicked(move |_| task.cancel());
        row.append(&label);
        row.append(&cancel);
        let bar = gtk::ProgressBar::new();
        root.append(&row);
        root.append(&bar);
        Self {
            root,
            dialog: None,
            label,
            bar,
        }
    }

    pub fn dialog(parent: &gtk::ApplicationWindow, task: &Arc<Task>) -> Self {
        let mut panel = Self::new(task);
        let window = gtk::ApplicationWindow::builder()
            .transient_for(parent)
            .modal(true)
            .title("Hy-MT2")
            .default_width(330)
            .resizable(false)
            .child(&panel.root)
            .build();
        let task = task.clone();
        window.connect_close_request(move |_| {
            task.cancel();
            glib::Propagation::Stop
        });
        window.present();
        panel.dialog = Some(window);
        panel
    }
}
