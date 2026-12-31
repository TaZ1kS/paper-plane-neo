use std::cell::Cell;
use std::cell::OnceCell;
use std::cell::RefCell;
use std::sync::OnceLock;

use adw::prelude::*;
use anyhow::anyhow;
use gettextrs::gettext;
use glib::clone;
use gtk::gio;
use gtk::glib;
use gtk::subclass::prelude::*;
use gtk::CompositeTemplate;

use crate::expressions;
use crate::haptics;
use crate::i18n::gettext_f;
use crate::model;
use crate::strings;
use crate::types::MessageId;
use crate::ui;
use crate::utils;

const PHOTO_MIME_TYPES: &[&str] = &["image/png", "image/jpeg"];

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum ChatActionBarState {
    #[default]
    Composing,
    Replying(i64),
    Editing(i64),
}

impl ChatActionBarState {
    fn replying(&self) -> i64 {
        match self {
            Self::Replying(message_id) => *message_id,
            _ => 0,
        }
    }
}

mod imp {
    use super::*;

    #[derive(Debug, Default, CompositeTemplate)]
    #[template(resource = "/app/drey/paper-plane/ui/session/content/chat_action_bar.ui")]
    pub(crate) struct ChatActionBar {
        pub(super) chat: glib::WeakRef<model::Chat>,
        pub(super) forum_topic_id: Cell<i32>,
        pub(super) chat_action_in_cooldown: Cell<bool>,
        pub(super) is_switching_chat: Cell<bool>,
        pub(super) state: Cell<ChatActionBarState>,
        pub(super) emoji_chooser: RefCell<Option<gtk::EmojiChooser>>,
        pub(super) voice_child: RefCell<Option<std::process::Child>>,
        pub(super) voice_path: RefCell<Option<std::path::PathBuf>>,
        pub(super) voice_started_at: Cell<Option<std::time::Instant>>,
        pub(super) voice_timer_source: RefCell<Option<glib::SourceId>>,
        pub(super) chat_signal_group: OnceCell<glib::SignalGroup>,
        pub(super) basic_group_signal_group: OnceCell<glib::SignalGroup>,
        pub(super) supergroup_signal_group: OnceCell<glib::SignalGroup>,
        pub(super) bindings: RefCell<Vec<gtk::ExpressionWatch>>,
        #[template_child]
        pub(super) top_bar_revealer: TemplateChild<gtk::Revealer>,
        #[template_child]
        pub(super) top_bar_image: TemplateChild<gtk::Image>,
        #[template_child]
        pub(super) top_bar_title_label: TemplateChild<gtk::Inscription>,
        #[template_child]
        pub(super) top_bar_message_label: TemplateChild<gtk::Inscription>,
        #[template_child]
        pub(super) message_entry: TemplateChild<ui::MessageEntry>,
        #[template_child]
        pub(super) send_message_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) send_or_mic_stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub(super) recording_time_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) select_file_button: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub(super) send_options_menu: TemplateChild<gio::MenuModel>,
        #[template_child]
        pub(super) restriction_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) mute_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) action_bar_stack: TemplateChild<gtk::Stack>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ChatActionBar {
        const NAME: &'static str = "PaplChatActionBar";
        type Type = super::ChatActionBar;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();

            klass.install_action(
                "chat-action-bar.cancel-action",
                None,
                move |widget, _, _| {
                    widget.cancel_action();
                },
            );
            klass.install_action_async(
                "chat-action-bar.select-file",
                None,
                |widget, _, _| async move {
                    widget.select_file().await;
                },
            );
            klass.install_action("chat-action-bar.create-poll", None, |widget, _, _| {
                widget.show_create_poll_dialog();
            });
            klass.install_action_async(
                "chat-action-bar.send-silent",
                None,
                |widget, _, _| async move {
                    widget.send_text_message_with_options(true, 0).await;
                },
            );
            klass.install_action("chat-action-bar.schedule-message", None, |widget, _, _| {
                widget.show_schedule_message_dialog();
            });
            klass.install_action("chat-action-bar.open-sticker-picker", None, |widget, _, _| {
                widget.open_sticker_picker();
            });
            klass.install_action("chat-action-bar.start-voice-record", None, |widget, _, _| {
                widget.start_voice_recording();
            });
            klass.install_action("chat-action-bar.cancel-voice-record", None, |widget, _, _| {
                widget.cancel_voice_recording();
            });
            klass.install_action_async(
                "chat-action-bar.send-voice-record",
                None,
                |widget, _, _| async move {
                    widget.send_voice_recording().await;
                },
            );
            klass.install_action_async(
                "chat-action-bar.send-message",
                None,
                |widget, _, _| async move {
                    if let ChatActionBarState::Editing(_) = widget.imp().state.get() {
                        widget.edit_message().await;
                    } else {
                        widget.send_text_message().await;
                    }
                },
            );
            klass.install_action_async(
                "chat-action-bar.join-chat",
                None,
                |widget, _, _| async move {
                    let chat = widget.chat().unwrap();
                    match tdlib::functions::join_chat(chat.id(), chat.session_().client_().id())
                        .await
                    {
                        Ok(_) => {
                            let sidebar = utils::ancestor::<_, ui::Sidebar>(&widget);
                            // Select chat recently joined by the user
                            sidebar.set_selected_chat(Some(&chat));
                        }
                        Err(e) => {
                            log::warn!("Failed to join chat: {e:?}");
                            utils::show_toast(
                                &widget,
                                gettext_f("Failed to join chat: {error}", &[("error", &e.message)]),
                            );
                        }
                    }
                },
            );
            klass.install_action_async(
                "chat-action-bar.toggle-mute",
                None,
                |widget, _, _| async move {
                    widget.toggle_mute().await;
                },
            );
            klass.install_action_async(
                "chat-action-bar.unblock-chat",
                None,
                |widget, _, _| async move {
                    let chat = widget.chat().unwrap();
                    if let model::ChatType::Private(user) = chat.chat_type() {
                        let message_sender =
                            tdlib::enums::MessageSender::User(tdlib::types::MessageSenderUser {
                                user_id: user.id(),
                            });
                        let result = tdlib::functions::set_message_sender_block_list(
                            message_sender,
                            None,
                            chat.session_().client_().id(),
                        )
                        .await;
                        if let Err(e) = result {
                            log::warn!("Failed to unblock user: {:?}", e);
                        }
                    }
                },
            )
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for ChatActionBar {
        fn properties() -> &'static [glib::ParamSpec] {
            static PROPERTIES: OnceLock<Vec<glib::ParamSpec>> = OnceLock::new();
            PROPERTIES.get_or_init(|| {
                vec![glib::ParamSpecObject::builder::<model::Chat>("chat")
                    .explicit_notify()
                    .build()]
            })
        }

        fn set_property(&self, _id: usize, value: &glib::Value, pspec: &glib::ParamSpec) {
            match pspec.name() {
                "chat" => self.obj().set_chat(value.get().unwrap()),
                _ => unimplemented!(),
            }
        }

        fn property(&self, _id: usize, pspec: &glib::ParamSpec) -> glib::Value {
            match pspec.name() {
                "chat" => self.obj().chat().to_value(),
                _ => unimplemented!(),
            }
        }

        fn constructed(&self) {
            self.parent_constructed();

            let obj = self.obj();

            obj.layout_manager()
                .and_then(|l| l.downcast::<gtk::BoxLayout>().ok())
                .unwrap()
                .set_orientation(gtk::Orientation::Vertical);

            self.message_entry.connect_formatted_text_notify(clone!(
                #[weak]
                obj,
                move |message_entry, _| {
                    // Enable the send-message action only when the message entry contains
                    // at least one non-whitespace character
                    let should_enable = message_entry
                        .formatted_text()
                        .map(|f| f.0.text.contains(|c: char| !c.is_whitespace()))
                        .unwrap_or_default();
                    obj.action_set_enabled("chat-action-bar.send-message", should_enable);
                    obj.action_set_enabled("chat-action-bar.send-silent", should_enable);
                    obj.action_set_enabled("chat-action-bar.schedule-message", should_enable);
                    let is_editing = matches!(obj.imp().state.get(), ChatActionBarState::Editing(_));
                    obj.imp().send_or_mic_stack.set_visible_child_name(
                        if should_enable || is_editing {
                            "send"
                        } else {
                            "mic"
                        },
                    );

                    // Send typing action
                    if !should_enable || obj.imp().is_switching_chat.get() {
                        return;
                    }
                    utils::spawn(clone!(
                        #[weak]
                        obj,
                        async move {
                            obj.send_chat_action(tdlib::enums::ChatAction::Typing).await;
                        }
                    ));
                }
            ));

            self.message_entry.connect_paste_clipboard(clone!(
                #[weak]
                obj,
                move |_| {
                    obj.handle_paste_action();
                }
            ));

            self.message_entry.connect_emoji_button_press(clone!(
                #[weak]
                obj,
                move |_, button| {
                    obj.show_emoji_chooser(&button);
                }
            ));

            // The message entry is always empty at this point, so disable the
            // send-message action
            obj.action_set_enabled("chat-action-bar.send-message", false);
            obj.action_set_enabled("chat-action-bar.send-silent", false);
            obj.action_set_enabled("chat-action-bar.schedule-message", false);

            // Long-press or right-click on Send opens silent / schedule menu.
            let send_popover = gtk::PopoverMenu::from_model(Some(&*self.send_options_menu));
            send_popover.set_parent(&*self.send_message_button);
            send_popover.set_position(gtk::PositionType::Top);
            let lp = gtk::GestureLongPress::builder().touch_only(true).build();
            let pop_lp = send_popover.clone();
            lp.connect_pressed(move |_, _, _| {
                haptics::trigger("button-pressed");
                pop_lp.popup();
            });
            self.send_message_button.add_controller(lp);
            let rc = gtk::GestureClick::builder().button(3).build();
            let pop_rc = send_popover;
            rc.connect_pressed(move |_, _, _, _| {
                pop_rc.popup();
            });
            self.send_message_button.add_controller(rc);

            self.message_entry.connect_activate(clone!(
                #[weak]
                obj,
                move |_| {
                    obj.activate_action("chat-action-bar.send-message", None)
                        .unwrap()
                }
            ));

            obj.create_signal_groups();

            // Close reply/edit bar when Escape is pressed inside the action bar (#538).
            let key_controller = gtk::EventControllerKey::new();
            key_controller.set_propagation_phase(gtk::PropagationPhase::Capture);
            key_controller.connect_key_pressed(clone!(
                #[weak]
                obj,
                #[upgrade_or]
                glib::Propagation::Proceed,
                move |_, key, _, _| {
                    if key == gtk::gdk::Key::Escape
                        && obj.imp().state.get() != ChatActionBarState::Composing
                    {
                        obj.cancel_action();
                        glib::Propagation::Stop
                    } else {
                        glib::Propagation::Proceed
                    }
                }
            ));
            obj.add_controller(key_controller);
        }

        fn dispose(&self) {
            if let Some(src) = self.voice_timer_source.borrow_mut().take() {
                src.remove();
            }
            if let Some(mut child) = self.voice_child.borrow_mut().take() {
                let _ = child.kill();
                let _ = child.wait();
            }
            if let Some(path) = self.voice_path.borrow_mut().take() {
                let _ = std::fs::remove_file(path);
            }
            self.top_bar_revealer.unparent();
            self.action_bar_stack.unparent();
            if let Some(emoji_chooser) = self.emoji_chooser.take() {
                emoji_chooser.unparent();
            }
        }
    }

    impl WidgetImpl for ChatActionBar {}
}

