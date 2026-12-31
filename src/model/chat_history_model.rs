use std::cell::Cell;
use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::VecDeque;
use std::sync::OnceLock;

use gio::prelude::*;
use gio::subclass::prelude::*;
use glib::clone;
use gtk::gio;
use gtk::glib;
use thiserror::Error;

use crate::model;

#[derive(Error, Debug)]
pub(crate) enum ChatHistoryError {
    #[error("The chat history is already loading messages")]
    AlreadyLoading,
    #[error("TDLib error: {0:?}")]
    Tdlib(tdlib::types::Error),
}

mod imp {
    use super::*;

    #[derive(Debug, Default)]
    pub(crate) struct ChatHistoryModel {
        pub(super) chat: glib::WeakRef<model::Chat>,
        pub(super) forum_topic_id: Cell<i32>,
        pub(super) is_loading: Cell<bool>,
        pub(super) initial_last_read_inbox_id: Cell<i64>,
        pub(super) unread_divider_inserted: Cell<bool>,
        /// Chronological order: oldest item at index 0, newest item at index `len - 1`.
        pub(super) list: RefCell<VecDeque<model::ChatHistoryItem>>,
        /// Cached `(grouped_with_previous, same_album_as_previous)` per message ID.
        pub(super) grouping_cache: RefCell<HashMap<i64, (bool, bool)>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ChatHistoryModel {
        const NAME: &'static str = "ChatHistoryModel";
        type Type = super::ChatHistoryModel;
        type Interfaces = (gio::ListModel,);
    }

    impl ObjectImpl for ChatHistoryModel {
        fn properties() -> &'static [glib::ParamSpec] {
            static PROPERTIES: OnceLock<Vec<glib::ParamSpec>> = OnceLock::new();
            PROPERTIES.get_or_init(|| {
                vec![glib::ParamSpecObject::builder::<model::Chat>("chat")
                    .read_only()
                    .build()]
            })
        }

        fn property(&self, _id: usize, pspec: &glib::ParamSpec) -> glib::Value {
            let obj = self.obj();

            match pspec.name() {
                "chat" => obj.chat().to_value(),
                _ => unimplemented!(),
            }
        }
    }

    impl ListModelImpl for ChatHistoryModel {
        fn item_type(&self) -> glib::Type {
            model::ChatHistoryItem::static_type()
        }

        fn n_items(&self) -> u32 {
            self.list.borrow().len() as u32
        }

        fn item(&self, position: u32) -> Option<glib::Object> {
            self.list
                .borrow()
                .get(position as usize)
                .map(glib::object::Cast::upcast_ref::<glib::Object>)
                .cloned()
        }
    }
}

glib::wrapper! {
    pub(crate) struct ChatHistoryModel(ObjectSubclass<imp::ChatHistoryModel>)
        @implements gio::ListModel;
}

impl ChatHistoryModel {
    pub(crate) fn new(chat: &model::Chat) -> Self {
        Self::new_for_topic(chat, 0)
    }

    pub(crate) fn new_for_topic(chat: &model::Chat, forum_topic_id: i32) -> Self {
        let obj: ChatHistoryModel = glib::Object::new();

        obj.imp().chat.set(Some(chat));
        obj.imp().forum_topic_id.set(forum_topic_id);
        if forum_topic_id == 0 && chat.unread_count() > 0 && chat.last_read_inbox_message_id() > 0 {
            obj.imp()
                .initial_last_read_inbox_id
                .set(chat.last_read_inbox_message_id());
        }

        chat.connect_new_message(clone!(
            #[weak]
            obj,
            move |_, message| {
                let topic_id = obj.imp().forum_topic_id.get();
                if topic_id > 0 && message.forum_topic_id() != topic_id {
                    return;
                }
                obj.push_back(message);
            }
        ));
        chat.connect_deleted_message(clone!(
            #[weak]
            obj,
            move |_, message| {
                obj.remove(message);
            }
        ));

        obj
    }

    /// Fetches older messages from TDLib without mutating the list model yet.
    pub(crate) async fn fetch_older_messages(
        &self,
        limit: i32,
    ) -> Result<Vec<model::Message>, ChatHistoryError> {
        let imp = self.imp();

        if imp.is_loading.get() {
            return Err(ChatHistoryError::AlreadyLoading);
        }

        let oldest_message_id = imp
            .list
            .borrow()
            .iter()
            .find_map(|item| item.message())
            .map(|m| m.id())
            .unwrap_or_default();

        let Some(chat) = imp.chat.upgrade() else {
            return Ok(Vec::new());
        };

        imp.is_loading.set(true);

        let topic_id = imp.forum_topic_id.get();
        let result = if topic_id > 0 {
            chat.get_forum_topic_history(topic_id, oldest_message_id, limit)
                .await
        } else {
            chat.get_chat_history(oldest_message_id, limit).await
        };

        imp.is_loading.set(false);

        result.map_err(ChatHistoryError::Tdlib)
    }

