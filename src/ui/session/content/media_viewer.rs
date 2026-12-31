use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glib::clone;
use gtk::gdk;
use gtk::gio;
use gtk::glib;

use crate::haptics;

#[derive(Clone, Debug)]
pub(crate) struct GalleryItem {
    pub(crate) path: String,
    pub(crate) caption: Option<String>,
}

pub(crate) struct MediaViewer;

impl MediaViewer {
    pub(crate) fn present(
        parent: &gtk::Window,
        texture: &gdk::Texture,
        file_path: Option<String>,
        caption: Option<String>,
    ) {
        let items = file_path
            .clone()
            .map(|p| {
                vec![GalleryItem {
                    path: p,
                    caption: caption.clone(),
                }]
            })
            .unwrap_or_default();
        if !items.is_empty() {
            Self::present_gallery(parent, items, 0, Some(texture.clone()));
            return;
        }
        Self::present_single(parent, texture, file_path, caption);
    }

    pub(crate) fn present_gallery(
        parent: &gtk::Window,
        items: Vec<GalleryItem>,
        start_index: usize,
        initial_texture: Option<gdk::Texture>,
    ) {
        if items.is_empty() {
            return;
        }
        let total = items.len();
        let start_index = start_index.min(total - 1);
        let items = Rc::new(items);
        let current_idx = Rc::new(Cell::new(start_index));

        let dialog = adw::Dialog::builder()
            .content_width(480)
            .content_height(760)
            .follows_content_size(false)
            .build();
        dialog.add_css_class("media-viewer");

        let toast_overlay = adw::ToastOverlay::new();
        let overlay = gtk::Overlay::new();

        let scrolled = gtk::ScrolledWindow::builder()
            .hexpand(true)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Automatic)
            .vscrollbar_policy(gtk::PolicyType::Automatic)
            .build();

        let picture = gtk::Picture::builder()
            .can_shrink(true)
            .content_fit(gtk::ContentFit::Contain)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .hexpand(true)
            .vexpand(true)
            .build();
        scrolled.set_child(Some(&picture));
        overlay.set_child(Some(&scrolled));

        let status_label = gtk::Label::builder()
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .build();
        status_label.add_css_class("caption-heading");
        status_label.add_css_class("numeric");

