use std::cell::Cell;
use std::cell::RefCell;

use adw::prelude::*;
use adw::subclass::prelude::*;
use glib::clone;
use gtk::gio;
use gtk::glib;

use crate::model;
use crate::utils;

mod imp {
    use super::*;

    #[derive(Debug, Default, glib::Properties)]
    #[properties(wrapper_type = super::Sticker)]
    pub(crate) struct Sticker {
        pub(super) file_id: Cell<i32>,
        pub(super) aspect_ratio: Cell<f64>,
        pub(super) child: RefCell<Option<gtk::Widget>>,
        pub(super) media_file: RefCell<Option<gtk::MediaFile>>,
        pub(super) webm_path: RefCell<Option<String>>,
        pub(super) looped: Cell<bool>,

        #[property(get, set = Self::set_longer_side_size)]
        pub(super) longer_side_size: Cell<i32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Sticker {
        const NAME: &'static str = "PaplSticker";
        type Type = super::Sticker;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Sticker {
        fn properties() -> &'static [glib::ParamSpec] {
            Self::derived_properties()
        }

        fn set_property(&self, id: usize, value: &glib::Value, pspec: &glib::ParamSpec) {
            Self::derived_set_property(self, id, value, pspec)
        }

        fn property(&self, id: usize, pspec: &glib::ParamSpec) -> glib::Value {
            Self::derived_property(self, id, pspec)
        }

        fn dispose(&self) {
            self.obj().release_media();
            if let Some(child) = self.child.replace(None) {
                child.unparent()
            }
        }
    }

    impl WidgetImpl for Sticker {
        fn map(&self) {
            self.parent_map();
            if let Some(child) = self.child.borrow().as_ref() {
                if let Some(animation) = child.downcast_ref::<rlt::Animation>() {
                    if self.looped.get() && !animation.is_playing() {
                        animation.play();
                    }
                }
            }
            if self.media_file.borrow().is_none() {
                if let Some(path) = self.webm_path.borrow().clone() {
                    if std::path::Path::new(&path).is_file() {
                        self.obj().start_webm(&path, self.looped.get());
                    }
                }
            }
        }

        fn unmap(&self) {
            if let Some(child) = self.child.borrow().as_ref() {
                if let Some(animation) = child.downcast_ref::<rlt::Animation>() {
                    if animation.is_playing() {
                        animation.pause();
                    }
                }
            }
            self.obj().release_media();
            self.parent_unmap();
        }
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            let size = self.longer_side_size.get();
            let raw = self.aspect_ratio.get();
            let aspect_ratio = if raw.is_finite() && raw > 0.0 {
                raw
            } else {
                1.0
            };

            let min_size = 1;

            let size = if let gtk::Orientation::Horizontal = orientation {
                if aspect_ratio >= 1.0 {
                    size
                } else {
                    (size as f64 * aspect_ratio) as i32
                }
            } else if aspect_ratio >= 1.0 {
                (size as f64 / aspect_ratio) as i32
            } else {
                size
            }
            .max(min_size);

            (size, size, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            if let Some(child) = &*self.child.borrow() {
                child.allocate(width, height, baseline, None);
            }
        }
    }

    impl Sticker {
        fn set_longer_side_size(&self, size: i32) {
            self.longer_side_size.set(size);
            self.obj().queue_resize();
        }
    }
}

glib::wrapper! {
    pub(crate) struct Sticker(ObjectSubclass<imp::Sticker>)
        @extends gtk::Widget;
}

impl Sticker {
    pub(crate) fn update_sticker(
        &self,
        sticker: tdlib::types::Sticker,
        looped: bool,
        session: model::ClientStateSession,
    ) {
        let imp = self.imp();

        let file_id = sticker.sticker.id;
        if self.imp().file_id.replace(file_id) == file_id {
            return;
        }

        // TODO: draw sticker outline with cairo
        self.imp().webm_path.replace(None);
        self.imp().looped.set(looped);
        self.release_media();
        self.set_child(None);

        let aspect_ratio = utils::safe_aspect_ratio(sticker.width, sticker.height);
        imp.aspect_ratio.set(aspect_ratio);

        let format = sticker.format;

        utils::spawn(clone!(
            #[weak(rename_to = obj)]
            self,
            #[weak]
            session,
            async move {
                if utils::is_valid_local_file(&sticker.sticker) {
                    obj.load_sticker(
                        sticker.sticker.local.path,
                        file_id,
                        looped,
                        format,
                        &session,
                        true,
                    )
                    .await;
                } else {
                    obj.download_sticker(file_id, &session, looped, format, false)
                        .await
                }
            }
        ));
    }

