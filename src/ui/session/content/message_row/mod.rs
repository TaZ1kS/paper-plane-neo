mod animation;
mod audio;
mod base;
mod bubble;
mod document;
mod indicators;
mod label;
mod location;
mod media_picture;
mod photo;
mod poll;
mod reactions;
mod reply;
mod sticker;
mod text;
mod venue;
mod video;
mod video_note;

use std::cell::Cell;
use std::cell::RefCell;
use std::sync::OnceLock;

use adw::prelude::*;
use gettextrs::gettext;
use glib::clone;
use gtk::gio;
use gtk::glib;
use gtk::graphene;
use gtk::subclass::prelude::*;
use gtk::CompositeTemplate;

pub(crate) use self::animation::MessageAnimation;
pub(crate) use self::audio::MessageAudio;
pub(crate) use self::base::MessageBase;
pub(crate) use self::base::MessageBaseExt;
pub(crate) use self::base::MessageBaseImpl;
pub(crate) use self::bubble::MessageBubble;
pub(crate) use self::document::MessageDocument;
pub(crate) use self::document::StatusIndicator as MessageDocumentStatusIndicator;
pub(crate) use self::indicators::MessageIndicators;
pub(crate) use self::label::MessageLabel;
pub(crate) use self::location::MessageLocation;
pub(crate) use self::media_picture::MediaPicture;
pub(crate) use self::photo::MessagePhoto;
pub(crate) use self::poll::MessagePoll;
pub(crate) use self::reactions::display_reaction_emoji;
pub(crate) use self::reactions::MessageReactions;
pub(crate) use self::reactions::QUICK_REACTIONS;
pub(crate) use self::reply::MessageReply;
pub(crate) use self::sticker::MessageSticker;
pub(crate) use self::text::MessageText;
pub(crate) use self::venue::MessageVenue;
pub(crate) use self::video::MessageVideo;
pub(crate) use self::video_note::MessageVideoNote;
use crate::haptics;
use crate::model;
use crate::ui;
use crate::utils;

const AVATAR_SIZE: i32 = 32;
const SPACING: i32 = 6;

mod imp {
    use super::*;

    #[derive(Debug, Default, CompositeTemplate)]
    #[template(resource = "/app/drey/paper-plane/ui/session/content/message_row/mod.ui")]
    pub(crate) struct Row {
        /// A `model::Message` or `SponsoredMessage`
        pub(super) message: RefCell<Option<glib::Object>>,
        pub(super) content_handler_id: RefCell<Option<glib::SignalHandlerId>>,
        pub(super) content: RefCell<Option<gtk::Widget>>,
        pub(super) avatar: RefCell<Option<ui::Avatar>>,
        pub(super) swipe_offset_x: Cell<f32>,
        pub(super) swipe_threshold_crossed: Cell<bool>,
        pub(super) snap_animating: Cell<bool>,
        pub(super) drag_axis_lock: Cell<i8>,
        pub(super) drag_allowed: Cell<bool>,
        pub(super) last_refreshed_msg_id: Cell<i64>,
        #[template_child]
        pub(super) drag_gesture: TemplateChild<gtk::GestureDrag>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Row {
        const NAME: &'static str = "PaplMessageRow";
        type Type = super::Row;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
            klass.bind_template_instance_callbacks();
            klass.set_css_name("messagerow");

            klass.install_action("message-row.reply", None, move |widget, _, _| {
                widget.reply()
            });
            klass.install_action("message-row.copy", None, move |widget, _, _| {
                widget.copy_text()
            });
            klass.install_action("message-row.select-text", None, move |widget, _, _| {
                widget.show_select_text_dialog()
            });
            klass.install_action("message-row.forward", None, move |widget, _, _| {
                widget.show_forward_dialog()
            });
            klass.install_action("message-row.select", None, move |widget, _, _| {
                widget.enter_selection()
            });
            klass.install_action("message-row.pin", None, move |widget, _, _| {
                widget.toggle_pin(true)
            });
            klass.install_action("message-row.unpin", None, move |widget, _, _| {
                widget.toggle_pin(false)
            });
            klass.install_action("message-row.copy-link", None, move |widget, _, _| {
                widget.copy_message_link()
            });
            klass.install_action("message-row.save-media", None, move |widget, _, _| {
                widget.save_message_media()
            });
            klass.install_action(
                "message-row.react",
                Some(glib::VariantTy::STRING),
                move |widget, _, variant| {
                    if let (Some(emoji), Ok(msg)) = (
                        variant.and_then(|v| v.str()),
                        widget.message().downcast::<model::Message>(),
                    ) {
                        reactions::toggle_emoji_reaction(Some(widget.upcast_ref()), &msg, emoji);
                    }
                },
            );
            klass.install_action("message-row.react-more", None, move |widget, _, _| {
                if let Ok(msg) = widget.message().downcast::<model::Message>() {
                    reactions::show_all_reactions_dialog(widget.upcast_ref(), &msg);
                }
            });
            klass.install_action("message-row.edit", None, move |widget, _, _| widget.edit());
            klass.install_action("message-row.revoke-delete", None, move |widget, _, _| {
                widget.show_delete_dialog(true)
            });
            klass.install_action("message-row.delete", None, move |widget, _, _| {
                widget.show_delete_dialog(false)
            });
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for Row {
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
            let obj = self.obj();

            match pspec.name() {
                "message" => obj.message().to_value(),
                _ => unimplemented!(),
            }
        }

        fn dispose(&self) {
            if let (Some(msg_obj), Some(handler_id)) = (
                self.message.borrow().as_ref(),
                self.content_handler_id.take(),
            ) {
                if let Some(msg) = msg_obj.downcast_ref::<model::Message>() {
                    msg.disconnect(handler_id);
                }
            }

            if let Some(avatar) = self.avatar.borrow().as_ref() {
                avatar.unparent();
            }

            if let Some(content) = self.content.borrow().as_ref() {
                content.unparent();
            }
        }
    }

