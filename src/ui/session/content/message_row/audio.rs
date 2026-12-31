use std::cell::Cell;
use std::cell::RefCell;
use std::sync::OnceLock;

use adw::prelude::*;
use gettextrs::gettext;
use glib::clone;
use gtk::gio;
use gtk::glib;
use gtk::subclass::prelude::*;

use crate::haptics;
use crate::model;
use crate::ui;
use crate::ui::MessageBaseExt;
use crate::utils;

mod imp {
    use super::*;

    #[derive(Debug, Default)]
    pub(crate) struct MessageAudio {
        pub(super) message: glib::WeakRef<model::Message>,
        pub(super) content_handler: RefCell<Option<glib::SignalHandlerId>>,
        pub(super) bubble: RefCell<Option<ui::MessageBubble>>,
        pub(super) play_button: RefCell<Option<gtk::Button>>,
        pub(super) title_label: RefCell<Option<gtk::Label>>,
        pub(super) subtitle_label: RefCell<Option<gtk::Label>>,
        pub(super) progress: RefCell<Option<gtk::ProgressBar>>,
        pub(super) waveform_area: RefCell<Option<gtk::DrawingArea>>,
        pub(super) waveform_bars: RefCell<Vec<f32>>,
        pub(super) waveform_progress: Cell<f64>,
        pub(super) is_voice: Cell<bool>,
        pub(super) media_file: RefCell<Option<gtk::MediaFile>>,
        pub(super) tick_source: RefCell<Option<glib::SourceId>>,
        pub(super) is_downloading: RefCell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for MessageAudio {
        const NAME: &'static str = "PaplMessageAudio";
        type Type = super::MessageAudio;
        type ParentType = ui::MessageBase;
    }

    impl ObjectImpl for MessageAudio {
        fn properties() -> &'static [glib::ParamSpec] {
            static PROPERTIES: OnceLock<Vec<glib::ParamSpec>> = OnceLock::new();
            PROPERTIES.get_or_init(|| {
                vec![glib::ParamSpecObject::builder::<glib::Object>("message")
                    .explicit_notify()
                    .build()]
            })
        }

        fn set_property(&self, _id: usize, value: &glib::Value, pspec: &glib::ParamSpec) {
            match pspec.name() {
                "message" => self.obj().set_message(value.get().unwrap()),
                _ => unimplemented!(),
            }
        }

        fn property(&self, _id: usize, pspec: &glib::ParamSpec) -> glib::Value {
            match pspec.name() {
                "message" => self.message.upgrade().to_value(),
                _ => unimplemented!(),
            }
        }

        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.set_layout_manager(Some(gtk::BinLayout::new()));

            let bubble: ui::MessageBubble = glib::Object::new();
            bubble.add_css_class("audio");

            let row = gtk::Box::builder()
                .orientation(gtk::Orientation::Horizontal)
                .spacing(10)
                .margin_top(4)
                .margin_bottom(4)
                .width_request(230)
                .build();

            let play_button = gtk::Button::builder()
                .icon_name("media-playback-start-symbolic")
                .valign(gtk::Align::Center)
                .width_request(44)
                .height_request(44)
                .build();
            play_button.add_css_class("circular");
            play_button.add_css_class("suggested-action");

            let info_box = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(4)
                .hexpand(true)
                .valign(gtk::Align::Center)
                .build();

            let title_label = gtk::Label::builder()
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            title_label.add_css_class("heading");

            let progress = gtk::ProgressBar::builder().hexpand(true).build();
            progress.add_css_class("audio-progress");

            let waveform_area = gtk::DrawingArea::builder()
                .content_height(28)
                .hexpand(true)
                .visible(false)
                .build();
            waveform_area.set_draw_func(clone!(
                #[weak]
                obj,
                move |_, cr, width, height| {
                    let imp = obj.imp();
                    let bars = imp.waveform_bars.borrow();
                    let count = bars.len();
                    if count == 0 || width <= 0 || height <= 0 {
                        return;
                    }
                    let progress = imp.waveform_progress.get().clamp(0.0, 1.0);
                    let w = width as f64;
                    let h = height as f64;
                    let slot = w / count as f64;
                    let bar_w = (slot * 0.62).clamp(2.0, 5.0);
                    let played_count = progress * count as f64;

                    for (i, &amp) in bars.iter().enumerate() {
                        let bh = (h * amp as f64).clamp(4.0, h - 2.0);
                        let x = i as f64 * slot + (slot - bar_w) * 0.5;
                        let y = (h - bh) * 0.5;
                        let r = (bar_w * 0.5).min(bh * 0.5);

                        if (i as f64) < played_count {
                            cr.set_source_rgba(0.21, 0.52, 0.89, 1.0);
                        } else {
                            cr.set_source_rgba(0.55, 0.58, 0.64, 0.42);
                        }

                        cr.new_sub_path();
                        cr.arc(x + r, y + r, r, std::f64::consts::PI, 1.5 * std::f64::consts::PI);
                        cr.arc(x + bar_w - r, y + r, r, 1.5 * std::f64::consts::PI, 0.0);
                        cr.arc(x + bar_w - r, y + bh - r, r, 0.0, 0.5 * std::f64::consts::PI);
                        cr.arc(x + r, y + bh - r, r, 0.5 * std::f64::consts::PI, std::f64::consts::PI);
                        cr.close_path();
                        let _ = cr.fill();
                    }
                }
            ));

