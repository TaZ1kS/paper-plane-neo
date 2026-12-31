mod file_status;
mod status_indicator;

use std::cell::RefCell;
use std::sync::OnceLock;

use file_status::FileStatus;
use glib::clone;
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::CompositeTemplate;

pub(crate) use self::status_indicator::StatusIndicator;
use crate::model;
use crate::ui;
use crate::ui::MessageBaseExt;
use crate::utils;

mod imp {
    use super::*;

    #[derive(Debug, Default, CompositeTemplate)]
    #[template(resource = "/app/drey/paper-plane/ui/session/content/message_row/document/mod.ui")]
    pub(crate) struct MessageDocument {
        pub(super) bindings: RefCell<Vec<gtk::ExpressionWatch>>,
        pub(super) handler_id: RefCell<Option<glib::SignalHandlerId>>,
        pub(super) status_handler_id: RefCell<Option<glib::SignalHandlerId>>,
        pub(super) message: glib::WeakRef<model::Message>,
        #[template_child]
        pub(super) message_bubble: TemplateChild<ui::MessageBubble>,
        #[template_child]
        pub(super) file_box: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) click: TemplateChild<gtk::GestureClick>,
        #[template_child]
        pub(super) file_thumbnail_picture: TemplateChild<gtk::Picture>,
        #[template_child]
        pub(super) status_indicator: TemplateChild<ui::MessageDocumentStatusIndicator>,
        #[template_child]
        pub(super) file_name_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) file_size_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) save_button: TemplateChild<gtk::Button>,
        pub(super) save_handler_id: RefCell<Option<glib::SignalHandlerId>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for MessageDocument {
        const NAME: &'static str = "PaplMessageDocument";
        type Type = super::MessageDocument;
        type ParentType = ui::MessageBase;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for MessageDocument {
        fn properties() -> &'static [glib::ParamSpec] {
            static PROPERTIES: OnceLock<Vec<glib::ParamSpec>> = OnceLock::new();
            PROPERTIES.get_or_init(|| {
                vec![glib::ParamSpecObject::builder::<glib::Object>("message")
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

        fn dispose(&self) {
            let mut bindings = self.bindings.borrow_mut();
            while let Some(binding) = bindings.pop() {
                binding.unwatch();
            }
            if let (Some(msg), Some(handler_id)) = (self.message.upgrade(), self.handler_id.take()) {
                msg.disconnect(handler_id);
            }
        }
    }

    impl WidgetImpl for MessageDocument {}
    impl ui::MessageBaseImpl for MessageDocument {}
}

glib::wrapper! {
    pub(crate) struct MessageDocument(ObjectSubclass<imp::MessageDocument>)
        @extends gtk::Widget, ui::MessageBase;
}

impl ui::MessageBaseExt for MessageDocument {
    type Message = model::Message;

    fn set_message(&self, message: &Self::Message) {
        let imp = self.imp();

        let old_message = imp.message.upgrade();
        if old_message.as_ref() == Some(message) {
            return;
        }

        if let (Some(old_msg), Some(old_handler)) = (old_message, imp.handler_id.take()) {
            old_msg.disconnect(old_handler);
        }

        let mut bindings = imp.bindings.borrow_mut();

        while let Some(binding) = bindings.pop() {
            binding.unwatch();
        }
        drop(bindings);

        imp.message.set(Some(message));
        imp.message_bubble.update_from_message(message, false);

        let handler_id = message.connect_content_notify(clone!(
            #[weak(rename_to = obj)]
            self,
            move |message| {
                obj.update_document(message);
            }
        ));
        imp.handler_id.replace(Some(handler_id));
        self.update_document(message);

        self.notify("message");
    }
}

impl MessageDocument {
    fn update_document(&self, message: &model::Message) {
        if let tdlib::enums::MessageContent::MessageDocument(data) = message.content().0 {
            let imp = self.imp();

            let message_text = utils::parse_formatted_text(data.caption);
            imp.message_bubble.set_label(message_text);

            imp.file_name_label.set_label(&data.document.file_name);

            let session = message.chat_().session_();

            self.try_load_thumbnail(message);
            self.update_status(data.document.document, session);
        }
    }

    fn update_status(
        &self,
        file: tdlib::types::File,
        session: model::ClientStateSession,
    ) -> FileStatus {
        let status = FileStatus::from(&file);

        let size = file.size.max(file.expected_size) as u64;

        self.update_size_label(status, size);
        self.update_button(file, session, status);

        status
    }

    fn update_button(
        &self,
        file: tdlib::types::File,
        session: model::ClientStateSession,
        status: FileStatus,
    ) {
        let imp = self.imp();
        let click = &*imp.click;
        let file_id = file.id;

        imp.status_indicator.set_status(status);
        let handler_id = match status {
            FileStatus::Downloading(_) | FileStatus::Uploading(_) => {
                return;
            }
            FileStatus::CanBeDownloaded => {
                // Download file
                click.connect_released(clone!(
                    #[weak(rename_to = obj)]
                    self,
                    #[weak]
                    session,
                    move |click, _, _, _| {
                        // TODO: Fix bug mentioned here
                        // https://github.com/paper-plane-developers/paper-plane/pull/372#discussion_r968841370
                        session.download_file_with_updates(
                            file_id,
                            clone!(
                                #[weak]
                                obj,
                                #[weak]
                                session,
                                move |file| {
                                    obj.update_status(file, session);
                                }
                            ),
                        );

                        let imp = obj.imp();

                        imp.status_indicator
                            .set_status(FileStatus::Downloading(0.0));
                        let handler_id = click.connect_released(clone!(
                            #[weak]
                            session,
                            move |_, _, _, _| {
                                session.cancel_download_file(file_id);
                            }
                        ));
                        if let Some(handler_id) = imp.status_handler_id.replace(Some(handler_id)) {
                            click.disconnect(handler_id);
                        }
                    }
                ))
            }
            FileStatus::Downloaded => {
                // Open file via FileLauncher and expose "Save As..." button.
                if imp.file_thumbnail_picture.paintable().is_some() {
                    imp.status_indicator.set_visible(false);
                }
                let gio_file = gio::File::for_path(&file.local.path);
                let suggested_name = imp.file_name_label.label().to_string();
                let save_btn = &*imp.save_button;
                save_btn.set_visible(true);
                if let Some(old_id) = imp.save_handler_id.take() {
                    save_btn.disconnect(old_id);
                }
                let gio_for_save = gio_file.clone();
                let save_id = save_btn.connect_clicked(clone!(
                    #[weak(rename_to = obj)]
                    self,
                    move |_| {
                        let dialog = gtk::FileDialog::builder()
                            .title("Save File")
                            .initial_name(&suggested_name)
                            .build();
                        let parent = obj.root().and_then(|r| r.downcast::<gtk::Window>().ok());
                        let src = gio_for_save.clone();
                        dialog.save(
                            parent.as_ref(),
                            gio::Cancellable::NONE,
                            move |res| {
                                if let Ok(dest) = res {
                                    if let Err(e) = src.copy(
                                        &dest,
                                        gio::FileCopyFlags::OVERWRITE,
                                        gio::Cancellable::NONE,
                                        None,
                                    ) {
                                        log::warn!("Failed to save file: {:?}", e);
                                    }
                                }
                            },
                        );
                    }
                ));
                imp.save_handler_id.replace(Some(save_id));

                click.connect_released(clone!(
                    #[weak(rename_to = obj)]
                    self,
                    move |_, _, _, _| {
                        let launcher = gtk::FileLauncher::new(Some(&gio_file));
                        let parent = obj.root().and_then(|r| r.downcast::<gtk::Window>().ok());
                        launcher.launch(parent.as_ref(), gio::Cancellable::NONE, |res| {
                            if let Err(err) = res {
                                log::error!("Failed to open file: {}", err);
                            }
                        });
                    }
                ))
            }
        };

        if let Some(handler_id) = imp.status_handler_id.replace(Some(handler_id)) {
            click.disconnect(handler_id);
        }
    }

    fn update_size_label(&self, status: FileStatus, size: u64) {
        let size_label = &self.imp().file_size_label;

        match status {
            FileStatus::Downloading(progress) | FileStatus::Uploading(progress) => {
                let downloaded = glib::format_size((size as f64 * progress) as u64);
                let full_size = glib::format_size(size);

                size_label.set_label(&format!("{downloaded} / {full_size}"));
            }
            FileStatus::CanBeDownloaded | FileStatus::Downloaded => {
                size_label.set_label(&glib::format_size(size));
            }
        }
    }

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
                // Decode via `image` crate so WebP/PNG/JPEG thumbnails all render (#516).
                let result = gio::spawn_blocking(move || utils::decode_image_from_path(&path))
                    .await
                    .unwrap();

                let same_msg = obj
                    .imp()
                    .message
                    .upgrade()
                    .is_some_and(|m| m.id() == message_id);
                if !same_msg {
                    return;
                }

                match result {
                    Ok(texture) => {
                        obj.imp()
                            .file_thumbnail_picture
                            .set_paintable(Some(&texture));
                    }
                    Err(e) => {
                        log::warn!("Failed to decode document thumbnail: {e:?}");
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

    fn try_load_thumbnail(&self, message: &model::Message) {
        if let tdlib::enums::MessageContent::MessageDocument(data) = message.content().0 {
            let imp = self.imp();
            if let Some(thumbnail) = data.document.thumbnail {
                imp.status_indicator.set_masked(false);
                imp.file_thumbnail_picture.set_visible(true);
                imp.file_box.add_css_class("with-thumbnail");
                let session = message.chat_().session_();
                let thumb_id = thumbnail.file.id;
                let message_id = message.id();

                if utils::is_valid_local_file(&thumbnail.file) {
                    self.load_thumbnail(
                        thumbnail.file.local.path,
                        thumb_id,
                        message_id,
                        session,
                        true,
                    );
                } else {
                    if let Some(minithumbnail) = data.document.minithumbnail {
                        if let Ok(tex) = gdk::Texture::from_bytes(&glib::Bytes::from_owned(
                            glib::base64_decode(&minithumbnail.data),
                        )) {
                            imp.file_thumbnail_picture.set_paintable(Some(&tex));
                        }
                    }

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
            } else {
                imp.status_indicator.set_masked(true);
                imp.file_thumbnail_picture.set_visible(false);
                imp.file_thumbnail_picture
                    .set_paintable(gdk::Paintable::NONE);
            }
        }
    }
}