    impl WidgetImpl for Row {
        fn map(&self) {
            self.parent_map();
            let obj = self.obj();
            let current_id = self
                .message
                .borrow()
                .as_ref()
                .and_then(|o| o.downcast_ref::<model::Message>())
                .map(|m| m.id())
                .unwrap_or(0);
            if current_id == 0 || self.last_refreshed_msg_id.get() != current_id {
                obj.refresh_row_state();
            }
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let offset = self.swipe_offset_x.get();
            if offset.abs() > 0.5 {
                // Draw GPU-accelerated reply indicator pill with vector icon behind the row.
                if offset < -6.0 {
                    let obj = self.obj();
                    let w = obj.width() as f32;
                    let h = obj.height() as f32;
                    let progress = (-offset / 56.0).clamp(0.0, 1.0);
                    let size = 20.0 + 14.0 * progress;
                    let color = gtk::gdk::RGBA::new(0.21, 0.52, 0.89, 0.30 + 0.65 * progress);
                    utils::snapshot_swipe_pill(
                        &*obj,
                        snapshot,
                        w - size * 0.5 - 10.0,
                        h * 0.5,
                        size,
                        color,
                        "mail-reply-sender-symbolic",
                        0.35 + 0.65 * progress,
                    );
                }

                snapshot.save();
                snapshot.translate(&graphene::Point::new(offset, 0.0));
                self.parent_snapshot(snapshot);
                snapshot.restore();
            } else {
                self.parent_snapshot(snapshot);
            }
        }
    }
}

glib::wrapper! {
    pub(crate) struct Row(ObjectSubclass<imp::Row>)
        @extends gtk::Widget;
}

#[gtk::template_callbacks]
impl Row {
    pub(crate) fn new(message: &glib::Object) -> Self {
        let layout_manager = gtk::BoxLayout::builder().spacing(SPACING).build();
        glib::Object::builder()
            .property("layout-manager", layout_manager)
            .property("message", message)
            .build()
    }

    #[template_callback]
    fn on_released(&self, n_press: i32, _x: f64, _y: f64) {
        if n_press == 1 {
            if let (Ok(message), Some(history)) = (
                self.message().downcast::<model::Message>(),
                self.ancestor(ui::ChatHistory::static_type())
                    .and_downcast::<ui::ChatHistory>(),
            ) {
                if history.is_selection_mode() {
                    haptics::trigger("button-pressed");
                    let selected = history.toggle_message_selection(message.id());
                    if selected {
                        self.add_css_class("selected-message");
                    } else {
                        self.remove_css_class("selected-message");
                    }
                    return;
                }
            }
        }
        if n_press == 2 {
            let settings = utils::app_settings();
            if !settings.boolean("double-tap-react") {
                return;
            }
            if let Ok(message) = self.message().downcast::<model::Message>() {
                let emoji = settings.string("quick-reaction-emoji");
                reactions::toggle_emoji_reaction(
                    Some(self.upcast_ref()),
                    &message,
                    emoji.as_str(),
                );
            }
        }
    }

