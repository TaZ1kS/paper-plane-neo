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
        pub(super) root_box: RefCell<Option<gtk::Box>>,
        pub(super) sender_label: RefCell<Option<gtk::Label>>,
        pub(super) picture: RefCell<Option<gtk::Picture>>,
        pub(super) duration_label: RefCell<Option<gtk::Label>>,
        pub(super) indicators: RefCell<Option<ui::MessageIndicators>>,
        pub(super) reactions: RefCell<Option<ui::MessageReactions>>,
        pub(super) thumbnail: RefCell<Option<gdk::Texture>>,
        pub(super) media_file: RefCell<Option<gtk::MediaFile>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for MessageVideoNote {
        const NAME: &'static str = "PaplMessageVideoNote";
        type Type = super::MessageVideoNote;
        type ParentType = ui::MessageBase;

        fn class_init(klass: &mut Self::Class) {
            klass.set_layout_manager_type::<gtk::BinLayout>();
            klass.set_css_name("messagevideonote");
        }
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

            let root_box = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(4)
                .build();

            let sender_label = gtk::Label::builder()
                .xalign(0.0)
                .halign(gtk::Align::Start)
                .visible(false)
                .build();
            sender_label.add_css_class("caption-heading");
            sender_label.add_css_class("video-note-sender");

            let overlay = gtk::Overlay::builder()
                .width_request(VIDEO_NOTE_SIZE)
                .height_request(VIDEO_NOTE_SIZE)
                .halign(gtk::Align::Start)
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
            picture.add_css_class("video-note-circle");
            frame.append(&picture);

            let duration_label = gtk::Label::builder()
                .halign(gtk::Align::Start)
                .valign(gtk::Align::End)
                .margin_start(10)
                .margin_bottom(10)
                .build();
            duration_label.add_css_class("osd-indicator");

            let indicators: ui::MessageIndicators = glib::Object::new();
            indicators.set_halign(gtk::Align::End);
            indicators.set_valign(gtk::Align::End);
            indicators.set_margin_end(10);
            indicators.set_margin_bottom(10);

            overlay.set_child(Some(&frame));
            overlay.add_overlay(&duration_label);
            overlay.add_overlay(&indicators);

            let click = gtk::GestureClick::new();
            click.connect_released(clone!(
                #[weak]
                obj,
                move |_, _, _, _| {
                    obj.on_clicked();
                }
            ));
            overlay.add_controller(click);

            let reactions = ui::MessageReactions::new();
            reactions.set_visible(false);

            root_box.append(&sender_label);
            root_box.append(&overlay);
            root_box.append(&reactions);
            root_box.set_parent(&*obj);

            self.root_box.replace(Some(root_box));
            self.sender_label.replace(Some(sender_label));
            self.picture.replace(Some(picture));
            self.duration_label.replace(Some(duration_label));
            self.indicators.replace(Some(indicators));
            self.reactions.replace(Some(reactions));
        }

        fn dispose(&self) {
            self.obj().stop_and_release_media();
            if let Some(root_box) = self.root_box.borrow_mut().take() {
                root_box.unparent();
            }
        }
    }

    impl WidgetImpl for MessageVideoNote {
        fn unmap(&self) {
            self.obj().stop_and_release_media();
            self.parent_unmap();
        }
    }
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
        self.stop_and_release_media();
        imp.thumbnail.replace(None);

        if let Some(indicators) = imp.indicators.borrow().as_ref() {
            indicators.set_message(message.upcast_ref());
        }
        if let Some(reactions) = imp.reactions.borrow().as_ref() {
            reactions.update_from_message(message);
        }

        let show_sender = !message.is_outgoing()
            && matches!(
                message.chat_().chat_type(),
                model::ChatType::BasicGroup(_)
            )
            || (!message.is_outgoing()
                && matches!(
                    message.chat_().chat_type(),
                    model::ChatType::Supergroup(ref sg) if !sg.is_channel()
                ));
        if let Some(sender_label) = imp.sender_label.borrow().as_ref() {
            if show_sender {
                let name = match message.sender() {
                    model::MessageSender::User(u) => crate::strings::user_display_name(&u, true),
                    model::MessageSender::Chat(c) => c.title(),
                };
                sender_label.set_label(&name);
                sender_label.set_visible(true);
            } else {
                sender_label.set_visible(false);
            }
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
                        imp.thumbnail.replace(Some(tex.clone().upcast()));
                        pic.set_paintable(Some(&tex));
                    }
                }
            }
            if let Some(thumb) = data.video_note.thumbnail {
                let session = message.chat_().session_();
                let thumb_id = thumb.file.id;
                let message_id = message.id();
                if !thumb.file.local.path.is_empty() {
                    if let Some(tex) = utils::get_cached_small_texture(&thumb.file.local.path) {
                        imp.thumbnail.replace(Some(tex.clone()));
                        if let Some(pic) = imp.picture.borrow().as_ref() {
                            pic.set_paintable(Some(&tex));
                        }
                        self.notify("message");
                        return;
                    }
                }
                if utils::is_valid_local_file(&thumb.file) {
                    self.load_thumbnail(thumb.file.local.path, thumb_id, message_id, session, true);
                } else {
                    utils::spawn(clone!(
                        #[weak(rename_to = obj)]
                        self,
                        #[weak]
                        session,
                        async move {
                            if let Ok(file) = session.download_file(thumb_id).await {
                                obj.load_thumbnail(
                                    file.local.path,
                                    thumb_id,
                                    message_id,
                                    session,
                                    false,
                                );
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
    fn load_thumbnail(
        &self,
        path: String,
        file_id: i32,
        message_id: i64,
        session: model::ClientStateSession,
        allow_retry: bool,
    ) {
        utils::spawn(clone!(
            #[weak(rename_to = obj)]
            self,
            #[weak]
            session,
            async move {
                let path_key = path.clone();
                let result = gio::spawn_blocking(move || utils::decode_image_from_path(&path))
                    .await
                    .unwrap();
                let still_valid = obj.imp().media_file.borrow().is_none()
                    && obj
                        .imp()
                        .message
                        .upgrade()
                        .is_some_and(|m| m.id() == message_id);
                if !still_valid {
                    return;
                }
                match result {
                    Ok(texture) => {
                        let tex: gdk::Texture = texture.upcast();
                        utils::put_cached_small_texture(path_key, tex.clone());
                        obj.imp().thumbnail.replace(Some(tex.clone()));
                        if let Some(pic) = obj.imp().picture.borrow().as_ref() {
                            pic.set_paintable(Some(&tex));
                        }
                    }
                    Err(e) => {
                        log::warn!("Failed to decode video note thumbnail: {e:?}");
                        if allow_retry {
                            if let Ok(file) = session.download_file(file_id).await {
                                obj.load_thumbnail(
                                    file.local.path,
                                    file_id,
                                    message_id,
                                    session,
                                    false,
                                );
                            }
                        }
                    }
                }
            }
        ));
    }

    fn on_clicked(&self) {
        haptics::trigger("button-pressed");
        let imp = self.imp();
        if let Some(media) = imp.media_file.borrow().as_ref() {
            let next = !media.is_playing();
            if next {
                crate::audio_player::register_playing(media);
            }
            media.set_playing(next);
            return;
        }
        let Some(message) = imp.message.upgrade() else {
            return;
        };
        if let tdlib::enums::MessageContent::MessageVideoNote(data) = message.content().0 {
            let file = data.video_note.video;
            if utils::is_valid_local_file(&file) {
                self.play_file(&file.local.path);
            } else {
                let session = message.chat_().session_();
                let file_id = file.id;
                utils::spawn(clone!(
                    #[weak(rename_to = obj)]
                    self,
                    async move {
                        if let Ok(f) = session.download_file(file_id).await {
                            if utils::is_valid_local_file(&f) {
                                obj.play_file(&f.local.path);
                            }
                        }
                    }
                ));
            }
        }
    }

    fn stop_and_release_media(&self) {
        let imp = self.imp();
        if let Some(media) = imp.media_file.borrow_mut().take() {
            utils::release_media_file(media);
        }
        if let Some(pic) = imp.picture.borrow().as_ref() {
            pic.set_paintable(imp.thumbnail.borrow().as_ref());
        }
    }

    fn play_file(&self, path: &str) {
        self.stop_and_release_media();
        let imp = self.imp();
        let media = gtk::MediaFile::for_file(&gio::File::for_path(path));
        crate::audio_player::register_playing(&media);
        media.set_loop(false);
        media.connect_ended_notify(clone!(
            #[weak(rename_to = obj)]
            self,
            move |m| {
                if m.is_ended() {
                    obj.stop_and_release_media();
                }
            }
        ));
        media.set_playing(true);
        if let Some(pic) = imp.picture.borrow().as_ref() {
            pic.set_paintable(Some(&media));
        }
        imp.media_file.replace(Some(media));
    }
}
