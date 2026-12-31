use std::cell::Cell;
use std::cell::OnceCell;
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::OnceLock;

use adw::prelude::*;
use adw::subclass::prelude::*;
use futures::Future;
use gettextrs::gettext;
use glib::clone;
use gtk::gio;
use gtk::glib;
use gtk::graphene;
use gtk::CompositeTemplate;

use crate::expressions;
use crate::haptics;
use crate::i18n::ngettext_f;
use crate::model;
use crate::strings;
use crate::ui;
use crate::utils;

mod imp {
    use super::*;

    #[derive(Debug, Default, CompositeTemplate)]
    #[template(resource = "/app/drey/paper-plane/ui/session/content/chat_history.ui")]
    pub(crate) struct ChatHistory {
        pub(super) chat: glib::WeakRef<model::Chat>,
        pub(super) chat_handler: RefCell<Option<glib::SignalHandlerId>>,
        pub(super) model: RefCell<Option<model::ChatHistoryModel>>,
        pub(super) message_menu: OnceCell<gtk::PopoverMenu>,
        pub(super) is_auto_scrolling: Cell<bool>,
        pub(super) is_loading_messages: Cell<bool>,
        pub(super) has_more_history: Cell<bool>,
        pub(super) sticky: Cell<bool>,
        pub(super) pending_scroll_offset_from_bottom: Cell<Option<f64>>,
        pub(super) pending_prev_upper: Cell<f64>,
        pub(super) last_vadj_value: Cell<f64>,
        pub(super) last_dist_from_bottom: Cell<f64>,
        pub(super) scroll_bottom_scheduled: Cell<bool>,
        pub(super) viewed_message_ids: RefCell<HashSet<i64>>,
        pub(super) viewed_message_ids_changed: Cell<bool>,
        pub(super) viewed_flush_scheduled: Cell<bool>,
        pub(super) pinned_message_id: Cell<i64>,
        pub(super) pinned_messages: RefCell<Vec<(i64, String)>>,
        pub(super) pinned_index: Cell<usize>,
        pub(super) pinned_handler: RefCell<Option<glib::SignalHandlerId>>,
        pub(super) selection_mode: Cell<bool>,
        pub(super) selected_message_ids: RefCell<HashSet<i64>>,
        pub(super) forum_topics: RefCell<Vec<tdlib::types::ForumTopic>>,
        pub(super) active_forum_topic_id: Cell<i32>,
        pub(super) active_forum_topic_name: RefCell<Option<String>>,
        pub(super) back_swipe_offset_x: Cell<f32>,
        pub(super) back_swipe_threshold_crossed: Cell<bool>,
        pub(super) back_snap_animating: Cell<bool>,
        pub(super) back_axis_locked: Cell<i8>,
        pub(super) back_swipe_allowed: Cell<bool>,
        pub(super) chat_subtitle_signals: OnceCell<glib::SignalGroup>,
        pub(super) user_subtitle_signals: OnceCell<glib::SignalGroup>,
        pub(super) basic_group_subtitle_signals: OnceCell<glib::SignalGroup>,
        pub(super) supergroup_subtitle_signals: OnceCell<glib::SignalGroup>,
        #[template_child]
        pub(super) window_title: TemplateChild<adw::WindowTitle>,
        #[template_child]
        pub(super) background: TemplateChild<ui::Background>,
        #[template_child]
        pub(super) scrolled_window: TemplateChild<gtk::ScrolledWindow>,
        #[template_child]
        pub(super) list_view: TemplateChild<gtk::ListView>,
        #[template_child]
        pub(super) chat_action_bar: TemplateChild<ui::ChatActionBar>,
        #[template_child]
        pub(super) search_entry: TemplateChild<gtk::SearchEntry>,
        #[template_child]
        pub(super) search_bar: TemplateChild<gtk::SearchBar>,
        #[template_child]
        pub(super) search_results_revealer: TemplateChild<gtk::Revealer>,
        #[template_child]
        pub(super) search_results_list: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub(super) pinned_revealer: TemplateChild<gtk::Revealer>,
        #[template_child]
        pub(super) pinned_banner: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) pinned_title_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) pinned_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) pinned_close_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) selection_revealer: TemplateChild<gtk::Revealer>,
        #[template_child]
        pub(super) selection_count_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) topics_bar_revealer: TemplateChild<gtk::Revealer>,
        #[template_child]
        pub(super) topics_bar_box: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) forum_content_stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub(super) topics_list_box: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub(super) topics_status_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) all_messages_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) new_topic_button: TemplateChild<gtk::Button>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ChatHistory {
        const NAME: &'static str = "PaplChatHistory";
        type Type = super::ChatHistory;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();

            klass.install_action("chat-history.view-info", None, move |widget, _, _| {
                widget.open_info_dialog();
            });
            klass.install_action("chat-history.show-topics", None, move |widget, _, _| {
                widget.show_forum_topics_view();
            });
            klass.install_action("chat-history.create-topic", None, move |widget, _, _| {
                widget.show_create_topic_dialog();
            });
            klass.install_action("chat-history.scroll-down", None, move |widget, _, _| {
                haptics::trigger("button-pressed");
                widget.scroll_down();
            });
            klass.install_action(
                "chat-history.jump-unread-mention",
                None,
                move |widget, _, _| {
                    widget.jump_to_unread_mention();
                },
            );
            klass.install_action("chat-history.exit-selection", None, move |widget, _, _| {
                widget.exit_selection_mode();
            });
            klass.install_action("chat-history.selection-copy", None, move |widget, _, _| {
                widget.selection_copy();
            });
            klass.install_action("chat-history.selection-forward", None, move |widget, _, _| {
                widget.selection_forward();
            });
            klass.install_action("chat-history.selection-delete", None, move |widget, _, _| {
                widget.selection_delete();
            });
            klass.install_action(
                "chat-history.reply",
                Some(glib::VariantTy::INT64),
                move |widget, _, variant| {
                    let message_id = variant.and_then(|v| v.get()).unwrap();
                    widget.imp().chat_action_bar.reply_to_message_id(message_id);
                },
            );
            klass.install_action(
                "chat-history.edit",
                Some(glib::VariantTy::INT64),
                move |widget, _, variant| {
                    let message_id = variant.and_then(|v| v.get()).unwrap();
                    widget.imp().chat_action_bar.edit_message_id(message_id);
                },
            );
            klass.install_action_async(
                "chat-history.toggle-mute",
                None,
                |widget, _, _| async move {
                    widget.toggle_chat_mute().await;
                },
            );
            klass.install_action_async(
                "chat-history.mark-unread",
                None,
                |widget, _, _| async move {
                    widget.mark_chat_unread().await;
                },
            );
            klass.install_action_async(
                "chat-history.clear-history",
                None,
                |widget, _, _| async move {
                    widget.show_clear_history_dialog().await;
                },
            );
            klass.install_action_async(
                "chat-history.leave-chat",
                None,
                |widget, _, _| async move {
                    widget.show_leave_chat_dialog().await;
                },
            );
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for ChatHistory {
        fn properties() -> &'static [glib::ParamSpec] {
            static PROPERTIES: OnceLock<Vec<glib::ParamSpec>> = OnceLock::new();
            PROPERTIES.get_or_init(|| {
                vec![
                    glib::ParamSpecObject::builder::<model::Chat>("chat")
                        .explicit_notify()
                        .build(),
                    glib::ParamSpecBoolean::builder("sticky")
                        .read_only()
                        .build(),
                ]
            })
        }

        fn set_property(&self, _id: usize, value: &glib::Value, pspec: &glib::ParamSpec) {
            let obj = self.obj();

            match pspec.name() {
                "chat" => {
                    let chat = value.get().unwrap();
                    obj.set_chat(chat);
                }
                "sticky" => obj.set_sticky(value.get().unwrap()),
                _ => unimplemented!(),
            }
        }

        fn property(&self, _id: usize, pspec: &glib::ParamSpec) -> glib::Value {
            let obj = self.obj();

            match pspec.name() {
                "chat" => obj.chat().to_value(),
                "sticky" => obj.sticky().to_value(),
                _ => unimplemented!(),
            }
        }

        fn constructed(&self) {
            self.parent_constructed();

            let obj = self.obj();

            obj.setup_expressions();
            obj.create_subtitle_signal_groups();

            self.all_messages_button.connect_clicked(clone!(
                #[weak]
                obj,
                move |_| {
                    haptics::trigger("button-pressed");
                    obj.open_forum_topic(0, None);
                }
            ));

            // Swipe right in chat history to return to the chat list on mobile.
            let back_drag = gtk::GestureDrag::builder()
                .touch_only(true)
                .propagation_phase(gtk::PropagationPhase::Capture)
                .build();
            back_drag.connect_drag_begin(clone!(
                #[weak]
                obj,
                move |gesture, _, _| {
                    let imp = obj.imp();
                    let is_collapsed = obj
                        .ancestor(ui::Session::static_type())
                        .and_downcast::<ui::Session>()
                        .is_some_and(|s| s.is_collapsed());
                    let allowed = utils::app_settings().boolean("swipe-to-back") && is_collapsed;
                    imp.back_swipe_allowed.set(allowed);
                    if !allowed {
                        imp.back_axis_locked.set(-1);
                        gesture.set_state(gtk::EventSequenceState::Denied);
                    } else {
                        imp.back_axis_locked.set(0);
                    }
                }
            ));
            back_drag.connect_drag_update(clone!(
                #[weak]
                obj,
                move |gesture, offset_x, offset_y| {
                    let imp = obj.imp();
                    let lock = imp.back_axis_locked.get();
                    if lock == -1 {
                        return;
                    }
                    if lock == 0 {
                        if offset_x > 20.0 && offset_x > offset_y.abs() * 2.0 {
                            imp.back_axis_locked.set(1);
                            gesture.set_state(gtk::EventSequenceState::Claimed);
                        } else if offset_x < -6.0 || offset_y.abs() > 6.0 {
                            imp.back_axis_locked.set(-1);
                            gesture.set_state(gtk::EventSequenceState::Denied);
                            return;
                        } else {
                            return;
                        }
                    }
                    if offset_x > 20.0 {
                        imp.back_swipe_offset_x
                            .set((offset_x * 0.55).clamp(0.0, 96.0) as f32);
                        obj.queue_draw();
                        if offset_x >= 72.0 && !imp.back_swipe_threshold_crossed.replace(true) {
                            haptics::trigger("button-pressed");
                        }
                    } else if offset_x < 10.0 && imp.back_swipe_offset_x.get() > 0.0 {
                        imp.back_swipe_offset_x.set(0.0);
                        imp.back_swipe_threshold_crossed.set(false);
                        obj.queue_draw();
                    }
                }
            ));
            back_drag.connect_drag_end(clone!(
                #[weak]
                obj,
                move |_, offset_x, offset_y| {
                    let imp = obj.imp();
                    let was_locked = imp.back_axis_locked.replace(0) == 1;
                    let triggered = was_locked
                        && imp.back_swipe_allowed.get()
                        && (imp.back_swipe_threshold_crossed.get()
                            || (offset_x >= 72.0 && offset_x > offset_y.abs() * 2.0));
                    if triggered {
                        imp.back_swipe_offset_x.set(0.0);
                        imp.back_swipe_threshold_crossed.set(false);
                        obj.queue_draw();
                        if obj.chat().is_some_and(|c| c.is_forum())
                            && imp.forum_content_stack.visible_child_name().as_deref()
                                == Some("messages")
                        {
                            obj.show_forum_topics_view();
                        } else {
                            let _ = obj.activate_action("session.go-back", None);
                        }
                    } else {
                        obj.animate_back_swipe_snap_back();
                    }
                }
            ));
            back_drag.connect_cancel(clone!(
                #[weak]
                obj,
                move |_, _| {
                    obj.imp().back_axis_locked.set(0);
                    obj.animate_back_swipe_snap_back();
                }
            ));
            self.scrolled_window.add_controller(back_drag);

            // Tap pinned banner to jump to the current pinned message and cycle through pinned messages.
            let pinned_click = gtk::GestureClick::builder().button(1).build();
            pinned_click.connect_released(clone!(
                #[weak]
                obj,
                move |_, _, _, _| {
                    let imp = obj.imp();
                    let list_len = imp.pinned_messages.borrow().len();
                    if list_len > 0 {
                        let idx = imp.pinned_index.get() % list_len;
                        let target_id = imp.pinned_messages.borrow()[idx].0;
                        obj.scroll_to_message(target_id);
                        if list_len > 1 {
                            imp.pinned_index.set((idx + 1) % list_len);
                            obj.update_pinned_banner();
                        }
                    } else {
                        let pinned_id = imp.pinned_message_id.get();
                        if pinned_id != 0 {
                            obj.scroll_to_message(pinned_id);
                        }
                    }
                }
            ));
            self.pinned_banner.add_controller(pinned_click);

            // Exit selection mode on Escape.
            let esc_ctrl = gtk::EventControllerKey::new();
            esc_ctrl.connect_key_pressed(clone!(
                #[weak]
                obj,
                #[upgrade_or]
                glib::Propagation::Proceed,
                move |_, key, _, _| {
                    if key == gtk::gdk::Key::Escape && obj.imp().selection_mode.get() {
                        obj.exit_selection_mode();
                        glib::Propagation::Stop
                    } else {
                        glib::Propagation::Proceed
                    }
                }
            ));
            obj.add_controller(esc_ctrl);

            let adj = self.list_view.vadjustment().unwrap();
            adj.connect_value_changed(clone!(
                #[weak]
                obj,
                move |adj| {
                    let imp = obj.imp();
                    let val = adj.value();
                    let dist = (adj.upper() - adj.page_size() - val).max(0.0);
                    let prev_val = imp.last_vadj_value.replace(val);
                    let prev_dist = imp.last_dist_from_bottom.replace(dist);
                    // Only treat value decreases as user upward scrolling when distance from the
                    // bottom actually grew (GTK clamps `value` downward when `upper` shrinks on
                    // pending-message replacement, keeping `dist` at 0).
                    let scrolling_up = val + 0.5 < prev_val && dist > prev_dist + 2.0;

                    if imp.is_loading_messages.get() {
                        return;
                    }

                    let at_bottom = if !imp.is_auto_scrolling.get() && scrolling_up {
                        false
                    } else {
                        adj.upper() <= adj.page_size()
                            || val + adj.page_size() >= adj.upper() - 24.0
                    };

                    if imp.is_auto_scrolling.get() {
                        if scrolling_up {
                            imp.is_auto_scrolling.set(false);
                            obj.set_sticky(false);
                        } else if at_bottom {
                            imp.is_auto_scrolling.set(false);
                            obj.set_sticky(true);
                        }
                    } else {
                        obj.set_sticky(at_bottom);

                        // Auto-hide mobile on-screen keyboard when scrolling up to read history.
                        if scrolling_up
                            && !at_bottom
                            && !imp.is_loading_messages.get()
                            && !imp.is_auto_scrolling.get()
                        {
                            if let Some(root) = obj.root() {
                                if root
                                    .focus()
                                    .is_some_and(|w| w.is::<gtk::TextView>())
                                {
                                    gtk::prelude::RootExt::set_focus(&root, gtk::Widget::NONE);
                                }
                            }
                        }

                        // Trigger loading older messages well before hitting the top edge.
                        if val >= 800.0 || !imp.has_more_history.get() {
                            return;
                        }

                        if let Some(model) = imp.model.borrow().clone() {
                            imp.is_loading_messages.set(true);

                            utils::spawn(clone!(
                                #[weak]
                                obj,
                                #[weak]
                                model,
                                async move {
                                    let res = model.fetch_older_messages(30).await;
                                    let imp = obj.imp();

                                    if imp.model.borrow().as_ref() != Some(&model) {
                                        imp.is_loading_messages.set(false);
                                        return;
                                    }

                                    match res {
                                        Ok(messages) if !messages.is_empty() => {
                                            if let Some(adj) = imp.list_view.vadjustment() {
                                                imp.pending_prev_upper.set(adj.upper());
                                                imp.pending_scroll_offset_from_bottom
                                                    .set(Some((adj.upper() - adj.value()).max(0.0)));
                                            }
                                            model.prepend_messages(messages);
                                        }
                                        Ok(_) => {
                                            imp.has_more_history.set(false);
                                            imp.pending_scroll_offset_from_bottom.set(None);
                                        }
                                        Err(model::ChatHistoryError::Tdlib(e)) => {
                                            imp.pending_scroll_offset_from_bottom.set(None);
                                            log::warn!("Couldn't load more chat messages: {:?}", e);
                                        }
                                        Err(_) => {
                                            imp.pending_scroll_offset_from_bottom.set(None);
                                        }
                                    }

                                    imp.is_loading_messages.set(false);
                                }
                            ));
                        }
                    }
                }
            ));

            adj.connect_upper_notify(clone!(
                #[weak]
                obj,
                move |adj| {
                    let imp = obj.imp();
                    if imp.pending_scroll_offset_from_bottom.get().is_some()
                        && adj.upper() > imp.pending_prev_upper.get() + 0.5
                    {
                        if let Some(offset_from_bottom) =
                            imp.pending_scroll_offset_from_bottom.take()
                        {
                            glib::idle_add_local_once(clone!(
                                #[weak]
                                obj,
                                #[weak]
                                adj,
                                move || {
                                    let imp = obj.imp();
                                    let new_val = (adj.upper() - offset_from_bottom)
                                        .clamp(0.0, (adj.upper() - adj.page_size()).max(0.0));
                                    imp.last_vadj_value.set(new_val);
                                    imp.last_dist_from_bottom
                                        .set((adj.upper() - adj.page_size() - new_val).max(0.0));
                                    adj.set_value(new_val);
                                }
                            ));
                        }
                    } else if (obj.sticky() || imp.is_auto_scrolling.get())
                        && !imp.is_loading_messages.get()
                    {
                        obj.schedule_scroll_to_bottom();
                    }
                }
            ));

            // Keep anchored to bottom when on-screen keyboard resizes viewport.
            adj.connect_page_size_notify(clone!(
                #[weak]
                obj,
                move |_| {
                    if obj.sticky() && !obj.imp().is_loading_messages.get() {
                        obj.schedule_scroll_to_bottom();
                    }
                }
            ));

            // Dismiss pinned banner on close tap.
            self.pinned_close_button.connect_clicked(clone!(
                #[weak]
                obj,
                move |_| {
                    obj.imp().pinned_revealer.set_reveal_child(false);
                }
            ));

            // In-chat message search.
            self.search_entry.connect_search_changed(clone!(
                #[weak]
                obj,
                move |entry| {
                    let query = entry.text().trim().to_string();
                    obj.run_message_search(query);
                }
            ));
            self.search_bar.connect_search_mode_enabled_notify(clone!(
                #[weak]
                obj,
                move |bar| {
                    if !bar.is_search_mode() {
                        obj.imp().search_results_revealer.set_reveal_child(false);
                    }
                }
            ));
        }

        fn dispose(&self) {
            if let Some(chat) = self.obj().chat() {
                perform_chat_action(&chat, tdlib::functions::close_chat);
            }
        }
    }

    impl WidgetImpl for ChatHistory {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let offset = self.back_swipe_offset_x.get();
            if offset > 0.5 {
                let obj = self.obj();
                let h = obj.height() as f32;
                let progress = (offset / 40.0).clamp(0.0, 1.0);
                utils::snapshot_swipe_pill(
                    &*obj,
                    snapshot,
                    (offset * 0.45).clamp(18.0, 36.0),
                    h * 0.5,
                    22.0 + 16.0 * progress,
                    gtk::gdk::RGBA::new(0.21, 0.52, 0.89, 0.30 + 0.65 * progress),
                    "go-previous-symbolic",
                    0.35 + 0.65 * progress,
                );

                snapshot.save();
                snapshot.translate(&graphene::Point::new(offset, 0.0));
                self.parent_snapshot(snapshot);
                snapshot.restore();
            } else {
                self.parent_snapshot(snapshot);
            }
        }

        fn direction_changed(&self, previous_direction: gtk::TextDirection) {
            let obj = self.obj();

            if obj.direction() == previous_direction {
                return;
            }

            if let Some(menu) = self.message_menu.get() {
                menu.set_halign(if obj.direction() == gtk::TextDirection::Rtl {
                    gtk::Align::End
                } else {
                    gtk::Align::Start
                });
            }
        }
    }

    impl BinImpl for ChatHistory {}
}

