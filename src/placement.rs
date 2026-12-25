//! Keep the same anchor as the popup changes from progress to translated text.
use super::{
    gtk, hyprland_cursor_pos, own_hypr_window_selector, run_hypr_dispatch, AppConfig, PopupPosition,
};
use gtk::{glib, prelude::*};
use serde::Deserialize;
use std::{cell::Cell, process::Command, rc::Rc, time::Duration};

type Point = (i32, i32);

#[derive(Deserialize)]
struct Monitor {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    scale: f64,
    #[serde(default)]
    transform: u8,
    #[serde(default)]
    reserved: [i32; 4],
    #[serde(default)]
    focused: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Area {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Monitor {
    fn bounds(&self) -> Area {
        let (w, h) = if self.transform % 2 == 1 {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        };
        Area {
            left: self.x,
            top: self.y,
            right: self.x + (w as f64 / self.scale).round() as i32,
            bottom: self.y + (h as f64 / self.scale).round() as i32,
        }
    }

    fn work_area(&self) -> Area {
        let mut area = self.bounds();
        let [left, top, right, bottom] = self.reserved;
        area.left += left;
        area.top += top;
        area.right -= right;
        area.bottom -= bottom;
        area
    }
}

fn work_area(pointer: Option<Point>) -> Option<Area> {
    let output = Command::new("hyprctl")
        .args(["monitors", "-j"])
        .output()
        .ok()?;
    let monitors: Vec<Monitor> = serde_json::from_slice(&output.stdout).ok()?;
    monitors
        .iter()
        .find(|monitor| {
            let area = monitor.bounds();
            pointer.is_some_and(|(x, y)| {
                (area.left..area.right).contains(&x) && (area.top..area.bottom).contains(&y)
            })
        })
        .or_else(|| monitors.iter().find(|m| m.focused))
        .map(Monitor::work_area)
}

#[derive(Clone, Copy)]
struct Placement {
    mode: PopupPosition,
    pointer: Option<Point>,
    offset: Point,
    area: Option<Area>,
}

fn near(pointer: i32, offset: i32, size: i32, start: i32, end: i32) -> i32 {
    let desired = pointer.saturating_add(offset);
    let last = (end - size).max(start);
    if desired > last {
        // Prefer the opposite side to covering the selection at the screen edge.
        let opposite = pointer - size - offset.max(0);
        if opposite >= start {
            return opposite;
        }
    }
    desired.clamp(start, last)
}

impl Placement {
    fn position(&self, (w, h): Point) -> Option<Point> {
        match self.mode {
            PopupPosition::None => None,
            PopupPosition::Center => self.area.map(|a| {
                (
                    a.left + (a.right - a.left - w).max(0) / 2,
                    a.top + (a.bottom - a.top - h).max(0) / 2,
                )
            }),
            PopupPosition::NearPointer => {
                let (x, y) = self.pointer?;
                let (dx, dy) = self.offset;
                Some(match self.area {
                    Some(a) => (
                        near(x, dx, w, a.left, a.right),
                        near(y, dy, h, a.top, a.bottom),
                    ),
                    None => (x.saturating_add(dx), y.saturating_add(dy)),
                })
            }
        }
    }

    fn apply(&self, size: Point) {
        let Some(selector) = own_hypr_window_selector() else {
            return;
        };
        run_hypr_dispatch("setfloating", &selector);
        if let Some((x, y)) = self.position(size) {
            run_hypr_dispatch("movewindowpixel", &format!("exact {x} {y},{selector}"));
        }
    }
}

pub(super) fn install(window: &gtk::ApplicationWindow, config: &AppConfig) {
    let mode = config.popup_position;
    if mode == PopupPosition::None && !config.force_floating {
        return;
    }
    let offset = (config.pointer_offset_x, config.pointer_offset_y);
    window.connect_map(move |window| {
        let Some(surface) = window.surface() else {
            return;
        };
        let pointer = if mode == PopupPosition::NearPointer {
            hyprland_cursor_pos()
        } else {
            None
        };
        let area = if mode == PopupPosition::None {
            None
        } else {
            work_area(pointer)
        };
        let placement = Placement {
            mode,
            pointer,
            offset,
            area,
        };
        let generation = Rc::new(Cell::new(0u64));
        let schedule = move |surface: &gtk::gdk::Surface| {
            // The compositor may only expose the new geometry after a few frames.
            let current = generation.get() + 1;
            generation.set(current);
            for delay in [25, 70, 140, 260] {
                let generation = generation.clone();
                let weak = surface.downgrade();
                glib::timeout_add_local_once(Duration::from_millis(delay), move || {
                    if current != generation.get() {
                        return;
                    }
                    if let Some(surface) = weak
                        .upgrade()
                        .filter(|s| !s.is_destroyed() && s.is_mapped())
                    {
                        placement.apply((surface.width(), surface.height()));
                    }
                });
            }
        };
        schedule(&surface);
        if mode != PopupPosition::None {
            surface.connect_width_notify(schedule.clone());
            surface.connect_height_notify(schedule);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scaled_screen() -> Area {
        Monitor {
            x: 0,
            y: 0,
            width: 3840,
            height: 2160,
            scale: 1.25,
            transform: 0,
            reserved: [0, 42, 0, 0],
            focused: true,
        }
        .work_area()
    }

    #[test]
    fn growing_popup_keeps_pointer_offset_when_there_is_room() {
        let mut p = Placement {
            mode: PopupPosition::NearPointer,
            pointer: Some((600, 400)),
            offset: (18, 18),
            area: Some(scaled_screen()),
        };
        assert_eq!(p.position((310, 62)), Some((618, 418)));
        assert_eq!(p.position((560, 350)), Some((618, 418)));
        p.pointer = Some((2670, 1635));
        assert_eq!(p.position((310, 62)), Some((2688, 1653)));
        assert_eq!(p.position((560, 350)), Some((2092, 1267)));
    }

    #[test]
    fn center_follows_size_and_respects_reserved_space() {
        let mut p = Placement {
            mode: PopupPosition::Center,
            pointer: None,
            offset: (18, 18),
            area: Some(scaled_screen()),
        };
        assert_eq!(p.position((310, 62)), Some((1381, 854)));
        assert_eq!(p.position((560, 350)), Some((1256, 710)));
        assert_eq!(p.position((4000, 2200)), Some((0, 42)));
        p.mode = PopupPosition::None;
        assert_eq!(p.position((560, 350)), None);
    }

    #[test]
    fn negative_monitor_origin_and_rotated_bounds() {
        let area = Monitor {
            x: -1080,
            y: 0,
            width: 1920,
            height: 1080,
            scale: 1.,
            transform: 1,
            reserved: [0, 32, 0, 0],
            focused: false,
        }
        .work_area();
        assert_eq!(
            area,
            Area {
                left: -1080,
                top: 32,
                right: 0,
                bottom: 1920
            }
        );
        let p = Placement {
            mode: PopupPosition::NearPointer,
            pointer: Some((-940, 40)),
            offset: (-10, -20),
            area: Some(area),
        };
        assert_eq!(p.position((560, 110)), Some((-950, 32)));
    }
}
