use std::cell::RefCell;
use std::collections::HashSet;

use adw::prelude::*;
use gettextrs::gettext;
use glib::clone;
use gtk::glib;
use gtk::subclass::prelude::*;

use crate::haptics;
use crate::model;
use crate::utils;

/// Canonical TDLib emoji strings used in the quick reaction strip.
/// Note: Telegram/TDLib rejects Variation Selector-16 (`\u{FE0F}`) on `"❤"` and
/// rejects `"😂"` / `"😮"` as reactions in favor of `"🤣"` / `"😱"`.
pub(crate) const QUICK_REACTIONS: &[&str] = &["👍", "❤", "🔥", "😁", "😱", "😢", "🙏"];

const FALLBACK_REACTIONS: &[&str] = &[
    "👍", "👎", "❤", "🔥", "🥰", "👏", "😁", "🤔",
    "🤯", "😱", "🤬", "😢", "🎉", "🤩", "🤮", "💩",
    "🙏", "👌", "🕊", "🤡", "🥱", "🥴", "😍", "🐳",
];

/// Converts user/display emoji into the canonical form TDLib accepts for reactions.
pub(crate) fn canonical_tdlib_reaction_emoji(emoji: &str) -> String {
    let stripped: String = emoji.chars().filter(|&c| c != '\u{FE0F}').collect();
    match stripped.as_str() {
        "😂" => "🤣".to_string(),
        "😮" => "😱".to_string(),
        _ => stripped,
    }
}

/// Ensures monochrome-prone emojis render in crisp color via Pango by adding `\u{FE0F}`.
pub(crate) fn display_reaction_emoji(tdlib_emoji: &str) -> String {
    match tdlib_emoji {
        "❤" => "❤️".to_string(),
        "❤‍🔥" => "❤️‍🔥".to_string(),
        "⚡" => "⚡️".to_string(),
        "✍" => "✍️".to_string(),
        "☃" => "☃️".to_string(),
        "☠" => "☠️".to_string(),
        "❣" => "❣️".to_string(),
        "☀" => "☀️".to_string(),
        "⭐" => "⭐️".to_string(),
        _ => tdlib_emoji.to_string(),
    }
}

mod imp {
    use super::*;

    #[derive(Debug, Default)]
    pub(crate) struct MessageReactions {
        pub(super) flow_box: RefCell<Option<gtk::FlowBox>>,
        pub(super) message: glib::WeakRef<model::Message>,
        pub(super) info_handler:
            RefCell<Option<(glib::WeakRef<model::MessageInteractionInfo>, glib::SignalHandlerId)>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for MessageReactions {
        const NAME: &'static str = "PaplMessageReactions";
        type Type = super::MessageReactions;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_layout_manager_type::<gtk::BinLayout>();
            klass.set_css_name("messagereactions");
        }
    }

    impl ObjectImpl for MessageReactions {
        fn constructed(&self) {
            self.parent_constructed();
            let flow = gtk::FlowBox::builder()
                .selection_mode(gtk::SelectionMode::None)
                .column_spacing(4)
                .row_spacing(4)
                .max_children_per_line(8)
                .homogeneous(false)
                .build();
            flow.set_parent(&*self.obj());
            self.flow_box.replace(Some(flow));
        }

        fn dispose(&self) {
            self.obj().disconnect_info_handler();
            if let Some(flow) = self.flow_box.borrow_mut().take() {
                flow.unparent();
            }
        }
    }

    impl WidgetImpl for MessageReactions {}
}

glib::wrapper! {
    pub(crate) struct MessageReactions(ObjectSubclass<imp::MessageReactions>)
        @extends gtk::Widget;
}

impl Default for MessageReactions {
    fn default() -> Self {
        Self::new()
    }
}

impl MessageReactions {
    pub(crate) fn new() -> Self {
        glib::Object::new()
    }

    fn disconnect_info_handler(&self) {
        if let Some((weak_info, handler_id)) = self.imp().info_handler.borrow_mut().take() {
            if let Some(info) = weak_info.upgrade() {
                info.disconnect(handler_id);
            }
        }
    }

