mod contacts_window;
mod content;
mod preferences_dialog;
mod row;
mod sidebar;
mod switcher;

use std::sync::OnceLock;

use adw::prelude::*;
use adw::subclass::prelude::*;
use glib::clone;
use gtk::gdk;
use gtk::glib;
use gtk::CompositeTemplate;

pub(crate) use self::contacts_window::ContactsWindow;
pub(crate) use self::contacts_window::Row as ContactRow;
pub(crate) use self::content::Background;
pub(crate) use self::content::ChatActionBar;
pub(crate) use self::content::ChatHistory;
pub(crate) use self::content::ChatHistoryRow;
pub(crate) use self::content::ChatInfoWindow;
pub(crate) use self::content::Content;
pub(crate) use self::content::EventRow;
pub(crate) use self::content::GalleryItem;
pub(crate) use self::content::MediaPicture;
pub(crate) use self::content::MediaViewer;
pub(crate) use self::content::MessageAnimation;
pub(crate) use self::content::MessageAudio;
pub(crate) use self::content::MessageBase;
pub(crate) use self::content::MessageBaseExt;
pub(crate) use self::content::MessageBaseImpl;
pub(crate) use self::content::MessageBubble;
pub(crate) use self::content::MessageDocument;
pub(crate) use self::content::MessageDocumentStatusIndicator;
pub(crate) use self::content::MessageIndicators;
pub(crate) use self::content::MessageLabel;
pub(crate) use self::content::MessageLocation;
pub(crate) use self::content::MessagePhoto;
pub(crate) use self::content::MessagePoll;
pub(crate) use self::content::display_reaction_emoji;
pub(crate) use self::content::MessageReactions;
pub(crate) use self::content::QUICK_REACTIONS;
pub(crate) use self::content::MessageReply;
pub(crate) use self::content::MessageRow;
pub(crate) use self::content::MessageSticker;
pub(crate) use self::content::MessageText;
pub(crate) use self::content::MessageVenue;
pub(crate) use self::content::MessageVideo;
pub(crate) use self::content::MessageVideoNote;
pub(crate) use self::content::SendMediaWindow;
pub(crate) use self::content::StickerPicker;
pub(crate) use self::preferences_dialog::PreferencesDialog;
pub(crate) use self::row::Row;
pub(crate) use self::sidebar::Avatar as SidebarAvatar;
pub(crate) use self::sidebar::ChatFolderBar as SidebarChatFolderBar;
pub(crate) use self::sidebar::ChatFolderIcon as SidebarChatFolderIcon;
pub(crate) use self::sidebar::ChatFolderRow as SidebarChatFolderRow;
pub(crate) use self::sidebar::ChatFolderSelection as SidebarChatFolderSelection;
pub(crate) use self::sidebar::ChatList as SidebarChatList;
pub(crate) use self::sidebar::MiniThumbnail as SidebarMiniThumbnail;
pub(crate) use self::sidebar::Row as SidebarRow;
pub(crate) use self::sidebar::Search as SidebarSearch;
pub(crate) use self::sidebar::SearchItemRow as SidebarSearchItemRow;
pub(crate) use self::sidebar::SearchRow as SidebarSearchRow;
pub(crate) use self::sidebar::SearchSection as SidebarSearchSection;
pub(crate) use self::sidebar::SearchSectionRow as SidebarSearchSectionRow;
pub(crate) use self::sidebar::SearchSectionType as SidebarSearchSectionType;
pub(crate) use self::sidebar::Selection as SidebarSelection;
pub(crate) use self::sidebar::Sidebar;
pub(crate) use self::switcher::Switcher;
use crate::model;
use crate::types::ChatId;
use crate::ui;
use crate::utils;

mod imp {

    use super::*;

