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

            let subtitle_label = gtk::Label::builder()
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            subtitle_label.add_css_class("caption");
            subtitle_label.add_css_class("dim-label");

            info_box.append(&title_label);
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
                    let media_opt = obj.imp().media_file.borrow().clone();
                    if let Some(media) = media_opt {
                        let dur = media.duration();
                        if dur > 0 {
                            haptics::trigger("button-pressed");
                            media.seek((frac * dur as f64) as i64);
                            progress.set_fraction(frac);
                        }
                    }
                }
            ));
            progress.add_controller(seek_click);

            self.bubble.replace(Some(bubble));
            self.play_button.replace(Some(play_button));
            self.title_label.replace(Some(title_label));
            self.subtitle_label.replace(Some(subtitle_label));
            self.progress.replace(Some(progress));
        }

        fn dispose(&self) {
            if let Some(src) = self.tick_source.borrow_mut().take() {
                src.remove();
            }
            if let Some(media) = self.media_file.borrow_mut().take() {
                media.set_playing(false);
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
    fn extract_audio_info(
        content: &tdlib::enums::MessageContent,
    ) -> Option<(String, String, i32, tdlib::types::File, tdlib::types::FormattedText)> {
        match content {
            tdlib::enums::MessageContent::MessageVoiceNote(v) => Some((
                gettext("Voice message"),
                utils::human_friendly_duration(v.voice_note.duration),
                v.voice_note.duration,
                v.voice_note.voice.clone(),
                v.caption.clone(),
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
                ))
            }
            _ => None,
        }
    }

    fn update_audio(&self, message: &model::Message) {
        let imp = self.imp();
        let Some((title, subtitle, _dur, file, caption)) = Self::extract_audio_info(&message.content().0) else {
            return;
        };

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
            media.set_playing(false);
        }
        if let Some(bar) = imp.progress.borrow().as_ref() {
            bar.set_fraction(0.0);
        }
    }

    fn on_play_clicked(&self) {
        haptics::trigger("button-pressed");
        let imp = self.imp();
        let Some(message) = imp.message.upgrade() else {
            return;
        };
        let Some((_title, _subtitle, _dur, file, _caption)) =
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
                    if let Some(bar) = obj.imp().progress.borrow().as_ref() {
                        bar.set_fraction(frac);
                    }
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
                        if let Some(bar) = obj.imp().progress.borrow().as_ref() {
                            bar.set_fraction(frac);
                        }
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