    /// Prepends already-fetched older messages into the list model.
    ///
    /// Returns `true` when at least one message was provided.
    pub(crate) fn prepend_messages(&self, messages: Vec<model::Message>) -> bool {
        if messages.is_empty() {
            return false;
        }
        self.prepend(messages);
        true
    }

    /// Loads older messages from this chat history.
    ///
    /// Returns `true` when more messages can be loaded.
    pub(crate) async fn load_older_messages(&self, limit: i32) -> Result<bool, ChatHistoryError> {
        let messages = self.fetch_older_messages(limit).await?;
        Ok(self.prepend_messages(messages))
    }

    fn update_grouping_at(
        list: &VecDeque<model::ChatHistoryItem>,
        cache: &mut HashMap<i64, (bool, bool)>,
        idx: usize,
    ) {
        let Some(curr) = list.get(idx).and_then(|item| item.message()) else {
            return;
        };
        let flags = if idx == 0 {
            (false, false)
        } else if let Some(prev) = list.get(idx - 1).and_then(|item| item.message()) {
            let grouped =
                curr.sender().id() == prev.sender().id() && (curr.date() - prev.date()).abs() < 300;
            let same_album =
                curr.media_album_id() != 0 && curr.media_album_id() == prev.media_album_id();
            (grouped, same_album)
        } else {
            (false, false)
        };
        cache.insert(curr.id(), flags);
    }

    /// Appends a single new message at the bottom (end) of the chronological list.
    fn push_back(&self, message: model::Message) {
        let imp = self.imp();
        let (pos, added) = {
            let mut list = imp.list.borrow_mut();

            // Skip duplicates (e.g. optimistic/re-emitted updates).
            if list
                .iter()
                .rev()
                .take(20)
                .any(|item| item.message().is_some_and(|m| m.id() == message.id()))
            {
                return;
            }

            let pos = list.len() as u32;
            let new_item = model::ChatHistoryItem::for_message(message);
            let new_ymd = new_item.message_timestamp().map(|t| t.ymd());
            let prev_ymd = list
                .iter()
                .rev()
                .find_map(|item| item.message_timestamp().map(|t| t.ymd()));

            let mut added = 0u32;
            if new_ymd.is_some() && new_ymd != prev_ymd {
                if let Some(ts) = new_item.message_timestamp() {
                    list.push_back(model::ChatHistoryItem::for_day_divider(ts));
                    added += 1;
                }
            }

            list.push_back(new_item);
            added += 1;
            let mut cache = imp.grouping_cache.borrow_mut();
            Self::update_grouping_at(&list, &mut cache, list.len() - 1);
            (pos, added)
        };

        self.upcast_ref::<gio::ListModel>()
            .items_changed(pos, 0, added);
    }

    /// Prepends a batch of older messages (TDLib returns newest-first) at the front.
    fn prepend(&self, mut messages: Vec<model::Message>) {
        let imp = self.imp();
        // Convert newest-first -> oldest-first (chronological).
        messages.reverse();

        let (removed, added) = {
            let mut list = imp.list.borrow_mut();

            let mut existing_ids = std::collections::HashSet::with_capacity(list.len().min(200));
            for item in list.iter().take(200) {
                if let Some(msg) = item.message() {
                    existing_ids.insert(msg.id());
                }
            }
            messages.retain(|m| !existing_ids.contains(&m.id()));
            if messages.is_empty() {
                return;
            }

            let mut removed = 0u32;
            // If the current first item is a day divider matching the newest prepended message,
            // drop it so the divider moves to the start of that day.
            if let Some(last_new) = messages.last() {
                if let Some(last_new_ts) = glib::DateTime::from_unix_utc(last_new.date() as i64)
                    .ok()
                    .and_then(|dt| dt.to_local().ok())
                {
                    if let Some(model::ChatHistoryItemType::DayDivider(first_date)) =
                        list.front().map(|i| i.type_())
                    {
                        if first_date.ymd() == last_new_ts.ymd() {
                            list.pop_front();
                            removed = 1;
                        }
                    }
                }
            }

            let last_read_id = imp.initial_last_read_inbox_id.get();
            let mut inserted_unread = imp.unread_divider_inserted.get();
            let list_first_msg_id = list.iter().find_map(|i| i.message().map(|m| m.id()));
            let has_newer_after = list_first_msg_id.is_some_and(|id| id > last_read_id);

            let mut prefix: Vec<model::ChatHistoryItem> = Vec::with_capacity(messages.len() + 5);
            let mut prev_ymd: Option<(i32, i32, i32)> = None;
            let msg_count = messages.len();
            for (idx, message) in messages.into_iter().enumerate() {
                let msg_id = message.id();
                let item = model::ChatHistoryItem::for_message(message);
                if let Some(ts) = item.message_timestamp() {
                    let ymd = ts.ymd();
                    if prev_ymd != Some(ymd) {
                        prefix.push(model::ChatHistoryItem::for_day_divider(ts));
                        prev_ymd = Some(ymd);
                    }
                }
                if last_read_id > 0
                    && !inserted_unread
                    && msg_id > last_read_id
                    && idx > 0
                {
                    prefix.push(model::ChatHistoryItem::for_unread_divider());
                    inserted_unread = true;
                }
                prefix.push(item);
                if last_read_id > 0
                    && !inserted_unread
                    && msg_id == last_read_id
                    && (idx + 1 < msg_count || has_newer_after)
                {
                    prefix.push(model::ChatHistoryItem::for_unread_divider());
                    inserted_unread = true;
                }
            }
            if inserted_unread {
                imp.unread_divider_inserted.set(true);
            }

            let added = prefix.len() as u32;
            for item in prefix.into_iter().rev() {
                list.push_front(item);
            }
            let mut cache = imp.grouping_cache.borrow_mut();
            let update_end = (added as usize + 2).min(list.len());
            for i in 0..update_end {
                Self::update_grouping_at(&list, &mut cache, i);
            }
            (removed, added)
        };

        self.upcast_ref::<gio::ListModel>()
            .items_changed(0, removed, added);
    }

