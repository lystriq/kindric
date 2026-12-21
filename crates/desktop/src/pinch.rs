//! A pinch on the touchpad, given to the page as a wheel with Ctrl, what the other web engines make
//! of it. Linux only: WebKitGTK tells the page nothing of a pinch and magnifies the whole window of
//! kindric instead. Turned into a real scroll event, it also reaches the kept HTML pages, in their
//! own frame.

use std::cell::Cell;

use gtk::gdk::{self, EventScroll, EventTouchpadPinch, EventType, ModifierType, ScrollDirection};
use gtk::glib::Propagation;
use gtk::glib::translate::{IntoGlib, ToGlibPtr};
use gtk::prelude::*;

/// What a pixel of the wheel with Ctrl weighs in the page: `wheelFactor` of ui/artifact-zoom.js and
/// the atlas zoom by exp(0.012 × pixels).
const ZOOM_PER_PIXEL: f64 = 0.012;

pub fn as_wheel(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    window.with_webview(|webview| turn_into_wheel(&webview.inner()))
}

fn turn_into_wheel(view: &impl IsA<gtk::Widget>) {
    // How large the pinch was at its last event: it counts from its start.
    let last = Cell::new(1.0);
    view.connect_event(move |view, event| {
        let Some(pinch) = event.downcast_ref::<EventTouchpadPinch>() else { return Propagation::Proceed };
        match i32::from(pinch.as_ref().phase) {
            gdk::ffi::GDK_TOUCHPAD_GESTURE_PHASE_BEGIN => last.set(1.0),
            gdk::ffi::GDK_TOUCHPAD_GESTURE_PHASE_UPDATE => {
                if let Some(delta) = wheel_delta(last.get(), pinch.scale(), view.allocated_height()) {
                    last.set(pinch.scale());
                    scroll(pinch, delta);
                }
            }
            _ => {}
        }
        Propagation::Stop
    });
}

/// How far the wheel turns for a pinch going from the scale `before` to `now`, so that the page
/// zooms by as much; none when nothing moved. WebKitGTK makes height^(2/3) pixels of a turn of 1.
fn wheel_delta(before: f64, now: f64, view_height: i32) -> Option<f64> {
    let pixels = -(now / before).ln() / ZOOM_PER_PIXEL;
    let delta = pixels / f64::from(view_height).powf(2.0 / 3.0);
    (delta.is_finite() && delta != 0.0).then_some(delta)
}

fn scroll(pinch: &EventTouchpadPinch, delta: f64) {
    let mut event = gdk::Event::new(EventType::Scroll);
    if let Some(scroll) = event.downcast_mut::<EventScroll>() {
        let (x, y) = pinch.position();
        let (x_root, y_root) = pinch.root();
        let fields = scroll.as_mut();
        // The event owns its window: the reference given here goes with it.
        fields.window = pinch.window().to_glib_full();
        fields.time = pinch.time();
        (fields.x, fields.y, fields.x_root, fields.y_root) = (x, y, x_root, y_root);
        fields.direction = ScrollDirection::Smooth.into_glib();
        fields.delta_y = delta;
        fields.state = (pinch.state() | ModifierType::CONTROL_MASK).bits();
    }
    event.set_device(pinch.device().as_ref());
    event.set_source_device(pinch.source_device().as_ref());
    gtk::main_do_event(&mut event);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the page makes of the wheel: WebKitGTK's pixels, then `wheelFactor`.
    fn zoomed(delta: f64, view_height: i32) -> f64 {
        (-delta * f64::from(view_height).powf(2.0 / 3.0) * ZOOM_PER_PIXEL).exp()
    }

    #[test]
    fn the_page_zooms_as_much_as_the_fingers_part_whatever_its_height() {
        for height in [300, 800, 2160] {
            let mut zoom = 1.0;
            for (before, now) in [(1.0, 1.2), (1.2, 1.7), (1.7, 2.0)] {
                zoom *= zoomed(wheel_delta(before, now, height).unwrap(), height);
            }
            assert!((zoom - 2.0).abs() < 1e-9, "{zoom} in a view {height} high");
        }
    }

    #[test]
    fn fingers_that_close_turn_the_wheel_the_other_way() {
        assert!(wheel_delta(1.0, 1.1, 800).unwrap() < 0.0);
        assert!(wheel_delta(1.0, 0.9, 800).unwrap() > 0.0);
    }

    #[test]
    fn nothing_turns_when_nothing_moved_or_the_scale_makes_no_sense() {
        assert_eq!(wheel_delta(1.3, 1.3, 800), None);
        assert_eq!(wheel_delta(1.0, 0.0, 800), None);
        assert_eq!(wheel_delta(1.0, -1.0, 800), None);
        assert_eq!(wheel_delta(1.0, 2.0, 0), None);
    }

    fn pinch(area: &gtk::DrawingArea, phase: i32, scale: f64) {
        let mut event = gdk::Event::new(EventType::TouchpadPinch);
        let fields = event.downcast_mut::<EventTouchpadPinch>().unwrap().as_mut();
        fields.window = area.window().to_glib_full();
        fields.phase = phase.try_into().unwrap();
        (fields.x, fields.y, fields.scale) = (30.0, 40.0, scale);
        let pointer = area.display().default_seat().and_then(|seat| seat.pointer());
        event.set_device(pointer.as_ref());
        event.set_source_device(pointer.as_ref());
        gtk::main_do_event(&mut event);
    }

    #[test]
    #[ignore = "needs a display: xvfb-run cargo test -p kindric-desktop pinch -- --ignored"]
    fn a_pinch_reaches_the_view_as_a_wheel_with_ctrl() {
        gtk::init().unwrap();
        let window = gtk::Window::new(gtk::WindowType::Toplevel);
        let area = gtk::DrawingArea::new();
        area.add_events(gdk::EventMask::ALL_EVENTS_MASK);
        window.add(&area);
        window.set_default_size(600, 400);
        window.show_all();
        while gtk::events_pending() {
            gtk::main_iteration();
        }
        turn_into_wheel(&area);
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let kept = seen.clone();
        area.connect_scroll_event(move |_, event| {
            kept.borrow_mut().push((event.position(), event.delta().1, event.state().contains(ModifierType::CONTROL_MASK)));
            Propagation::Stop
        });
        // Two pinches: the second one starts again from its own beginning.
        for _ in 0..2 {
            pinch(&area, gdk::ffi::GDK_TOUCHPAD_GESTURE_PHASE_BEGIN, 1.0);
            pinch(&area, gdk::ffi::GDK_TOUCHPAD_GESTURE_PHASE_UPDATE, 1.5);
            pinch(&area, gdk::ffi::GDK_TOUCHPAD_GESTURE_PHASE_UPDATE, 2.0);
            pinch(&area, gdk::ffi::GDK_TOUCHPAD_GESTURE_PHASE_END, 2.0);
        }
        let seen = seen.borrow();
        assert_eq!(seen.len(), 4, "{seen:?}");
        assert!(seen.iter().all(|(at, _, ctrl)| *at == (30.0, 40.0) && *ctrl), "{seen:?}");
        let zoom: f64 = seen.iter().map(|(_, delta, _)| zoomed(*delta, area.allocated_height())).product();
        assert!((zoom - 4.0).abs() < 1e-9, "{zoom}");
    }
}