            let subtitle_label = gtk::Label::builder()
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            subtitle_label.add_css_class("caption");
            subtitle_label.add_css_class("dim-label");

            info_box.append(&title_label);
            info_box.append(&waveform_area);
            info_box.append(&progress);
            info_box.append(&subtitle_label);

            row.append(&play_button);
            row.append(&info_box);

            bubble.set_prefix(Some(row.upcast_ref()));
            bubble.set_parent(&*obj);

            play_button.connect_clicked(clone!(
                #[weak]
                obj,
                move |_| {
                    obj.on_play_clicked();
                }
            ));

            // Tap progress bar to seek.
            let seek_click = gtk::GestureClick::builder().button(1).build();
            seek_click.connect_released(clone!(
                #[weak]
                obj,
                #[weak]
                progress,
                move |_, _, x, _| {
                    let w = progress.width().max(1) as f64;
                    let frac = (x / w).clamp(0.0, 1.0);
                    obj.seek_to_fraction(frac, true);
                }
            ));
            progress.add_controller(seek_click);

            // Tap or drag/scrub waveform to seek.
            let wf_click = gtk::GestureClick::builder().button(1).build();
            wf_click.connect_released(clone!(
                #[weak]
                obj,
                #[weak]
                waveform_area,
                move |_, _, x, _| {
                    let w = waveform_area.width().max(1) as f64;
                    let frac = (x / w).clamp(0.0, 1.0);
                    obj.seek_to_fraction(frac, true);
                }
            ));
            waveform_area.add_controller(wf_click);

            let wf_start_x = std::rc::Rc::new(Cell::new(0.0_f64));
            let wf_drag = gtk::GestureDrag::builder().button(1).build();
            let wf_start_x_begin = wf_start_x.clone();
            wf_drag.connect_drag_begin(move |_, start_x, _| {
                wf_start_x_begin.set(start_x);
            });
            wf_drag.connect_drag_update(clone!(
                #[weak]
                obj,
                #[weak]
                waveform_area,
                move |_, offset_x, _| {
                    let w = waveform_area.width().max(1) as f64;
                    let x = wf_start_x.get() + offset_x;
                    let frac = (x / w).clamp(0.0, 1.0);
                    obj.seek_to_fraction(frac, false);
                }
            ));
            waveform_area.add_controller(wf_drag);

            self.bubble.replace(Some(bubble));
            self.play_button.replace(Some(play_button));
            self.title_label.replace(Some(title_label));
            self.subtitle_label.replace(Some(subtitle_label));
            self.progress.replace(Some(progress));
            self.waveform_area.replace(Some(waveform_area));
        }

        fn dispose(&self) {
            if let Some(src) = self.tick_source.borrow_mut().take() {
                src.remove();
            }
            if let Some(media) = self.media_file.borrow_mut().take() {
                utils::release_media_file(media);
            }
            if let Some(bubble) = self.bubble.borrow_mut().take() {
                bubble.unparent();
            }
        }
    }

    impl WidgetImpl for MessageAudio {}
    impl ui::MessageBaseImpl for MessageAudio {}
}

glib::wrapper! {
    pub(crate) struct MessageAudio(ObjectSubclass<imp::MessageAudio>)
        @extends gtk::Widget, ui::MessageBase;
}

impl ui::MessageBaseExt for MessageAudio {
    type Message = model::Message;

    fn set_message(&self, message: &Self::Message) {
        let imp = self.imp();
        if imp.message.upgrade().as_ref() == Some(message) {
            return;
        }

        if let Some(old_msg) = imp.message.upgrade() {
            if let Some(handler) = imp.content_handler.borrow_mut().take() {
                old_msg.disconnect(handler);
            }
        }
        self.stop_playback();

        if let Some(bubble) = imp.bubble.borrow().as_ref() {
            bubble.update_from_message(message, false);
        }

        let handler = message.connect_content_notify(clone!(
            #[weak(rename_to = obj)]
            self,
            move |msg| {
                obj.update_audio(msg);
            }
        ));
        imp.content_handler.replace(Some(handler));
        imp.message.set(Some(message));
        self.update_audio(message);
        self.notify("message");
    }
}

