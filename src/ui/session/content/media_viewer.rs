use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glib::clone;
use gtk::gdk;
use gtk::gio;
use gtk::glib;

use crate::haptics;

pub(crate) struct MediaViewer;

impl MediaViewer {
    pub(crate) fn present(
        parent: &gtk::Window,
        texture: &gdk::Texture,
        file_path: Option<String>,
        caption: Option<String>,
    ) {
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
            .paintable(texture)
            .can_shrink(true)
            .content_fit(gtk::ContentFit::Contain)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .hexpand(true)
            .vexpand(true)
            .build();
        scrolled.set_child(Some(&picture));
        overlay.set_child(Some(&scrolled));

        let zoom_label = gtk::Label::builder()
            .label("1.0×")
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .build();
        zoom_label.add_css_class("caption-heading");
        zoom_label.add_css_class("numeric");

        let zoom_scale = Rc::new(Cell::new(1.0_f64));
        let base_zoom = Rc::new(Cell::new(1.0_f64));
        let tex_w = texture.width().max(1) as f64;
        let tex_h = texture.height().max(1) as f64;
        let tex_ratio = tex_w / tex_h;

        let apply_zoom = {
            let zoom_scale = zoom_scale.clone();
            let picture = picture.clone();
            let scrolled = scrolled.clone();
            let zoom_label = zoom_label.clone();
            move |next: f64| {
                let scale = next.clamp(1.0, 4.0);
                zoom_scale.set(scale);
                zoom_label.set_label(&format!("{scale:.1}×"));
                if scale <= 1.02 {
                    picture.set_size_request(-1, -1);
                    picture.set_content_fit(gtk::ContentFit::Contain);
                } else {
                    let avail_w = scrolled.width().max(320) as f64;
                    let avail_h = scrolled.height().max(320) as f64;
                    let (fit_w, fit_h) = if avail_w / avail_h > tex_ratio {
                        (avail_h * tex_ratio, avail_h)
                    } else {
                        (avail_w, avail_w / tex_ratio)
                    };
                    picture.set_size_request(
                        (fit_w * scale).round() as i32,
                        (fit_h * scale).round() as i32,
                    );
                }
            }
        };

        // Pinch-to-zoom gesture.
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

        // Double-tap to toggle 1x / 2.5x zoom.
        let double_tap = gtk::GestureClick::builder().button(1).build();
        {
            let zoom_scale = zoom_scale.clone();
            let apply_zoom = apply_zoom.clone();
            double_tap.connect_released(move |_, n_press, _, _| {
                if n_press == 2 {
                    haptics::trigger("button-pressed");
                    if zoom_scale.get() > 1.2 {
                        apply_zoom(1.0);
                    } else {
                        apply_zoom(2.5);
                    }
                }
            });
        }
        picture.add_controller(double_tap);

        // Swipe down to dismiss when not zoomed in.
        let dismiss_drag = gtk::GestureDrag::builder().touch_only(true).build();
        {
            let zoom_scale = zoom_scale.clone();
            dismiss_drag.connect_drag_end(clone!(
                #[weak]
                dialog,
                move |_, offset_x, offset_y| {
                    if zoom_scale.get() <= 1.05
                        && offset_y > 90.0
                        && offset_y > offset_x.abs() * 1.5
                    {
                        haptics::trigger("button-pressed");
                        dialog.close();
                    }
                }
            ));
        }
        scrolled.add_controller(dismiss_drag);

        // Top OSD overlay bar (Close, Zoom indicator, Save).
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

        let spacer_l = gtk::Box::builder().hexpand(true).build();
        let spacer_r = gtk::Box::builder().hexpand(true).build();

        let save_btn = gtk::Button::builder()
            .icon_name("document-save-symbolic")
            .tooltip_text(gettext("Save Image"))
            .sensitive(file_path.is_some())
            .build();
        save_btn.add_css_class("circular");
        save_btn.add_css_class("flat");
        if let Some(path) = file_path {
            save_btn.connect_clicked(clone!(
                #[weak]
                parent,
                #[weak]
                toast_overlay,
                move |_| {
                    let src = gio::File::for_path(&path);
                    let suggested = src
                        .basename()
                        .and_then(|b| b.to_str().map(String::from))
                        .unwrap_or_else(|| "image.jpg".to_string());
                    let file_dialog = gtk::FileDialog::builder()
                        .title(gettext("Save Image"))
                        .initial_name(&suggested)
                        .build();
                    file_dialog.save(Some(&parent), gio::Cancellable::NONE, move |res| {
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
                                    log::warn!("Failed to save image: {e:?}");
                                    toast_overlay.add_toast(adw::Toast::new(&gettext(
                                        "Failed to save image",
                                    )));
                                }
                            }
                        }
                    });
                }
            ));
        }

        top_bar.append(&close_btn);
        top_bar.append(&spacer_l);
        top_bar.append(&zoom_label);
        top_bar.append(&spacer_r);
        top_bar.append(&save_btn);
        overlay.add_overlay(&top_bar);

        // Optional bottom caption overlay.
        if let Some(text) = caption.filter(|c| !c.trim().is_empty()) {
            let cap_label = gtk::Label::builder()
                .label(&text)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .justify(gtk::Justification::Center)
                .max_width_chars(40)
                .halign(gtk::Align::Center)
                .valign(gtk::Align::End)
                .margin_bottom(20)
                .margin_start(16)
                .margin_end(16)
                .build();
            cap_label.add_css_class("media-viewer-caption");
            overlay.add_overlay(&cap_label);
        }

        // Keyboard shortcuts: Escape closes, +/-/0 control zoom.
        let key_ctrl = gtk::EventControllerKey::new();
        {
            let zoom_scale = zoom_scale.clone();
            let apply_zoom = apply_zoom.clone();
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
}
