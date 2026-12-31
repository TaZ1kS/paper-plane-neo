use std::cell::Cell;
use std::cell::RefCell;

use glib::Properties;
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

mod imp {
    use super::*;

    #[derive(Debug, Properties, Default)]
    #[properties(wrapper_type = super::MessageInteractionInfo)]
    pub(crate) struct MessageInteractionInfo {
        #[property(get)]
        pub(super) reply_count: Cell<u32>,
        #[property(get)]
        pub(super) reactions_version: Cell<u32>,
        pub(super) reactions: RefCell<Vec<tdlib::types::MessageReaction>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for MessageInteractionInfo {
        const NAME: &'static str = "MessageInteractionInfo";
        type Type = super::MessageInteractionInfo;
    }

    impl ObjectImpl for MessageInteractionInfo {
        fn properties() -> &'static [glib::ParamSpec] {
            Self::derived_properties()
        }
        fn property(&self, id: usize, pspec: &glib::ParamSpec) -> glib::Value {
            self.derived_property(id, pspec)
        }
    }
}

glib::wrapper! {
    pub(crate) struct MessageInteractionInfo(ObjectSubclass<imp::MessageInteractionInfo>);
}

impl From<Option<tdlib::types::MessageInteractionInfo>> for MessageInteractionInfo {
    fn from(interaction_info: Option<tdlib::types::MessageInteractionInfo>) -> Self {
        let obj: Self = glib::Object::new();
        obj.imp()
            .reply_count
            .set(extract_reply_count(interaction_info.as_ref()));
        obj.imp()
            .reactions
            .replace(extract_reactions(interaction_info));
        obj
    }
}

impl MessageInteractionInfo {
    pub(crate) fn update(&self, interaction_info: Option<tdlib::types::MessageInteractionInfo>) {
        self.set_reply_count(extract_reply_count(interaction_info.as_ref()));
        self.imp()
            .reactions
            .replace(extract_reactions(interaction_info));
        let next = self.imp().reactions_version.get().wrapping_add(1);
        self.imp().reactions_version.set(next);
        self.notify_reactions_version();
    }

    pub(crate) fn reactions(&self) -> Vec<tdlib::types::MessageReaction> {
        self.imp().reactions.borrow().clone()
    }

    fn set_reply_count(&self, reply_count: u32) {
        if self.reply_count() == reply_count {
            return;
        }
        self.imp().reply_count.set(reply_count);
        self.notify_reply_count()
    }
}

fn extract_reply_count(interaction_info: Option<&tdlib::types::MessageInteractionInfo>) -> u32 {
    interaction_info
        .and_then(|info| info.reply_info.as_ref())
        .map(|reply_info| reply_info.reply_count)
        .unwrap_or(0) as u32
}

fn extract_reactions(
    interaction_info: Option<tdlib::types::MessageInteractionInfo>,
) -> Vec<tdlib::types::MessageReaction> {
    interaction_info
        .and_then(|info| info.reactions)
        .map(|r| r.reactions)
        .unwrap_or_default()
}