glib::wrapper! {
    pub(crate) struct ChatHistory(ObjectSubclass<imp::ChatHistory>)
        @extends gtk::Widget, adw::Bin;
}

impl Default for ChatHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl ChatHistory {
    pub(crate) fn new() -> Self {
        glib::Object::new()
    }

    fn setup_expressions(&self) {
        let chat_expression = Self::this_expression("chat");

        // Chat title
        expressions::chat_display_name(&chat_expression).bind(
            &*self.imp().window_title,
            "title",
            Some(self),
        );
    }

    fn create_subtitle_signal_groups(&self) {
        let imp = self.imp();

        let chat_group = glib::SignalGroup::new::<model::Chat>();
        chat_group.connect_notify_local(
            Some("actions"),
            clone!(
                #[weak(rename_to = obj)]
                self,
                move |_, _| obj.update_header_subtitle()
            ),
        );
        let _ = imp.chat_subtitle_signals.set(chat_group);

        let user_group = glib::SignalGroup::new::<model::User>();
        user_group.connect_notify_local(
            Some("status"),
            clone!(
                #[weak(rename_to = obj)]
                self,
                move |_, _| obj.update_header_subtitle()
            ),
        );
        let _ = imp.user_subtitle_signals.set(user_group);

        let bg_group = glib::SignalGroup::new::<model::BasicGroup>();
        bg_group.connect_notify_local(
            Some("member-count"),
            clone!(
                #[weak(rename_to = obj)]
                self,
                move |_, _| obj.update_header_subtitle()
            ),
        );
        let _ = imp.basic_group_subtitle_signals.set(bg_group);

        let sg_group = glib::SignalGroup::new::<model::Supergroup>();
        sg_group.connect_notify_local(
            Some("member-count"),
            clone!(
                #[weak(rename_to = obj)]
                self,
                move |_, _| obj.update_header_subtitle()
            ),
        );
        let _ = imp.supergroup_subtitle_signals.set(sg_group);
    }