impl MessageAudio {
    fn seek_to_fraction(&self, frac: f64, haptic: bool) {
        let imp = self.imp();
        let media_opt = imp.media_file.borrow().clone();
        if let Some(media) = media_opt {
            let dur = media.duration();
            if dur > 0 {
                if haptic {
                    haptics::trigger("button-pressed");
                }
                media.seek((frac * dur as f64) as i64);
                self.set_visual_progress(frac);
            }
        }
    }

    fn set_visual_progress(&self, frac: f64) {
        let imp = self.imp();
        let clamped = frac.clamp(0.0, 1.0);
        if let Some(bar) = imp.progress.borrow().as_ref() {
            bar.set_fraction(clamped);
        }
        imp.waveform_progress.set(clamped);
        if let Some(area) = imp.waveform_area.borrow().as_ref() {
            if area.is_visible() {
                area.queue_draw();
            }
        }
    }

    fn extract_audio_info(
        content: &tdlib::enums::MessageContent,
    ) -> Option<(
        String,
        String,
        i32,
        tdlib::types::File,
        tdlib::types::FormattedText,
        Option<String>,
    )> {
        match content {
            tdlib::enums::MessageContent::MessageVoiceNote(v) => Some((
                gettext("Voice message"),
                utils::human_friendly_duration(v.voice_note.duration),
                v.voice_note.duration,
                v.voice_note.voice.clone(),
                v.caption.clone(),
                Some(v.voice_note.waveform.clone()),
            )),
            tdlib::enums::MessageContent::MessageAudio(a) => {
                let title = if !a.audio.title.is_empty() {
                    a.audio.title.clone()
                } else if !a.audio.file_name.is_empty() {
                    a.audio.file_name.clone()
                } else {
                    gettext("Audio")
                };
                let subtitle = if !a.audio.performer.is_empty() {
                    format!(
                        "{} · {}",
                        a.audio.performer,
                        utils::human_friendly_duration(a.audio.duration)
                    )
                } else {
                    utils::human_friendly_duration(a.audio.duration)
                };
                Some((
                    title,
                    subtitle,
                    a.audio.duration,
                    a.audio.audio.clone(),
                    a.caption.clone(),
                    None,
                ))
            }
            _ => None,
        }
    }

    fn update_audio(&self, message: &model::Message) {
        let imp = self.imp();
        let Some((title, subtitle, _dur, file, caption, waveform)) =
            Self::extract_audio_info(&message.content().0)
        else {
            return;
        };

        let is_voice = waveform.is_some();
        imp.is_voice.set(is_voice);
        if let Some(wf) = waveform {
            imp.waveform_bars.replace(decode_tdlib_waveform(&wf));
        } else {
            imp.waveform_bars.borrow_mut().clear();
        }
        if let Some(area) = imp.waveform_area.borrow().as_ref() {
            area.set_visible(is_voice);
            if is_voice {
                area.queue_draw();
            }
        }
        if let Some(bar) = imp.progress.borrow().as_ref() {
            bar.set_visible(!is_voice);
        }

        if let Some(bubble) = imp.bubble.borrow().as_ref() {
            bubble.set_label(utils::parse_formatted_text(caption));
        }
        if let Some(label) = imp.title_label.borrow().as_ref() {
            label.set_label(&title);
        }
        if let Some(label) = imp.subtitle_label.borrow().as_ref() {
            let size = file.size.max(file.expected_size) as u64;
            if size > 0 {
                label.set_label(&format!("{} · {}", subtitle, glib::format_size(size)));
            } else {
                label.set_label(&subtitle);
            }
        }
        if let Some(btn) = imp.play_button.borrow().as_ref() {
            if utils::is_valid_local_file(&file) {
                let playing = imp
                    .media_file
                    .borrow()
                    .as_ref()
                    .is_some_and(|m| m.is_playing());
                btn.set_icon_name(if playing {
                    "media-playback-pause-symbolic"
                } else {
                    "media-playback-start-symbolic"
                });
            } else if *imp.is_downloading.borrow() {
                btn.set_icon_name("process-stop-symbolic");
            } else {
                btn.set_icon_name("document-save-symbolic");
            }
        }
    }

    fn stop_playback(&self) {
        let imp = self.imp();
        if let Some(src) = imp.tick_source.borrow_mut().take() {
            src.remove();
        }
        if let Some(media) = imp.media_file.borrow_mut().take() {
            utils::release_media_file(media);
        }
        if let Some(btn) = imp.play_button.borrow().as_ref() {
            btn.set_icon_name("media-playback-start-symbolic");
        }
        self.set_visual_progress(0.0);
    }