    #[derive(Debug, Default, CompositeTemplate)]
    #[template(resource = "/app/drey/paper-plane/ui/session/mod.ui")]
    pub(crate) struct Session {
        pub(super) model: glib::WeakRef<model::ClientStateSession>,
        #[template_child]
        pub(super) split_view: TemplateChild<adw::NavigationSplitView>,
        #[template_child]
        pub(super) sidebar: TemplateChild<ui::Sidebar>,
        #[template_child]
        pub(super) content: TemplateChild<ui::Content>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Session {
        const NAME: &'static str = "Session";
        type Type = super::Session;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();

            klass.install_action("session.show-preferences", None, move |session, _, _| {
                ui::PreferencesDialog::from(session).present(
                    session
                        .root()
                        .and_then(|r| r.downcast::<gtk::Window>().ok())
                        .as_ref(),
                );
            });
            klass.install_action("session.show-contacts", None, move |widget, _, _| {
                let parent = widget.root().and_then(|r| r.downcast().ok());
                let contacts = ui::ContactsWindow::new(parent.as_ref(), widget.clone());

                contacts.connect_contact_activated(clone!(
                    #[weak]
                    widget,
                    move |_, user_id| {
                        widget.select_chat(user_id);
                    }
                ));

                contacts.present();
            });

            klass.add_binding_action(
                gdk::Key::F,
                gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::SHIFT_MASK,
                "session.begin-chats-search",
            );
            klass.install_action("session.begin-chats-search", None, |widget, _, _| {
                widget.begin_chats_search();
            });

            klass.add_binding_action(
                gdk::Key::v,
                gdk::ModifierType::CONTROL_MASK,
                "session.paste",
            );
            klass.install_action("session.paste", None, move |widget, _, _| {
                widget.handle_paste_action();
            });
            klass.install_action("session.open-saved-messages", None, move |widget, _, _| {
                if let Some(me) = widget.model().and_then(|m| m.me()) {
                    widget.select_chat(me.id());
                }
            });
            klass.install_action("session.new-group", None, move |widget, _, _| {
                widget.show_new_group_dialog();
            });
            klass.install_action("session.new-channel", None, move |widget, _, _| {
                widget.show_new_channel_dialog();
            });
            klass.install_action("session.go-back", None, move |widget, _, _| {
                let split_view = &widget.imp().split_view;
                if split_view.is_collapsed() && split_view.shows_content() {
                    split_view.set_show_content(false);
                }
            });
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for Session {
        fn properties() -> &'static [glib::ParamSpec] {
            static PROPERTIES: OnceLock<Vec<glib::ParamSpec>> = OnceLock::new();
            PROPERTIES.get_or_init(|| {
                vec![
                    glib::ParamSpecObject::builder::<model::ClientStateSession>("model")
                        .construct_only()
                        .build(),
                ]
            })
        }

        fn set_property(&self, _id: usize, value: &glib::Value, pspec: &glib::ParamSpec) {
            match pspec.name() {
                "model" => self.model.set(value.get().unwrap()),
                _ => unimplemented!(),
            }
        }

        fn property(&self, _id: usize, pspec: &glib::ParamSpec) -> glib::Value {
            match pspec.name() {
                "model" => self.obj().model().to_value(),
                _ => unimplemented!(),
            }
        }

        fn constructed(&self) {
            self.parent_constructed();

            // Support mouse back button (button 8) to return from chat view in compact mode (#290).
            let back_click = gtk::GestureClick::builder()
                .button(8)
                .propagation_phase(gtk::PropagationPhase::Capture)
                .build();
            let split_view = self.split_view.clone();
            back_click.connect_pressed(move |gesture, _, _, _| {
                if split_view.is_collapsed() && split_view.shows_content() {
                    split_view.set_show_content(false);
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                }
            });
            self.split_view.add_controller(back_click);
        }
    }