    #[template_callback]
    fn on_drag_begin(&self, _x: f64, _y: f64) {
        let imp = self.imp();
        let allowed =
            utils::app_settings().boolean("swipe-to-reply") && self.can_reply_to_message();
        imp.drag_allowed.set(allowed);
        if !allowed {
            imp.drag_axis_lock.set(-1);
            imp.drag_gesture.set_state(gtk::EventSequenceState::Denied);
        } else {
            imp.drag_axis_lock.set(0);
        }
    }

    #[template_callback]
    fn on_drag_update(&self, offset_x: f64, offset_y: f64) {
        let imp = self.imp();
        let lock = imp.drag_axis_lock.get();
        if lock == -1 {
            return;
        }
        if lock == 0 {
            if offset_x < -16.0 && offset_x.abs() > offset_y.abs() * 2.0 {
                imp.drag_axis_lock.set(1);
                imp.drag_gesture.set_state(gtk::EventSequenceState::Claimed);
            } else if offset_x > 6.0 || offset_y.abs() > 6.0 {
                imp.drag_axis_lock.set(-1);
                imp.drag_gesture.set_state(gtk::EventSequenceState::Denied);
                return;
            } else {
                return;
            }
        }
        // Horizontal axis lock (leftward swipe-to-reply) with zero-layout GPU translate.
        if offset_x < -16.0 {
            let visual = if offset_x >= -56.0 {
                offset_x as f32
            } else {
                (-56.0 + (offset_x + 56.0) * 0.35).max(-80.0) as f32
            };
            imp.swipe_offset_x.set(visual);
            self.queue_draw();

            if offset_x <= -56.0 {
                if !imp.swipe_threshold_crossed.replace(true) {
                    haptics::trigger("button-pressed");
                    self.add_css_class("swipe-reply-ready");
                }
            } else if offset_x > -48.0 && imp.swipe_threshold_crossed.replace(false) {
                self.remove_css_class("swipe-reply-ready");
            }
        }
    }

    #[template_callback]
    fn on_drag_end(&self, offset_x: f64, offset_y: f64) {
        let imp = self.imp();
        let was_locked = imp.drag_axis_lock.replace(0) == 1;
        let triggered = was_locked
            && imp.drag_allowed.get()
            && (imp.swipe_threshold_crossed.get()
                || (offset_x <= -56.0 && offset_x.abs() > offset_y.abs() * 2.0));
        self.animate_swipe_snap_back();
        if triggered {
            self.reply();
        }
    }

    #[template_callback]
    fn on_drag_cancel(&self, _sequence: Option<&gtk::gdk::EventSequence>) {
        self.imp().drag_axis_lock.set(0);
        self.animate_swipe_snap_back();
    }

    fn animate_swipe_snap_back(&self) {
        let imp = self.imp();
        if imp.swipe_threshold_crossed.replace(false) {
            self.remove_css_class("swipe-reply-ready");
        }

        let start_offset = imp.swipe_offset_x.get();
        if start_offset.abs() <= 0.5 {
            imp.swipe_offset_x.set(0.0);
            return;
        }
        if imp.snap_animating.replace(true) {
            return;
        }

        let start_time = std::cell::Cell::new(None::<i64>);
        self.add_tick_callback(move |widget, frame_clock| {
            let now = frame_clock.frame_time();
            let t0 = match start_time.get() {
                Some(t) => t,
                None => {
                    start_time.set(Some(now));
                    now
                }
            };
            let progress = ((now - t0) as f32 / 160_000.0).clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - progress).powi(3);
            let imp = widget.imp();
            if progress >= 1.0 {
                imp.swipe_offset_x.set(0.0);
                imp.snap_animating.set(false);
                widget.queue_draw();
                glib::ControlFlow::Break
            } else {
                imp.swipe_offset_x.set(start_offset * (1.0 - eased));
                widget.queue_draw();
                glib::ControlFlow::Continue
            }
        });
    }

