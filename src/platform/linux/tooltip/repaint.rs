//! Unmapping a tooltip and removing it from the composited desktop are separate events.
use super::super::x11::existing_atom;
use super::{hint_id, tooltip};
use egui::Context;
use rustix::event::{PollFd, PollFlags, poll};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        damage::{ConnectionExt as _, ReportLevel},
        xproto::{Atom, ChangeWindowAttributesAux, ConnectionExt as _, EventMask},
    },
};

#[derive(Default)]
pub(super) struct Repaint(Option<JoinHandle<()>>);

impl egui::Plugin for Repaint {
    fn debug_name(&self) -> &'static str {
        "X11 tooltip dismissal"
    }

    fn on_end_pass(&mut self, ui: &mut egui::Ui) {
        // A button press can retire the hint one pass before the click starts capture.
        let ctx = ui.ctx();
        let owner = ctx.viewport_id();
        let id = hint_id(owner);
        if ctx.input(|i| i.raw.viewports.contains_key(&id))
            && !ctx.viewport_for(id, |v| v.used)
            && !ctx.will_discard()
            && !tooltip::suppressed(ctx)
        {
            self.watch();
        }
    }
}

impl Repaint {
    pub(super) fn watch(&mut self) {
        // Subscribe before eframe unmaps the tooltip. Closing the one-shot connection
        // also ends the subscriptions if no capture follows.
        self.0 = subscribe().ok().flatten();
    }
}

/// Only the capture worker waits. A cancelled job must not take a newer frame.
pub(crate) fn wait_for_dismissal(ctx: &Context, cancelled: &AtomicBool) {
    let Some(pending) = ctx.plugin_opt::<Repaint>() else {
        return;
    };
    let mut pending = pending.lock();
    if !cancelled.load(Ordering::Acquire)
        && let Some(frame) = pending.0.take()
    {
        drop(pending);
        let _ = frame.join();
    }
}

fn subscribe() -> Result<Option<JoinHandle<()>>, Box<dyn std::error::Error>> {
    let (connection, screen) = x11rb::connect(None)?;
    let root = connection.setup().roots[screen].root;
    let manager = existing_atom(&connection, format!("_NET_WM_CM_S{screen}").as_bytes())?;
    let clients = existing_atom(&connection, b"_NET_CLIENT_LIST")?;
    if manager == 0 || clients == 0 || connection.get_selection_owner(manager)?.reply()?.owner == 0
    {
        return Ok(None);
    }
    connection.damage_query_version(1, 1)?.reply()?;
    let mask = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
    connection.change_window_attributes(root, &mask)?.check()?;
    let id = connection.generate_id()?;
    connection
        .damage_create(id, root, ReportLevel::RAW_RECTANGLES)?
        .check()?;
    // Bound the wait for compositors that do not report root damage.
    let deadline = Instant::now() + Duration::from_secs(3);
    let events = std::iter::from_fn(move || {
        loop {
            let remaining = deadline.checked_duration_since(Instant::now())?;
            if let Some(event) = connection.poll_for_event().ok()? {
                return Some(event);
            }
            let mut fds = [PollFd::new(connection.stream(), PollFlags::IN)];
            if poll(&mut fds, Some(&remaining.try_into().ok()?)).ok()? == 0 {
                return None;
            }
        }
    });
    Ok(Some(thread::Builder::new().spawn(move || {
        repaint_after_close(events, clients);
    })?))
}

// Damage before the window manager updates its client list can be an older frame.
fn repaint_after_close(mut events: impl Iterator<Item = Event>, clients: Atom) -> bool {
    events.any(|e| matches!(e, Event::PropertyNotify(p) if p.atom == clients))
        && events.any(|e| matches!(e, Event::DamageNotify(_)))
}

#[test]
fn queued_frame_does_not_clear_a_composited_tooltip() {
    use x11rb::protocol::xproto::PropertyNotifyEvent;
    let changed = |atom| {
        Event::PropertyNotify(PropertyNotifyEvent {
            atom,
            ..Default::default()
        })
    };
    let damage = || Event::DamageNotify(Default::default());
    let mut events = vec![changed(1), damage(), changed(2)];
    assert!(!repaint_after_close(events.iter().cloned(), 2));
    events.push(damage());
    assert!(repaint_after_close(events.into_iter(), 2));
}