    fn on_play_clicked(&self) {
        haptics::trigger("button-pressed");
        let imp = self.imp();
        let Some(message) = imp.message.upgrade() else {
            return;
        };
        let Some((_title, _subtitle, _dur, file, _caption, _waveform)) =
            Self::extract_audio_info(&message.content().0)
        else {
            return;
        };

        if let Some(media) = imp.media_file.borrow().clone() {
            let next_playing = !media.is_playing();
            if next_playing {
                crate::audio_player::register_playing(&media);
            }
            media.set_playing(next_playing);
            if let Some(btn) = imp.play_button.borrow().as_ref() {
                btn.set_icon_name(if next_playing {
                    "media-playback-pause-symbolic"
                } else {
                    "media-playback-start-symbolic"
                });
            }
            return;
        }

        if utils::is_valid_local_file(&file) {
            self.start_playback(&file.local.path);
            return;
        }

        if *imp.is_downloading.borrow() {
            message.chat_().session_().cancel_download_file(file.id);
            *imp.is_downloading.borrow_mut() = false;
            self.update_audio(&message);
            return;
        }

        *imp.is_downloading.borrow_mut() = true;
        if let Some(btn) = imp.play_button.borrow().as_ref() {
            btn.set_icon_name("process-stop-symbolic");
        }
        let session = message.chat_().session_();
        let file_id = file.id;
        session.download_file_with_updates(
            file_id,
            clone!(
                #[weak(rename_to = obj)]
                self,
                move |updated| {
                    let size = updated.size.max(updated.expected_size).max(1) as f64;
                    let frac = (updated.local.downloaded_size as f64 / size).clamp(0.0, 1.0);
                    obj.set_visual_progress(frac);
                    if utils::is_valid_local_file(&updated) {
                        *obj.imp().is_downloading.borrow_mut() = false;
                        obj.start_playback(&updated.local.path);
                    }
                }
            ),
        );
    }

    fn start_playback(&self, path: &str) {
        let imp = self.imp();
        self.stop_playback();

        let media = gtk::MediaFile::for_file(&gio::File::for_path(path));
        crate::audio_player::register_playing(&media);
        media.set_playing(true);

        media.connect_playing_notify(clone!(
            #[weak(rename_to = obj)]
            self,
            move |m| {
                let btn = obj.imp().play_button.borrow().clone();
                if let Some(btn) = btn {
                    btn.set_icon_name(if m.is_playing() {
                        "media-playback-pause-symbolic"
                    } else {
                        "media-playback-start-symbolic"
                    });
                }
            }
        ));
        media.connect_ended_notify(clone!(
            #[weak(rename_to = obj)]
            self,
            move |m| {
                if m.is_ended() {
                    obj.stop_playback();
                }
            }
        ));

        let src = glib::timeout_add_local(
            std::time::Duration::from_millis(120),
            clone!(
                #[weak(rename_to = obj)]
                self,
                #[weak]
                media,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    let dur = media.duration();
                    if dur > 0 {
                        let frac = (media.timestamp() as f64 / dur as f64).clamp(0.0, 1.0);
                        obj.set_visual_progress(frac);
                    }
                    glib::ControlFlow::Continue
                }
            ),
        );

        imp.media_file.replace(Some(media));
        imp.tick_source.replace(Some(src));
        if let Some(btn) = imp.play_button.borrow().as_ref() {
            btn.set_icon_name("media-playback-pause-symbolic");
        }
    }
}

fn decode_tdlib_waveform(encoded: &str) -> Vec<f32> {
    const TARGET_BARS: usize = 32;
    let fallback = || -> Vec<f32> {
        (0..TARGET_BARS)
            .map(|i| {
                let t = i as f32 / TARGET_BARS as f32;
                (0.28 + 0.42 * (t * std::f32::consts::PI * 3.0).sin().abs()).clamp(0.15, 1.0)
            })
            .collect()
    };

    if encoded.is_empty() {
        return fallback();
    }
    let bytes = glib::base64_decode(encoded);
    let total_bits = bytes.len() * 8;
    let sample_count = total_bits / 5;
    if sample_count == 0 {
        return fallback();
    }

    let mut samples = Vec::with_capacity(sample_count);
    for i in 0..sample_count {
        let bit_pos = i * 5;
        let byte_idx = bit_pos / 8;
        let bit_off = bit_pos % 8;
        let mut val = (bytes[byte_idx] >> bit_off) as u32;
        if bit_off > 3 && byte_idx + 1 < bytes.len() {
            val |= (bytes[byte_idx + 1] as u32) << (8 - bit_off);
        }
        samples.push((val & 0x1f) as f32 / 31.0);
    }

    let mut out = Vec::with_capacity(TARGET_BARS);
    for i in 0..TARGET_BARS {
        let start = i * samples.len() / TARGET_BARS;
        let end = ((i + 1) * samples.len() / TARGET_BARS).max(start + 1).min(samples.len());
        let avg: f32 = samples[start..end].iter().sum::<f32>() / (end - start) as f32;
        out.push((0.15 + avg * 0.85).clamp(0.15, 1.0));
    }
    out
}