    pub(crate) fn play_animation(&self) {
        if let Some(animation) = &*self.imp().child.borrow() {
            if let Some(animation) = animation.downcast_ref::<rlt::Animation>() {
                if !animation.is_playing() {
                    animation.play();
                }
            }
        }
    }

    async fn download_sticker(
        &self,
        file_id: i32,
        session: &model::ClientStateSession,
        looped: bool,
        format: tdlib::enums::StickerFormat,
        allow_retry: bool,
    ) {
        match session.download_file(file_id).await {
            Ok(file) => {
                self.load_sticker(file.local.path, file_id, looped, format, session, allow_retry)
                    .await;
            }
            Err(e) => {
                log::warn!("Failed to download a sticker: {e:?}");
            }
        }
    }

    async fn load_sticker(
        &self,
        path: String,
        file_id: i32,
        looped: bool,
        format: tdlib::enums::StickerFormat,
        session: &model::ClientStateSession,
        allow_retry: bool,
    ) {
        let widget: gtk::Widget = match format {
            tdlib::enums::StickerFormat::Tgs => {
                if !std::path::Path::new(&path).is_file() {
                    if allow_retry {
                        utils::spawn(clone!(
                            #[weak(rename_to = obj)]
                            self,
                            #[weak]
                            session,
                            async move {
                                obj.download_sticker(file_id, &session, looped, format, false)
                                    .await;
                            }
                        ));
                    }
                    return;
                }
                let animation = rlt::Animation::from_filename(&path);
                animation.set_loop(looped);
                animation.use_cache(looped);
                animation.play();
                animation.upcast()
            }
            tdlib::enums::StickerFormat::Webp => {
                let result = gio::spawn_blocking(move || utils::decode_image_from_path(&path))
                    .await
                    .unwrap();

                match result {
                    Ok(texture) => {
                        if self.imp().file_id.get() == file_id {
                            self.imp().aspect_ratio.set(utils::safe_aspect_ratio(
                                texture.width(),
                                texture.height(),
                            ));
                            self.queue_resize();
                        }
                        let picture = gtk::Picture::new();
                        picture.set_paintable(Some(&texture));
                        picture.upcast()
                    }
                    Err(e) => {
                        log::warn!("Error decoding a sticker: {e:?}");
                        if allow_retry {
                            utils::spawn(clone!(
                                #[weak(rename_to = obj)]
                                self,
                                #[weak]
                                session,
                                async move {
                                    obj.download_sticker(file_id, &session, looped, format, false)
                                        .await;
                                }
                            ));
                        }
                        return;
                    }
                }
            }
            tdlib::enums::StickerFormat::Webm => {
                if !std::path::Path::new(&path).is_file() {
                    if allow_retry {
                        utils::spawn(clone!(
                            #[weak(rename_to = obj)]
                            self,
                            #[weak]
                            session,
                            async move {
                                obj.download_sticker(file_id, &session, looped, format, false)
                                    .await;
                            }
                        ));
                    }
                    return;
                }
                self.imp().webm_path.replace(Some(path.clone()));
                self.imp().looped.set(looped);
                let picture = gtk::Picture::new();
                if self.imp().file_id.get() == file_id {
                    self.set_child(Some(picture.upcast()));
                    if self.is_mapped() {
                        self.start_webm(&path, looped);
                    }
                }
                return;
            }
        };

        // Skip if widget was recycled by ListView
        if self.imp().file_id.get() == file_id {
            self.set_child(Some(widget));
        }
    }

    fn start_webm(&self, path: &str, looped: bool) {
        self.release_media();
        let media = gtk::MediaFile::for_filename(path);
        media.set_muted(true);
        media.set_loop(looped);
        media.play();
        if let Some(pic) = self
            .imp()
            .child
            .borrow()
            .as_ref()
            .and_then(|c| c.downcast_ref::<gtk::Picture>())
        {
            pic.set_paintable(Some(&media));
        }
        self.imp().media_file.replace(Some(media));
    }

    fn release_media(&self) {
        if let Some(pic) = self
            .imp()
            .child
            .borrow()
            .as_ref()
            .and_then(|c| c.downcast_ref::<gtk::Picture>())
        {
            pic.set_paintable(gtk::gdk::Paintable::NONE);
        }
        if let Some(media) = self.imp().media_file.borrow_mut().take() {
            utils::release_media_file(media);
        }
    }

    fn set_child(&self, child: Option<gtk::Widget>) {
        let imp = self.imp();

        if child.is_none() {
            self.release_media();
        }

        if let Some(ref child) = child {
            child.set_parent(self);
        }

        if let Some(old) = imp.child.replace(child) {
            old.unparent()
        }
    }
}
