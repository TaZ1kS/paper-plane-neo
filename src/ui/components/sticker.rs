use std::cell::Cell;
use std::cell::RefCell;

use adw::prelude::*;
use adw::subclass::prelude::*;
use glib::clone;
use gtk::gdk;
use gtk::gio;
use gtk::glib;

use crate::model;
use crate::utils;

thread_local! {
    static ACTIVE_WEBM_STICKER: RefCell<glib::WeakRef<Sticker>> = RefCell::new(glib::WeakRef::new());
}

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
        pub(super) is_webm: Cell<bool>,
        pub(super) session: glib::WeakRef<model::ClientStateSession>,
        pub(super) thumbnail_texture: RefCell<Option<gdk::Texture>>,
        pub(super) emoji: RefCell<String>,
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
        if imp.file_id.replace(file_id) == file_id {
            return;
        }

        let is_webm = matches!(sticker.format, tdlib::enums::StickerFormat::Webm);
        imp.webm_path.replace(None);
        imp.is_webm.set(is_webm);
        imp.session.set(Some(&session));
        imp.thumbnail_texture.replace(None);
        imp.emoji.replace(sticker.emoji.clone());
        imp.looped.set(looped);
        self.release_media();
        self.set_child(None);

        let aspect_ratio = utils::safe_aspect_ratio(sticker.width, sticker.height);
        imp.aspect_ratio.set(aspect_ratio);

        let format = sticker.format;

        if is_webm {
            // Never auto-download or spawn GStreamer/VPX pipelines while scrolling.
            if utils::is_valid_local_file(&sticker.sticker) {
                imp.webm_path.replace(Some(sticker.sticker.local.path));
            }
            self.show_webm_placeholder_or_thumbnail(sticker.thumbnail, file_id, &session);
            return;
        }

        if matches!(format, tdlib::enums::StickerFormat::Webp) && !sticker.sticker.local.path.is_empty()
        {
            if let Some(texture) = utils::get_cached_small_texture(&sticker.sticker.local.path) {
                imp.aspect_ratio
                    .set(utils::safe_aspect_ratio(texture.width(), texture.height()));
                let picture = gtk::Picture::new();
                picture.set_can_shrink(true);
                picture.set_paintable(Some(&texture));
                self.set_child(Some(picture.upcast()));
                return;
            }
        }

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

    fn show_webm_placeholder_or_thumbnail(
        &self,
        thumbnail: Option<tdlib::types::Thumbnail>,
        file_id: i32,
        session: &model::ClientStateSession,
    ) {
        if let Some(thumb) = thumbnail {
            let is_raster = matches!(
                thumb.format,
                tdlib::enums::ThumbnailFormat::Jpeg
                    | tdlib::enums::ThumbnailFormat::Png
                    | tdlib::enums::ThumbnailFormat::Webp
            );
            if !is_raster {
                self.show_emoji_fallback();
                return;
            }
            if !thumb.file.local.path.is_empty() {
                if let Some(tex) = utils::get_cached_small_texture(&thumb.file.local.path) {
                    self.imp().thumbnail_texture.replace(Some(tex.clone()));
                    let picture = gtk::Picture::new();
                    picture.set_can_shrink(true);
                    picture.set_paintable(Some(&tex));
                    self.set_child(Some(picture.upcast()));
                    return;
                }
            }

            self.show_emoji_fallback();

            let thumb_id = thumb.file.id;
            let thumb_local = utils::is_valid_local_file(&thumb.file).then_some(thumb.file.local.path);
            utils::spawn(clone!(
                #[weak(rename_to = obj)]
                self,
                #[weak]
                session,
                async move {
                    let path = match thumb_local {
                        Some(p) => p,
                        None => match session.download_file(thumb_id).await {
                            Ok(f) if utils::is_valid_local_file(&f) => f.local.path,
                            _ => return,
                        },
                    };
                    let path_key = path.clone();
                    let Ok(result) =
                        gio::spawn_blocking(move || utils::decode_image_from_path(&path)).await
                    else {
                        return;
                    };
                    if let Ok(mem_tex) = result {
                        let tex: gdk::Texture = mem_tex.upcast();
                        utils::put_cached_small_texture(path_key, tex.clone());
                        if obj.imp().file_id.get() == file_id {
                            obj.imp().thumbnail_texture.replace(Some(tex.clone()));
                            if obj.imp().media_file.borrow().is_none() {
                                let picture = gtk::Picture::new();
                                picture.set_can_shrink(true);
                                picture.set_paintable(Some(&tex));
                                obj.set_child(Some(picture.upcast()));
                            }
                        }
                    }
                }
            ));
        } else {
            self.show_emoji_fallback();
        }
    }

    fn show_emoji_fallback(&self) {
        let emoji = self.imp().emoji.borrow().clone();
        let label = gtk::Label::new(Some(if emoji.is_empty() { "🎞" } else { &emoji }));
        label.set_halign(gtk::Align::Center);
        label.set_valign(gtk::Align::Center);
        let attrs = gtk::pango::AttrList::new();
        attrs.insert(gtk::pango::AttrFloat::new_scale(3.0));
        label.set_attributes(Some(&attrs));
        self.set_child(Some(label.upcast()));
    }

    pub(crate) fn play_animation(&self) {
        let imp = self.imp();
        if imp.is_webm.get() {
            if imp.media_file.borrow().is_some() {
                self.release_media();
                return;
            }

            if let Some(path) = imp.webm_path.borrow().clone() {
                if std::path::Path::new(&path).is_file() {
                    self.start_webm(&path, imp.looped.get());
                    return;
                }
            }

            let file_id = imp.file_id.get();
            let looped = imp.looped.get();
            if let Some(session) = imp.session.upgrade() {
                utils::spawn(clone!(
                    #[weak(rename_to = obj)]
                    self,
                    #[weak]
                    session,
                    async move {
                        if let Ok(file) = session.download_file(file_id).await {
                            if utils::is_valid_local_file(&file)
                                && obj.imp().file_id.get() == file_id
                            {
                                let path = file.local.path;
                                obj.imp().webm_path.replace(Some(path.clone()));
                                if obj.is_mapped() {
                                    obj.start_webm(&path, looped);
                                }
                            }
                        }
                    }
                ));
            }
            return;
        }

        if let Some(animation) = &*imp.child.borrow() {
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
                let path_key = path.clone();
                let result = gio::spawn_blocking(move || utils::decode_image_from_path(&path))
                    .await
                    .unwrap();

                match result {
                    Ok(mem_tex) => {
                        let texture: gdk::Texture = mem_tex.upcast();
                        utils::put_cached_small_texture(path_key, texture.clone());
                        if self.imp().file_id.get() == file_id {
                            self.imp().aspect_ratio.set(utils::safe_aspect_ratio(
                                texture.width(),
                                texture.height(),
                            ));
                            self.queue_resize();
                        }
                        let picture = gtk::Picture::new();
                        picture.set_can_shrink(true);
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
        // Ensure at most one WebM sticker runs a GStreamer pipeline at any time.
        ACTIVE_WEBM_STICKER.with(|slot| {
            if let Some(prev) = slot.borrow().upgrade() {
                if prev != *self {
                    prev.release_media();
                }
            }
            slot.borrow().set(Some(self));
        });
        let picture = if let Some(pic) = self
            .imp()
            .child
            .borrow()
            .as_ref()
            .and_then(|c| c.downcast_ref::<gtk::Picture>())
            .cloned()
        {
            pic
        } else {
            let pic = gtk::Picture::new();
            pic.set_can_shrink(true);
            self.set_child(Some(pic.clone().upcast()));
            pic
        };
        let media = gtk::MediaFile::for_filename(path);
        media.set_muted(true);
        media.set_loop(looped);
        media.play();
        picture.set_paintable(Some(&media));
        self.imp().media_file.replace(Some(media));
    }

    fn release_media(&self) {
        let Some(media) = self.imp().media_file.borrow_mut().take() else {
            return;
        };
        utils::release_media_file(media);
        ACTIVE_WEBM_STICKER.with(|slot| {
            let is_me = slot
                .borrow()
                .upgrade()
                .is_some_and(|active| active == *self);
            if is_me {
                slot.borrow().set(None);
            }
        });
        let thumb = self.imp().thumbnail_texture.borrow().clone();
        if let Some(pic) = self
            .imp()
            .child
            .borrow()
            .as_ref()
            .and_then(|c| c.downcast_ref::<gtk::Picture>())
        {
            pic.set_paintable(thumb.as_ref());
        } else if self.imp().is_webm.get() {
            if let Some(tex) = thumb {
                let pic = gtk::Picture::new();
                pic.set_can_shrink(true);
                pic.set_paintable(Some(&tex));
                self.set_child(Some(pic.upcast()));
            }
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