    pub(crate) fn update_from_message(&self, message: &model::Message) {
        self.disconnect_info_handler();
        self.imp().message.set(Some(message));

        let info = message.interaction_info();
        let handler_id = info.connect_reactions_version_notify(clone!(
            #[weak(rename_to = obj)]
            self,
            move |_| {
                obj.rebuild_pills();
            }
        ));
        self.imp()
            .info_handler
            .replace(Some((info.downgrade(), handler_id)));

        self.rebuild_pills();
    }

    pub(crate) fn rebuild_pills(&self) {
        let imp = self.imp();
        let Some(flow) = imp.flow_box.borrow().clone() else {
            return;
        };

        while let Some(child) = flow.first_child() {
            flow.remove(&child);
        }

        let Some(message) = imp.message.upgrade() else {
            self.set_visible(false);
            return;
        };

        let reactions = message.interaction_info().reactions();
        if reactions.is_empty() {
            self.set_visible(false);
            return;
        }

        let chat_id = message.chat_().id();
        let message_id = message.id();
        let client_id = message.chat_().session_().client_().id();

        for reaction in reactions {
            let (label_text, emoji_opt) = match &reaction.r#type {
                tdlib::enums::ReactionType::Emoji(e) => (
                    format!("{} {}", display_reaction_emoji(&e.emoji), reaction.total_count),
                    Some(e.emoji.clone()),
                ),
                tdlib::enums::ReactionType::CustomEmoji(_) => {
                    (format!("⭐️ {}", reaction.total_count), None)
                }
                tdlib::enums::ReactionType::Paid => {
                    (format!("🌟 {}", reaction.total_count), None)
                }
            };

            let button = gtk::Button::builder().label(&label_text).build();
            button.add_css_class("reaction-pill");
            if reaction.is_chosen {
                button.add_css_class("accent");
                button.add_css_class("chosen");
            }

            if let Some(emoji) = emoji_opt {
                let is_chosen = reaction.is_chosen;
                button.connect_clicked(clone!(
                    #[weak]
                    button,
                    move |_| {
                        haptics::trigger("button-pressed");
                        let emoji = emoji.clone();
                        button.set_sensitive(false);
                        utils::spawn(clone!(
                            #[weak]
                            button,
                            async move {
                                let reaction_type = tdlib::enums::ReactionType::Emoji(
                                    tdlib::types::ReactionTypeEmoji { emoji },
                                );
                                let res = if is_chosen {
                                    tdlib::functions::remove_message_reaction(
                                        chat_id,
                                        message_id,
                                        reaction_type,
                                        client_id,
                                    )
                                    .await
                                } else {
                                    tdlib::functions::add_message_reaction(
                                        chat_id,
                                        message_id,
                                        reaction_type,
                                        false,
                                        true,
                                        client_id,
                                    )
                                    .await
                                };
                                if let Err(e) = res {
                                    log::warn!("Failed to toggle reaction: {:?}", e);
                                    utils::show_toast(&button, e.message);
                                }
                                button.set_sensitive(true);
                            }
                        ));
                    }
                ));
            } else {
                button.set_sensitive(false);
            }

            flow.insert(&button, -1);
        }

        self.set_visible(true);
    }
}

/// Toggles an emoji reaction (e.g. `"❤️"` or `"❤"`) on a message.
pub(crate) fn toggle_emoji_reaction(
    widget: Option<&gtk::Widget>,
    message: &model::Message,
    emoji: &str,
) {
    let chat_id = message.chat_().id();
    let message_id = message.id();
    let client_id = message.chat_().session_().client_().id();
    let canonical = canonical_tdlib_reaction_emoji(emoji);
    let already_chosen = message.interaction_info().reactions().iter().any(|item| {
        item.is_chosen
            && matches!(
                &item.r#type,
                tdlib::enums::ReactionType::Emoji(e)
                    if canonical_tdlib_reaction_emoji(&e.emoji) == canonical
            )
    });

    let widget_weak = widget.map(|w| w.downgrade());
    haptics::trigger("button-pressed");
    utils::spawn(async move {
        let reaction_type = tdlib::enums::ReactionType::Emoji(tdlib::types::ReactionTypeEmoji {
            emoji: canonical,
        });
        let res = if already_chosen {
            tdlib::functions::remove_message_reaction(
                chat_id,
                message_id,
                reaction_type,
                client_id,
            )
            .await
        } else {
            tdlib::functions::add_message_reaction(
                chat_id,
                message_id,
                reaction_type,
                false,
                true,
                client_id,
            )
            .await
        };
        if let Err(e) = res {
            log::warn!("Failed to toggle quick reaction: {:?}", e);
            if let Some(w) = widget_weak.and_then(|w| w.upgrade()) {
                utils::show_toast(&w, e.message);
            }
        }
    });
}