glib::wrapper! {
    pub(crate) struct ChatActionBar(ObjectSubclass<imp::ChatActionBar>)
        @extends gtk::Widget;
}

impl Default for ChatActionBar {
    fn default() -> Self {
        Self::new()
    }
}

impl ChatActionBar {
    pub(crate) fn new() -> Self {
        glib::Object::new()
    }

    fn create_signal_groups(&self) {
        let imp = self.imp();

        let chat_signal_group = glib::SignalGroup::new::<model::Chat>();
        chat_signal_group.connect_notify_local(
            Some("notification-settings"),
            clone!(
                #[weak(rename_to = obj)]
                self,
                move |_, _| {
                    obj.update_stack_page();
                }
            ),
        );
        chat_signal_group.connect_notify_local(
            Some("block-list"),
            clone!(
                #[weak(rename_to = obj)]
                self,
                move |_, _| {
                    obj.update_stack_page();
                }
            ),
        );
        imp.chat_signal_group.set(chat_signal_group).unwrap();

        let basic_group_signal_group = glib::SignalGroup::new::<model::BasicGroup>();
        basic_group_signal_group.connect_notify_local(
            Some("status"),
            clone!(
                #[weak(rename_to = obj)]
                self,
                move |_, _| {
                    obj.update_stack_page();
                }
            ),
        );
        imp.basic_group_signal_group
            .set(basic_group_signal_group)
            .unwrap();

        let supergroup_signal_group = glib::SignalGroup::new::<model::Supergroup>();
        supergroup_signal_group.connect_notify_local(
            Some("status"),
            clone!(
                #[weak(rename_to = obj)]
                self,
                move |_, _| {
                    obj.update_stack_page();
                }
            ),
        );
        imp.supergroup_signal_group
            .set(supergroup_signal_group)
            .unwrap();
    }

