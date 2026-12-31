use std::cell::RefCell;

use gtk::glib;
use gtk::prelude::*;

thread_local! {
    static CURRENT_MEDIA: RefCell<Option<glib::WeakRef<gtk::MediaFile>>> = const { RefCell::new(None) };
}

/// Ensures only one voice/audio/video-note plays at a time by pausing the previous one.
pub(crate) fn register_playing(media: &gtk::MediaFile) {
    CURRENT_MEDIA.with(|cell| {
        if let Some(prev) = cell.borrow().as_ref().and_then(|w| w.upgrade()) {
            if &prev != media && prev.is_playing() {
                prev.set_playing(false);
            }
        }
        cell.replace(Some(media.downgrade()));
    });
}

/// Pauses any currently playing audio/voice/video-note stream (e.g., when hiding to tray).
pub(crate) fn pause_active() {
    CURRENT_MEDIA.with(|cell| {
        if let Some(prev) = cell.borrow().as_ref().and_then(|w| w.upgrade()) {
            if prev.is_playing() {
                prev.set_playing(false);
            }
        }
    });
}