    fn extract_message_text(&self) -> String {
        let Ok(message) = self.message().downcast::<model::Message>() else {
            return String::new();
        };
        match message.content().0 {
            tdlib::enums::MessageContent::MessageText(d) => d.text.text,
            tdlib::enums::MessageContent::MessagePhoto(d) => d.caption.text,
            tdlib::enums::MessageContent::MessageVideo(d) => d.caption.text,
            tdlib::enums::MessageContent::MessageDocument(d) => d.caption.text,
            tdlib::enums::MessageContent::MessageAnimation(d) => d.caption.text,
            tdlib::enums::MessageContent::MessageAudio(d) => d.caption.text,
            tdlib::enums::MessageContent::MessageVoiceNote(d) => d.caption.text,
            _ => String::new(),
        }
    }

    fn copy_text(&self) {
        let text = self.extract_message_text();
        if !text.is_empty() {
            self.clipboard().set_text(&text);
            haptics::trigger("button-pressed");
            utils::show_toast(self, gettext("Copied to clipboard"));
        }
    }

    fn show_select_text_dialog(&self) {
        let text = self.extract_message_text();
        if text.is_empty() {
            return;
        }
        let Some(window) = self.root().and_then(|r| r.downcast::<gtk::Window>().ok()) else {
            return;
        };

        let dialog = adw::Dialog::builder()
            .title(gettext("Select Text"))
            .content_width(340)
            .content_height(320)
            .build();

        let toolbar_view = adw::ToolbarView::new();
        let header = adw::HeaderBar::new();
        let copy_all = gtk::Button::builder()
            .label(gettext("Copy All"))
            .build();
        copy_all.add_css_class("suggested-action");
        let text_for_copy = text.clone();
        copy_all.connect_clicked(clone!(
            #[weak(rename_to = obj)]
            self,
            #[weak]
            dialog,
            move |_| {
                obj.clipboard().set_text(&text_for_copy);
                haptics::trigger("button-pressed");
                dialog.close();
            }
        ));
        header.pack_end(&copy_all);
        toolbar_view.add_top_bar(&header);

        let scrolled = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        let label = gtk::Label::builder()
            .label(&text)
            .selectable(true)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .xalign(0.0)
            .yalign(0.0)
            .margin_top(16)
            .margin_bottom(16)
            .margin_start(16)
            .margin_end(16)
            .build();
        scrolled.set_child(Some(&label));
        toolbar_view.set_content(Some(&scrolled));
        dialog.set_child(Some(&toolbar_view));

        dialog.present(Some(&window));
    }

    fn show_forward_dialog(&self) {
        let Ok(message) = self.message().downcast::<model::Message>() else {
            return;
        };
        let Some(window) = self.root().and_then(|r| r.downcast::<gtk::Window>().ok()) else {
            return;
        };
        let session = message.chat_().session_();
        ui::ChatHistory::show_forward_messages_dialog(
            &window,
            &session,
            message.chat_().id(),
            vec![message.id()],
        );
    }

    fn enter_selection(&self) {
        if let (Ok(message), Some(history)) = (
            self.message().downcast::<model::Message>(),
            self.ancestor(ui::ChatHistory::static_type())
                .and_downcast::<ui::ChatHistory>(),
        ) {
            haptics::trigger("button-pressed");
            history.enter_selection_mode(message.id());
        }
    }