    fn cancel_action(&self) {
        use ChatActionBarState::*;

        if let Editing(_) = self.imp().state.get() {
            // If we were editing, go back to the previous state by loading the
            // draft message if we have one, otherwise just reset everything
            // and go back to the "Composing" state.
            if let Some(draft_message) = self.chat().and_then(|c| c.draft_message()) {
                self.load_draft_message(draft_message);
            } else {
                self.reset();
            }
        } else {
            // We were probably replying, so just go back to "Composing" state
            self.set_state(Composing);
        }
    }

    fn set_state(&self, state: ChatActionBarState) {
        let imp = self.imp();
        if imp.state.get() == state {
            return;
        }

        // If we were editing, reset the message entry
        if let ChatActionBarState::Editing(_) = imp.state.get() {
            self.imp().message_entry.set_formatted_text(None);
        }

        // If the new state is "Editing", save the current
        // message composition state as draft message first
        if let ChatActionBarState::Editing(_) = state {
            utils::block_on(async move {
                self.save_message_as_draft().await;
            });
        }

        imp.state.set(state);

        self.update_top_bar();
        self.update_send_button();

        if let ChatActionBarState::Editing(message_id) = state {
            self.load_message_to_edit(message_id);
        }
    }

    fn update_top_bar(&self) {
        use ChatActionBarState::*;
        let imp = self.imp();

        match imp.state.get() {
            Composing => {
                imp.top_bar_title_label.set_text(None);
                imp.top_bar_message_label.set_text(None);
                imp.top_bar_revealer.set_reveal_child(false);
            }
            Replying(message_id) => {
                // TODO: Use TDLib to retrieve the message if we don't have it locally
                if let Some(message) = self.chat().and_then(|c| c.message(message_id)) {
                    // TODO: Make these labels auto update
                    imp.top_bar_title_label
                        .set_text(Some(&strings::message_sender(&message.sender(), true)));
                    imp.top_bar_message_label
                        .set_text(Some(&strings::message_content(&message)));
                } else {
                    imp.top_bar_title_label.set_text(Some(&gettext("Unknown")));
                    imp.top_bar_message_label
                        .set_text(Some(&gettext("Deleted Message")));
                }

                imp.top_bar_image
                    .set_icon_name(Some("mail-reply-sender-symbolic"));
                imp.top_bar_revealer.set_reveal_child(true);
            }
            Editing(message_id) => {
                // TODO: Use TDLib to retrieve the message if we don't have it locally
                if let Some(message) = self.chat().and_then(|c| c.message(message_id)) {
                    imp.top_bar_title_label
                        .set_text(Some(&gettext("Edit Message")));
                    imp.top_bar_message_label
                        .set_text(Some(&strings::message_content(&message)));
                } else {
                    imp.top_bar_title_label.set_text(Some(&gettext("Unknown")));
                    imp.top_bar_message_label
                        .set_text(Some(&gettext("Deleted Message")));
                }

                imp.top_bar_image.set_icon_name(Some("edit-symbolic"));
                imp.top_bar_revealer.set_reveal_child(true);
            }
        }
    }

    fn update_send_button(&self) {
        use ChatActionBarState::*;
        let imp = self.imp();

        let has_text = imp
            .message_entry
            .formatted_text()
            .map(|f| f.0.text.contains(|c: char| !c.is_whitespace()))
            .unwrap_or_default();
        match imp.state.get() {
            Editing(_) => {
                imp.send_message_button.set_icon_name("done-symbolic");
                imp.send_or_mic_stack.set_visible_child_name("send");
            }
            _ => {
                imp.send_message_button.set_icon_name("go-up-symbolic");
                imp.send_or_mic_stack
                    .set_visible_child_name(if has_text { "send" } else { "mic" });
            }
        }
    }

    fn open_sticker_picker(&self) {
        let Some(chat) = self.chat() else {
            return;
        };
        let Some(parent) = self.root().and_downcast::<gtk::Window>() else {
            return;
        };
        haptics::trigger("button-pressed");
        let reply_to = self.imp().state.get().replying();
        let topic_id = self.imp().forum_topic_id.get();
        let obj = self.clone();
        ui::StickerPicker::present(&parent, &chat, reply_to, topic_id, move || {
            if matches!(obj.imp().state.get(), ChatActionBarState::Replying(_)) {
                obj.set_state(ChatActionBarState::Composing);
            }
        });
    }

