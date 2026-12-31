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
            if let (Some(msg), Some(handler_id)) = (self.message.upgrade(), self.handler_id.take()) {
                msg.disconnect(handler_id);
            }
        }
    }

    impl WidgetImpl for MessageVideo {}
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

        let (caption, file, thumbnail, aspect_ratio, minithumbnail) =
            if let tdlib::enums::MessageContent::MessageAnimation(data) = content {
                imp.indicator.set_label("▶ GIF");
                imp.is_animation.set(true);
                (
                    data.caption,
                    data.animation.animation,
                    data.animation.thumbnail,
                    utils::safe_aspect_ratio(data.animation.width, data.animation.height),
                    data.animation.minithumbnail,
                )
            } else if let tdlib::enums::MessageContent::MessageVideo(data) = content {
                self.update_remaining_time(data.video.duration as i64);
                imp.is_animation.set(false);
                (
                    data.caption,
                    data.video.video,
                    data.video.thumbnail,
                    utils::safe_aspect_ratio(data.video.width, data.video.height),
                    data.video.minithumbnail,
                )
            } else {
                return;
            };

        let caption = utils::parse_formatted_text(caption);
        imp.message_bubble.set_label(caption);

        imp.picture.set_aspect_ratio(aspect_ratio);

        let is_local = utils::is_valid_local_file(&file);
        if is_local {
            imp.loaded_path.replace(Some(file.local.path));
        }

        // Always render a lightweight thumbnail instead of spawning live GStreamer pipelines in chat rows.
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

        if let Some(thumb) = thumbnail {
            let thumb_id = thumb.file.id;
            let message_id = self.imp().message.upgrade().map(|m| m.id());
            let cached = if !thumb.file.local.path.is_empty() {
                utils::get_cached_small_texture(&thumb.file.local.path)
            } else {
                None
            };
            if let Some(tex) = cached {
                imp.picture.set_paintable(Some(&tex));
            } else if utils::is_valid_local_file(&thumb.file) {
                self.load_thumbnail(thumb.file.local.path, thumb_id, message_id, session, true);
            } else {
                utils::spawn(clone!(
                    #[weak(rename_to = obj)]
                    self,
                    #[weak]
                    session,
                    async move {
                        if let Ok(f) = session.download_file(thumb_id).await {
                            obj.load_thumbnail(f.local.path, thumb_id, message_id, &session, false);
                        }
                    }
                ));
            }
        }

        let file_id = file.id;
        let auto_dl = utils::app_settings().boolean("auto-download-videos");
        if !is_local && (auto_dl || imp.is_animation.get()) {
            utils::spawn(clone!(
                #[weak(rename_to = obj)]
                self,
                #[weak]
                session,
                async move {
                    if let Ok(f) = session.download_file(file_id).await {
                        if utils::is_valid_local_file(&f) {
                            obj.imp().loaded_path.replace(Some(f.local.path));
                        }
                    }
                }
            ));
        }
    }

    fn load_thumbnail(
        &self,
        path: String,
        file_id: i32,
        expected_msg_id: Option<i64>,
        session: &model::ClientStateSession,
        allow_retry: bool,
    ) {
        utils::spawn(clone!(
            #[weak(rename_to = obj)]
            self,
            #[weak]
            session,
            async move {
                let path_key = path.clone();
                let result = gtk::gio::spawn_blocking(move || utils::decode_image_from_path(&path))
                    .await
                    .unwrap();
                if expected_msg_id.is_some()
                    && obj.imp().message.upgrade().map(|m| m.id()) != expected_msg_id
                {
                    return;
                }
                match result {
                    Ok(texture) => {
                        let tex: gdk::Texture = texture.upcast();
                        utils::put_cached_small_texture(path_key, tex.clone());
                        obj.imp().picture.set_paintable(Some(&tex));
                    }
                    Err(e) => {
                        log::warn!("Failed to decode video thumbnail: {e:?}");
                        if allow_retry {
                            if let Ok(f) = session.download_file(file_id).await {
                                obj.load_thumbnail(
                                    f.local.path,
                                    file_id,
                                    expected_msg_id,
                                    &session,
                                    false,
                                );
                            }
                        }
                    }
                }
            }
        ));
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
        let prev_label = imp.indicator.label().to_string();
        imp.indicator.set_label("…");
        utils::spawn(clone!(
            #[weak(rename_to = obj)]
            self,
            #[weak]
            window,
            #[weak]
            session,
            async move {
                match session.download_file(file_id).await {
                    Ok(file) if utils::is_valid_local_file(&file) => {
                        let path = file.local.path;
                        obj.imp().loaded_path.replace(Some(path.clone()));
                        obj.imp().indicator.set_label(&prev_label);
                        ui::MediaViewer::present_video(&window, &path, caption);
                    }
                    _ => {
                        obj.imp().indicator.set_label(&prev_label);
                    }
                }
            }
        ));
    }

    fn update_remaining_time(&self, time: i64) {
        let imp = self.imp();
        let seconds = time % 60;
        let minutes = (time % (60 * 60)) / 60;
        let hours = time / (60 * 60);

        if hours > 0 {
            imp.indicator
                .set_label(&format!("▶ {hours}:{minutes:02}:{seconds:02}"));
        } else {
            imp.indicator
                .set_label(&format!("▶ {minutes}:{seconds:02}"));
        }
    }
}