    impl WidgetImpl for Session {}
    impl BinImpl for Session {}
}

glib::wrapper! {
    pub(crate) struct Session(ObjectSubclass<imp::Session>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl From<&model::ClientStateSession> for Session {
    fn from(model: &model::ClientStateSession) -> Self {
        glib::Object::builder().property("model", model).build()
    }
}

impl Session {
    pub(crate) fn model(&self) -> Option<model::ClientStateSession> {
        self.imp().model.upgrade()
    }

    pub(crate) fn is_collapsed(&self) -> bool {
        self.imp().split_view.is_collapsed()
    }

    pub(crate) fn open_telegram_link(&self, uri: &str) -> bool {
        let Some(model) = self.model() else {
            return false;
        };
        let client_id = model.client_().id();

        // Invite links: https://t.me/+hash, https://t.me/joinchat/hash, tg://join?invite=hash
        let is_invite = uri.starts_with("https://t.me/+")
            || uri.starts_with("http://t.me/+")
            || uri.starts_with("https://t.me/joinchat/")
            || uri.starts_with("http://t.me/joinchat/")
            || uri.starts_with("tg://join?invite=");
        if is_invite {
            let invite_link = if let Some(hash) = uri.strip_prefix("tg://join?invite=") {
                format!("https://t.me/+{}", hash.split(['&', '#']).next().unwrap_or(""))
            } else {
                uri.to_string()
            };
            self.handle_invite_link(invite_link, client_id);
            return true;
        }

        let username = if let Some(rest) = uri
            .strip_prefix("https://t.me/")
            .or_else(|| uri.strip_prefix("http://t.me/"))
        {
            let first = rest.split(['/', '?', '#']).next().unwrap_or("");
            if first.is_empty()
                || first == "c"
                || first == "addstickers"
                || first == "share"
            {
                return false;
            }
            first
        } else if let Some(rest) = uri.strip_prefix("tg://resolve?domain=") {
            let first = rest.split(['&', '#']).next().unwrap_or("");
            if first.is_empty() {
                return false;
            }
            first
        } else {
            return false;
        };

        let username = username.to_string();
        utils::spawn(clone!(
            #[weak(rename_to = obj)]
            self,
            async move {
                if let Ok(tdlib::enums::Chat::Chat(chat)) =
                    tdlib::functions::search_public_chat(username, client_id).await
                {
                    obj.select_chat(chat.id);
                }
            }
        ));
        true
    }

    fn handle_invite_link(&self, invite_link: String, client_id: i32) {
        utils::spawn(clone!(
            #[weak(rename_to = obj)]
            self,
            async move {
                match tdlib::functions::check_chat_invite_link(invite_link.clone(), client_id).await
                {
                    Ok(tdlib::enums::ChatInviteLinkInfo::ChatInviteLinkInfo(info)) => {
                        if info.chat_id != 0 {
                            obj.select_chat(info.chat_id);
                            return;
                        }
                        let Some(win) = obj.root().and_downcast::<gtk::Window>() else {
                            return;
                        };
                        let body = format!(
                            "{}\n{} members",
                            info.description, info.member_count
                        );
                        let dlg = adw::AlertDialog::builder()
                            .heading(&info.title)
                            .body(body.trim())
                            .build();
                        dlg.add_responses(&[
                            ("cancel", &gettextrs::gettext("Cancel")),
                            ("join", &gettextrs::gettext("Join")),
                        ]);
                        dlg.set_response_appearance("join", adw::ResponseAppearance::Suggested);
                        dlg.set_default_response(Some("join"));
                        dlg.choose(
                            &win,
                            gtk::gio::Cancellable::NONE,
                            clone!(
                                #[weak]
                                obj,
                                move |resp| {
                                    if resp == "join" {
                                        let link = invite_link.clone();
                                        utils::spawn(clone!(
                                            #[weak]
                                            obj,
                                            async move {
                                                match tdlib::functions::join_chat_by_invite_link(
                                                    link, client_id,
                                                )
                                                .await
                                                {
                                                    Ok(tdlib::enums::Chat::Chat(chat)) => {
                                                        obj.select_chat(chat.id);
                                                    }
                                                    Err(e) => {
                                                        utils::show_toast(&obj, e.message);
                                                    }
                                                }
                                            }
                                        ));
                                    }
                                }
                            ),
                        );
                    }
                    Err(e) => {
                        utils::show_toast(&obj, e.message);
                    }
                }
            }
        ));
    }

    fn show_new_group_dialog(&self) {
        use std::cell::RefCell;
        use std::collections::HashSet;
        use std::rc::Rc;

        let Some(model) = self.model() else {
            return;
        };
        let Some(win) = self.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let client_id = model.client_().id();

        let dialog = adw::Dialog::builder()
            .title(gettextrs::gettext("New Group"))
            .content_width(360)
            .content_height(480)
            .build();
        let tv = adw::ToolbarView::new();
        let header = adw::HeaderBar::new();
        let create_btn = gtk::Button::builder()
            .label(gettextrs::gettext("Create"))
            .build();
        create_btn.add_css_class("suggested-action");
        header.pack_end(&create_btn);
        tv.add_top_bar(&header);

        let vbox = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();

        let title_list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .build();
        title_list.add_css_class("boxed-list");
        let title_row = adw::EntryRow::builder()
            .title(gettextrs::gettext("Group Name"))
            .build();
        title_list.append(&title_row);

        let search_entry = gtk::SearchEntry::builder()
            .placeholder_text(gettextrs::gettext("Filter contacts…"))
            .build();

        let scrolled = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        let contacts_box = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .build();
        contacts_box.add_css_class("boxed-list");
        scrolled.set_child(Some(&contacts_box));

        vbox.append(&title_list);
        vbox.append(&search_entry);
        vbox.append(&scrolled);
        tv.set_content(Some(&vbox));
        dialog.set_child(Some(&tv));

        let selected_ids: Rc<RefCell<HashSet<i64>>> = Rc::new(RefCell::new(HashSet::new()));
        let rows_data: Rc<RefCell<Vec<(String, adw::ActionRow)>>> =
            Rc::new(RefCell::new(Vec::new()));
        let selected_for_load = selected_ids.clone();
        let rows_for_load = rows_data.clone();

        utils::spawn(clone!(
            #[weak]
            model,
            #[weak]
            contacts_box,
            async move {
                let Ok(users) = model.fetch_contacts().await else {
                    return;
                };
                for user in users {
                    let uid = user.id();
                    let name = crate::strings::user_display_name(&user, true);
                    let row = adw::ActionRow::builder()
                        .title(&name)
                        .activatable(true)
                        .build();
                    let check = gtk::CheckButton::new();
                    row.add_suffix(&check);
                    row.set_activatable_widget(Some(&check));
                    let sel = selected_for_load.clone();
                    check.connect_toggled(move |c| {
                        if c.is_active() {
                            sel.borrow_mut().insert(uid);
                        } else {
                            sel.borrow_mut().remove(&uid);
                        }
                    });
                    rows_for_load.borrow_mut().push((name.to_lowercase(), row.clone()));
                    contacts_box.append(&row);
                }
            }
        ));

        let rows_for_filter = rows_data.clone();
        search_entry.connect_search_changed(move |entry| {
            let q = entry.text().trim().to_lowercase();
            for (name, row) in rows_for_filter.borrow().iter() {
                row.set_visible(q.is_empty() || name.contains(&q));
            }
        });

        let selected_for_create = selected_ids.clone();
        create_btn.connect_clicked(clone!(
            #[weak(rename_to = session)]
            self,
            #[weak]
            dialog,
            #[weak]
            title_row,
            move |btn| {
                let title = title_row.text().trim().to_string();
                if title.is_empty() {
                    return;
                }
                btn.set_sensitive(false);
                let btn_weak = btn.downgrade();
                let user_ids: Vec<i64> = selected_for_create.borrow().iter().copied().collect();
                utils::spawn(clone!(
                    #[weak]
                    session,
                    #[weak]
                    dialog,
                    async move {
                        let res = if !user_ids.is_empty() {
                            tdlib::functions::create_new_basic_group_chat(
                                user_ids, title, 0, client_id,
                            )
                            .await
                            .map(|tdlib::enums::CreatedBasicGroupChat::CreatedBasicGroupChat(c)| c.chat_id)
                        } else {
                            tdlib::functions::create_new_supergroup_chat(
                                title,
                                false,
                                false,
                                String::new(),
                                None,
                                0,
                                false,
                                client_id,
                            )
                            .await
                            .map(|tdlib::enums::Chat::Chat(c)| c.id)
                        };
                        if let Some(b) = btn_weak.upgrade() {
                            b.set_sensitive(true);
                        }
                        match res {
                            Ok(chat_id) => {
                                crate::haptics::trigger("button-pressed");
                                dialog.close();
                                session.select_chat(chat_id);
                            }
                            Err(e) => {
                                utils::show_toast(&session, e.message);
                            }
                        }
                    }
                ));
            }
        ));

        dialog.present(Some(&win));
    }

    fn show_new_channel_dialog(&self) {
        let Some(model) = self.model() else {
            return;
        };
        let Some(win) = self.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let client_id = model.client_().id();

        let dialog = adw::Dialog::builder()
            .title(gettextrs::gettext("New Channel"))
            .content_width(340)
            .content_height(280)
            .build();
        let tv = adw::ToolbarView::new();
        let header = adw::HeaderBar::new();
        let create_btn = gtk::Button::builder()
            .label(gettextrs::gettext("Create"))
            .build();
        create_btn.add_css_class("suggested-action");
        header.pack_end(&create_btn);
        tv.add_top_bar(&header);

        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .margin_top(16)
            .margin_bottom(16)
            .margin_start(16)
            .margin_end(16)
            .build();
        list.add_css_class("boxed-list");
        let title_row = adw::EntryRow::builder()
            .title(gettextrs::gettext("Channel Name"))
            .build();
        let desc_row = adw::EntryRow::builder()
            .title(gettextrs::gettext("Description (optional)"))
            .build();
        list.append(&title_row);
        list.append(&desc_row);
        tv.set_content(Some(&list));
        dialog.set_child(Some(&tv));

        create_btn.connect_clicked(clone!(
            #[weak(rename_to = session)]
            self,
            #[weak]
            dialog,
            #[weak]
            title_row,
            #[weak]
            desc_row,
            move |btn| {
                let title = title_row.text().trim().to_string();
                let desc = desc_row.text().trim().to_string();
                if title.is_empty() {
                    return;
                }
                btn.set_sensitive(false);
                let btn_weak = btn.downgrade();
                utils::spawn(clone!(
                    #[weak]
                    session,
                    #[weak]
                    dialog,
                    async move {
                        let res = tdlib::functions::create_new_supergroup_chat(
                            title, false, true, desc, None, 0, false, client_id,
                        )
                        .await;
                        if let Some(b) = btn_weak.upgrade() {
                            b.set_sensitive(true);
                        }
                        match res {
                            Ok(tdlib::enums::Chat::Chat(chat)) => {
                                crate::haptics::trigger("button-pressed");
                                dialog.close();
                                session.select_chat(chat.id);
                            }
                            Err(e) => {
                                utils::show_toast(&session, e.message);
                            }
                        }
                    }
                ));
            }
        ));

        dialog.present(Some(&win));
    }

    pub(crate) fn select_chat(&self, id: ChatId) {
        match self.model().unwrap().try_chat(id) {
            Some(chat) => self.imp().sidebar.set_selected_chat(Some(&chat)),
            None => utils::spawn(clone!(
                #[weak(rename_to = obj)]
                self,
                async move {
                    match tdlib::functions::create_private_chat(
                        id,
                        true,
                        obj.model().unwrap().client_().id(),
                    )
                    .await
                    {
                        Ok(tdlib::enums::Chat::Chat(data)) => obj
                            .imp()
                            .sidebar
                            .set_selected_chat(obj.model().unwrap().try_chat(data.id).as_ref()),
                        Err(e) => log::warn!("Failed to create private chat: {:?}", e),
                    }
                }
            )),
        }
    }

    pub(crate) fn handle_paste_action(&self) {
        self.imp().content.handle_paste_action();
    }

    pub(crate) fn begin_chats_search(&self) {
        let imp = self.imp();
        imp.split_view.set_show_content(false);
        imp.sidebar.begin_chats_search();
    }
}
