use std::sync::atomic::{AtomicBool, Ordering};

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;

use crate::config;

/// Set to true once we determine `org.sigxcpu.Feedback` (feedbackd) is absent,
/// avoiding D-Bus overhead on desktop environments without mobile haptics.
static HAPTICS_UNAVAILABLE: AtomicBool = AtomicBool::new(false);

/// Fires a non-blocking haptic pulse via Phosh/Droidian `feedbackd`.
/// Common event names: `"button-pressed"`, `"message-new-instant"`, `"window-close"`.
pub(crate) fn trigger(event: &'static str) {
    if HAPTICS_UNAVAILABLE.load(Ordering::Relaxed) {
        return;
    }
    if !gio::Settings::new(config::APP_ID).boolean("haptics-enabled") {
        return;
    }

    glib::MainContext::default().spawn_local(async move {
        let bus = match gio::bus_get_future(gio::BusType::Session).await {
            Ok(bus) => bus,
            Err(_) => {
                HAPTICS_UNAVAILABLE.store(true, Ordering::Relaxed);
                return;
            }
        };

        let result = bus
            .call_future(
                Some("org.sigxcpu.Feedback"),
                "/org/sigxcpu/Feedback",
                "org.sigxcpu.Feedback",
                "TriggerFeedback",
                Some(&("io.github.taziks.PaperPlaneNeo", event, std::collections::HashMap::<String, glib::Variant>::new(), -1i32).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                1500,
            )
            .await;

        if let Err(err) = result {
            let msg = err.message();
            if msg.contains("ServiceUnknown")
                || msg.contains("NameHasNoOwner")
                || msg.contains("not activatable")
            {
                HAPTICS_UNAVAILABLE.store(true, Ordering::Relaxed);
            } else {
                log::debug!("feedbackd trigger '{}' failed: {}", event, msg);
            }
        }
    });
}
