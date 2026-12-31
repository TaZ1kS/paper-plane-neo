use std::cell::RefCell;
use std::sync::OnceLock;

use adw::prelude::*;
use glib::clone;
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::subclass::prelude::*;

use crate::model;
use crate::ui;
use crate::ui::MessageBaseExt;
use crate::utils;

mod imp {
    use super::*;

    #[derive(Debug, Default)]
    pub(crate) struct MessageAnimation {
        pub(super) message: glib::WeakRef<model::Message>,
        pub(super) bubble: RefCell<Option<ui::MessageBubble>>,
        pub(super) picture: RefCell<Option<gtk::Picture>>,
        pub(super) badge: RefCell<Option<gtk::Label>>,
        pub(super) thumbnail: RefCell<Option<gdk::Texture>>,
        pub(super) local_path: RefCell<Option<String>>,
        pub(super) media_file: RefCell<Option<gtk::MediaFile>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for MessageAnimation {
        const NAME: &'static str = "PaplMessageAnimation";
        type Type = super::MessageAnimation;
        type ParentType = ui::MessageBase;
    }

    impl ObjectImpl for MessageAnimation {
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
            bubble.add_css_class("media");

            let overlay = gtk::Overlay::new();
            let picture = gtk::Picture::builder()
                .can_shrink(true)
                .content_fit(gtk::ContentFit::Cover)
                .width_request(200)
                .height_request(140)
                .build();
            picture.add_css_class("gif-picture");

            let badge = gtk::Label::builder()
                .label("GIF")
                .halign(gtk::Align::Start)
                .valign(gtk::Align::Start)
                .margin_start(8)
                .margin_top(8)
                .build();
            badge.add_css_class("osd-indicator");

            overlay.set_child(Some(&picture));
            overlay.add_overlay(&badge);

            let click = gtk::GestureClick::new();
            click.connect_released(clone!(
                #[weak]
                obj,
                move |_, _, _, _| {
                    obj.toggle_or_download();
                }
            ));
            overlay.add_controller(click);

            bubble.set_suffix(Some(overlay.upcast_ref()));
            bubble.set_parent(&*obj);

            self.bubble.replace(Some(bubble));
            self.picture.replace(Some(picture));
            self.badge.replace(Some(badge));
        }

        fn dispose(&self) {
            self.obj().stop_and_release_media();
            if let Some(bubble) = self.bubble.borrow_mut().take() {
                bubble.unparent();
            }
        }
    }

    impl WidgetImpl for MessageAnimation {
        fn unmap(&self) {
            self.obj().stop_and_release_media();
            self.parent_unmap();
        }

        fn map(&self) {
            self.parent_map();
            if utils::app_settings().boolean("autoplay-gifs")
                && self.media_file.borrow().is_none()
            {
                if let Some(path) = self.local_path.borrow().clone() {
                    if std::path::Path::new(&path).is_file() {
                        self.obj().play_file(&path);
                    }
                }
            }
        }
    }
    impl ui::MessageBaseImpl for MessageAnimation {}
}

glib::wrapper! {
    pub(crate) struct MessageAnimation(ObjectSubclass<imp::MessageAnimation>)
        @extends gtk::Widget, ui::MessageBase;
}

impl ui::MessageBaseExt for MessageAnimation {
    type Message = model::Message;

    fn set_message(&self, message: &Self::Message) {
        let imp = self.imp();
        if imp.message.upgrade().as_ref() == Some(message) {
            return;
        }
        self.stop_and_release_media();
        imp.thumbnail.replace(None);
        imp.local_path.replace(None);

        if let Some(bubble) = imp.bubble.borrow().as_ref() {
            bubble.update_from_message(message, false);
        }
        imp.message.set(Some(message));

        if let tdlib::enums::MessageContent::MessageAnimation(data) = message.content().0 {
            if let Some(bubble) = imp.bubble.borrow().as_ref() {
                bubble.set_label(utils::parse_formatted_text(data.caption));
            }
            if let Some(pic) = imp.picture.borrow().as_ref() {
                if let Some(mini) = data.animation.minithumbnail {
                    if let Ok(tex) = gdk::Texture::from_bytes(&glib::Bytes::from_owned(
                        glib::base64_decode(&mini.data),
                    )) {
                        imp.thumbnail.replace(Some(tex.clone().upcast()));
                        pic.set_paintable(Some(&tex));
                    }
                }
            }
            let autoplay = utils::app_settings().boolean("autoplay-gifs");
            if utils::is_valid_local_file(&data.animation.animation) {
                let path = data.animation.animation.local.path;
                imp.local_path.replace(Some(path.clone()));
                if autoplay && self.is_mapped() {
                    self.play_file(&path);
                }
            } else if autoplay {
                let session = message.chat_().session_();
                let file_id = data.animation.animation.id;
                utils::spawn(clone!(
                    #[weak(rename_to = obj)]
                    self,
                    async move {
                        if let Ok(file) = session.download_file(file_id).await {
                            if utils::is_valid_local_file(&file) {
                                let path = file.local.path;
                                obj.imp().local_path.replace(Some(path.clone()));
                                if obj.is_mapped() {
                                    obj.play_file(&path);
                                }
                            }
                        }
                    }
                ));
            }
        }
        self.notify("message");
    }
}

impl MessageAnimation {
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
        media.set_loop(true);
        media.set_muted(true);
        media.set_playing(true);
        if let Some(pic) = imp.picture.borrow().as_ref() {
            pic.set_paintable(Some(&media));
        }
        imp.media_file.replace(Some(media));
    }

    fn toggle_or_download(&self) {
        if self.imp().media_file.borrow().is_some() {
            self.stop_and_release_media();
            return;
        }
        if let Some(path) = self.imp().local_path.borrow().clone() {
            if std::path::Path::new(&path).is_file() {
                self.play_file(&path);
                return;
            }
        }
        let Some(message) = self.imp().message.upgrade() else {
            return;
        };
        if let tdlib::enums::MessageContent::MessageAnimation(data) = message.content().0 {
            let session = message.chat_().session_();
            let file_id = data.animation.animation.id;
            utils::spawn(clone!(
                #[weak(rename_to = obj)]
                self,
                async move {
                    if let Ok(file) = session.download_file(file_id).await {
                        if utils::is_valid_local_file(&file) {
                            let path = file.local.path;
                            obj.imp().local_path.replace(Some(path.clone()));
                            if obj.is_mapped() {
                                obj.play_file(&path);
                            }
                        }
                    }
                }
            ));
        }
    }
}