    fn start_voice_recording(&self) {
        let imp = self.imp();
        if imp.voice_child.borrow().is_some() {
            return;
        }
        let temp_dir = utils::temp_dir()
            .cloned()
            .unwrap_or_else(std::env::temp_dir);
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let path = temp_dir.join(format!("voice_{ts}.ogg"));
        let path_str = path.to_string_lossy().to_string();

        let spawned = std::process::Command::new("gst-launch-1.0")
            .args([
                "-e",
                "autoaudiosrc",
                "!",
                "audioconvert",
                "!",
                "audioresample",
                "!",
                "audio/x-raw,channels=1,rate=48000",
                "!",
                "opusenc",
                "!",
                "oggmux",
                "!",
                "filesink",
                &format!("location={path_str}"),
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .or_else(|_| {
                std::process::Command::new("parecord")
                    .args(["--file-format=oga", "--channels=1", "--rate=48000", &path_str])
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
            });

        let Ok(child) = spawned else {
            utils::show_toast(
                self,
                gettext("Voice recording requires gst-launch-1.0 or parecord"),
            );
            return;
        };

        haptics::trigger("button-pressed");
        imp.voice_child.replace(Some(child));
        imp.voice_path.replace(Some(path));
        imp.voice_started_at.set(Some(std::time::Instant::now()));
        imp.recording_time_label.set_label("0:00");
        imp.action_bar_stack.set_visible_child_name("recording");

        let src = glib::timeout_add_local(
            std::time::Duration::from_millis(250),
            clone!(
                #[weak(rename_to = obj)]
                self,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    if let Some(t0) = obj.imp().voice_started_at.get() {
                        let secs = t0.elapsed().as_secs();
                        obj.imp()
                            .recording_time_label
                            .set_label(&format!("{}:{:02}", secs / 60, secs % 60));
                        glib::ControlFlow::Continue
                    } else {
                        glib::ControlFlow::Break
                    }
                }
            ),
        );
        imp.voice_timer_source.replace(Some(src));
    }

    fn cancel_voice_recording(&self) {
        let imp = self.imp();
        if let Some(src) = imp.voice_timer_source.borrow_mut().take() {
            src.remove();
        }
        imp.voice_started_at.set(None);
        if let Some(mut child) = imp.voice_child.borrow_mut().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(path) = imp.voice_path.borrow_mut().take() {
            let _ = std::fs::remove_file(path);
        }
        haptics::trigger("button-pressed");
        self.update_stack_page();
    }

    async fn send_voice_recording(&self) {
        let imp = self.imp();
        if let Some(src) = imp.voice_timer_source.borrow_mut().take() {
            src.remove();
        }
        let duration = imp
            .voice_started_at
            .take()
            .map(|t0| t0.elapsed().as_secs().max(1) as i32)
            .unwrap_or(1);
        let child_opt = imp.voice_child.borrow_mut().take();
        let path_opt = imp.voice_path.borrow_mut().take();
        self.update_stack_page();

        let (Some(mut child), Some(path)) = (child_opt, path_opt) else {
            return;
        };

        let _ = gio::spawn_blocking(move || {
            let pid = child.id().to_string();
            let _ = std::process::Command::new("kill")
                .args(["-INT", &pid])
                .status();
            for _ in 0..12 {
                if let Ok(Some(_)) = child.try_wait() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            let _ = child.kill();
            let _ = child.wait();
        })
        .await;

        let valid = std::fs::metadata(&path)
            .map(|m| m.len() > 256)
            .unwrap_or(false);
        if !valid {
            let _ = std::fs::remove_file(&path);
            utils::show_toast(self, gettext("Voice message was empty"));
            return;
        }

        let Some(chat) = self.chat() else {
            return;
        };
        let chat_id = chat.id();
        let client_id = chat.session_().client_().id();
        let reply_id = self.imp().state.get().replying();
        let reply_to = if reply_id != 0 {
            Some(tdlib::enums::InputMessageReplyTo::Message(
                tdlib::types::InputMessageReplyToMessage {
                    message_id: reply_id,
                    quote: None,
                    checklist_task_id: 0,
                },
            ))
        } else {
            None
        };
        let content = tdlib::enums::InputMessageContent::InputMessageVoiceNote(
            tdlib::types::InputMessageVoiceNote {
                voice_note: tdlib::enums::InputFile::Local(tdlib::types::InputFileLocal {
                    path: path.to_string_lossy().to_string(),
                }),
                duration,
                waveform: String::new(),
                caption: None,
                self_destruct_type: None,
            },
        );
        haptics::trigger("button-pressed");
        if let Err(e) = tdlib::functions::send_message(
            chat_id,
            self.message_topic(),
            reply_to,
            None,
            content,
            client_id,
        )
        .await
        {
            log::warn!("Failed to send voice note: {e:?}");
            utils::show_toast(self, e.message);
        } else if matches!(self.imp().state.get(), ChatActionBarState::Replying(_)) {
            self.set_state(ChatActionBarState::Composing);
        }
    }

    fn load_message_to_edit(&self, id: MessageId) {
        if let Some(chat) = self.chat() {
            let client_id = chat.session_().client_().id();

            if let Some(message) = chat.message(id) {
                match message.content().0 {
                    tdlib::enums::MessageContent::MessageText(data) => {
                        utils::block_on(async move {
                            let tdlib::enums::FormattedText::FormattedText(markdown_text) =
                                tdlib::functions::get_markdown_text(data.text, client_id)
                                    .await
                                    .unwrap();

                            self.imp()
                                .message_entry
                                .set_formatted_text(Some(model::BoxedFormattedText(markdown_text)));
                        });
                    }
                    _ => unimplemented!(),
                }
            }
        }
    }

    fn reset(&self) {
        self.set_state(ChatActionBarState::Composing);
        self.imp().message_entry.set_formatted_text(None);
    }

    async fn compose_text_message(&self) -> Option<tdlib::enums::InputMessageContent> {
        if let Some(formatted_text) = self.imp().message_entry.as_markdown().await {
            let content = tdlib::types::InputMessageText {
                text: formatted_text,
                link_preview_options: None,
                clear_draft: true,
            };

            Some(tdlib::enums::InputMessageContent::InputMessageText(content))
        } else {
            None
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
                    obj.imp().message_entry.insert_at_cursor(emoji);
                }
            ));
            chooser.connect_hide(clone!(
                #[weak(rename_to = obj)]
                self,
                move |_| {
                    obj.imp().message_entry.grab_focus();
                }
            ));
            *emoji_chooser = Some(chooser);
        }
        emoji_chooser.as_ref().unwrap().popup();
    }

    async fn select_file(&self) {
        let dialog = gtk::FileDialog::builder()
            .title(gettext("Attach Files"))
            .build();
        let filters = gio::ListStore::new::<gtk::FileFilter>();

        let all_filter = gtk::FileFilter::new();
        all_filter.set_name(Some(&gettext("All Files")));
        all_filter.add_pattern("*");
        filters.append(&all_filter);

        let img_filter = gtk::FileFilter::new();
        img_filter.set_name(Some(&gettext("Images")));
        for mime in PHOTO_MIME_TYPES {
            img_filter.add_mime_type(mime);
        }
        filters.append(&img_filter);

        let video_filter = gtk::FileFilter::new();
        video_filter.set_name(Some(&gettext("Videos")));
        video_filter.add_mime_type("video/*");
        filters.append(&video_filter);

        let audio_filter = gtk::FileFilter::new();
        audio_filter.set_name(Some(&gettext("Audio")));
        audio_filter.add_mime_type("audio/*");
        filters.append(&audio_filter);

        dialog.set_filters(Some(&filters));
        dialog.set_default_filter(Some(&all_filter));

        let parent = self.root().and_downcast::<gtk::Window>().unwrap();
        if let Ok(files) = dialog.open_multiple_future(Some(&parent)).await {
            let mut paths = Vec::new();
            for i in 0..files.n_items() {
                if let Some(file) = files.item(i).and_downcast::<gio::File>() {
                    if let Some(p) = file.path().and_then(|p| p.to_str().map(String::from)) {
                        paths.push(p);
                    }
                }
            }
            if !paths.is_empty() {
                let chat = self.chat().unwrap();
                let win = ui::SendMediaWindow::new(
                    &parent,
                    &chat,
                    paths,
                    self.imp().state.get().replying(),
                    self.imp().forum_topic_id.get(),
                );
                win.connect_sent(clone!(
                    #[weak(rename_to = obj)]
                    self,
                    move |_| {
                        if matches!(obj.imp().state.get(), ChatActionBarState::Replying(_)) {
                            obj.set_state(ChatActionBarState::Composing);
                        }
                    }
                ));
                win.present();
            }
        }
    }

    async fn edit_message(&self) {
        if let Some(chat) = self.chat() {
            if let ChatActionBarState::Editing(message_id) = self.imp().state.get() {
                if let Some(message) = self.compose_text_message().await {
                    let client_id = chat.session_().client_().id();
                    let chat_id = chat.id();

                    let result = tdlib::functions::edit_message_text(
                        chat_id, message_id, message, client_id,
                    )
                    .await;
                    if let Err(e) = result {
                        log::warn!("Error editing a text message: {:?}", e);
                    }

                    self.cancel_action();
                }
            }
        }
    }

    async fn send_text_message(&self) {
        self.send_text_message_with_options(false, 0).await;
    }

    async fn send_text_message_with_options(&self, disable_notification: bool, send_date: i32) {
        if let Some(chat) = self.chat() {
            if let Some(message) = self.compose_text_message().await {
                let client_id = chat.session_().client_().id();
                let chat_id = chat.id();
                let message_id = match self.imp().state.get() {
                    ChatActionBarState::Replying(id) => id,
                    _ => 0,
                };
                let reply_to = if message_id != 0 {
                    Some(tdlib::enums::InputMessageReplyTo::Message(
                        tdlib::types::InputMessageReplyToMessage {
                            message_id,
                            quote: None,
                            checklist_task_id: 0,
                        },
                    ))
                } else {
                    None
                };
                let options = if disable_notification || send_date > 0 {
                    Some(tdlib::types::MessageSendOptions {
                        suggested_post_info: None,
                        disable_notification,
                        from_background: false,
                        paid_message_star_count: 0,
                        update_order_of_installed_sticker_sets: false,
                        scheduling_state: if send_date > 0 {
                            Some(tdlib::enums::MessageSchedulingState::SendAtDate(
                                tdlib::types::MessageSchedulingStateSendAtDate {
                                    send_date,
                                    repeat_period: 0,
                                },
                            ))
                        } else {
                            None
                        },
                        effect_id: 0,
                        sending_id: 0,
                        only_preview: false,
                    })
                } else {
                    None
                };

                // Send the message
                haptics::trigger("button-pressed");
                let result = tdlib::functions::send_message(
                    chat_id,
                    self.message_topic(),
                    reply_to,
                    options,
                    message,
                    client_id,
                )
                .await;
                match result {
                    Ok(_) => {
                        if send_date > 0 {
                            utils::show_toast(self, gettext("Message scheduled"));
                        } else if disable_notification {
                            utils::show_toast(self, gettext("Sent silently"));
                        }
                    }
                    Err(e) => {
                        log::warn!("Error sending a message: {:?}", e);
                        utils::show_toast(self, e.message);
                    }
                }

                self.reset();
            }
        }
    }

    fn show_schedule_message_dialog(&self) {
        let Some(win) = self.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let dialog = adw::Dialog::builder()
            .title(gettext("Schedule Message"))
            .content_width(320)
            .content_height(300)
            .build();
        let tv = adw::ToolbarView::new();
        tv.add_top_bar(&adw::HeaderBar::new());

        let vbox = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(10)
            .margin_top(16)
            .margin_bottom(16)
            .margin_start(16)
            .margin_end(16)
            .build();

        let now = glib::DateTime::now_local()
            .map(|d| d.to_unix())
            .unwrap_or(0);
        let tomorrow_9 = glib::DateTime::now_local()
            .and_then(|d| d.add_days(1))
            .and_then(|next| {
                glib::DateTime::from_local(next.year(), next.month(), next.day_of_month(), 9, 0, 0.0)
            })
            .map(|d| d.to_unix())
            .unwrap_or(now + 86_400);

        for (label, target_ts) in [
            (gettext("In 15 minutes"), now + 15 * 60),
            (gettext("In 1 hour"), now + 3600),
            (gettext("In 3 hours"), now + 3 * 3600),
            (gettext("Tomorrow 09:00"), tomorrow_9),
        ] {
            let btn = gtk::Button::builder().label(&label).build();
            btn.add_css_class("pill");
            let ts = target_ts as i32;
            btn.connect_clicked(clone!(
                #[weak(rename_to = bar)]
                self,
                #[weak]
                dialog,
                move |_| {
                    dialog.close();
                    utils::spawn(clone!(
                        #[weak]
                        bar,
                        async move {
                            bar.send_text_message_with_options(false, ts).await;
                        }
                    ));
                }
            ));
            vbox.append(&btn);
        }

        tv.set_content(Some(&vbox));
        dialog.set_child(Some(&tv));
        dialog.present(Some(&win));
    }

    fn show_create_poll_dialog(&self) {
        use std::cell::RefCell;
        use std::rc::Rc;

        let Some(chat) = self.chat() else {
            return;
        };
        let Some(win) = self.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let chat_id = chat.id();
        let client_id = chat.session_().client_().id();

        let dialog = adw::Dialog::builder()
            .title(gettext("Create Poll"))
            .content_width(360)
            .content_height(480)
            .build();
        let tv = adw::ToolbarView::new();
        let header = adw::HeaderBar::new();
        let send_btn = gtk::Button::builder().label(gettext("Send")).build();
        send_btn.add_css_class("suggested-action");
        header.pack_end(&send_btn);
        tv.add_top_bar(&header);

        let scrolled = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        let vbox = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();

        let q_list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .build();
        q_list.add_css_class("boxed-list");
        let q_row = adw::EntryRow::builder()
            .title(gettext("Question"))
            .build();
        q_list.append(&q_row);

        let opt_list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .build();
        opt_list.add_css_class("boxed-list");
        let opt_rows: Rc<RefCell<Vec<adw::EntryRow>>> = Rc::new(RefCell::new(Vec::new()));
        let add_option = {
            let opt_list = opt_list.clone();
            let opt_rows = opt_rows.clone();
            move || {
                let n = opt_rows.borrow().len();
                if n >= 10 {
                    return;
                }
                let r = adw::EntryRow::builder()
                    .title(format!("{} {}", gettext("Option"), n + 1))
                    .build();
                opt_list.append(&r);
                opt_rows.borrow_mut().push(r);
            }
        };
        add_option();
        add_option();

        let add_opt_btn = gtk::Button::builder()
            .label(gettext("+ Add Option"))
            .halign(gtk::Align::Center)
            .build();
        add_opt_btn.add_css_class("pill");
        let add_opt_cb = add_option.clone();
        add_opt_btn.connect_clicked(move |_| add_opt_cb());

        let flags_list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .build();
        flags_list.add_css_class("boxed-list");
        let anon_row = adw::SwitchRow::builder()
            .title(gettext("Anonymous Voting"))
            .active(true)
            .build();
        let multi_row = adw::SwitchRow::builder()
            .title(gettext("Allow Multiple Answers"))
            .active(false)
            .build();
        flags_list.append(&anon_row);
        flags_list.append(&multi_row);

        vbox.append(&q_list);
        vbox.append(&opt_list);
        vbox.append(&add_opt_btn);
        vbox.append(&flags_list);
        scrolled.set_child(Some(&vbox));
        tv.set_content(Some(&scrolled));
        dialog.set_child(Some(&tv));

        send_btn.connect_clicked(clone!(
            #[weak(rename_to = bar)]
            self,
            #[weak]
            dialog,
            #[weak]
            q_row,
            #[weak]
            anon_row,
            #[weak]
            multi_row,
            move |btn| {
                let question = q_row.text().trim().to_string();
                let options: Vec<tdlib::types::FormattedText> = opt_rows
                    .borrow()
                    .iter()
                    .map(|r| r.text().trim().to_string())
                    .filter(|s| !s.is_empty())
                    .map(|text| tdlib::types::FormattedText {
                        text,
                        entities: vec![],
                    })
                    .collect();
                if question.is_empty() || options.len() < 2 {
                    utils::show_toast(&bar, gettext("Enter a question and at least 2 options"));
                    return;
                }
                let is_anonymous = anon_row.is_active();
                let allow_multiple = multi_row.is_active();
                let content = tdlib::enums::InputMessageContent::InputMessagePoll(
                    tdlib::types::InputMessagePoll {
                        question: tdlib::types::FormattedText {
                            text: question,
                            entities: vec![],
                        },
                        options,
                        is_anonymous,
                        r#type: tdlib::enums::PollType::Regular(tdlib::types::PollTypeRegular {
                            allow_multiple_answers: allow_multiple,
                        }),
                    },
                );
                btn.set_sensitive(false);
                let btn_weak = btn.downgrade();
                let topic = bar.message_topic();
                utils::spawn(clone!(
                    #[weak]
                    bar,
                    #[weak]
                    dialog,
                    async move {
                        let res = tdlib::functions::send_message(
                            chat_id, topic, None, None, content, client_id,
                        )
                        .await;
                        if let Some(b) = btn_weak.upgrade() {
                            b.set_sensitive(true);
                        }
                        match res {
                            Ok(_) => {
                                haptics::trigger("button-pressed");
                                dialog.close();
                            }
                            Err(e) => utils::show_toast(&bar, e.message),
                        }
                    }
                ));
            }
        ));

        dialog.present(Some(&win));
    }

    fn is_chat_muted(&self) -> bool {
        let chat = self.chat().unwrap();
        let notifications = chat.notification_settings().0;
        if notifications.use_default_mute_for {
            chat.session_()
                .channel_chats_notification_settings()
                .0
                .mute_for
                != 0
        } else {
            notifications.mute_for != 0
        }
    }

    async fn toggle_mute(&self) {
        let chat = self.chat().unwrap();
        let mut notifications = chat.clone().notification_settings().0;
        let default = chat.session_().channel_chats_notification_settings().0;
        if default.mute_for == notifications.mute_for {
            notifications.use_default_mute_for = false;
            if notifications.mute_for == 0 {
                let now = glib::DateTime::now_utc().unwrap().to_unix() as i32;
                notifications.mute_for = i32::MAX - now
            } else {
                notifications.mute_for = 0
            }
        } else {
            notifications.use_default_mute_for = true;
        }

        let result = tdlib::functions::set_chat_notification_settings(
            chat.id(),
            notifications.clone(),
            chat.session_().client_().id(),
        )
        .await;
        if let Err(e) = result {
            log::warn!("Failed to unmute/mute chat: {:?}", e);
        }
    }

    async fn save_message_as_draft(&self) {
        if let Some(chat) = self.chat() {
            let client_id = chat.session_().client_().id();
            let chat_id = chat.id();
            let reply_to = if let ChatActionBarState::Replying(id) = self.imp().state.get() {
                Some(tdlib::enums::InputMessageReplyTo::Message(
                    tdlib::types::InputMessageReplyToMessage {
                        message_id: id,
                        quote: None,
                        checklist_task_id: 0,
                    },
                ))
            } else {
                None
            };
            let draft_message =
                self.compose_text_message()
                    .await
                    .map(|message| tdlib::types::DraftMessage {
                        reply_to,
                        date: glib::DateTime::now_local().unwrap().to_unix() as i32,
                        input_message_text: message,
                        effect_id: 0,
                        suggested_post_info: None,
                    });

            // Save draft message
            let result = tdlib::functions::set_chat_draft_message(
                chat_id,
                self.message_topic(),
                draft_message,
                client_id,
            )
            .await;
            if let Err(e) = result {
                log::warn!("Error setting a draft message: {:?}", e);
            }
        }
    }

    fn load_draft_message(&self, message: model::BoxedDraftMessage) {
        let imp = self.imp();

        if let Some(tdlib::enums::InputMessageReplyTo::Message(reply)) = message.0.reply_to {
            if reply.message_id != 0 {
                self.set_state(ChatActionBarState::Replying(reply.message_id));
            } else {
                self.set_state(ChatActionBarState::Composing);
            }
        } else {
            self.set_state(ChatActionBarState::Composing);
        }

        if let tdlib::enums::InputMessageContent::InputMessageText(content) =
            message.0.input_message_text
        {
            imp.message_entry
                .set_formatted_text(Some(model::BoxedFormattedText(content.text)));
        } else {
            log::warn!(
                "Unexpected draft message type: {:?}",
                message.0.input_message_text
            );
            imp.message_entry.set_formatted_text(None);
        }
    }

    async fn send_chat_action(&self, action: tdlib::enums::ChatAction) {
        let imp = self.imp();
        if imp.chat_action_in_cooldown.get() {
            return;
        }

        if let Some(chat) = self.chat() {
            let client_id = chat.session_().client_().id();
            let chat_id = chat.id();

            // Enable chat action cooldown right away
            imp.chat_action_in_cooldown.set(true);

            // Send typing action
            let result = tdlib::functions::send_chat_action(
                chat_id,
                self.message_topic(),
                Some(action),
                client_id,
            )
            .await;
            if result.is_ok() {
                glib::timeout_add_seconds_local_once(
                    5,
                    clone!(
                        #[weak(rename_to = obj)]
                        self,
                        move || {
                            obj.imp().chat_action_in_cooldown.set(false);
                        }
                    ),
                );
            } else {
                imp.chat_action_in_cooldown.set(false);
            }
        }
    }

    pub(crate) fn handle_paste_action(&self) {
        if let Some(chat) = self.chat() {
            utils::spawn(clone!(
                #[weak(rename_to = obj)]
                self,
                async move {
                    if let Err(e) = obj.handle_image_clipboard(chat).await {
                        log::warn!("Error on pasting an image: {:?}", e);
                    }
                }
            ));
        }
    }

    async fn handle_image_clipboard(&self, chat: model::Chat) -> Result<(), anyhow::Error> {
        if let Ok((stream, mime)) = self
            .clipboard()
            .read_future(PHOTO_MIME_TYPES, glib::Priority::DEFAULT)
            .await
        {
            let extension = match mime.as_str() {
                "image/png" => "png",
                "image/jpeg" | "image/jpg" => "jpg",
                _ => "png",
            };

            let temp_dir = utils::temp_dir()
                .ok_or_else(|| anyhow!("The temporary directory doesn't exist"))?;
            let path = temp_dir.join("clipboard").with_extension(extension);

            save_stream_to_file(stream, &path).await?;

            let parent = self.root().and_downcast().unwrap();
            let path = path.to_str().unwrap().to_string();
            let win = ui::SendMediaWindow::new(
                &parent,
                &chat,
                vec![path],
                self.imp().state.get().replying(),
                self.imp().forum_topic_id.get(),
            );
            win.connect_sent(clone!(
                #[weak(rename_to = obj)]
                self,
                move |_| {
                    if matches!(obj.imp().state.get(), ChatActionBarState::Replying(_)) {
                        obj.set_state(ChatActionBarState::Composing);
                    }
                }
            ));
            win.present();
        }

        Ok(())
    }

    pub(crate) fn set_forum_topic_id(&self, topic_id: i32) {
        self.imp().forum_topic_id.set(topic_id);
    }

    fn message_topic(&self) -> Option<tdlib::enums::MessageTopic> {
        let tid = self.imp().forum_topic_id.get();
        (tid > 0).then(|| {
            tdlib::enums::MessageTopic::Forum(tdlib::types::MessageTopicForum {
                forum_topic_id: tid,
            })
        })
    }

    pub(crate) fn chat(&self) -> Option<model::Chat> {
        self.imp().chat.upgrade()
    }

    fn set_chat(&self, chat: Option<&model::Chat>) {
        if self.chat().as_ref() == chat {
            return;
        }

        let imp = self.imp();

        // Snapshot previous chat's state and text before mutating anything (#611).
        let old_chat = self.chat();
        let old_topic = self.message_topic();
        let old_state = imp.state.get();
        let old_text = imp.message_entry.formatted_text();
        if let Some(prev_chat) = old_chat {
            if !matches!(old_state, ChatActionBarState::Editing(_)) {
                let old_reply_id = old_state.replying();
                let has_text = old_text.as_ref().is_some_and(|t| !t.0.text.is_empty());
                let has_content = has_text || old_reply_id != 0;
                if has_content || prev_chat.draft_message().is_some() {
                    utils::spawn(async move {
                        let client_id = prev_chat.session_().client_().id();
                        let reply_to = if old_reply_id != 0 {
                            Some(tdlib::enums::InputMessageReplyTo::Message(
                                tdlib::types::InputMessageReplyToMessage {
                                    message_id: old_reply_id,
                                    quote: None,
                                    checklist_task_id: 0,
                                },
                            ))
                        } else {
                            None
                        };
                        let draft_message = if has_content {
                            let formatted = if let Some(boxed) = old_text {
                                if !boxed.0.text.is_empty() {
                                    tdlib::functions::parse_markdown(boxed.0.clone(), client_id)
                                        .await
                                        .map(|f| {
                                            let tdlib::enums::FormattedText::FormattedText(t) = f;
                                            t
                                        })
                                        .unwrap_or(boxed.0)
                                } else {
                                    boxed.0
                                }
                            } else {
                                tdlib::types::FormattedText {
                                    text: String::new(),
                                    entities: vec![],
                                }
                            };
                            Some(tdlib::types::DraftMessage {
                                reply_to,
                                date: glib::DateTime::now_local()
                                    .map(|dt| dt.to_unix() as i32)
                                    .unwrap_or_default(),
                                input_message_text:
                                    tdlib::enums::InputMessageContent::InputMessageText(
                                        tdlib::types::InputMessageText {
                                            text: formatted,
                                            link_preview_options: None,
                                            clear_draft: true,
                                        },
                                    ),
                                effect_id: 0,
                                suggested_post_info: None,
                            })
                        } else {
                            None
                        };
                        if let Err(e) = tdlib::functions::set_chat_draft_message(
                            prev_chat.id(),
                            old_topic,
                            draft_message,
                            client_id,
                        )
                        .await
                        {
                            log::warn!("Error setting a draft message: {:?}", e);
                        }
                    });
                }
            }
        }

        let mut bindings = imp.bindings.borrow_mut();
        while let Some(binding) = bindings.pop() {
            binding.unwatch();
        }
        drop(bindings);

        // Set the new chat before loading its draft so reply previews resolve from the new chat.
        imp.is_switching_chat.set(true);
        imp.forum_topic_id.set(0);
        imp.chat.set(chat);

        if let Some(chat) = chat {
            if let Some(draft_message) = chat.draft_message() {
                self.load_draft_message(draft_message);
            } else {
                self.reset();
            }

            imp.chat_action_in_cooldown.set(false);

            // Handle restriction_label caption
            let restriction_label_binding = expressions::restriction_expression(chat).bind(
                &*imp.restriction_label,
                "label",
                Some(chat),
            );

            imp.bindings.borrow_mut().push(restriction_label_binding);
        } else {
            self.reset();
        }

        imp.is_switching_chat.set(false);

        self.update_stack_page();
        self.update_signal_groups();

        self.notify("chat");
    }

    pub(crate) fn reply_to_message_id(&self, id: MessageId) {
        self.set_state(ChatActionBarState::Replying(id));
        self.imp().message_entry.grab_focus();
    }

    pub(crate) fn edit_message_id(&self, id: MessageId) {
        self.set_state(ChatActionBarState::Editing(id));
        self.imp().message_entry.grab_focus();
    }

    fn update_stack_page(&self) {
        if let Some(chat) = self.chat() {
            let imp = self.imp();

            match chat.chat_type() {
                model::ChatType::Private(user) => {
                    let is_deleted = matches!(user.user_type().0, tdlib::enums::UserType::Deleted);
                    let is_blocked = chat.is_blocked();
                    if is_deleted {
                        // TODO: Add delete chat button
                        imp.action_bar_stack.set_visible_child_name("entry");
                    } else if is_blocked {
                        imp.action_bar_stack.set_visible_child_name("unblock");
                    } else {
                        imp.action_bar_stack.set_visible_child_name("entry");
                    }
                }
                model::ChatType::Secret(secret) => {
                    let is_closed = matches!(secret.state(), model::SecretChatState::Closed);
                    let is_blocked = chat.is_blocked();
                    if is_closed {
                        // TODO: Add delete chat button
                        imp.action_bar_stack.set_visible_child_name("entry");
                    } else if is_blocked {
                        imp.action_bar_stack.set_visible_child_name("unblock");
                    } else {
                        imp.action_bar_stack.set_visible_child_name("entry");
                    }
                }
                model::ChatType::Supergroup(data) if data.is_channel() => match data.status().0 {
                    tdlib::enums::ChatMemberStatus::Creator(_)
                    | tdlib::enums::ChatMemberStatus::Administrator(_) => {
                        imp.action_bar_stack.set_visible_child_name("entry");
                    }
                    tdlib::enums::ChatMemberStatus::Left => {
                        imp.action_bar_stack.set_visible_child_name("join");
                    }
                    _ => {
                        imp.action_bar_stack.set_visible_child_name("mute");

                        if self.is_chat_muted() {
                            imp.mute_button.set_label(&gettext("Unmute"));
                        } else {
                            imp.mute_button.set_label(&gettext("Mute"));
                        }
                    }
                },
                model::ChatType::Supergroup(data) => match data.status().0 {
                    tdlib::enums::ChatMemberStatus::Restricted(data)
                        if !data.permissions.can_send_basic_messages =>
                    {
                        imp.action_bar_stack.set_visible_child_name("restricted");
                    }
                    tdlib::enums::ChatMemberStatus::Left => {
                        imp.action_bar_stack.set_visible_child_name("join");
                    }
                    _ => {
                        imp.action_bar_stack.set_visible_child_name("entry");
                    }
                },
                model::ChatType::BasicGroup(data) => match data.status().0 {
                    tdlib::enums::ChatMemberStatus::Restricted(_) => {
                        imp.action_bar_stack.set_visible_child_name("restricted");
                    }
                    tdlib::enums::ChatMemberStatus::Left => {
                        imp.action_bar_stack.set_visible_child_name("join");
                    }
                    _ => {
                        imp.action_bar_stack.set_visible_child_name("entry");
                    }
                },
            }
        }
    }

    fn update_signal_groups(&self) {
        let imp = self.imp();

        let chat = self.chat();
        imp.chat_signal_group
            .get()
            .unwrap()
            .set_target(chat.as_ref());

        let basic_group = chat
            .as_ref()
            .and_then(|c| c.chat_type().basic_group().cloned());
        imp.basic_group_signal_group
            .get()
            .unwrap()
            .set_target(basic_group.as_ref());

        let supergroup = chat.and_then(|c| c.chat_type().supergroup().cloned());
        imp.supergroup_signal_group
            .get()
            .unwrap()
            .set_target(supergroup.as_ref());
    }
}

async fn save_stream_to_file(
    stream: gio::InputStream,
    path: impl AsRef<std::path::Path>,
) -> Result<(), glib::Error> {
    let file = gio::File::for_path(path);
    let file_stream = file
        .replace_future(
            None,
            false,
            gio::FileCreateFlags::REPLACE_DESTINATION,
            glib::Priority::DEFAULT,
        )
        .await?;

    file_stream
        .splice_future(
            &stream,
            gio::OutputStreamSpliceFlags::CLOSE_SOURCE | gio::OutputStreamSpliceFlags::CLOSE_TARGET,
            glib::Priority::DEFAULT,
        )
        .await?;

    Ok(())
}