    fn update_header_subtitle(&self) {
        let imp = self.imp();
        let Some(chat) = self.chat() else {
            imp.window_title.set_subtitle("");
            return;
        };

        if let Some(topic_name) = imp.active_forum_topic_name.borrow().as_ref() {
            imp.window_title.set_subtitle(&format!("# {topic_name}"));
            return;
        }

        if let Some(action) = chat.actions().last() {
            imp.window_title.set_subtitle(&strings::chat_action(&action));
            return;
        }
        if chat.is_own_chat() {
            imp.window_title.set_subtitle("");
            return;
        }

        let subtitle = match chat.chat_type() {
            model::ChatType::Private(user) => {
                if matches!(user.user_type().0, tdlib::enums::UserType::Bot(_)) {
                    gettext("bot")
                } else {
                    strings::user_status(&user.status().0)
                }
            }
            model::ChatType::Secret(secret) => {
                let user = secret.user_();
                if matches!(user.user_type().0, tdlib::enums::UserType::Bot(_)) {
                    gettext("bot")
                } else {
                    strings::user_status(&user.status().0)
                }
            }
            model::ChatType::BasicGroup(bg) => {
                let count = bg.member_count().max(0) as u32;
                ngettext_f(
                    "{num} member",
                    "{num} members",
                    count,
                    &[("num", &count.to_string())],
                )
            }
            model::ChatType::Supergroup(sg) => {
                let count = sg.member_count().max(0) as u32;
                if sg.is_channel() {
                    ngettext_f(
                        "{num} subscriber",
                        "{num} subscribers",
                        count,
                        &[("num", &count.to_string())],
                    )
                } else {
                    ngettext_f(
                        "{num} member",
                        "{num} members",
                        count,
                        &[("num", &count.to_string())],
                    )
                }
            }
        };
        imp.window_title.set_subtitle(&subtitle);
    }

