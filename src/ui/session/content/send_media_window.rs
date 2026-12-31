use std::cell::OnceCell;
use std::cell::RefCell;
use std::path::Path;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::gettext;
use glib::clone;
use glib::subclass::Signal;
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::CompositeTemplate;

use crate::model;
use crate::ui;

const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "webp"];
const VIDEO_EXTS: &[&str] = &["mp4", "mkv", "webm", "mov"];
const AUDIO_EXTS: &[&str] = &["mp3", "ogg", "opus", "flac", "m4a", "wav"];

mod imp {
    use super::*;

    #[derive(Debug, Default, CompositeTemplate)]
    #[template(resource = "/app/drey/paper-plane/ui/session/content/send_media_window.ui")]
    pub(crate) struct SendMediaWindow {
        pub(super) chat: glib::WeakRef<model::Chat>,
        pub(super) paths: RefCell<Vec<String>>,
        pub(super) reply_to: OnceCell<i64>,
        pub(super) forum_topic_id: OnceCell<i32>,
        pub(super) emoji_chooser: RefCell<Option<gtk::EmojiChooser>>,
        #[template_child]
        pub(super) toast_overlay: TemplateChild<adw::ToastOverlay>,
        #[template_child]
        pub(super) preview_stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub(super) picture: TemplateChild<gtk::Picture>,
        #[template_child]
        pub(super) files_list_box: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub(super) caption_entry: TemplateChild<ui::MessageEntry>,
        #[template_child]
        pub(super) send_button: TemplateChild<adw::SplitButton>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SendMediaWindow {
        const NAME: &'static str = "PaplSendMediaWindow";
        type Type = super::SendMediaWindow;
        type ParentType = adw::Window;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
            klass.bind_template_callbacks();

            klass.install_action_async(
                "send-media-window.send-message",
                None,
                |widget, _, _| async move {
                    widget.send_all(false).await;
                },
            );
            klass.install_action_async(
                "send-media-window.send-as-file",
                None,
                |widget, _, _| async move {
                    widget.send_all(true).await;
                },
            );
            klass.install_action_async(
                "send-media-window.add-file",
                None,
                |widget, _, _| async move {
                    widget.add_files().await;
                },
            );
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for SendMediaWindow {
        fn signals() -> &'static [Signal] {
            static SIGNALS: std::sync::OnceLock<Vec<Signal>> = std::sync::OnceLock::new();
            SIGNALS.get_or_init(|| vec![Signal::builder("sent").build()])
        }

        fn constructed(&self) {
            self.parent_constructed();

            let obj = self.obj();

            self.caption_entry.connect_activate(clone!(
                #[weak]
                obj,
                move |_| {
                    obj.activate_action("send-media-window.send-message", None)
                        .unwrap()
                }
            ));

            self.caption_entry.connect_emoji_button_press(clone!(
                #[weak]
                obj,
                move |_, button| {
                    obj.show_emoji_chooser(&button);
                }
            ));
        }

        fn dispose(&self) {
            if let Some(emoji_chooser) = self.emoji_chooser.take() {
                emoji_chooser.unparent();
            }
        }
    }

    impl WidgetImpl for SendMediaWindow {}
    impl WindowImpl for SendMediaWindow {}
    impl AdwWindowImpl for SendMediaWindow {}

    #[gtk::template_callbacks]
    impl SendMediaWindow {
        #[template_callback]
        fn on_key_pressed(
            &self,
            key: gdk::Key,
            _: u32,
            modifier: gdk::ModifierType,
            _: &gtk::EventControllerKey,
        ) -> glib::Propagation {
            if key == gdk::Key::Escape
                || (key == gdk::Key::w && modifier == gdk::ModifierType::CONTROL_MASK)
            {
                self.obj().close();
            }

            glib::Propagation::Proceed
        }
    }
}

glib::wrapper! {
    pub(crate) struct SendMediaWindow(ObjectSubclass<imp::SendMediaWindow>)
        @extends gtk::Widget, gtk::Window, adw::Window;
}

fn file_ext_lower(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default()
}

fn is_image_path(path: &str) -> bool {
    IMAGE_EXTS.contains(&file_ext_lower(path).as_str())
}

fn is_video_path(path: &str) -> bool {
    VIDEO_EXTS.contains(&file_ext_lower(path).as_str())
}

fn is_audio_path(path: &str) -> bool {
    AUDIO_EXTS.contains(&file_ext_lower(path).as_str())
}

impl SendMediaWindow {
    pub(crate) fn new(
        parent: &gtk::Window,
        chat: &model::Chat,
        paths: Vec<String>,
        reply_to: i64,
        forum_topic_id: i32,
    ) -> Self {
        let obj: Self = glib::Object::builder()
            .property("transient-for", parent)
            .build();
        let imp = obj.imp();

        imp.caption_entry.set_chat(Some(chat.clone()));
        imp.chat.set(Some(chat));
        imp.paths.replace(paths);
        imp.reply_to.set(reply_to).unwrap();
        imp.forum_topic_id.set(forum_topic_id).unwrap();
        obj.refresh_preview();

        obj
    }