        let cap_label = gtk::Label::builder()
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .justify(gtk::Justification::Center)
            .max_width_chars(40)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::End)
            .margin_bottom(20)
            .margin_start(16)
            .margin_end(16)
            .visible(false)
            .build();
        cap_label.add_css_class("media-viewer-caption");

        let zoom_scale = Rc::new(Cell::new(1.0_f64));
        let base_zoom = Rc::new(Cell::new(1.0_f64));
        let tex_ratio = Rc::new(Cell::new(1.0_f64));

        let apply_zoom = {
            let zoom_scale = zoom_scale.clone();
            let picture = picture.clone();
            let scrolled = scrolled.clone();
            let status_label = status_label.clone();
            let current_idx = current_idx.clone();
            let tex_ratio = tex_ratio.clone();
            move |next: f64| {
                let scale = next.clamp(1.0, 4.0);
                zoom_scale.set(scale);
                let title = if scale > 1.05 {
                    format!("{scale:.1}×")
                } else if total > 1 {
                    format!("{} / {total}", current_idx.get() + 1)
                } else {
                    "1.0×".to_string()
                };
                status_label.set_label(&title);
                if scale <= 1.02 {
                    picture.set_size_request(-1, -1);
                    picture.set_content_fit(gtk::ContentFit::Contain);
                } else {
                    let ratio = tex_ratio.get().max(0.2);
                    let avail_w = scrolled.width().max(320) as f64;
                    let avail_h = scrolled.height().max(320) as f64;
                    let (fit_w, fit_h) = if avail_w / avail_h > ratio {
                        (avail_h * ratio, avail_h)
                    } else {
                        (avail_w, avail_w / ratio)
                    };
                    picture.set_size_request(
                        (fit_w * scale).round() as i32,
                        (fit_h * scale).round() as i32,
                    );
                }
            }
        };

        let show_index = {
            let items = items.clone();
            let current_idx = current_idx.clone();
            let picture = picture.clone();
            let cap_label = cap_label.clone();
            let tex_ratio = tex_ratio.clone();
            let apply_zoom = apply_zoom.clone();
            move |idx: usize, override_tex: Option<gdk::Texture>| {
                let idx = idx.min(items.len() - 1);
                current_idx.set(idx);
                let item = &items[idx];
                let tex = override_tex
                    .or_else(|| gdk::Texture::from_filename(&item.path).ok());
                if let Some(t) = tex {
                    let r = t.width().max(1) as f64 / t.height().max(1) as f64;
                    tex_ratio.set(r);
                    picture.set_paintable(Some(&t));
                } else {
                    picture.set_filename(Some(&item.path));
                }
                if let Some(ref c) = item.caption.as_deref().filter(|c| !c.trim().is_empty()) {
                    cap_label.set_label(c);
                    cap_label.set_visible(true);
                } else {
                    cap_label.set_visible(false);
                }
                apply_zoom(1.0);
            }
        };

        show_index(start_index, initial_texture);

        // Pinch-to-zoom.
        let zoom_gesture = gtk::GestureZoom::new();
        {
            let zoom_scale = zoom_scale.clone();
            let base_zoom = base_zoom.clone();
            zoom_gesture.connect_begin(move |_, _| {
                base_zoom.set(zoom_scale.get());
            });
        }
        {
            let base_zoom = base_zoom.clone();
            let apply_zoom = apply_zoom.clone();
            zoom_gesture.connect_scale_changed(move |_, scale| {
                apply_zoom(base_zoom.get() * scale);
            });
        }
        scrolled.add_controller(zoom_gesture);

        // Double-tap zoom.
        let double_tap = gtk::GestureClick::builder().button(1).build();
        {
            let zoom_scale = zoom_scale.clone();
            let apply_zoom = apply_zoom.clone();
            double_tap.connect_released(move |_, n_press, _, _| {
                if n_press == 2 {
                    haptics::trigger("button-pressed");
                    apply_zoom(if zoom_scale.get() > 1.2 { 1.0 } else { 2.5 });
                }
            });
        }
        picture.add_controller(double_tap);

        // Touch swipe left/right (gallery) or down (dismiss) when not zoomed.
        let drag = gtk::GestureDrag::builder()
            .touch_only(true)
            .propagation_phase(gtk::PropagationPhase::Capture)
            .build();
        {
            let zoom_scale = zoom_scale.clone();
            drag.connect_drag_update(move |gesture, offset_x, offset_y| {
                if zoom_scale.get() <= 1.05 && (offset_x.abs() > 16.0 || offset_y > 16.0) {
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                }
            });
        }
        {
            let zoom_scale = zoom_scale.clone();
            let current_idx = current_idx.clone();
            let show_index = show_index.clone();
            drag.connect_drag_end(clone!(
                #[weak]
                dialog,
                move |_, offset_x, offset_y| {
                    if zoom_scale.get() > 1.05 {
                        return;
                    }
                    if offset_y > 90.0 && offset_y > offset_x.abs() * 1.5 {
                        haptics::trigger("button-pressed");
                        dialog.close();
                    } else if total > 1 && offset_x.abs() > 70.0 && offset_x.abs() > offset_y.abs() * 1.5
                    {
                        let idx = current_idx.get();
                        if offset_x < 0.0 && idx + 1 < total {
                            haptics::trigger("button-pressed");
                            show_index(idx + 1, None);
                        } else if offset_x > 0.0 && idx > 0 {
                            haptics::trigger("button-pressed");
                            show_index(idx - 1, None);
                        }
                    }
                }
            ));
        }
        scrolled.add_controller(drag);

        // Top OSD bar.
        let top_bar = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .halign(gtk::Align::Fill)
            .valign(gtk::Align::Start)
            .margin_top(8)
            .margin_start(8)
            .margin_end(8)
            .build();
        top_bar.add_css_class("media-viewer-osd");

        let close_btn = gtk::Button::builder()
            .icon_name("window-close-symbolic")
            .tooltip_text(gettext("Close"))
            .build();
        close_btn.add_css_class("circular");
        close_btn.add_css_class("flat");
        close_btn.connect_clicked(clone!(
            #[weak]
            dialog,
            move |_| {
                dialog.close();
            }
        ));

        let save_btn = gtk::Button::builder()
            .icon_name("document-save-symbolic")
            .tooltip_text(gettext("Save Image"))
            .build();
        save_btn.add_css_class("circular");
        save_btn.add_css_class("flat");
        {
            let items = items.clone();
            let current_idx = current_idx.clone();
            save_btn.connect_clicked(clone!(
                #[weak]
                parent,
                #[weak]
                toast_overlay,
                move |_| {
                    let path = items[current_idx.get()].path.clone();
                    save_file_with_dialog(&parent, &toast_overlay, path, "image.jpg");
                }
            ));
        }

        top_bar.append(&close_btn);
        top_bar.append(&gtk::Box::builder().hexpand(true).build());
        if total > 1 {
            let prev_btn = gtk::Button::builder()
                .icon_name("go-previous-symbolic")
                .build();
            prev_btn.add_css_class("circular");
            prev_btn.add_css_class("flat");
            let current_idx_p = current_idx.clone();
            let show_p = show_index.clone();
            prev_btn.connect_clicked(move |_| {
                let idx = current_idx_p.get();
                if idx > 0 {
                    haptics::trigger("button-pressed");
                    show_p(idx - 1, None);
                }
            });
            top_bar.append(&prev_btn);
        }
        top_bar.append(&status_label);
        if total > 1 {
            let next_btn = gtk::Button::builder()
                .icon_name("go-next-symbolic")
                .build();
            next_btn.add_css_class("circular");
            next_btn.add_css_class("flat");
            let current_idx_n = current_idx.clone();
            let show_n = show_index.clone();
            next_btn.connect_clicked(move |_| {
                let idx = current_idx_n.get();
                if idx + 1 < total {
                    haptics::trigger("button-pressed");
                    show_n(idx + 1, None);
                }
            });
            top_bar.append(&next_btn);
        }
        top_bar.append(&gtk::Box::builder().hexpand(true).build());
        top_bar.append(&save_btn);

        overlay.add_overlay(&top_bar);
        overlay.add_overlay(&cap_label);

        let key_ctrl = gtk::EventControllerKey::new();
        {
            let zoom_scale = zoom_scale.clone();
            let apply_zoom = apply_zoom.clone();
            let current_idx = current_idx.clone();
            let show_index = show_index.clone();
            key_ctrl.connect_key_pressed(clone!(
                #[weak]
                dialog,
                #[upgrade_or]
                glib::Propagation::Proceed,
                move |_, key, _, _| match key {
                    gdk::Key::Escape => {
                        dialog.close();
                        glib::Propagation::Stop
                    }
                    gdk::Key::Left if total > 1 => {
                        let idx = current_idx.get();
                        if idx > 0 {
                            show_index(idx - 1, None);
                        }
                        glib::Propagation::Stop
                    }
                    gdk::Key::Right if total > 1 => {
                        let idx = current_idx.get();
                        if idx + 1 < total {
                            show_index(idx + 1, None);
                        }
                        glib::Propagation::Stop
                    }
                    gdk::Key::plus | gdk::Key::equal | gdk::Key::KP_Add => {
                        apply_zoom(zoom_scale.get() + 0.5);
                        glib::Propagation::Stop
                    }
                    gdk::Key::minus | gdk::Key::KP_Subtract => {
                        apply_zoom(zoom_scale.get() - 0.5);
                        glib::Propagation::Stop
                    }
                    gdk::Key::_0 | gdk::Key::KP_0 => {
                        apply_zoom(1.0);
                        glib::Propagation::Stop
                    }
                    _ => glib::Propagation::Proceed,
                }
            ));
        }
        dialog.add_controller(key_ctrl);

        toast_overlay.set_child(Some(&overlay));
        dialog.set_child(Some(&toast_overlay));
        dialog.present(Some(parent));
    }

    pub(crate) fn present_video(parent: &gtk::Window, path: &str, caption: Option<String>) {
        let dialog = adw::Dialog::builder()
            .content_width(480)
            .content_height(760)
            .follows_content_size(false)
            .build();
        dialog.add_css_class("media-viewer");

        let toast_overlay = adw::ToastOverlay::new();
        let overlay = gtk::Overlay::new();

        let video = gtk::Video::for_filename(Some(path));
        video.set_autoplay(true);
        video.set_vexpand(true);
        video.set_hexpand(true);
        overlay.set_child(Some(&video));

        dialog.connect_closed(clone!(
            #[weak]
            video,
            move |_| {
                if let Some(media) = video
                    .media_stream()
                    .and_downcast::<gtk::MediaFile>()
                {
                    crate::utils::release_media_file(media);
                }
                video.set_media_stream(gtk::MediaStream::NONE);
            }
        ));

        // Swipe down to dismiss.
        let dismiss_drag = gtk::GestureDrag::builder().touch_only(true).build();
        dismiss_drag.connect_drag_end(clone!(
            #[weak]
            dialog,
            move |_, offset_x, offset_y| {
                if offset_y > 90.0 && offset_y > offset_x.abs() * 1.5 {
                    haptics::trigger("button-pressed");
                    dialog.close();
                }
            }
        ));
        overlay.add_controller(dismiss_drag);

        let top_bar = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .halign(gtk::Align::Fill)
            .valign(gtk::Align::Start)
            .margin_top(8)
            .margin_start(8)
            .margin_end(8)
            .build();
        top_bar.add_css_class("media-viewer-osd");

        let close_btn = gtk::Button::builder()
            .icon_name("window-close-symbolic")
            .tooltip_text(gettext("Close"))
            .build();
        close_btn.add_css_class("circular");
        close_btn.add_css_class("flat");
        close_btn.connect_clicked(clone!(
            #[weak]
            dialog,
            move |_| {
                dialog.close();
            }
        ));

        let save_btn = gtk::Button::builder()
            .icon_name("document-save-symbolic")
            .tooltip_text(gettext("Save Video"))
            .build();
        save_btn.add_css_class("circular");
        save_btn.add_css_class("flat");
        let path_owned = path.to_string();
        save_btn.connect_clicked(clone!(
            #[weak]
            parent,
            #[weak]
            toast_overlay,
            move |_| {
                save_file_with_dialog(&parent, &toast_overlay, path_owned.clone(), "video.mp4");
            }
        ));

        top_bar.append(&close_btn);
        top_bar.append(&gtk::Box::builder().hexpand(true).build());
        top_bar.append(&save_btn);
        overlay.add_overlay(&top_bar);

        if let Some(text) = caption.filter(|c| !c.trim().is_empty()) {
            let cap_label = gtk::Label::builder()
                .label(&text)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .justify(gtk::Justification::Center)
                .max_width_chars(40)
                .halign(gtk::Align::Center)
                .valign(gtk::Align::End)
                .margin_bottom(56)
                .margin_start(16)
                .margin_end(16)
                .build();
            cap_label.add_css_class("media-viewer-caption");
            overlay.add_overlay(&cap_label);
        }

        let key_ctrl = gtk::EventControllerKey::new();
        key_ctrl.connect_key_pressed(clone!(
            #[weak]
            dialog,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, _| {
                if key == gdk::Key::Escape {
                    dialog.close();
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            }
        ));
        dialog.add_controller(key_ctrl);

        toast_overlay.set_child(Some(&overlay));
        dialog.set_child(Some(&toast_overlay));
        dialog.present(Some(parent));
    }

    fn present_single(
        parent: &gtk::Window,
        texture: &gdk::Texture,
        _file_path: Option<String>,
        caption: Option<String>,
    ) {
        let dialog = adw::Dialog::builder()
            .content_width(480)
            .content_height(760)
            .follows_content_size(false)
            .build();
        dialog.add_css_class("media-viewer");
        let overlay = gtk::Overlay::new();
        let picture = gtk::Picture::builder()
            .paintable(texture)
            .can_shrink(true)
            .content_fit(gtk::ContentFit::Contain)
            .build();
        overlay.set_child(Some(&picture));
        let close_btn = gtk::Button::builder()
            .icon_name("window-close-symbolic")
            .halign(gtk::Align::Start)
            .valign(gtk::Align::Start)
            .margin_top(8)
            .margin_start(8)
            .build();
        close_btn.add_css_class("circular");
        close_btn.add_css_class("media-viewer-osd");
        close_btn.connect_clicked(clone!(
            #[weak]
            dialog,
            move |_| {
                dialog.close();
            }
        ));
        overlay.add_overlay(&close_btn);
        if let Some(text) = caption.filter(|c| !c.trim().is_empty()) {
            let cap_label = gtk::Label::builder()
                .label(&text)
                .wrap(true)
                .halign(gtk::Align::Center)
                .valign(gtk::Align::End)
                .margin_bottom(20)
                .build();
            cap_label.add_css_class("media-viewer-caption");
            overlay.add_overlay(&cap_label);
        }
        dialog.set_child(Some(&overlay));
        dialog.present(Some(parent));
    }
}

fn save_file_with_dialog(
    parent: &gtk::Window,
    toast_overlay: &adw::ToastOverlay,
    src_path: String,
    fallback_name: &str,
) {
    let src = gio::File::for_path(&src_path);
    let suggested = src
        .basename()
        .and_then(|b| b.to_str().map(String::from))
        .unwrap_or_else(|| fallback_name.to_string());
    let file_dialog = gtk::FileDialog::builder()
        .title(gettext("Save File"))
        .initial_name(&suggested)
        .build();
    let toast_overlay = toast_overlay.clone();
    file_dialog.save(Some(parent), gio::Cancellable::NONE, move |res| {
        if let Ok(dest) = res {
            match src.copy(
                &dest,
                gio::FileCopyFlags::OVERWRITE,
                gio::Cancellable::NONE,
                None,
            ) {
                Ok(_) => {
                    haptics::trigger("button-pressed");
                    toast_overlay.add_toast(adw::Toast::new(&gettext("Saved")));
                }
                Err(e) => {
                    log::warn!("Failed to save file: {e:?}");
                    toast_overlay.add_toast(adw::Toast::new(&gettext("Failed to save file")));
                }
            }
        }
    });
}