    fn extract_media_file_info(&self) -> Option<(i32, String)> {
        let msg = self.message().downcast::<model::Message>().ok()?;
        match msg.content().0 {
            tdlib::enums::MessageContent::MessagePhoto(mut p) => {
                let sz = p
                    .photo
                    .sizes
                    .iter()
                    .position(|s| s.r#type == "y")
                    .map(|i| p.photo.sizes.swap_remove(i))
                    .or_else(|| p.photo.sizes.pop())?;
                Some((sz.photo.id, "photo.jpg".to_string()))
            }
            tdlib::enums::MessageContent::MessageVideo(v) => Some((
                v.video.video.id,
                if v.video.file_name.is_empty() {
                    "video.mp4".to_string()
                } else {
                    v.video.file_name
                },
            )),
            tdlib::enums::MessageContent::MessageDocument(d) => Some((
                d.document.document.id,
                if d.document.file_name.is_empty() {
                    "document".to_string()
                } else {
                    d.document.file_name
                },
            )),
            tdlib::enums::MessageContent::MessageAudio(a) => Some((
                a.audio.audio.id,
                if a.audio.file_name.is_empty() {
                    "audio.mp3".to_string()
                } else {
                    a.audio.file_name
                },
            )),
            tdlib::enums::MessageContent::MessageVoiceNote(v) => {
                Some((v.voice_note.voice.id, "voice.oga".to_string()))
            }
            tdlib::enums::MessageContent::MessageVideoNote(v) => {
                Some((v.video_note.video.id, "video_note.mp4".to_string()))
            }
            _ => None,
        }
    }

    fn copy_message_link(&self) {
        let Ok(message) = self.message().downcast::<model::Message>() else {
            return;
        };
        let chat_id = message.chat_().id();
        let message_id = message.id();
        let client_id = message.chat_().session_().client_().id();
        utils::spawn(clone!(
            #[weak(rename_to = obj)]
            self,
            async move {
                match tdlib::functions::get_message_link(
                    chat_id, message_id, 0, false, false, client_id,
                )
                .await
                {
                    Ok(tdlib::enums::MessageLink::MessageLink(ml)) => {
                        obj.clipboard().set_text(&ml.link);
                        haptics::trigger("button-pressed");
                        utils::show_toast(&obj, gettext("Link copied"));
                    }
                    Err(e) => utils::show_toast(&obj, e.message),
                }
            }
        ));
    }

    fn save_message_media(&self) {
        let Some((file_id, suggested_name)) = self.extract_media_file_info() else {
            return;
        };
        let Ok(message) = self.message().downcast::<model::Message>() else {
            return;
        };
        let Some(window) = self.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let session = message.chat_().session_();
        utils::spawn(clone!(
            #[weak(rename_to = obj)]
            self,
            #[weak]
            window,
            #[weak]
            session,
            async move {
                let Ok(file) = session.download_file(file_id).await else {
                    utils::show_toast(&obj, gettext("Failed to download media"));
                    return;
                };
                let src = gio::File::for_path(&file.local.path);
                let dlg = gtk::FileDialog::builder()
                    .title(gettext("Save Media"))
                    .initial_name(&suggested_name)
                    .build();
                dlg.save(Some(&window), gio::Cancellable::NONE, move |res| {
                    if let Ok(dest) = res {
                        let _ = src.copy(
                            &dest,
                            gio::FileCopyFlags::OVERWRITE,
                            gio::Cancellable::NONE,
                            None,
                        );
                        haptics::trigger("button-pressed");
                    }
                });
            }
        ));
    }

    fn toggle_pin(&self, pin: bool) {
        let Ok(message) = self.message().downcast::<model::Message>() else {
            return;
        };
        let chat_id = message.chat_().id();
        let message_id = message.id();
        let client_id = message.chat_().session_().client_().id();
        haptics::trigger("button-pressed");
        utils::spawn(clone!(
            #[weak(rename_to = obj)]
            self,
            async move {
                let res = if pin {
                    tdlib::functions::pin_chat_message(chat_id, message_id, false, false, client_id)
                        .await
                } else {
                    tdlib::functions::unpin_chat_message(chat_id, message_id, client_id).await
                };
                match res {
                    Ok(_) => utils::show_toast(
                        &obj,
                        if pin {
                            gettext("Message pinned")
                        } else {
                            gettext("Message unpinned")
                        },
                    ),
                    Err(e) => utils::show_toast(&obj, e.message),
                }
            }
        ));
    }

    pub(crate) fn force_refresh_row_state(&self) {
        self.imp().last_refreshed_msg_id.set(0);
        self.refresh_row_state();
    }

    pub(crate) fn refresh_row_state(&self) {
        let Some(msg_obj) = self.imp().message.borrow().clone() else {
            return;
        };
        let Some(msg) = msg_obj.downcast_ref::<model::Message>() else {
            self.imp().last_refreshed_msg_id.set(0);
            self.remove_css_class("grouped-continuation");
            self.remove_css_class("album-continuation");
            self.remove_css_class("selected-message");
            return;
        };
        let Some(history) = self
            .ancestor(ui::ChatHistory::static_type())
            .and_downcast::<ui::ChatHistory>()
        else {
            return;
        };

        let (grouped, same_album) = history.row_grouping_flags(msg.id());
        if grouped {
            self.add_css_class("grouped-continuation");
        } else {
            self.remove_css_class("grouped-continuation");
        }
        if let Some(avatar) = self.imp().avatar.borrow().as_ref() {
            avatar.set_opacity(if grouped { 0.0 } else { 1.0 });
            avatar.set_can_target(!grouped);
        }
        if let Some(content) = self.imp().content.borrow().as_ref() {
            if let Some(bubble) = find_message_bubble(content) {
                bubble.set_grouped_continuation(grouped);
            }
        }

        if same_album {
            self.add_css_class("album-continuation");
        } else {
            self.remove_css_class("album-continuation");
        }

        if history.is_message_selected(msg.id()) {
            self.add_css_class("selected-message");
        } else {
            self.remove_css_class("selected-message");
        }
        self.imp().last_refreshed_msg_id.set(msg.id());
    }

    fn reply(&self) {
        if let Ok(message) = self.message().downcast::<model::Message>() {
            self.activate_action("chat-history.reply", Some(&message.id().to_variant()))
                .unwrap();
        }
    }

    fn edit(&self) {
        if let Ok(message) = self.message().downcast::<model::Message>() {
            self.activate_action("chat-history.edit", Some(&message.id().to_variant()))
                .unwrap();
        }
    }

    fn show_delete_dialog(&self, revoke: bool) {
        let Some(window) = self.root().and_then(|root| root.downcast::<gtk::Window>().ok()) else {
            return;
        };

        let message = if revoke {
            gettext("Do you want to delete this message for <b>everyone</b>?")
        } else {
            gettext("Do you want to delete this message?")
        };

        let dialog = adw::AlertDialog::builder()
            .heading(gettext("Confirm Message Deletion"))
            .body_use_markup(true)
            .body(message)
            .build();

        dialog.add_responses(&[("no", &gettext("_No")), ("yes", &gettext("_Yes"))]);
        dialog.set_default_response(Some("no"));
        dialog.set_response_appearance("yes", adw::ResponseAppearance::Destructive);

        dialog.choose(
            &window,
            gio::Cancellable::NONE,
            clone!(
                #[weak(rename_to = obj)]
                self,
                move |response| {
                    if response == "yes" {
                        if let Ok(message) = obj.message().downcast::<model::Message>() {
                            utils::spawn(async move {
                                if let Err(e) = message.delete(revoke).await {
                                    log::warn!(
                                        "Error deleting a message (revoke = {}): {:?}",
                                        revoke,
                                        e
                                    );
                                }
                            });
                        }
                    }
                }
            ),
        );
    }

    pub(crate) fn message(&self) -> glib::Object {
        self.imp().message.borrow().clone().unwrap()
    }

    pub(crate) fn set_message(&self, message: glib::Object) {
        let imp = self.imp();

        if imp.message.borrow().as_ref() == Some(&message) {
            return;
        }

        // Disconnect previous message content listener before swapping (#263).
        if let (Some(prev_obj), Some(handler_id)) = (
            imp.message.borrow().as_ref(),
            imp.content_handler_id.take(),
        ) {
            if let Some(prev_msg) = prev_obj.downcast_ref::<model::Message>() {
                prev_msg.disconnect(handler_id);
            }
        }

        if let Some(message) = message.downcast_ref::<model::Message>() {
            let show_avatar = if message.is_outgoing() {
                false
            } else if message.chat_().is_own_chat() {
                message.forward_info().is_some()
            } else {
                match message.chat_().chat_type() {
                    model::ChatType::BasicGroup(_) => true,
                    model::ChatType::Supergroup(supergroup) => !supergroup.is_channel(),
                    _ => false,
                }
            };

            if show_avatar {
                let avatar = {
                    let mut avatar_borrow = imp.avatar.borrow_mut();
                    if let Some(avatar) = avatar_borrow.clone() {
                        avatar
                    } else {
                        let avatar = ui::Avatar::new();
                        avatar.set_size(AVATAR_SIZE);
                        avatar.set_valign(gtk::Align::End);

                        // Tap avatar in group chat to open a private chat with the sender.
                        let avatar_click = gtk::GestureClick::builder().button(1).build();
                        avatar_click.connect_released(clone!(
                            #[weak(rename_to = row)]
                            self,
                            move |gesture, _, _, _| {
                                if let Ok(msg) = row.message().downcast::<model::Message>() {
                                    if let model::MessageSender::User(user) = msg.sender() {
                                        if let Some(session) = row
                                            .ancestor(ui::Session::static_type())
                                            .and_downcast::<ui::Session>()
                                        {
                                            gesture.set_state(gtk::EventSequenceState::Claimed);
                                            haptics::trigger("button-pressed");
                                            session.select_chat(user.id());
                                        }
                                    }
                                }
                            }
                        ));
                        avatar.add_controller(avatar_click);

                        // Insert at the beginning
                        avatar.insert_after(self, gtk::Widget::NONE);

                        *avatar_borrow = Some(avatar.clone());
                        avatar
                    }
                };

                avatar.set_visible(true);
                if message.chat_().is_own_chat() {
                    match message.forward_info().unwrap().origin() {
                        model::MessageForwardOrigin::User(user) => {
                            avatar.set_custom_text(None);
                            avatar.set_item(Some(user.upcast()));
                        }
                        model::MessageForwardOrigin::Chat { chat, .. }
                        | model::MessageForwardOrigin::Channel { chat, .. } => {
                            avatar.set_custom_text(None);
                            avatar.set_item(Some(chat.upcast()));
                        }
                        model::MessageForwardOrigin::HiddenUser { sender_name }
                        | model::MessageForwardOrigin::MessageImport { sender_name } => {
                            avatar.set_item(None);
                            avatar.set_custom_text(Some(&sender_name));
                        }
                    }
                } else {
                    let avatar_item = match message.sender() {
                        model::MessageSender::User(user) => user.upcast(),
                        model::MessageSender::Chat(chat) => chat.upcast(),
                    };
                    avatar.set_custom_text(None);
                    avatar.set_item(Some(avatar_item));
                }
            } else {
                if let Some(avatar) = imp.avatar.borrow().as_ref() {
                    avatar.set_visible(false);
                }
            }
        }

        self.update_content(message.clone());

        if let Some(msg) = message.downcast_ref::<model::Message>() {
            let handler_id = msg.connect_content_notify(clone!(
                #[weak(rename_to = obj)]
                self,
                move |msg| {
                    obj.update_content(msg.clone().upcast());
                    obj.update_actions();
                }
            ));
            imp.content_handler_id.replace(Some(handler_id));
        }

        imp.message.replace(Some(message));
        imp.last_refreshed_msg_id.set(0);

        self.refresh_row_state();

        self.notify("message");
    }

    fn can_reply_to_message(&self) -> bool {
        if let Some(message) = self.message().downcast_ref::<model::Message>() {
            can_send_messages_in_chat(&message.chat_())
        } else {
            false
        }
    }

    fn can_edit_message(&self) -> bool {
        if let Some(message) = self.message().downcast_ref::<model::Message>() {
            let is_text_message = matches!(
                message.content().0,
                tdlib::enums::MessageContent::MessageText(_)
            );

            // TODO: Support more message types in the future
            is_text_message
                && message.can_be_edited()
                && can_send_messages_in_chat(&message.chat_())
        } else {
            false
        }
    }

    pub(crate) fn update_actions(&self) {
        self.action_set_enabled("message-row.reply", self.can_reply_to_message());
        self.action_set_enabled("message-row.edit", self.can_edit_message());

        if let Some(message) = self.message().downcast_ref::<model::Message>() {
            let has_text = !self.extract_message_text().is_empty();
            self.action_set_enabled("message-row.copy", has_text);
            self.action_set_enabled("message-row.select-text", has_text);
            self.action_set_enabled("message-row.forward", true);
            self.action_set_enabled("message-row.select", true);
            let is_supergroup =
                matches!(message.chat_().chat_type(), model::ChatType::Supergroup(_));
            self.action_set_enabled("message-row.copy-link", is_supergroup);
            self.action_set_enabled(
                "message-row.save-media",
                self.extract_media_file_info().is_some(),
            );
            self.action_set_enabled("message-row.pin", !message.is_pinned());
            self.action_set_enabled("message-row.unpin", message.is_pinned());
            self.action_set_enabled("message-row.react", true);
            self.action_set_enabled("message-row.react-more", true);
            self.action_set_enabled("message-row.delete", message.can_be_deleted_only_for_self());
            self.action_set_enabled(
                "message-row.revoke-delete",
                message.can_be_deleted_for_all_users(),
            );
        } else {
            self.action_set_enabled("message-row.copy", false);
            self.action_set_enabled("message-row.select-text", false);
            self.action_set_enabled("message-row.forward", false);
            self.action_set_enabled("message-row.select", false);
            self.action_set_enabled("message-row.pin", false);
            self.action_set_enabled("message-row.unpin", false);
            self.action_set_enabled("message-row.copy-link", false);
            self.action_set_enabled("message-row.save-media", false);
            self.action_set_enabled("message-row.react", false);
            self.action_set_enabled("message-row.react-more", false);
            self.action_set_enabled("message-row.delete", false);
            self.action_set_enabled("message-row.revoke-delete", false);
        }
    }

    fn update_content(&self, message: glib::Object) {
        use tdlib::enums::MessageContent::*;

        let is_outgoing = if let Some(message_) = message.downcast_ref::<model::Message>() {
            // Do not mark channel messages as outgoing
            let is_outgoing = match message_.chat_().chat_type() {
                model::ChatType::Supergroup(data) if data.is_channel() => false,
                _ => message_.is_outgoing(),
            };

            match message_.content().0 {
                MessageAnimation(_) => {
                    self.update_specific_content::<_, ui::MessageAnimation>(message_);
                }
                MessageAudio(_) | MessageVoiceNote(_) => {
                    self.update_specific_content::<_, ui::MessageAudio>(message_);
                }
                MessageVideoNote(_) => {
                    self.update_specific_content::<_, ui::MessageVideoNote>(message_);
                }
                MessagePoll(_) => {
                    self.update_specific_content::<_, ui::MessagePoll>(message_);
                }
                MessageAnimatedEmoji(data)
                    if data.animated_emoji.sticker.clone().map(
                        |s| matches!(s.format, tdlib::enums::StickerFormat::Webp | tdlib::enums::StickerFormat::Tgs | tdlib::enums::StickerFormat::Webm)
                    ).unwrap_or_default() => {
                    self.update_specific_content::<_, ui::MessageSticker>(message_);
                }
                MessageLocation(_) => {
                    self.update_specific_content::<_, ui::MessageLocation>(message_);
                }
                MessagePhoto(_) => {
                    self.update_specific_content::<_, ui::MessagePhoto>(message_);
                }
                MessageVideo(_) => {
                    self.update_specific_content::<_, ui::MessageVideo>(message_);
                }
                MessageSticker(data)
                    if matches!(data.sticker.format, tdlib::enums::StickerFormat::Webp | tdlib::enums::StickerFormat::Tgs | tdlib::enums::StickerFormat::Webm) =>
                {
                    self.update_specific_content::<_, ui::MessageSticker>(message_);
                }
                MessageDocument(_) => {
                    self.update_specific_content::<_, ui::MessageDocument>(message_);
                }
                MessageVenue(_) => {
                    self.update_specific_content::<_, ui::MessageVenue>(message_);
                }
                _ => {
                    self.update_specific_content::<_, ui::MessageText>(&message);
                }
            }

            is_outgoing
        } else {
            self.update_specific_content::<_, ui::MessageText>(&message);
            false
        };

        let content_ref = self.imp().content.borrow();
        let content = content_ref.as_ref().unwrap();

        if is_outgoing {
            content.set_halign(gtk::Align::End);
        } else {
            content.set_halign(gtk::Align::Start);
        }
    }

    fn update_specific_content<M, B>(&self, message: &M)
    where
        B: MessageBaseExt<Message = M>,
    {
        let mut content_ref = self.imp().content.borrow_mut();
        match content_ref.as_ref().and_then(|c| c.downcast_ref::<B>()) {
            Some(content) => {
                content.set_message(message);
            }
            None => {
                if let Some(old_content) = &*content_ref {
                    old_content.unparent();
                }

                let content = B::new(message);
                content.set_hexpand(true);
                content.set_valign(gtk::Align::Start);

                // Insert at the end
                content.insert_before(self, gtk::Widget::NONE);

                *content_ref = Some(content.upcast());
            }
        }
    }
}

fn find_message_bubble(widget: &gtk::Widget) -> Option<ui::MessageBubble> {
    if let Some(bubble) = widget.downcast_ref::<ui::MessageBubble>() {
        return Some(bubble.clone());
    }
    let mut child = widget.first_child();
    while let Some(c) = child {
        if let Some(found) = find_message_bubble(&c) {
            return Some(found);
        }
        child = c.next_sibling();
    }
    None
}

fn can_send_messages_in_chat(chat: &model::Chat) -> bool {
    use tdlib::enums::ChatMemberStatus::*;
    let member_status = match chat.chat_type() {
        model::ChatType::Supergroup(supergroup) => Some(supergroup.status()),
        model::ChatType::BasicGroup(supergroup) => Some(supergroup.status()),
        _ => None,
    };
    member_status
        .map(|s| match s.0 {
            Creator(_) => true,
            Administrator(_) => true,
            Member(_) => chat.permissions().0.can_send_basic_messages,
            Restricted(data) => {
                chat.permissions().0.can_send_basic_messages
                    && data.permissions.can_send_basic_messages
            }
            Left => false,
            Banned(_) => false,
        })
        .unwrap_or(true)
}