    pub(crate) fn connect_sent<F: Fn(&Self) + 'static>(&self, f: F) -> glib::SignalHandlerId {
        self.connect_local("sent", false, move |values| {
            let obj = values[0].get::<Self>().unwrap();
            f(&obj);
            None
        })
    }

    fn refresh_preview(&self) {
        let imp = self.imp();
        let paths = imp.paths.borrow().clone();

        imp.send_button.set_sensitive(!paths.is_empty());

        if paths.is_empty() {
            self.set_title(Some(&gettext("Attach Files")));
            imp.preview_stack.set_visible_child_name("list");
        } else if paths.len() == 1 && is_image_path(&paths[0]) {
            self.set_title(Some(&gettext("Send Image")));
            imp.picture.set_filename(Some(&paths[0]));
            imp.preview_stack.set_visible_child_name("image");
            return;
        } else if paths.len() == 1 {
            self.set_title(Some(&gettext("Send File")));
            imp.preview_stack.set_visible_child_name("list");
        } else {
            self.set_title(Some(&format!("{} ({})", gettext("Send Files"), paths.len())));
            imp.preview_stack.set_visible_child_name("list");
        }

        let list = &*imp.files_list_box;
        while let Some(child) = list.first_child() {
            list.remove(&child);
        }

        for (idx, path) in paths.iter().enumerate() {
            let p = Path::new(path);
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(path.as_str());
            let size = std::fs::metadata(p)
                .map(|m| glib::format_size(m.len()).to_string())
                .unwrap_or_default();

            let row = adw::ActionRow::builder()
                .title(name)
                .subtitle(&size)
                .build();

            let icon_name = if is_image_path(path) {
                "image-x-generic-symbolic"
            } else if is_video_path(path) {
                "video-x-generic-symbolic"
            } else if is_audio_path(path) {
                "audio-x-generic-symbolic"
            } else {
                "text-x-generic-symbolic"
            };
            row.add_prefix(&gtk::Image::from_icon_name(icon_name));

            let remove_btn = gtk::Button::builder()
                .icon_name("window-close-symbolic")
                .valign(gtk::Align::Center)
                .tooltip_text(gettext("Remove"))
                .build();
            remove_btn.add_css_class("flat");
            remove_btn.add_css_class("circular");
            remove_btn.connect_clicked(clone!(
                #[weak(rename_to = obj)]
                self,
                move |_| {
                    obj.imp().paths.borrow_mut().remove(idx);
                    obj.refresh_preview();
                }
            ));
            row.add_suffix(&remove_btn);

            list.append(&row);
        }
    }

    async fn add_files(&self) {
        let dialog = gtk::FileDialog::builder()
            .title(gettext("Add Files"))
            .build();
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        let all = gtk::FileFilter::new();
        all.set_name(Some(&gettext("All Files")));
        all.add_pattern("*");
        filters.append(&all);
        dialog.set_filters(Some(&filters));
        dialog.set_default_filter(Some(&all));

        if let Ok(files) = dialog.open_multiple_future(Some(self)).await {
            let mut paths = self.imp().paths.borrow_mut();
            for i in 0..files.n_items() {
                if let Some(file) = files.item(i).and_downcast::<gio::File>() {
                    if let Some(p) = file.path().and_then(|p| p.to_str().map(String::from)) {
                        if !paths.contains(&p) {
                            paths.push(p);
                        }
                    }
                }
            }
            drop(paths);
            self.refresh_preview();
        }
    }

    fn show_emoji_chooser(&self, parent: &impl IsA<gtk::Widget>) {
        let imp = self.imp();
        let mut emoji_chooser = imp.emoji_chooser.borrow_mut();
        if emoji_chooser.is_none() {
            let chooser = gtk::EmojiChooser::new();
            chooser.set_parent(parent);
            chooser.connect_emoji_picked(clone!(
                #[weak(rename_to = obj)]
                self,
                move |_, emoji| {
                    obj.imp().caption_entry.insert_at_cursor(emoji);
                }
            ));
            chooser.connect_hide(clone!(
                #[weak(rename_to = obj)]
                self,
                move |_| {
                    obj.imp().caption_entry.grab_focus();
                }
            ));
            *emoji_chooser = Some(chooser);
        }
        emoji_chooser.as_ref().unwrap().popup();
    }

