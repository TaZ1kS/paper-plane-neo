use std::cell::RefCell;

use adw::prelude::*;
use glib::clone;
use gtk::glib;
use gtk::subclass::prelude::*;

use crate::haptics;
use crate::model;
use crate::utils;

pub(crate) const QUICK_REACTIONS: &[&str] = &["👍", "❤️", "🔥", "😂", "😮", "😢", "🙏"];

mod imp {
    use super::*;

    #[derive(Debug, Default)]
    pub(crate) struct MessageReactions {
        pub(super) flow_box: RefCell<Option<gtk::FlowBox>>,
        pub(super) message: glib::WeakRef<model::Message>,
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

    pub(crate) fn update_from_message(&self, message: &model::Message) {
        let imp = self.imp();
        imp.message.set(Some(message));

        let Some(flow) = imp.flow_box.borrow().clone() else {
            return;
        };

        while let Some(child) = flow.first_child() {
            flow.remove(&child);
        }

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
                    format!("{} {}", e.emoji, reaction.total_count),
                    Some(e.emoji.clone()),
                ),
                tdlib::enums::ReactionType::CustomEmoji(_) => {
                    (format!("⭐ {}", reaction.total_count), None)
                }
                tdlib::enums::ReactionType::Paid => {
                    (format!("🌟 {}", reaction.total_count), None)
                }
            };

            let button = gtk::Button::builder()
                .label(&label_text)
                .build();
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

/// Toggles an emoji reaction (e.g. `"❤️"`) on a message.
pub(crate) fn toggle_emoji_reaction(message: &model::Message, emoji: &str) {
    let chat_id = message.chat_().id();
    let message_id = message.id();
    let client_id = message.chat_().session_().client_().id();
    let already_chosen = message
        .interaction_info()
        .reactions()
        .iter()
        .any(|item| {
            item.is_chosen
                && matches!(
                    &item.r#type,
                    tdlib::enums::ReactionType::Emoji(e) if e.emoji == emoji
                )
        });

    let emoji = emoji.to_string();
    haptics::trigger("button-pressed");
    utils::spawn(async move {
        let reaction_type =
            tdlib::enums::ReactionType::Emoji(tdlib::types::ReactionTypeEmoji { emoji });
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
        }
    });
}