    fn animate_back_swipe_snap_back(&self) {
        let imp = self.imp();
        imp.back_swipe_threshold_crossed.set(false);
        let start_offset = imp.back_swipe_offset_x.get();
        if start_offset.abs() <= 0.5 {
            imp.back_swipe_offset_x.set(0.0);
            return;
        }
        if imp.back_snap_animating.replace(true) {
            return;
        }

        let start_time = Cell::new(None::<i64>);
        self.add_tick_callback(move |widget, frame_clock| {
            let now = frame_clock.frame_time();
            let t0 = match start_time.get() {
                Some(t) => t,
                None => {
                    start_time.set(Some(now));
                    now
                }
            };
            let progress = ((now - t0) as f32 / 150_000.0).clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - progress).powi(3);
            let imp = widget.imp();
            if progress >= 1.0 {
                imp.back_swipe_offset_x.set(0.0);
                imp.back_snap_animating.set(false);
                widget.queue_draw();
                glib::ControlFlow::Break
            } else {
                imp.back_swipe_offset_x.set(start_offset * (1.0 - eased));
                widget.queue_draw();
                glib::ControlFlow::Continue
            }
        });
    }

    pub(crate) fn row_grouping_flags(&self, message_id: i64) -> (bool, bool) {
        self.imp()
            .model
            .borrow()
            .as_ref()
            .map(|m| m.row_grouping_flags(message_id))
            .unwrap_or((false, false))
    }

    pub(crate) fn is_selection_mode(&self) -> bool {
        self.imp().selection_mode.get()
    }

    pub(crate) fn is_message_selected(&self, message_id: i64) -> bool {
        self.imp().selected_message_ids.borrow().contains(&message_id)
    }

    pub(crate) fn enter_selection_mode(&self, message_id: i64) {
        let imp = self.imp();
        imp.selection_mode.set(true);
        imp.selected_message_ids.borrow_mut().insert(message_id);
        self.update_selection_toolbar();
        self.refresh_visible_rows_state();
    }

    pub(crate) fn toggle_message_selection(&self, message_id: i64) -> bool {
        let imp = self.imp();
        let selected = {
            let mut ids = imp.selected_message_ids.borrow_mut();
            if ids.contains(&message_id) {
                ids.remove(&message_id);
                false
            } else {
                ids.insert(message_id);
                true
            }
        };
        if imp.selected_message_ids.borrow().is_empty() {
            self.exit_selection_mode();
            return false;
        }
        self.update_selection_toolbar();
        selected
    }

    pub(crate) fn exit_selection_mode(&self) {
        let imp = self.imp();
        if !imp.selection_mode.replace(false) && imp.selected_message_ids.borrow().is_empty() {
            return;
        }
        imp.selected_message_ids.borrow_mut().clear();
        imp.selection_revealer.set_reveal_child(false);
        self.refresh_visible_rows_state();
    }

    fn update_selection_toolbar(&self) {
        let imp = self.imp();
        let count = imp.selected_message_ids.borrow().len() as u32;
        if count == 0 {
            imp.selection_revealer.set_reveal_child(false);
        } else {
            imp.selection_count_label.set_label(&ngettext_f(
                "{num} selected",
                "{num} selected",
                count,
                &[("num", &count.to_string())],
            ));
            imp.selection_revealer.set_reveal_child(true);
        }
    }

    fn refresh_visible_rows_state(&self) {
        let list_widget: gtk::Widget = self.imp().list_view.clone().upcast();
        refresh_message_rows_recursive(&list_widget);
    }

    fn selection_copy(&self) {
        let imp = self.imp();
        let ids = imp.selected_message_ids.borrow().clone();
        if ids.is_empty() {
            return;
        }
        let Some(model) = imp.model.borrow().clone() else {
            return;
        };
        let msgs = model.ordered_messages(&ids);
        let mut parts = Vec::new();
        for msg in msgs {
            let txt = match msg.content().0 {
                tdlib::enums::MessageContent::MessageText(d) => d.text.text,
                tdlib::enums::MessageContent::MessagePhoto(d) => d.caption.text,
                tdlib::enums::MessageContent::MessageVideo(d) => d.caption.text,
                tdlib::enums::MessageContent::MessageDocument(d) => d.caption.text,
                tdlib::enums::MessageContent::MessageAnimation(d) => d.caption.text,
                tdlib::enums::MessageContent::MessageAudio(d) => d.caption.text,
                tdlib::enums::MessageContent::MessageVoiceNote(d) => d.caption.text,
                _ => String::new(),
            };
            if !txt.is_empty() {
                parts.push(txt);
            }
        }
        if !parts.is_empty() {
            self.clipboard().set_text(&parts.join("\n\n"));
            haptics::trigger("button-pressed");
            utils::show_toast(self, gettext("Copied to clipboard"));
        }
        self.exit_selection_mode();
    }

    fn selection_forward(&self) {
        let Some(chat) = self.chat() else {
            return;
        };
        let Some(window) = self.parent_window() else {
            return;
        };
        let ids: Vec<i64> = {
            let set = self.imp().selected_message_ids.borrow();
            let mut v: Vec<i64> = set.iter().copied().collect();
            v.sort_unstable();
            v
        };
        if ids.is_empty() {
            return;
        }
        let session = chat.session_();
        let from_chat_id = chat.id();
        self.exit_selection_mode();
        Self::show_forward_messages_dialog(&window, &session, from_chat_id, ids);
    }

    fn selection_delete(&self) {
        let Some(chat) = self.chat() else {
            return;
        };
        let Some(window) = self.parent_window() else {
            return;
        };
        let ids: Vec<i64> = self
            .imp()
            .selected_message_ids
            .borrow()
            .iter()
            .copied()
            .collect();
        if ids.is_empty() {
            return;
        }
        let count = ids.len() as u32;
        let dialog = adw::AlertDialog::builder()
            .heading(gettext("Confirm Message Deletion"))
            .body(ngettext_f(
                "Delete {num} selected message?",
                "Delete {num} selected messages?",
                count,
                &[("num", &count.to_string())],
            ))
            .build();
        dialog.add_responses(&[("no", &gettext("_No")), ("yes", &gettext("_Delete"))]);
        dialog.set_default_response(Some("no"));
        dialog.set_close_response("no");
        dialog.set_response_appearance("yes", adw::ResponseAppearance::Destructive);

        let chat_id = chat.id();
        let client_id = chat.session_().client_().id();
        dialog.choose(
            &window,
            gio::Cancellable::NONE,
            clone!(
                #[weak(rename_to = obj)]
                self,
                move |resp| {
                    if resp == "yes" {
                        haptics::trigger("button-pressed");
                        obj.exit_selection_mode();
                        utils::spawn(async move {
                            if let Err(e) =
                                tdlib::functions::delete_messages(chat_id, ids, true, client_id)
                                    .await
                            {
                                log::warn!("Batch delete failed: {e:?}");
                            }
                        });
                    }
                }
            ),
        );
    }

    pub(crate) fn show_forward_messages_dialog(
        parent: &gtk::Window,
        session: &model::ClientStateSession,
        from_chat_id: i64,
        message_ids: Vec<i64>,
    ) {
        let chat_list = session.main_chat_list();
        let dialog = adw::Dialog::builder()
            .title(gettext("Forward Message"))
            .content_width(340)
            .content_height(480)
            .build();

        let toolbar_view = adw::ToolbarView::new();
        toolbar_view.add_top_bar(&adw::HeaderBar::new());

        let search_entry = gtk::SearchEntry::builder()
            .placeholder_text(gettext("Search chats…"))
            .margin_start(12)
            .margin_end(12)
            .margin_top(6)
            .margin_bottom(6)
            .build();
        toolbar_view.add_top_bar(&search_entry);

        let scrolled = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        let list_box = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .margin_start(12)
            .margin_end(12)
            .margin_bottom(12)
            .build();
        list_box.add_css_class("boxed-list");
        scrolled.set_child(Some(&list_box));
        toolbar_view.set_content(Some(&scrolled));
        dialog.set_child(Some(&toolbar_view));

        let client_id = session.client_().id();
        let mut all_rows: Vec<(String, adw::ActionRow)> = Vec::new();

        for i in 0..chat_list.n_items().min(120) {
            let Some(item) = chat_list.item(i).and_downcast::<model::ChatListItem>() else {
                continue;
            };
            let Some(target_chat) = item.chat() else {
                continue;
            };
            let target_chat_id = target_chat.id();
            let title = target_chat.title();
            let title_lower = title.to_lowercase();
            let row = adw::ActionRow::builder()
                .title(title)
                .activatable(true)
                .build();
            let msg_ids = message_ids.clone();
            row.connect_activated(clone!(
                #[weak]
                dialog,
                move |_| {
                    haptics::trigger("button-pressed");
                    let ids = msg_ids.clone();
                    utils::spawn(async move {
                        if let Err(e) = tdlib::functions::forward_messages(
                            target_chat_id,
                            None,
                            from_chat_id,
                            ids,
                            None,
                            false,
                            false,
                            client_id,
                        )
                        .await
                        {
                            log::warn!("Failed to forward message(s): {:?}", e);
                        }
                    });
                    dialog.close();
                }
            ));
            list_box.append(&row);
            all_rows.push((title_lower, row));
        }

        search_entry.connect_search_changed(move |entry| {
            let q = entry.text().trim().to_lowercase();
            for (title_lower, row) in &all_rows {
                row.set_visible(q.is_empty() || title_lower.contains(&q));
            }
        });

        dialog.present(Some(parent));
    }

    pub(crate) fn gallery_items_for(
        &self,
        current_id: i64,
    ) -> Option<(Vec<ui::GalleryItem>, usize)> {
        let model = self.imp().model.borrow().clone()?;
        let photos = model.downloaded_photos();
        let idx = photos.iter().position(|(id, _, _)| *id == current_id)?;
        let items = photos
            .into_iter()
            .map(|(_, path, caption)| ui::GalleryItem { path, caption })
            .collect();
        Some((items, idx))
    }

    fn jump_to_unread_mention(&self) {
        let Some(chat) = self.chat() else {
            return;
        };
        haptics::trigger("button-pressed");
        let chat_id = chat.id();
        let client_id = chat.session_().client_().id();
        utils::spawn(clone!(
            #[weak(rename_to = obj)]
            self,
            async move {
                let res = tdlib::functions::search_chat_messages(
                    chat_id,
                    None,
                    String::new(),
                    None,
                    0,
                    0,
                    1,
                    Some(tdlib::enums::SearchMessagesFilter::UnreadMention),
                    client_id,
                )
                .await;
                if let Ok(tdlib::enums::FoundChatMessages::FoundChatMessages(found)) = res {
                    if let Some(msg) = found.messages.into_iter().next() {
                        obj.add_to_viewed_message_ids(msg.id);
                        obj.scroll_to_message(msg.id);
                    }
                }
            }
        ));
    }

    pub(crate) fn scroll_to_message(&self, target_id: i64) {
        let imp = self.imp();
        let Some(model) = imp.model.borrow().clone() else {
            return;
        };
        if let Some(pos) = model.position_of_message(target_id) {
            haptics::trigger("button-pressed");
            self.set_sticky(false);
            imp.list_view
                .scroll_to(pos, gtk::ListScrollFlags::FOCUS, None);
            return;
        }

        utils::spawn(clone!(
            #[weak(rename_to = obj)]
            self,
            #[weak]
            model,
            async move {
                for _ in 0..6 {
                    match model.load_older_messages(40).await {
                        Ok(true) => {
                            if let Some(pos) = model.position_of_message(target_id) {
                                haptics::trigger("button-pressed");
                                obj.set_sticky(false);
                                obj.imp().list_view.scroll_to(
                                    pos,
                                    gtk::ListScrollFlags::FOCUS,
                                    None,
                                );
                                return;
                            }
                        }
                        Ok(false) => {
                            obj.imp().has_more_history.set(false);
                            break;
                        }
                        Err(_) => break,
                    }
                }
                if let Some(overlay) = obj
                    .ancestor(adw::ToastOverlay::static_type())
                    .and_downcast::<adw::ToastOverlay>()
                {
                    overlay.add_toast(adw::Toast::new(&gettext(
                        "Message not found in loaded history",
                    )));
                }
            }
        ));
    }

    fn open_info_dialog(&self) {
        if let Some(chat) = self.chat() {
            haptics::trigger("button-pressed");
            ui::ChatInfoWindow::new(&self.parent_window(), &chat).present();
        }
    }

    async fn toggle_chat_mute(&self) {
        let Some(chat) = self.chat() else {
            return;
        };
        let mut s = chat.notification_settings().0;
        let is_muted = !s.use_default_mute_for && s.mute_for != 0;
        s.use_default_mute_for = false;
        s.mute_for = if is_muted { 0 } else { i32::MAX / 2 };
        let client_id = chat.session_().client_().id();
        match tdlib::functions::set_chat_notification_settings(chat.id(), s, client_id).await {
            Ok(()) => {
                haptics::trigger("button-pressed");
                utils::show_toast(
                    self,
                    if is_muted {
                        gettext("Notifications unmuted")
                    } else {
                        gettext("Notifications muted")
                    },
                );
            }
            Err(e) => utils::show_toast(self, e.message),
        }
    }

    async fn mark_chat_unread(&self) {
        let Some(chat) = self.chat() else {
            return;
        };
        let client_id = chat.session_().client_().id();
        match tdlib::functions::toggle_chat_is_marked_as_unread(chat.id(), true, client_id).await {
            Ok(()) => {
                haptics::trigger("button-pressed");
                utils::show_toast(self, gettext("Marked as unread"));
            }
            Err(e) => utils::show_toast(self, e.message),
        }
    }

    async fn show_clear_history_dialog(&self) {
        let Some(chat) = self.chat() else {
            return;
        };
        let Some(window) = self.parent_window() else {
            return;
        };
        let dialog = adw::AlertDialog::new(
            Some(&gettext("Clear Chat History?")),
            Some(&gettext("All messages in this chat will be removed.")),
        );
        dialog.add_responses(&[("no", &gettext("_Cancel")), ("yes", &gettext("_Clear"))]);
        dialog.set_default_response(Some("no"));
        dialog.set_close_response("no");
        dialog.set_response_appearance("yes", adw::ResponseAppearance::Destructive);

        if dialog.choose_future(&window).await == "yes" {
            let client_id = chat.session_().client_().id();
            match tdlib::functions::delete_chat_history(chat.id(), false, false, client_id).await {
                Ok(()) => {
                    haptics::trigger("button-pressed");
                    utils::show_toast(self, gettext("Chat history cleared"));
                }
                Err(e) => utils::show_toast(self, e.message),
            }
        }
    }

    async fn show_leave_chat_dialog(&self) {
        if let Some(chat) = self.chat() {
            let dialog = adw::AlertDialog::new(
                Some(&gettext("Leave chat?")),
                Some(&gettext("Do you want to leave this chat?")),
            );
            dialog.add_responses(&[("no", &gettext("_No")), ("yes", &gettext("_Yes"))]);
            dialog.set_default_response(Some("no"));
            dialog.set_close_response("no");
            dialog.set_response_appearance("yes", adw::ResponseAppearance::Destructive);

            if let Some(window) = self.parent_window() {
                if dialog.choose_future(&window).await == "yes" {
                    match tdlib::functions::leave_chat(chat.id(), chat.session_().client_().id())
                        .await
                    {
                        Ok(_) => {
                            // Unselect recently left chat
                            if let Some(sidebar) = self
                                .ancestor(ui::Sidebar::static_type())
                                .and_downcast::<ui::Sidebar>()
                            {
                                sidebar.set_selected_chat(Option::<model::Chat>::None);
                            }
                        }
                        Err(e) => log::warn!("Failed to leave chat: {:?}", e),
                    }
                }
            }
        }
    }

    fn parent_window(&self) -> Option<gtk::Window> {
        self.root()?.downcast().ok()
    }

    fn request_sponsored_message(&self, chat: &model::Chat, list: &gio::ListStore) {
        utils::spawn(clone!(
            #[weak]
            chat,
            #[weak]
            list,
            async move {
                match model::SponsoredMessage::request(&chat).await {
                    Ok(sponsored_message) => {
                        if let Some(sponsored_message) = sponsored_message {
                            list.append(&sponsored_message);
                        }
                    }
                    Err(e) => {
                        if e.code != 404 {
                            log::warn!("Failed to request a SponsoredMessage: {:?}", e);
                        }
                    }
                }
            }
        ));
    }

    pub(crate) fn add_to_viewed_message_ids(&self, message_id: i64) {
        let imp = self.imp();
        if imp.viewed_message_ids.borrow_mut().insert(message_id) {
            imp.viewed_message_ids_changed.set(true);
            self.schedule_view_messages();
        }
    }

    fn schedule_view_messages(&self) {
        let imp = self.imp();
        if !imp.viewed_flush_scheduled.replace(true) {
            glib::timeout_add_local_once(
                std::time::Duration::from_millis(150),
                clone!(
                    #[weak(rename_to = obj)]
                    self,
                    move || {
                        obj.imp().viewed_flush_scheduled.set(false);
                        obj.view_messages();
                    }
                ),
            );
        }
    }

    pub(crate) fn remove_from_viewed_message_ids(&self, message_id: i64) {
        let imp = self.imp();
        if imp.viewed_message_ids.borrow_mut().remove(&message_id) {
            imp.viewed_message_ids_changed.set(true);
        }
    }

    pub(crate) fn message_menu(&self) -> &gtk::PopoverMenu {
        self.imp().message_menu.get_or_init(|| {
            let menu = gtk::Builder::from_resource(
                "/app/drey/paper-plane/ui/session/content/message_menu.ui",
            )
            .object::<gtk::PopoverMenu>("menu")
            .unwrap();

            menu.set_halign(if self.direction() == gtk::TextDirection::Rtl {
                gtk::Align::End
            } else {
                gtk::Align::Start
            });

            // Horizontal quick reaction emoji strip inside context menu.
            let reactions_bar = gtk::Box::builder()
                .orientation(gtk::Orientation::Horizontal)
                .spacing(2)
                .halign(gtk::Align::Center)
                .margin_top(4)
                .margin_bottom(4)
                .margin_start(6)
                .margin_end(6)
                .build();
            for &raw_emoji in ui::QUICK_REACTIONS {
                let btn = gtk::Button::builder()
                    .label(ui::display_reaction_emoji(raw_emoji))
                    .action_name("message-row.react")
                    .action_target(&raw_emoji.to_variant())
                    .build();
                btn.add_css_class("flat");
                btn.add_css_class("circular");
                btn.add_css_class("reaction-quick-btn");
                btn.connect_clicked(clone!(
                    #[weak]
                    menu,
                    move |_| {
                        haptics::trigger("button-pressed");
                        menu.popdown();
                    }
                ));
                reactions_bar.append(&btn);
            }
            let more_btn = gtk::Button::builder()
                .icon_name("list-add-symbolic")
                .action_name("message-row.react-more")
                .tooltip_text(gettext("More reactions"))
                .build();
            more_btn.add_css_class("flat");
            more_btn.add_css_class("circular");
            more_btn.add_css_class("reaction-quick-btn");
            more_btn.add_css_class("reaction-more-btn");
            more_btn.connect_clicked(clone!(
                #[weak]
                menu,
                move |_| {
                    haptics::trigger("button-pressed");
                    menu.popdown();
                }
            ));
            reactions_bar.append(&more_btn);
            menu.add_child(&reactions_bar, "reactions");

            menu
        })
    }

    pub(crate) fn handle_paste_action(&self) {
        self.imp().chat_action_bar.handle_paste_action();
    }

    pub(crate) fn chat(&self) -> Option<model::Chat> {
        self.imp().chat.upgrade()
    }

    pub(crate) fn set_chat(&self, chat: Option<&model::Chat>) {
        let old_chat = self.chat();
        if chat == old_chat.as_ref() {
            return;
        }

        let imp = self.imp();

        if let Some(chat) = old_chat {
            if let Some(handler) = imp.chat_handler.take() {
                chat.disconnect(handler);
            }
            if let Some(handler) = imp.pinned_handler.take() {
                chat.disconnect(handler);
            }
            perform_chat_action(chat.as_ref(), tdlib::functions::close_chat);
        }

        self.exit_selection_mode();

        // Reset forum topic state on chat switch.
        imp.active_forum_topic_id.set(0);
        imp.active_forum_topic_name.replace(None);
        imp.forum_topics.borrow_mut().clear();
        imp.chat_action_bar.set_forum_topic_id(0);

        // Never leak viewed message IDs from the previous chat into the next one.
        imp.viewed_message_ids.borrow_mut().clear();
        imp.viewed_message_ids_changed.set(false);

        if let Some(chat) = chat {
            let is_forum = chat.is_forum();
            self.action_set_enabled("chat-history.show-topics", is_forum);
            self.action_set_enabled("chat-history.create-topic", is_forum);

            self.action_set_enabled(
                "chat-history.leave-chat",
                match chat.chat_type() {
                    model::ChatType::BasicGroup(data) => {
                        data.status().0 != tdlib::enums::ChatMemberStatus::Left
                    }
                    model::ChatType::Supergroup(data) => {
                        data.status().0 != tdlib::enums::ChatMemberStatus::Left
                    }
                    _ => false,
                },
            );

            let handler = chat.connect_new_message(clone!(
                #[weak(rename_to = obj)]
                self,
                move |_, msg| {
                    let active_tid = obj.imp().active_forum_topic_id.get();
                    let in_active_view = active_tid == 0 || msg.forum_topic_id() == active_tid;
                    if msg.is_outgoing() {
                        obj.imp().background.animate();
                        if in_active_view {
                            obj.set_sticky(true);
                            obj.schedule_scroll_to_bottom();
                        }
                    }
                    if obj.is_mapped()
                        && obj.parent_window().is_none_or(|w| w.is_active())
                        && in_active_view
                    {
                        obj.add_to_viewed_message_ids(msg.id());
                    }
                }
            ));
            imp.chat_handler.replace(Some(handler));

            let pinned_handler = chat.connect_pinned_changed(clone!(
                #[weak(rename_to = obj)]
                self,
                move |chat| {
                    obj.fetch_pinned_message(chat);
                }
            ));
            imp.pinned_handler.replace(Some(pinned_handler));

            perform_chat_action(chat, tdlib::functions::open_chat);
            self.fetch_pinned_message(chat);
            imp.search_bar.set_search_mode(false);
            imp.search_results_revealer.set_reveal_child(false);

            if is_forum {
                imp.topics_bar_revealer.set_reveal_child(false);
                imp.chat_action_bar.set_visible(false);
                imp.forum_content_stack.set_visible_child_name("topics");
                self.load_forum_topics(chat);
            } else {
                imp.topics_bar_revealer.set_reveal_child(false);
                imp.chat_action_bar.set_visible(true);
                imp.forum_content_stack.set_visible_child_name("messages");
                self.load_history_model(chat, 0);
            }
        } else {
            self.action_set_enabled("chat-history.show-topics", false);
            self.action_set_enabled("chat-history.create-topic", false);
            imp.topics_bar_revealer.set_reveal_child(false);
        }

        imp.chat.set(chat);

        if let Some(g) = imp.chat_subtitle_signals.get() {
            g.set_target(chat);
        }
        let user = chat.and_then(|c| c.chat_type().user());
        if let Some(g) = imp.user_subtitle_signals.get() {
            g.set_target(user.as_ref());
        }
        let basic_group = chat.and_then(|c| c.chat_type().basic_group().cloned());
        if let Some(g) = imp.basic_group_subtitle_signals.get() {
            g.set_target(basic_group.as_ref());
        }
        let supergroup = chat.and_then(|c| c.chat_type().supergroup().cloned());
        if let Some(g) = imp.supergroup_subtitle_signals.get() {
            g.set_target(supergroup.as_ref());
        }
        self.update_header_subtitle();

        self.notify("chat");
    }

    fn load_history_model(&self, chat: &model::Chat, forum_topic_id: i32) {
        let imp = self.imp();
        let model = model::ChatHistoryModel::new_for_topic(chat, forum_topic_id);

        // Request sponsored message, if needed (only for channels, not forum topics).
        let list_view_model: gio::ListModel = if forum_topic_id == 0
            && matches!(chat.chat_type(), model::ChatType::Supergroup(supergroup) if supergroup.is_channel())
        {
            let list = gio::ListStore::new::<gio::ListModel>();
            let sponsored_message_list = gio::ListStore::new::<model::SponsoredMessage>();
            list.append(&model);
            list.append(&sponsored_message_list);
            self.request_sponsored_message(chat, &sponsored_message_list);
            gtk::FlattenListModel::new(Some(list)).upcast()
        } else {
            model.clone().upcast()
        };

        let selection = gtk::NoSelection::new(Some(list_view_model));
        imp.list_view.set_model(Some(&selection));
        imp.model.replace(Some(model.clone()));

        model.connect_items_changed(clone!(
            #[weak(rename_to = obj)]
            self,
            move |model, pos, _removed, added| {
                if added > 0
                    && pos + added == model.n_items()
                    && obj.sticky()
                    && !obj.imp().is_loading_messages.get()
                {
                    obj.schedule_scroll_to_bottom();
                }
            }
        ));

        utils::spawn(clone!(
            #[weak(rename_to = obj)]
            self,
            #[weak]
            model,
            async move {
                let imp = obj.imp();

                imp.is_loading_messages.set(true);

                let scrollbar = imp.scrolled_window.vscrollbar();
                scrollbar.set_visible(false);
                imp.has_more_history.set(true);

                for _ in 0..8 {
                    match model.load_older_messages(30).await {
                        Ok(true) => {
                            if model.n_items() >= 35 {
                                break;
                            }
                        }
                        Ok(false) => {
                            obj.imp().has_more_history.set(false);
                            break;
                        }
                        Err(e) => {
                            log::warn!("Couldn't load initial history messages: {}", e);
                            break;
                        }
                    }
                }

                obj.set_sticky(true);
                obj.scroll_down();
                glib::idle_add_local_once(clone!(
                    #[weak]
                    obj,
                    move || {
                        if obj.sticky() {
                            obj.scroll_down();
                        }
                    }
                ));
                glib::timeout_add_local_once(
                    std::time::Duration::from_millis(120),
                    clone!(
                        #[weak]
                        obj,
                        move || {
                            if obj.sticky() {
                                obj.scroll_down();
                            }
                        }
                    ),
                );

                scrollbar.set_visible(true);
                obj.imp().is_loading_messages.set(false);

                if let Some(chat) = obj.chat() {
                    if forum_topic_id == 0
                        && (chat.unread_count() > 0 || chat.is_marked_as_unread())
                    {
                        if let Some(last_msg) = chat.last_message() {
                            obj.add_to_viewed_message_ids(last_msg.id());
                        }
                        if chat.is_marked_as_unread() {
                            let chat_id = chat.id();
                            let client_id = chat.session_().client_().id();
                            utils::spawn(async move {
                                if let Err(e) = tdlib::functions::toggle_chat_is_marked_as_unread(
                                    chat_id, false, client_id,
                                )
                                .await
                                {
                                    log::warn!("Failed to clear marked-as-unread: {:?}", e);
                                }
                            });
                        }
                    }
                }

                obj.view_messages();
            }
        ));
    }

    fn show_forum_topics_view(&self) {
        let Some(chat) = self.chat() else {
            return;
        };
        if !chat.is_forum() {
            return;
        }
        let imp = self.imp();
        imp.active_forum_topic_name.replace(None);
        imp.topics_bar_revealer.set_reveal_child(false);
        imp.chat_action_bar.set_visible(false);
        imp.forum_content_stack.set_visible_child_name("topics");
        self.update_header_subtitle();
        self.load_forum_topics(&chat);
    }

    fn open_forum_topic(&self, topic_id: i32, topic_name: Option<String>) {
        let Some(chat) = self.chat() else {
            return;
        };
        let imp = self.imp();
        imp.active_forum_topic_id.set(topic_id);
        imp.active_forum_topic_name.replace(topic_name);
        imp.chat_action_bar.set_forum_topic_id(topic_id);
        imp.chat_action_bar.set_visible(true);
        imp.topics_bar_revealer.set_reveal_child(chat.is_forum());
        imp.forum_content_stack.set_visible_child_name("messages");
        self.update_header_subtitle();
        self.rebuild_topics_bar();
        self.load_history_model(&chat, topic_id);
    }

    fn load_forum_topics(&self, chat: &model::Chat) {
        let imp = self.imp();
        let list = &*imp.topics_list_box;
        while let Some(child) = list.first_child() {
            list.remove(&child);
        }
        imp.topics_status_label.set_label(&gettext("Loading topics…"));
        imp.topics_status_label.set_visible(true);

        let chat_id = chat.id();
        let client_id = chat.session_().client_().id();
        utils::spawn(clone!(
            #[weak(rename_to = obj)]
            self,
            async move {
                let res = tdlib::functions::get_forum_topics(
                    chat_id,
                    String::new(),
                    0,
                    0,
                    0,
                    100,
                    client_id,
                )
                .await;
                if obj.chat().map(|c| c.id()) != Some(chat_id) {
                    return;
                }
                match res {
                    Ok(tdlib::enums::ForumTopics::ForumTopics(data)) => {
                        obj.imp().forum_topics.replace(data.topics);
                        obj.rebuild_topics_list();
                        obj.rebuild_topics_bar();
                    }
                    Err(e) => {
                        log::warn!("Failed to load forum topics: {e:?}");
                        obj.imp().topics_status_label.set_label(&e.message);
                        obj.imp().topics_status_label.set_visible(true);
                    }
                }
            }
        ));
    }

    fn rebuild_topics_list(&self) {
        let imp = self.imp();
        let list = &*imp.topics_list_box;
        while let Some(child) = list.first_child() {
            list.remove(&child);
        }
        let topics = imp.forum_topics.borrow().clone();
        if topics.is_empty() {
            imp.topics_status_label.set_label(&gettext("No topics yet"));
            imp.topics_status_label.set_visible(true);
            return;
        }
        imp.topics_status_label.set_visible(false);

        let chat_opt = self.chat();
        for topic in topics {
            let tid = topic.info.forum_topic_id;
            let name = topic.info.name.clone();
            let color = topic.info.icon.color;
            let is_closed = topic.info.is_closed;
            let is_pinned = topic.is_pinned;
            let unread = topic.unread_count;

            let preview = if let (Some(chat), Some(last_msg)) = (&chat_opt, &topic.last_message) {
                let m = model::Message::new(chat, last_msg.clone());
                strings::message_content(&m).replace('\n', " ")
            } else {
                String::new()
            };

            let row_title = if is_pinned {
                format!("📌 {name}")
            } else if is_closed {
                format!("🔒 {name}")
            } else {
                name.clone()
            };

            let row = adw::ActionRow::builder()
                .title(row_title)
                .subtitle(preview)
                .activatable(true)
                .build();
            row.set_title_lines(1);
            row.set_subtitle_lines(1);

            let badge = gtk::Label::builder()
                .label(if topic.info.is_general { "#" } else { "●" })
                .width_request(36)
                .height_request(36)
                .valign(gtk::Align::Center)
                .build();
            badge.add_css_class("forum-topic-icon");
            let r = ((color >> 16) & 0xFF) as u8;
            let g = ((color >> 8) & 0xFF) as u8;
            let b = (color & 0xFF) as u8;
            let provider = gtk::CssProvider::new();
            provider.load_from_string(&format!(
                "label.forum-topic-icon {{ background-color: rgba({r}, {g}, {b}, 0.24); color: rgb({r}, {g}, {b}); }}"
            ));
            badge
                .style_context()
                .add_provider(&provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
            row.add_prefix(&badge);

            if unread > 0 {
                let unread_label = gtk::Label::builder()
                    .label(unread.to_string())
                    .valign(gtk::Align::Center)
                    .build();
                unread_label.add_css_class("unread-count");
                row.add_suffix(&unread_label);
            }
            let arrow = gtk::Image::from_icon_name("go-next-symbolic");
            arrow.add_css_class("dim-label");
            row.add_suffix(&arrow);

            row.connect_activated(clone!(
                #[weak(rename_to = obj)]
                self,
                move |_| {
                    haptics::trigger("button-pressed");
                    obj.open_forum_topic(tid, Some(name.clone()));
                }
            ));
            list.append(&row);
        }
    }

    fn rebuild_topics_bar(&self) {
        let imp = self.imp();
        let box_ = &*imp.topics_bar_box;
        while let Some(child) = box_.first_child() {
            box_.remove(&child);
        }
        let active_tid = imp.active_forum_topic_id.get();

        let topics_btn = gtk::Button::builder()
            .icon_name("view-list-symbolic")
            .tooltip_text(gettext("All Topics"))
            .build();
        topics_btn.add_css_class("pill");
        topics_btn.add_css_class("forum-topic-pill");
        topics_btn.connect_clicked(clone!(
            #[weak(rename_to = obj)]
            self,
            move |_| {
                haptics::trigger("button-pressed");
                obj.show_forum_topics_view();
            }
        ));
        box_.append(&topics_btn);

        let all_btn = gtk::Button::builder().label(gettext("All")).build();
        all_btn.add_css_class("pill");
        all_btn.add_css_class("forum-topic-pill");
        if active_tid == 0 {
            all_btn.add_css_class("active");
        }
        all_btn.connect_clicked(clone!(
            #[weak(rename_to = obj)]
            self,
            move |_| {
                haptics::trigger("button-pressed");
                obj.open_forum_topic(0, None);
            }
        ));
        box_.append(&all_btn);

        for topic in imp.forum_topics.borrow().iter() {
            let tid = topic.info.forum_topic_id;
            let name = topic.info.name.clone();
            let label = if topic.unread_count > 0 {
                format!("# {} ({})", name, topic.unread_count)
            } else {
                format!("# {name}")
            };
            let btn = gtk::Button::builder().label(label).build();
            btn.add_css_class("pill");
            btn.add_css_class("forum-topic-pill");
            if tid == active_tid {
                btn.add_css_class("active");
            }
            btn.connect_clicked(clone!(
                #[weak(rename_to = obj)]
                self,
                move |_| {
                    haptics::trigger("button-pressed");
                    obj.open_forum_topic(tid, Some(name.clone()));
                }
            ));
            box_.append(&btn);
        }
    }

    fn show_create_topic_dialog(&self) {
        let Some(chat) = self.chat() else {
            return;
        };
        let Some(win) = self.parent_window() else {
            return;
        };
        let chat_id = chat.id();
        let client_id = chat.session_().client_().id();

        let dialog = adw::Dialog::builder()
            .title(gettext("New Topic"))
            .content_width(340)
            .content_height(260)
            .build();
        let tv = adw::ToolbarView::new();
        let header = adw::HeaderBar::new();
        let create_btn = gtk::Button::builder().label(gettext("Create")).build();
        create_btn.add_css_class("suggested-action");
        header.pack_end(&create_btn);
        tv.add_top_bar(&header);

        let vbox = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(16)
            .margin_bottom(16)
            .margin_start(16)
            .margin_end(16)
            .build();
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .build();
        list.add_css_class("boxed-list");
        let name_row = adw::EntryRow::builder()
            .title(gettext("Topic Name"))
            .build();
        list.append(&name_row);

        const COLORS: &[i32] = &[0x6FB9F0, 0xFFD67E, 0xCB86DB, 0x8EEE98, 0xFF93B2, 0xFB6F5F];
        let selected_color = std::rc::Rc::new(Cell::new(COLORS[0]));
        let color_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(10)
            .halign(gtk::Align::Center)
            .build();
        for &col in COLORS {
            let r = (col >> 16) & 0xFF;
            let g = (col >> 8) & 0xFF;
            let b = col & 0xFF;
            let sw = gtk::Button::builder()
                .width_request(34)
                .height_request(34)
                .build();
            sw.add_css_class("circular");
            sw.add_css_class("forum-topic-color-swatch");
            let p = gtk::CssProvider::new();
            p.load_from_string(&format!(
                "button.forum-topic-color-swatch {{ background: rgb({r}, {g}, {b}); }}"
            ));
            sw.style_context()
                .add_provider(&p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
            let sc = selected_color.clone();
            sw.connect_clicked(move |_| {
                haptics::trigger("button-pressed");
                sc.set(col);
            });
            color_box.append(&sw);
        }

        vbox.append(&list);
        vbox.append(&color_box);
        tv.set_content(Some(&vbox));
        dialog.set_child(Some(&tv));

        create_btn.connect_clicked(clone!(
            #[weak(rename_to = obj)]
            self,
            #[weak]
            dialog,
            #[weak]
            name_row,
            move |btn| {
                let name = name_row.text().trim().to_string();
                if name.is_empty() {
                    return;
                }
                let color = selected_color.get();
                btn.set_sensitive(false);
                let btn_w = btn.downgrade();
                utils::spawn(clone!(
                    #[weak]
                    obj,
                    #[weak]
                    dialog,
                    async move {
                        let res = tdlib::functions::create_forum_topic(
                            chat_id,
                            name.clone(),
                            false,
                            tdlib::types::ForumTopicIcon {
                                color,
                                custom_emoji_id: 0,
                            },
                            client_id,
                        )
                        .await;
                        if let Some(b) = btn_w.upgrade() {
                            b.set_sensitive(true);
                        }
                        match res {
                            Ok(tdlib::enums::ForumTopicInfo::ForumTopicInfo(info)) => {
                                haptics::trigger("button-pressed");
                                dialog.close();
                                if let Some(chat) = obj.chat() {
                                    obj.load_forum_topics(&chat);
                                }
                                obj.open_forum_topic(info.forum_topic_id, Some(info.name));
                            }
                            Err(e) => utils::show_toast(&obj, e.message),
                        }
                    }
                ));
            }
        ));

        dialog.present(Some(&win));
    }

    pub(crate) fn sticky(&self) -> bool {
        self.imp().sticky.get()
    }

    fn set_sticky(&self, sticky: bool) {
        if self.sticky() == sticky {
            return;
        }

        self.imp().sticky.set(sticky);
        self.notify("sticky");
    }

    fn snap_vadj_to_bottom(&self) {
        let imp = self.imp();
        if let Some(adj) = imp.list_view.vadjustment() {
            let target = (adj.upper() - adj.page_size()).max(0.0);
            if (target - adj.value()).abs() > 0.5 {
                imp.is_auto_scrolling.set(true);
                imp.last_vadj_value.set(target);
                imp.last_dist_from_bottom.set(0.0);
                adj.set_value(target);
                imp.is_auto_scrolling.set(false);
            } else {
                imp.is_auto_scrolling.set(false);
            }
        } else {
            imp.is_auto_scrolling.set(false);
        }
    }

    fn schedule_scroll_to_bottom(&self) {
        if self.imp().scroll_bottom_scheduled.replace(true) {
            return;
        }
        glib::idle_add_local_once(clone!(
            #[weak(rename_to = obj)]
            self,
            move || {
                obj.imp().scroll_bottom_scheduled.set(false);
                if obj.sticky() && !obj.imp().is_loading_messages.get() {
                    obj.scroll_down();
                }
            }
        ));
    }

    fn scroll_down(&self) {
        let imp = self.imp();

        imp.is_auto_scrolling.set(true);
        self.set_sticky(true);

        if let Some(model) = imp.list_view.model() {
            let n = model.n_items();
            if n > 0 {
                imp.list_view
                    .scroll_to(n - 1, gtk::ListScrollFlags::NONE, None);
            }
        }

        let ticks = Cell::new(0u8);
        self.add_tick_callback(move |widget, _| {
            if !widget.sticky() || widget.imp().is_loading_messages.get() {
                widget.imp().is_auto_scrolling.set(false);
                return glib::ControlFlow::Break;
            }
            let next = ticks.get() + 1;
            ticks.set(next);
            if next >= 2 {
                widget.snap_vadj_to_bottom();
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }

    fn update_pinned_banner(&self) {
        let imp = self.imp();
        let list = imp.pinned_messages.borrow();
        if list.is_empty() {
            imp.pinned_message_id.set(0);
            imp.pinned_revealer.set_reveal_child(false);
            return;
        }
        let idx = imp.pinned_index.get() % list.len();
        let (msg_id, ref preview) = list[idx];
        imp.pinned_message_id.set(msg_id);
        let title = if list.len() > 1 {
            format!("{} ({}/{})", gettext("Pinned Message"), idx + 1, list.len())
        } else {
            gettext("Pinned Message")
        };
        imp.pinned_title_label.set_label(&title);
        imp.pinned_label.set_label(preview);
        imp.pinned_revealer.set_reveal_child(true);
    }

    fn fetch_pinned_message(&self, chat: &model::Chat) {
        let imp = self.imp();
        imp.pinned_message_id.set(0);
        imp.pinned_messages.borrow_mut().clear();
        imp.pinned_index.set(0);
        imp.pinned_revealer.set_reveal_child(false);
        let chat_id = chat.id();
        let client_id = chat.session_().client_().id();

        utils::spawn(clone!(
            #[weak(rename_to = obj)]
            self,
            async move {
                let res = tdlib::functions::search_chat_messages(
                    chat_id,
                    None,
                    String::new(),
                    None,
                    0,
                    0,
                    10,
                    Some(tdlib::enums::SearchMessagesFilter::Pinned),
                    client_id,
                )
                .await;
                if let Ok(tdlib::enums::FoundChatMessages::FoundChatMessages(found)) = res {
                    let entries: Vec<(i64, String)> = found
                        .messages
                        .into_iter()
                        .map(|msg| {
                            let preview = match msg.content {
                                tdlib::enums::MessageContent::MessageText(t) => t.text.text,
                                tdlib::enums::MessageContent::MessagePhoto(p) => {
                                    if p.caption.text.is_empty() {
                                        gettext("Photo")
                                    } else {
                                        p.caption.text
                                    }
                                }
                                tdlib::enums::MessageContent::MessageVideo(v) => {
                                    if v.caption.text.is_empty() {
                                        gettext("Video")
                                    } else {
                                        v.caption.text
                                    }
                                }
                                tdlib::enums::MessageContent::MessageDocument(d) => {
                                    d.document.file_name
                                }
                                _ => gettext("Pinned message"),
                            };
                            (msg.id, preview.replace('\n', " "))
                        })
                        .collect();
                    let imp = obj.imp();
                    imp.pinned_messages.replace(entries);
                    imp.pinned_index.set(0);
                    obj.update_pinned_banner();
                }
            }
        ));
    }

    fn run_message_search(&self, query: String) {
        let imp = self.imp();
        let list = &*imp.search_results_list;
        while let Some(child) = list.first_child() {
            list.remove(&child);
        }
        if query.is_empty() {
            imp.search_results_revealer.set_reveal_child(false);
            return;
        }
        let Some(chat) = self.chat() else {
            return;
        };
        let chat_id = chat.id();
        let client_id = chat.session_().client_().id();

        utils::spawn(clone!(
            #[weak(rename_to = obj)]
            self,
            async move {
                let res = tdlib::functions::search_chat_messages(
                    chat_id,
                    None,
                    query,
                    None,
                    0,
                    0,
                    20,
                    None,
                    client_id,
                )
                .await;
                let imp = obj.imp();
                let list = &*imp.search_results_list;
                while let Some(child) = list.first_child() {
                    list.remove(&child);
                }
                if let Ok(tdlib::enums::FoundChatMessages::FoundChatMessages(found)) = res {
                    if found.messages.is_empty() {
                        imp.search_results_revealer.set_reveal_child(false);
                        return;
                    }
                    for msg in found.messages {
                        let msg_id = msg.id;
                        let snippet = match msg.content {
                            tdlib::enums::MessageContent::MessageText(t) => t.text.text,
                            tdlib::enums::MessageContent::MessagePhoto(p) => p.caption.text,
                            tdlib::enums::MessageContent::MessageVideo(v) => v.caption.text,
                            tdlib::enums::MessageContent::MessageDocument(d) => {
                                d.document.file_name
                            }
                            _ => gettext("Message"),
                        };
                        let row = adw::ActionRow::builder()
                            .title(snippet.replace('\n', " "))
                            .activatable(true)
                            .build();
                        row.set_title_lines(1);
                        row.connect_activated(clone!(
                            #[weak]
                            obj,
                            move |_| {
                                let imp = obj.imp();
                                imp.search_results_revealer.set_reveal_child(false);
                                imp.search_bar.set_search_mode(false);
                                obj.scroll_to_message(msg_id);
                            }
                        ));
                        list.append(&row);
                    }
                    imp.search_results_revealer.set_reveal_child(true);
                } else {
                    imp.search_results_revealer.set_reveal_child(false);
                }
            }
        ));
    }

    pub(crate) fn view_messages(&self) {
        let imp = self.imp();

        if imp.viewed_message_ids_changed.get() {
            imp.viewed_message_ids_changed.set(false);

            let Some(chat) = self.chat() else {
                return;
            };
            let viewed_message_ids =
                Vec::from_iter(imp.viewed_message_ids.borrow().iter().copied());
            if viewed_message_ids.is_empty() {
                return;
            }
            let chat_id = chat.id();
            let client_id = chat.session_().client_().id();

            utils::spawn(async move {
                if let Err(e) = tdlib::functions::view_messages(
                    chat_id,
                    viewed_message_ids,
                    None,
                    true,
                    client_id,
                )
                .await
                {
                    log::warn!("Failed to mark messages as viewed: {:?}", e);
                }
            });
        }
    }
}

fn perform_chat_action<F, Fut>(chat: &model::Chat, op: F)
where
    F: Fn(i64, i32) -> Fut + 'static,
    Fut: Future<Output = Result<(), tdlib::types::Error>>,
{
    utils::spawn(clone!(
        #[weak]
        chat,
        async move {
            if let Err(e) = op(chat.id(), chat.session_().client_().id()).await {
                log::warn!("Chat action failed: {:?}", e);
            }
        }
    ));
}

fn refresh_message_rows_recursive(widget: &gtk::Widget) {
    if let Some(row) = widget.downcast_ref::<ui::MessageRow>() {
        row.force_refresh_row_state();
        return;
    }
    let mut child = widget.first_child();
    while let Some(c) = child {
        refresh_message_rows_recursive(&c);
        child = c.next_sibling();
    }
}