    async fn send_all(&self, send_as_file: bool) {
        use tdlib::enums::*;
        use tdlib::types::*;

        let imp = self.imp();
        let paths = imp.paths.borrow().clone();
        if paths.is_empty() {
            return;
        }

        imp.send_button.set_sensitive(false);
        let caption = imp.caption_entry.as_markdown().await;
        let chat = imp.chat.upgrade().unwrap();
        let chat_id = chat.id();
        let client_id = chat.session_().client_().id();
        let reply_id = *imp.reply_to.get().unwrap();

        let is_album = !send_as_file
            && paths.len() >= 2
            && paths.len() <= 10
            && paths.iter().all(|p| is_image_path(p) || is_video_path(p));

        if is_album {
            let mut contents = Vec::with_capacity(paths.len());
            for (idx, path) in paths.iter().enumerate() {
                let file = InputFile::Local(InputFileLocal { path: path.clone() });
                let msg_caption = if idx == 0 { caption.clone() } else { None };
                let content = if is_image_path(path) {
                    let (width, height) = gdk::Texture::from_filename(path)
                        .map(|t| (t.width(), t.height()))
                        .unwrap_or((0, 0));
                    InputMessageContent::InputMessagePhoto(InputMessagePhoto {
                        photo: file,
                        thumbnail: None,
                        added_sticker_file_ids: vec![],
                        width,
                        height,
                        caption: msg_caption,
                        show_caption_above_media: false,
                        self_destruct_type: None,
                        has_spoiler: false,
                    })
                } else {
                    InputMessageContent::InputMessageVideo(InputMessageVideo {
                        video: file,
                        thumbnail: None,
                        cover: None,
                        start_timestamp: 0,
                        added_sticker_file_ids: vec![],
                        duration: 0,
                        width: 0,
                        height: 0,
                        supports_streaming: true,
                        caption: msg_caption,
                        show_caption_above_media: false,
                        self_destruct_type: None,
                        has_spoiler: false,
                    })
                };
                contents.push(content);
            }
            let reply_to = if reply_id != 0 {
                Some(InputMessageReplyTo::Message(InputMessageReplyToMessage {
                    message_id: reply_id,
                    quote: None,
                    checklist_task_id: 0,
                }))
            } else {
                None
            };
            let topic_id = *imp.forum_topic_id.get().unwrap_or(&0);
            let topic = (topic_id > 0).then(|| {
                tdlib::enums::MessageTopic::Forum(tdlib::types::MessageTopicForum {
                    forum_topic_id: topic_id,
                })
            });
            if let Err(e) = tdlib::functions::send_message_album(
                chat_id, topic, reply_to, None, contents, client_id,
            )
            .await
            {
                imp.toast_overlay.add_toast(
                    adw::Toast::builder()
                        .title(e.message)
                        .timeout(3)
                        .priority(adw::ToastPriority::High)
                        .build(),
                );
                imp.send_button.set_sensitive(true);
                return;
            }
            self.emit_by_name::<()>("sent", &[]);
            self.close();
            return;
        }

        for (idx, path) in paths.into_iter().enumerate() {
            let file = InputFile::Local(InputFileLocal { path: path.clone() });
            let msg_caption = if idx == 0 { caption.clone() } else { None };

            let content = if send_as_file {
                InputMessageContent::InputMessageDocument(InputMessageDocument {
                    document: file,
                    thumbnail: None,
                    disable_content_type_detection: true,
                    caption: msg_caption,
                })
            } else if is_image_path(&path) {
                let (width, height) = gdk::Texture::from_filename(&path)
                    .map(|t| (t.width(), t.height()))
                    .unwrap_or((0, 0));
                InputMessageContent::InputMessagePhoto(InputMessagePhoto {
                    photo: file,
                    thumbnail: None,
                    added_sticker_file_ids: vec![],
                    width,
                    height,
                    caption: msg_caption,
                    show_caption_above_media: false,
                    self_destruct_type: None,
                    has_spoiler: false,
                })
            } else if is_video_path(&path) {
                InputMessageContent::InputMessageVideo(InputMessageVideo {
                    video: file,
                    thumbnail: None,
                    cover: None,
                    start_timestamp: 0,
                    added_sticker_file_ids: vec![],
                    duration: 0,
                    width: 0,
                    height: 0,
                    supports_streaming: true,
                    caption: msg_caption,
                    show_caption_above_media: false,
                    self_destruct_type: None,
                    has_spoiler: false,
                })
            } else if is_audio_path(&path) {
                let title = Path::new(&path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string();
                InputMessageContent::InputMessageAudio(InputMessageAudio {
                    audio: file,
                    album_cover_thumbnail: None,
                    duration: 0,
                    title,
                    performer: String::new(),
                    caption: msg_caption,
                })
            } else {
                InputMessageContent::InputMessageDocument(InputMessageDocument {
                    document: file,
                    thumbnail: None,
                    disable_content_type_detection: true,
                    caption: msg_caption,
                })
            };

            let reply_to = if idx == 0 && reply_id != 0 {
                Some(InputMessageReplyTo::Message(InputMessageReplyToMessage {
                    message_id: reply_id,
                    quote: None,
                    checklist_task_id: 0,
                }))
            } else {
                None
            };

            let topic_id = *imp.forum_topic_id.get().unwrap_or(&0);
            let topic = (topic_id > 0).then(|| {
                tdlib::enums::MessageTopic::Forum(tdlib::types::MessageTopicForum {
                    forum_topic_id: topic_id,
                })
            });
            if let Err(e) =
                tdlib::functions::send_message(chat_id, topic, reply_to, None, content, client_id)
                    .await
            {
                imp.toast_overlay.add_toast(
                    adw::Toast::builder()
                        .title(e.message)
                        .timeout(3)
                        .priority(adw::ToastPriority::High)
                        .build(),
                );
                imp.send_button.set_sensitive(true);
                return;
            }
        }

        self.emit_by_name::<()>("sent", &[]);
        self.close();
    }
}