    fn remove(&self, message: model::Message) {
        let imp = self.imp();
        let target_id = message.id();

        let change = {
            let mut list = imp.list.borrow_mut();

            let Some(index) = list
                .iter()
                .rposition(|item| item.message().is_some_and(|m| m.id() == target_id))
            else {
                return;
            };

            list.remove(index);
            let mut pos = index;
            let mut removed = 1u32;

            // If a day divider now precedes another divider or the end of the list, drop it.
            if pos > 0 {
                if let Some(model::ChatHistoryItemType::DayDivider(_)) =
                    list.get(pos - 1).map(|i| i.type_())
                {
                    let is_orphaned = match list.get(pos).map(|i| i.type_()) {
                        None | Some(model::ChatHistoryItemType::DayDivider(_)) => true,
                        _ => false,
                    };
                    if is_orphaned {
                        list.remove(pos - 1);
                        pos -= 1;
                        removed += 1;
                    }
                }
            }

            let mut cache = imp.grouping_cache.borrow_mut();
            cache.remove(&target_id);
            if pos < list.len() {
                Self::update_grouping_at(&list, &mut cache, pos);
            }
            if pos + 1 < list.len() {
                Self::update_grouping_at(&list, &mut cache, pos + 1);
            }

            (pos as u32, removed)
        };

        self.upcast_ref::<gio::ListModel>()
            .items_changed(change.0, change.1, 0);
    }

    pub(crate) fn chat(&self) -> model::Chat {
        self.imp().chat.upgrade().unwrap()
    }

    pub(crate) fn position_of_message(&self, message_id: i64) -> Option<u32> {
        self.imp()
            .list
            .borrow()
            .iter()
            .position(|item| item.message().is_some_and(|m| m.id() == message_id))
            .map(|i| i as u32)
    }

    pub(crate) fn row_grouping_flags(&self, message_id: i64) -> (bool, bool) {
        self.imp()
            .grouping_cache
            .borrow()
            .get(&message_id)
            .copied()
            .unwrap_or((false, false))
    }

    pub(crate) fn ordered_messages(
        &self,
        ids: &std::collections::HashSet<i64>,
    ) -> Vec<model::Message> {
        self.imp()
            .list
            .borrow()
            .iter()
            .filter_map(|item| item.message().filter(|m| ids.contains(&m.id())).cloned())
            .collect()
    }

    pub(crate) fn downloaded_photos(&self) -> Vec<(i64, String, Option<String>)> {
        let list = self.imp().list.borrow();
        let mut out = Vec::new();
        for item in list.iter() {
            let Some(msg) = item.message() else {
                continue;
            };
            if let tdlib::enums::MessageContent::MessagePhoto(mut d) = msg.content().0 {
                let best = d
                    .photo
                    .sizes
                    .iter()
                    .position(|s| s.r#type == "y")
                    .map(|p| d.photo.sizes.swap_remove(p))
                    .or_else(|| d.photo.sizes.pop());
                if let Some(sz) = best {
                    if crate::utils::is_valid_local_file(&sz.photo) {
                        let cap = if d.caption.text.is_empty() {
                            None
                        } else {
                            Some(d.caption.text)
                        };
                        out.push((msg.id(), sz.photo.local.path, cap));
                    }
                }
            }
        }
        out
    }
}
