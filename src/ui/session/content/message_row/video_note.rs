use std::cell::RefCell;
use std::sync::OnceLock;

use adw::prelude::*;
use glib::clone;
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::subclass::prelude::*;

use crate::haptics;
use crate::model;
use crate::ui;
use crate::ui::MessageBaseExt;
use crate::utils;

const VIDEO_NOTE_SIZE: i32 = 220;

mod imp {
    use super::*;

    #[derive(Debug, Default)]
    pub(crate) struct MessageVideoNote {
        pub(super) message: glib::WeakRef<model::Message>,
        pub(super) bubble: RefCell<Option<ui::MessageBubble>>,
        pub(super) picture: RefCell<Option<gtk::Picture>>,
        pub(super) duration_label: RefCell<Option<gtk::Label>>,
        pub(super) media_file: RefCell<Option<gtk::MediaFile>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for MessageVideoNote {
        const NAME: &'static str = "PaplMessageVideoNote";
        type Type = super::MessageVideoNote;
        type ParentType = ui::MessageBase;
    }

    impl ObjectImpl for MessageVideoNote {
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
            bubble.add_css_class("video-note");

            let overlay = gtk::Overlay::builder()
                .width_request(VIDEO_NOTE_SIZE)
                .height_request(VIDEO_NOTE_SIZE)
                .halign(gtk::Align::Center)
                .build();

            let frame = gtk::Box::builder()
                .width_request(VIDEO_NOTE_SIZE)
                .height_request(VIDEO_NOTE_SIZE)
                .overflow(gtk::Overflow::Hidden)
                .build();
            frame.add_css_class("video-note-circle");

            let picture = gtk::Picture::builder()
                .can_shrink(true)
                .content_fit(gtk::ContentFit::Cover)
                .width_request(VIDEO_NOTE_SIZE)
                .height_request(VIDEO_NOTE_SIZE)
                .build();
            frame.append(&picture);

            let duration_label = gtk::Label::builder()
                .halign(gtk::Align::Start)
                .valign(gtk::Align::End)
                .margin_start(12)
                .margin_bottom(12)
                .build();
            duration_label.add_css_class("osd-indicator");

            overlay.set_child(Some(&frame));
            overlay.add_overlay(&duration_label);

            let click = gtk::GestureClick::new();
            click.connect_released(clone!(
                #[weak]
                obj,
                move |_, _, _, _| {
                    obj.on_clicked();
                }
            ));
            overlay.add_controller(click);

            bubble.set_prefix(Some(overlay.upcast_ref()));
            bubble.set_parent(&*obj);

            self.bubble.replace(Some(bubble));
            self.picture.replace(Some(picture));
            self.duration_label.replace(Some(duration_label));
        }

        fn dispose(&self) {
            if let Some(media) = self.media_file.borrow_mut().take() {
                media.set_playing(false);
            }
            if let Some(bubble) = self.bubble.borrow_mut().take() {
                bubble.unparent();
            }
        }
    }

    impl WidgetImpl for MessageVideoNote {}
    impl ui::MessageBaseImpl for MessageVideoNote {}
}

glib::wrapper! {
    pub(crate) struct MessageVideoNote(ObjectSubclass<imp::MessageVideoNote>)
        @extends gtk::Widget, ui::MessageBase;
}

impl ui::MessageBaseExt for MessageVideoNote {
    type Message = model::Message;

    fn set_message(&self, message: &Self::Message) {
        let imp = self.imp();
        if imp.message.upgrade().as_ref() == Some(message) {
            return;
        }
        if let Some(media) = imp.media_file.borrow_mut().take() {
            media.set_playing(false);
        }

        if let Some(bubble) = imp.bubble.borrow().as_ref() {
            bubble.update_from_message(message, false);
        }
        imp.message.set(Some(message));

        if let tdlib::enums::MessageContent::MessageVideoNote(data) = message.content().0 {
            if let Some(label) = imp.duration_label.borrow().as_ref() {
                label.set_label(&utils::human_friendly_duration(data.video_note.duration));
            }
            if let Some(pic) = imp.picture.borrow().as_ref() {
                if let Some(mini) = data.video_note.minithumbnail {
                    if let Ok(tex) = gdk::Texture::from_bytes(&glib::Bytes::from_owned(
                        glib::base64_decode(&mini.data),
                    )) {
                        pic.set_paintable(Some(&tex));
                    }
                }
            }
            if let Some(thumb) = data.video_note.thumbnail {
                if thumb.file.local.is_downloading_completed && !thumb.file.local.path.is_empty() {
                    if let Some(pic) = imp.picture.borrow().as_ref() {
                        pic.set_filename(Some(&thumb.file.local.path));
                    }
                } else {
                    let session = message.chat_().session_();
                    let thumb_id = thumb.file.id;
                    utils::spawn(clone!(
                        #[weak(rename_to = obj)]
                        self,
                        async move {
                            if let Ok(file) = session.download_file(thumb_id).await {
                                if obj.imp().media_file.borrow().is_none() {
                                    if let Some(pic) = obj.imp().picture.borrow().as_ref() {
                                        pic.set_filename(Some(&file.local.path));
                                    }
                                }
                            }
                        }
                    ));
                }
            }
        }
        self.notify("message");
    }
}

impl MessageVideoNote {
    fn on_clicked(&self) {
        haptics::trigger("button-pressed");
        let imp = self.imp();
        if let Some(media) = imp.media_file.borrow().as_ref() {
            media.set_playing(!media.is_playing());
            return;
        }
        let Some(message) = imp.message.upgrade() else {
            return;
        };
        if let tdlib::enums::MessageContent::MessageVideoNote(data) = message.content().0 {
            let file = data.video_note.video;
            if file.local.is_downloading_completed && !file.local.path.is_empty() {
                self.play_file(&file.local.path);
            } else {
                let session = message.chat_().session_();
                let file_id = file.id;
                utils::spawn(clone!(
                    #[weak(rename_to = obj)]
                    self,
                    async move {
                        if let Ok(f) = session.download_file(file_id).await {
                            if f.local.is_downloading_completed && !f.local.path.is_empty() {
                                obj.play_file(&f.local.path);
                            }
                        }
                    }
                ));
            }
        }
    }

    fn play_file(&self, path: &str) {
        let imp = self.imp();
        let media = gtk::MediaFile::for_file(&gio::File::for_path(path));
        media.set_loop(false);
        media.set_playing(true);
        if let Some(pic) = imp.picture.borrow().as_ref() {
            pic.set_paintable(Some(&media));
        }
        imp.media_file.replace(Some(media));
    }
}
