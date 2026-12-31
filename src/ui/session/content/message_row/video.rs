use std::cell::Cell;
use std::cell::RefCell;
use std::sync::OnceLock;

use glib::clone;
use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::CompositeTemplate;

use crate::haptics;
use crate::model;
use crate::ui;
use crate::ui::MessageBaseExt;
use crate::utils;

mod imp {
    use super::*;

    #[derive(Debug, Default, CompositeTemplate)]
    #[template(resource = "/app/drey/paper-plane/ui/session/content/message_row/video.ui")]
    pub(crate) struct MessageVideo {
        pub(super) handler_id: RefCell<Option<glib::SignalHandlerId>>,
        pub(super) message: glib::WeakRef<model::Message>,
        pub(super) is_animation: Cell<bool>,
        pub(super) loaded_path: RefCell<Option<String>>,
        pub(super) media_file: RefCell<Option<gtk::MediaFile>>,
        #[template_child]
        pub(super) message_bubble: TemplateChild<ui::MessageBubble>,
        #[template_child]
        pub(super) picture: TemplateChild<ui::MediaPicture>,
        #[template_child]
        pub(super) indicator: TemplateChild<gtk::Label>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for MessageVideo {
        const NAME: &'static str = "PaplMessageVideo";
        type Type = super::MessageVideo;
        type ParentType = ui::MessageBase;

        fn class_init(klass: &mut Self::Class) {
            Self::bind_template(klass);
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for MessageVideo {
        fn properties() -> &'static [glib::ParamSpec] {
            static PROPERTIES: OnceLock<Vec<glib::ParamSpec>> = OnceLock::new();
            PROPERTIES.get_or_init(|| {
                vec![glib::ParamSpecObject::builder::<model::Message>("message")
                    .explicit_notify()
                    .build()]
            })
        }

        fn set_property(&self, _id: usize, value: &glib::Value, pspec: &glib::ParamSpec) {
            let obj = self.obj();

            match pspec.name() {
                "message" => obj.set_message(value.get().unwrap()),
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
            let obj = self.obj().clone();
            let click = gtk::GestureClick::builder().button(1).build();
            click.connect_released(move |_, n_press, _, _| {
                if n_press == 1 {
                    obj.on_video_tapped();
                }
            });
            self.picture.add_controller(click);
        }

        fn dispose(&self) {
            if let Some(media) = self.media_file.borrow_mut().take() {
                media.set_playing(false);
            }
            if let (Some(msg), Some(handler_id)) = (self.message.upgrade(), self.handler_id.take()) {
                msg.disconnect(handler_id);
            }
        }
    }

    impl WidgetImpl for MessageVideo {
        fn unmap(&self) {
            if let Some(media) = self.media_file.borrow().as_ref() {
                if media.is_playing() {
                    media.set_playing(false);
                }
            }
            self.parent_unmap();
        }
    }
    impl ui::MessageBaseImpl for MessageVideo {}
}

glib::wrapper! {
    pub(crate) struct MessageVideo(ObjectSubclass<imp::MessageVideo>)
        @extends gtk::Widget, ui::MessageBase;
}

impl ui::MessageBaseExt for MessageVideo {
    type Message = model::Message;

    fn set_message(&self, message: &Self::Message) {
        let imp = self.imp();

        let old_message = imp.message.upgrade();
        if old_message.as_ref() == Some(message) {
            return;
        }

        if let Some(old_message) = old_message {
            let handler_id = imp.handler_id.take().unwrap();
            old_message.disconnect(handler_id);
        }

        imp.loaded_path.replace(None);
        if let Some(media) = imp.media_file.borrow_mut().take() {
            media.set_playing(false);
        }
        imp.message_bubble.update_from_message(message, true);

        let handler_id = message.connect_content_notify(clone!(
            #[weak(rename_to = obj)]
            self,
            move |message| {
                obj.update_content(message.content().0, &message.chat_().session_());
            }
        ));
        imp.handler_id.replace(Some(handler_id));

        self.update_content(message.content().0, &message.chat_().session_());

        imp.message.set(Some(message));
        self.notify("message");
    }
}

impl MessageVideo {
    fn update_content(
        &self,
        content: tdlib::enums::MessageContent,
        session: &model::ClientStateSession,
    ) {
        let imp = self.imp();

        let (caption, file, aspect_ratio, minithumbnail) =
            if let tdlib::enums::MessageContent::MessageAnimation(data) = content {
                imp.indicator.set_label("GIF");
                imp.is_animation.set(true);
                (
                    data.caption,
                    data.animation.animation,
                    utils::safe_aspect_ratio(data.animation.width, data.animation.height),
                    data.animation.minithumbnail,
                )
            } else if let tdlib::enums::MessageContent::MessageVideo(data) = content {
                self.update_remaining_time(data.video.duration as i64);
                imp.is_animation.set(false);
                (
                    data.caption,
                    data.video.video,
                    utils::safe_aspect_ratio(data.video.width, data.video.height),
                    data.video.minithumbnail,
                )
            } else {
                return;
            };

        let caption = utils::parse_formatted_text(caption);
        imp.message_bubble.set_label(caption);

        imp.picture.set_aspect_ratio(aspect_ratio);

        let file_id = file.id;
        let auto_dl = gtk::gio::Settings::new(crate::config::APP_ID).boolean("auto-download-videos");
        if utils::is_valid_local_file(&file) {
            self.load_video(&file.local.path, file_id, session, true);
        } else {
            imp.picture.set_paintable(
                minithumbnail
                    .and_then(|m| {
                        gdk::Texture::from_bytes(&glib::Bytes::from_owned(glib::base64_decode(
                            &m.data,
                        )))
                        .ok()
                    })
                    .as_ref(),
            );

            if auto_dl || imp.is_animation.get() {
                utils::spawn(clone!(
                    #[weak(rename_to = obj)]
                    self,
                    #[weak]
                    session,
                    async move {
                        obj.download_video(file_id, &session, false).await;
                    }
                ));
            } else {
                let current = imp.indicator.label().to_string();
                if !current.starts_with('▶') {
                    imp.indicator.set_label(&format!("▶ {current}"));
                }
            }
        }
    }

    async fn download_video(
        &self,
        file_id: i32,
        session: &model::ClientStateSession,
        allow_retry: bool,
    ) {
        match session.download_file(file_id).await {
            Ok(file) => {
                self.load_video(&file.local.path, file_id, session, allow_retry);
            }
            Err(e) => {
                log::warn!("Failed to download a video: {e:?}");
            }
        }
    }

    fn on_video_tapped(&self) {
        haptics::trigger("button-pressed");
        let imp = self.imp();
        let Some(window) = self.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let Some(msg) = imp.message.upgrade() else {
            return;
        };
        let (file_id, caption) = match msg.content().0 {
            tdlib::enums::MessageContent::MessageVideo(d) => (
                d.video.video.id,
                if d.caption.text.is_empty() {
                    None
                } else {
                    Some(d.caption.text)
                },
            ),
            tdlib::enums::MessageContent::MessageAnimation(d) => (
                d.animation.animation.id,
                if d.caption.text.is_empty() {
                    None
                } else {
                    Some(d.caption.text)
                },
            ),
            _ => return,
        };

        if let Some(path) = imp.loaded_path.borrow().clone() {
            if std::path::Path::new(&path).is_file() {
                ui::MediaViewer::present_video(&window, &path, caption);
                return;
            }
        }

        let session = msg.chat_().session_();
        imp.indicator.set_label("…");
        utils::spawn(clone!(
            #[weak(rename_to = obj)]
            self,
            #[weak]
            window,
            #[weak]
            session,
            async move {
                if let Ok(file) = session.download_file(file_id).await {
                    if utils::is_valid_local_file(&file) {
                        let path = file.local.path;
                        obj.load_video(&path, file_id, &session, false);
                        ui::MediaViewer::present_video(&window, &path, caption);
                    }
                }
            }
        ));
    }

    fn load_video(
        &self,
        path: &str,
        file_id: i32,
        session: &model::ClientStateSession,
        allow_retry: bool,
    ) {
        let imp = self.imp();
        imp.loaded_path.replace(Some(path.to_string()));

        let media = gtk::MediaFile::for_filename(path);
        media.set_muted(true);
        media.set_loop(true);

        media.connect_prepared_notify(clone!(
            #[weak(rename_to = obj)]
            self,
            move |media| {
                let ratio = media.intrinsic_aspect_ratio();
                if ratio.is_finite() && ratio > 0.0 {
                    obj.imp().picture.set_aspect_ratio(ratio);
                }
            }
        ));

        if allow_retry {
            let retried = std::cell::Cell::new(false);
            media.connect_error_notify(clone!(
                #[weak(rename_to = obj)]
                self,
                #[weak]
                session,
                move |media| {
                    if media.error().is_some() && !retried.replace(true) {
                        utils::spawn(clone!(
                            #[weak]
                            obj,
                            #[weak]
                            session,
                            async move {
                                obj.download_video(file_id, &session, false).await;
                            }
                        ));
                    }
                }
            ));
        }

        media.play();

        if !imp.is_animation.get() {
            media.connect_timestamp_notify(clone!(
                #[weak(rename_to = obj)]
                self,
                move |media| {
                    let time = (media.duration() - media.timestamp()) / i64::pow(10, 6);
                    obj.update_remaining_time(time);
                }
            ));
        }

        imp.picture.set_paintable(Some(&media));
        imp.media_file.replace(Some(media));
    }

    fn update_remaining_time(&self, time: i64) {
        let imp = self.imp();
        let seconds = time % 60;
        let minutes = (time % (60 * 60)) / 60;
        let hours = time / (60 * 60);

        if hours > 0 {
            imp.indicator
                .set_label(&format!("{hours}:{minutes:02}:{seconds:02}"));
        } else {
            imp.indicator.set_label(&format!("{minutes}:{seconds:02}"));
        }
    }
}