/// Opens a full picker showing all reactions available for the given message in its chat.
pub(crate) fn show_all_reactions_dialog(parent_widget: &gtk::Widget, message: &model::Message) {
    let Some(window) = parent_widget.root().and_downcast::<gtk::Window>() else {
        return;
    };

    let dialog = adw::Dialog::builder()
        .title(gettext("Reactions"))
        .content_width(340)
        .content_height(380)
        .build();
    dialog.add_css_class("reactions-dialog");

    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&adw::HeaderBar::new());

    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .build();
    let flow = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .min_children_per_line(5)
        .max_children_per_line(6)
        .column_spacing(6)
        .row_spacing(6)
        .homogeneous(true)
        .valign(gtk::Align::Start)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    scrolled.set_child(Some(&flow));
    tv.set_content(Some(&scrolled));
    dialog.set_child(Some(&tv));

    let chosen_set: HashSet<String> = message
        .interaction_info()
        .reactions()
        .into_iter()
        .filter(|r| r.is_chosen)
        .filter_map(|r| match r.r#type {
            tdlib::enums::ReactionType::Emoji(e) => Some(canonical_tdlib_reaction_emoji(&e.emoji)),
            _ => None,
        })
        .collect();

    let chat_id = message.chat_().id();
    let message_id = message.id();
    let client_id = message.chat_().session_().client_().id();
    let msg_weak = message.downgrade();
    let parent_weak = parent_widget.downgrade();

    utils::spawn(clone!(
        #[weak]
        dialog,
        #[weak]
        flow,
        async move {
            let mut emojis: Vec<String> = Vec::new();
            let mut seen: HashSet<String> = HashSet::new();

            if let Ok(tdlib::enums::AvailableReactions::AvailableReactions(avail)) =
                tdlib::functions::get_message_available_reactions(
                    chat_id, message_id, 8, client_id,
                )
                .await
            {
                for item in avail
                    .top_reactions
                    .into_iter()
                    .chain(avail.recent_reactions)
                    .chain(avail.popular_reactions)
                {
                    if item.needs_premium {
                        continue;
                    }
                    if let tdlib::enums::ReactionType::Emoji(e) = item.r#type {
                        let key = canonical_tdlib_reaction_emoji(&e.emoji);
                        if seen.insert(key.clone()) {
                            emojis.push(key);
                        }
                    }
                }
            }

            if emojis.is_empty() {
                for &e in FALLBACK_REACTIONS {
                    emojis.push(e.to_string());
                }
            }

            for raw_emoji in emojis {
                let btn = gtk::Button::builder()
                    .label(display_reaction_emoji(&raw_emoji))
                    .build();
                btn.add_css_class("flat");
                btn.add_css_class("circular");
                btn.add_css_class("reaction-grid-btn");
                if chosen_set.contains(&raw_emoji) {
                    btn.add_css_class("chosen");
                }
                let msg_weak = msg_weak.clone();
                let parent_weak = parent_weak.clone();
                btn.connect_clicked(clone!(
                    #[weak]
                    dialog,
                    move |_| {
                        if let Some(msg) = msg_weak.upgrade() {
                            let pw = parent_weak.upgrade();
                            toggle_emoji_reaction(pw.as_ref(), &msg, &raw_emoji);
                        }
                        dialog.close();
                    }
                ));
                flow.insert(&btn, -1);
            }
        }
    ));

    dialog.present(Some(&window));
}
