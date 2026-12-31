use std::cell::OnceCell;
use std::sync::OnceLock;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::gettext;
use glib::clone;
use glib::closure;
use gtk::gdk;
use gtk::glib;
use gtk::CompositeTemplate;

use crate::expressions;
use crate::haptics;
use crate::i18n::ngettext_f;
use crate::model;
use crate::strings;
use crate::utils;

mod imp {
    use super::*;

    #[derive(Debug, Default, CompositeTemplate)]
    #[template(resource = "/app/drey/paper-plane/ui/session/content/chat_info_window.ui")]
    pub(crate) struct ChatInfoWindow {
        pub(super) chat: OnceCell<model::Chat>,
        #[template_child]
        pub(super) toast_overlay: TemplateChild<adw::ToastOverlay>,
        #[template_child]
        pub(super) name_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) subtitle_label: TemplateChild<gtk::Inscription>,
        #[template_child]
        pub(super) info_list: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub(super) media_tab_photos: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub(super) media_tab_videos: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub(super) media_tab_files: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub(super) media_tab_links: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub(super) media_tab_members: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub(super) shared_content_list: TemplateChild<gtk::ListBox>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ChatInfoWindow {
        const NAME: &'static str = "PaplChatInfoWindow";
        type Type = super::ChatInfoWindow;
        type ParentType = adw::Window;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
            klass.bind_template_callbacks();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for ChatInfoWindow {
        fn properties() -> &'static [glib::ParamSpec] {
            static PROPERTIES: OnceLock<Vec<glib::ParamSpec>> = OnceLock::new();
            PROPERTIES.get_or_init(|| {
                vec![glib::ParamSpecObject::builder::<model::Chat>("chat")
                    .construct_only()
                    .build()]
            })
        }

        fn set_property(&self, _id: usize, value: &glib::Value, pspec: &glib::ParamSpec) {
            match pspec.name() {
                "chat" => self.chat.set(value.get().unwrap()).unwrap(),
                _ => unimplemented!(),
            }
        }

        fn property(&self, _id: usize, pspec: &glib::ParamSpec) -> glib::Value {
            let obj = self.obj();

            match pspec.name() {
                "chat" => obj.chat().to_value(),
                _ => unimplemented!(),
            }
        }

        fn constructed(&self) {
            self.parent_constructed();
            self.obj().setup_window();
        }
    }

    impl WidgetImpl for ChatInfoWindow {}
    impl WindowImpl for ChatInfoWindow {}
    impl AdwWindowImpl for ChatInfoWindow {}

    #[gtk::template_callbacks]
    impl ChatInfoWindow {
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
    pub(crate) struct ChatInfoWindow(ObjectSubclass<imp::ChatInfoWindow>)
        @extends gtk::Widget, gtk::Window, adw::Window;
}

impl ChatInfoWindow {
    pub(crate) fn new(parent_window: &Option<gtk::Window>, chat: &model::Chat) -> Self {
        glib::Object::builder()
            .property("transient-for", parent_window)
            .property("chat", chat)
            .build()
    }

    fn setup_window(&self) {
        let imp = self.imp();
        let chat_expression = Self::this_expression("chat");

        // Bind the name
        expressions::chat_display_name(&chat_expression).bind(
            &*imp.name_label,
            "label",
            Some(self),
        );

        // Quick Mute Notifications toggle for mobile convenience.
        if let Some(chat) = self.chat() {
            let notif = chat.notification_settings().0;
            let default_muted = match chat.chat_type() {
                model::ChatType::Private(_) | model::ChatType::Secret(_) => {
                    chat.session_().private_chats_notification_settings().0.mute_for != 0
                }
                model::ChatType::Supergroup(ref sg) if sg.is_channel() => {
                    chat.session_().channel_chats_notification_settings().0.mute_for != 0
                }
                _ => chat.session_().group_chats_notification_settings().0.mute_for != 0,
            };
            let is_muted = if notif.use_default_mute_for {
                default_muted
            } else {
                notif.mute_for != 0
            };
            let mute_row = adw::SwitchRow::builder()
                .title(gettext("Mute Notifications"))
                .active(is_muted)
                .build();
            let chat_weak = chat.downgrade();
            mute_row.connect_active_notify(move |row| {
                let Some(chat) = chat_weak.upgrade() else {
                    return;
                };
                haptics::trigger("button-pressed");
                let mut settings = chat.notification_settings().0;
                settings.use_default_mute_for = false;
                settings.mute_for = if row.is_active() { i32::MAX / 2 } else { 0 };
                let chat_id = chat.id();
                let client_id = chat.session_().client_().id();
                utils::spawn(async move {
                    if let Err(e) = tdlib::functions::set_chat_notification_settings(
                        chat_id, settings, client_id,
                    )
                    .await
                    {
                        log::warn!("Failed to update chat mute setting: {e:?}");
                    }
                });
            });
            imp.info_list.append(&mute_row);
            self.update_info_list_visibility();
        }

        match self.chat().unwrap().chat_type() {
            model::ChatType::Private(user) => {
                self.setup_user_info(&user);
            }
            model::ChatType::BasicGroup(basic_group) => {
                self.setup_basic_group_info(&basic_group);
            }
            model::ChatType::Supergroup(supergroup) => {
                self.setup_supergroup_info(&supergroup);
            }
            model::ChatType::Secret(secret) => {
                self.setup_user_info(&secret.user_());
            }
        }

        // Shared media / videos / files / links / members tabs.
        let obj = self.clone();
        imp.media_tab_photos.connect_toggled(move |btn| {
            if btn.is_active() {
                obj.load_shared_content(tdlib::enums::SearchMessagesFilter::Photo);
            }
        });
        let obj = self.clone();
        imp.media_tab_videos.connect_toggled(move |btn| {
            if btn.is_active() {
                obj.load_shared_content(tdlib::enums::SearchMessagesFilter::Video);
            }
        });
        let obj = self.clone();
        imp.media_tab_files.connect_toggled(move |btn| {
            if btn.is_active() {
                obj.load_shared_content(tdlib::enums::SearchMessagesFilter::Document);
            }
        });
        let obj = self.clone();
        imp.media_tab_links.connect_toggled(move |btn| {
            if btn.is_active() {
                obj.load_shared_content(tdlib::enums::SearchMessagesFilter::Url);
            }
        });
        let is_group = self.chat().is_some_and(|c| {
            matches!(
                c.chat_type(),
                model::ChatType::BasicGroup(_) | model::ChatType::Supergroup(_)
            )
        });
        imp.media_tab_members.set_visible(is_group);
        let obj = self.clone();
        imp.media_tab_members.connect_toggled(move |btn| {
            if btn.is_active() {
                obj.load_members();
            }
        });
        self.load_shared_content(tdlib::enums::SearchMessagesFilter::Photo);
    }

    fn load_shared_content(&self, filter: tdlib::enums::SearchMessagesFilter) {
        let Some(chat) = self.chat() else {
            return;
        };
        let chat_id = chat.id();
        let session = chat.session_();
        let client_id = session.client_().id();
        let list = &*self.imp().shared_content_list;
        while let Some(child) = list.first_child() {
            list.remove(&child);
        }
        let loading = adw::ActionRow::builder()
            .title(gettext("Loading…"))
            .build();
        list.append(&loading);

        utils::spawn(clone!(
            #[weak(rename_to = obj)]
            self,
            #[weak]
            session,
            async move {
                let res = tdlib::functions::search_chat_messages(
                    chat_id,
                    None,
                    String::new(),
                    None,
                    0,
                    0,
                    20,
                    Some(filter),
                    client_id,
                )
                .await;
                let list = &*obj.imp().shared_content_list;
                while let Some(child) = list.first_child() {
                    list.remove(&child);
                }
                let Ok(tdlib::enums::FoundChatMessages::FoundChatMessages(found)) = res else {
                    return;
                };
                if found.messages.is_empty() {
                    let empty = adw::ActionRow::builder()
                        .title(gettext("Nothing here yet"))
                        .build();
                    list.append(&empty);
                    return;
                }
                for msg in found.messages {
                    match msg.content {
                        tdlib::enums::MessageContent::MessagePhoto(mut p) => {
                            let title = if p.caption.text.is_empty() {
                                gettext("Photo")
                            } else {
                                p.caption.text.clone()
                            };
                            let sz = p
                                .photo
                                .sizes
                                .iter()
                                .position(|s| s.r#type == "y")
                                .map(|i| p.photo.sizes.swap_remove(i))
                                .or_else(|| p.photo.sizes.pop());
                            let row = adw::ActionRow::builder()
                                .title(title)
                                .activatable(sz.is_some())
                                .build();
                            row.set_title_lines(1);
                            if let Some(sz) = sz {
                                let fid = sz.photo.id;
                                let cap = if p.caption.text.is_empty() {
                                    None
                                } else {
                                    Some(p.caption.text)
                                };
                                row.connect_activated(clone!(
                                    #[weak]
                                    obj,
                                    #[weak]
                                    session,
                                    move |_| {
                                        haptics::trigger("button-pressed");
                                        let cap = cap.clone();
                                        utils::spawn(clone!(
                                            #[weak]
                                            obj,
                                            #[weak]
                                            session,
                                            async move {
                                                if let Ok(f) = session.download_file(fid).await {
                                                    if let Ok(tex) =
                                                        gtk::gdk::Texture::from_filename(
                                                            &f.local.path,
                                                        )
                                                    {
                                                        crate::ui::MediaViewer::present(
                                                            obj.upcast_ref(),
                                                            &tex,
                                                            Some(f.local.path),
                                                            cap,
                                                        );
                                                    }
                                                }
                                            }
                                        ));
                                    }
                                ));
                            }
                            list.append(&row);
                        }
                        tdlib::enums::MessageContent::MessageVideo(v) => {
                            let title = if v.caption.text.is_empty() {
                                if !v.video.file_name.is_empty() {
                                    v.video.file_name.clone()
                                } else {
                                    gettext("Video")
                                }
                            } else {
                                v.caption.text.clone()
                            };
                            let size = v.video.video.size.max(v.video.video.expected_size) as u64;
                            let subtitle = format!(
                                "{} · {}",
                                utils::human_friendly_duration(v.video.duration),
                                glib::format_size(size)
                            );
                            let row = adw::ActionRow::builder()
                                .title(title)
                                .subtitle(subtitle)
                                .activatable(true)
                                .build();
                            row.set_title_lines(1);
                            let fid = v.video.video.id;
                            let cap = if v.caption.text.is_empty() {
                                None
                            } else {
                                Some(v.caption.text)
                            };
                            row.connect_activated(clone!(
                                #[weak]
                                obj,
                                #[weak]
                                session,
                                move |_| {
                                    haptics::trigger("button-pressed");
                                    let cap = cap.clone();
                                    utils::spawn(clone!(
                                        #[weak]
                                        obj,
                                        #[weak]
                                        session,
                                        async move {
                                            if let Ok(f) = session.download_file(fid).await {
                                                crate::ui::MediaViewer::present_video(
                                                    obj.upcast_ref(),
                                                    &f.local.path,
                                                    cap,
                                                );
                                            }
                                        }
                                    ));
                                }
                            ));
                            list.append(&row);
                        }
                        tdlib::enums::MessageContent::MessageDocument(d) => {
                            let size = d.document.document.size.max(d.document.document.expected_size) as u64;
                            let row = adw::ActionRow::builder()
                                .title(&d.document.file_name)
                                .subtitle(glib::format_size(size))
                                .activatable(true)
                                .build();
                            row.set_title_lines(1);
                            let fid = d.document.document.id;
                            row.connect_activated(clone!(
                                #[weak]
                                obj,
                                #[weak]
                                session,
                                move |_| {
                                    haptics::trigger("button-pressed");
                                    utils::spawn(clone!(
                                        #[weak]
                                        obj,
                                        #[weak]
                                        session,
                                        async move {
                                            if let Ok(f) = session.download_file(fid).await {
                                                let gf = gtk::gio::File::for_path(&f.local.path);
                                                gtk::FileLauncher::new(Some(&gf)).launch(
                                                    Some(obj.upcast_ref::<gtk::Window>()),
                                                    gtk::gio::Cancellable::NONE,
                                                    |_| {},
                                                );
                                            }
                                        }
                                    ));
                                }
                            ));
                            list.append(&row);
                        }
                        tdlib::enums::MessageContent::MessageText(t) => {
                            let url = t
                                .link_preview
                                .as_ref()
                                .map(|lp| lp.url.clone())
                                .or_else(|| {
                                    t.text
                                        .text
                                        .split_whitespace()
                                        .find(|w| w.starts_with("http://") || w.starts_with("https://"))
                                        .map(String::from)
                                });
                            let row = adw::ActionRow::builder()
                                .title(t.text.text.replace('\n', " "))
                                .subtitle(url.as_deref().unwrap_or(""))
                                .activatable(url.is_some())
                                .build();
                            row.set_title_lines(1);
                            if let Some(u) = url {
                                row.connect_activated(clone!(
                                    #[weak]
                                    obj,
                                    move |_| {
                                        haptics::trigger("button-pressed");
                                        gtk::UriLauncher::new(&u).launch(
                                            Some(obj.upcast_ref::<gtk::Window>()),
                                            gtk::gio::Cancellable::NONE,
                                            |_| {},
                                        );
                                    }
                                ));
                            }
                            list.append(&row);
                        }
                        _ => {}
                    }
                }
            }
        ));
    }

    fn load_members(&self) {
        let Some(chat) = self.chat() else {
            return;
        };
        let session = chat.session_();
        let client_id = session.client_().id();
        let list = &*self.imp().shared_content_list;
        while let Some(child) = list.first_child() {
            list.remove(&child);
        }
        let loading = adw::ActionRow::builder()
            .title(gettext("Loading…"))
            .build();
        list.append(&loading);

        let chat_type = chat.chat_type();
        utils::spawn(clone!(
            #[weak(rename_to = obj)]
            self,
            #[weak]
            session,
            async move {
                let members: Vec<tdlib::types::ChatMember> = match chat_type {
                    model::ChatType::Supergroup(sg) => {
                        match tdlib::functions::get_supergroup_members(
                            sg.id(),
                            Some(tdlib::enums::SupergroupMembersFilter::Recent),
                            0,
                            30,
                            client_id,
                        )
                        .await
                        {
                            Ok(tdlib::enums::ChatMembers::ChatMembers(m)) => m.members,
                            _ => Vec::new(),
                        }
                    }
                    model::ChatType::BasicGroup(bg) => {
                        match tdlib::functions::get_basic_group_full_info(bg.id(), client_id).await
                        {
                            Ok(tdlib::enums::BasicGroupFullInfo::BasicGroupFullInfo(info)) => {
                                info.members.into_iter().take(30).collect()
                            }
                            _ => Vec::new(),
                        }
                    }
                    _ => Vec::new(),
                };
                let list = &*obj.imp().shared_content_list;
                while let Some(child) = list.first_child() {
                    list.remove(&child);
                }
                if members.is_empty() {
                    list.append(&adw::ActionRow::builder().title(gettext("Members hidden")).build());
                    return;
                }
                for m in members {
                    let (name, uid) = match m.member_id {
                        tdlib::enums::MessageSender::User(u) => {
                            let name = session
                                .try_chat(u.user_id)
                                .map(|c| c.title())
                                .unwrap_or_else(|| format!("User {}", u.user_id));
                            (name, Some(u.user_id))
                        }
                        tdlib::enums::MessageSender::Chat(c) => {
                            let name = session
                                .try_chat(c.chat_id)
                                .map(|ch| ch.title())
                                .unwrap_or_else(|| format!("Chat {}", c.chat_id));
                            (name, None)
                        }
                    };
                    let row = adw::ActionRow::builder()
                        .title(name)
                        .activatable(uid.is_some())
                        .build();
                    if let Some(uid) = uid {
                        if let Some(parent) = obj.transient_for() {
                            row.connect_activated(clone!(
                                #[weak]
                                obj,
                                #[weak]
                                parent,
                                move |_| {
                                    if let Some(sess_view) = parent
                                        .child()
                                        .and_then(|c| find_session_widget(&c))
                                    {
                                        sess_view.select_chat(uid);
                                    }
                                    obj.close();
                                }
                            ));
                        }
                    }
                    list.append(&row);
                }
            }
        ));
    }

    fn setup_user_info(&self, user: &model::User) {
        let imp = self.imp();

        // Online status or bot label
        if let tdlib::enums::UserType::Bot(_) = user.user_type().0 {
            imp.subtitle_label.set_text(Some(&gettext("bot")));
        } else {
            model::User::this_expression("status")
                .chain_closure::<String>(closure!(
                    |_: glib::Object, status: model::BoxedUserStatus| {
                        strings::user_status(&status.0)
                    }
                ))
                .bind(&*imp.subtitle_label, "text", Some(user));
        }

        // Phone number
        if !user.phone_number().is_empty() {
            let row = new_property_row(&gettext("Mobile"), &format!("+{}", &user.phone_number()));
            self.make_row_copyable(&row);
            imp.info_list.append(&row);
        }

        // Username
        if !user.username().is_empty() {
            let row = new_property_row(&gettext("Username"), &format!("@{}", &user.username()));
            self.make_row_copyable(&row);
            imp.info_list.append(&row);
        }

        // Start Secret Chat & Block/Unblock actions for private chats.
        if let Some(chat) = self.chat() {
            let is_self = chat.is_own_chat();
            let is_bot = matches!(user.user_type().0, tdlib::enums::UserType::Bot(_));
            let client_id = chat.session_().client_().id();
            let uid = user.id();
            if !is_self && !is_bot {
                let secret_row = adw::ActionRow::builder()
                    .title(gettext("Start Secret Chat"))
                    .activatable(true)
                    .build();
                secret_row.add_prefix(&gtk::Image::from_icon_name("system-lock-screen-symbolic"));
                secret_row.connect_activated(clone!(
                    #[weak(rename_to = obj)]
                    self,
                    move |_| {
                        haptics::trigger("button-pressed");
                        utils::spawn(clone!(
                            #[weak]
                            obj,
                            async move {
                                match tdlib::functions::create_new_secret_chat(uid, client_id).await
                                {
                                    Ok(tdlib::enums::Chat::Chat(sc)) => {
                                        if let Some(parent) = obj.transient_for() {
                                            if let Some(sv) =
                                                parent.child().and_then(|c| find_session_widget(&c))
                                            {
                                                sv.select_chat(sc.id);
                                            }
                                        }
                                        obj.close();
                                    }
                                    Err(e) => {
                                        obj.imp()
                                            .toast_overlay
                                            .add_toast(adw::Toast::new(&e.message));
                                    }
                                }
                            }
                        ));
                    }
                ));
                imp.info_list.append(&secret_row);
            }
            if !is_self {
                let is_blocked = chat.is_blocked();
                let block_row = adw::ActionRow::builder()
                    .title(if is_blocked {
                        gettext("Unblock User")
                    } else {
                        gettext("Block User")
                    })
                    .activatable(true)
                    .build();
                if !is_blocked {
                    block_row.add_css_class("error");
                }
                block_row.connect_activated(clone!(
                    #[weak(rename_to = obj)]
                    self,
                    #[weak]
                    chat,
                    move |r| {
                        haptics::trigger("button-pressed");
                        let currently_blocked = chat.is_blocked();
                        let next_list = if currently_blocked {
                            None
                        } else {
                            Some(tdlib::enums::BlockList::Main)
                        };
                        let r_weak = r.downgrade();
                        utils::spawn(clone!(
                            #[weak]
                            obj,
                            async move {
                                let sender = tdlib::enums::MessageSender::User(
                                    tdlib::types::MessageSenderUser { user_id: uid },
                                );
                                match tdlib::functions::set_message_sender_block_list(
                                    sender, next_list, client_id,
                                )
                                .await
                                {
                                    Ok(()) => {
                                        if let Some(row) = r_weak.upgrade() {
                                            row.set_title(&if currently_blocked {
                                                gettext("Block User")
                                            } else {
                                                gettext("Unblock User")
                                            });
                                        }
                                        obj.imp().toast_overlay.add_toast(adw::Toast::new(
                                            &if currently_blocked {
                                                gettext("User unblocked")
                                            } else {
                                                gettext("User blocked")
                                            },
                                        ));
                                    }
                                    Err(e) => {
                                        obj.imp()
                                            .toast_overlay
                                            .add_toast(adw::Toast::new(&e.message));
                                    }
                                }
                            }
                        ));
                    }
                ));
                imp.info_list.append(&block_row);
            }
        }

        self.update_info_list_visibility();
    }

    fn setup_basic_group_info(&self, basic_group: &model::BasicGroup) {
        let client_id = self.chat().unwrap().session_().client_().id();
        let basic_group_id = basic_group.id();
        let imp = self.imp();

        // Members number
        model::BasicGroup::this_expression("member-count")
            .chain_closure::<String>(closure!(|_: glib::Object, member_count: i32| {
                ngettext_f(
                    "{num} member",
                    "{num} members",
                    member_count as u32,
                    &[("num", &member_count.to_string())],
                )
            }))
            .bind(&*imp.subtitle_label, "text", Some(basic_group));

        self.update_info_list_visibility();

        // Full info
        utils::spawn(clone!(
            #[weak(rename_to = obj)]
            self,
            async move {
                let result =
                    tdlib::functions::get_basic_group_full_info(basic_group_id, client_id).await;
                match result {
                    Ok(tdlib::enums::BasicGroupFullInfo::BasicGroupFullInfo(full_info)) => {
                        obj.setup_basic_group_full_info(full_info);
                    }
                    Err(e) => {
                        log::warn!("Failed to get basic group full info: {e:?}");
                    }
                }
            }
        ));
    }

    fn setup_basic_group_full_info(&self, basic_group_full_info: tdlib::types::BasicGroupFullInfo) {
        let imp = self.imp();

        // Description
        if !basic_group_full_info.description.is_empty() {
            let row = new_property_row(&gettext("Description"), &basic_group_full_info.description);
            self.make_row_copyable(&row);
            imp.info_list.append(&row);
        }

        self.update_info_list_visibility();
    }

    fn setup_supergroup_info(&self, supergroup: &model::Supergroup) {
        let client_id = self.chat().unwrap().session_().client_().id();
        let supergroup_id = supergroup.id();
        let imp = self.imp();

        // Members number
        model::Supergroup::this_expression("member-count")
            .chain_closure::<String>(closure!(|_: glib::Object, member_count: i32| {
                ngettext_f(
                    "{num} member",
                    "{num} members",
                    member_count as u32,
                    &[("num", &member_count.to_string())],
                )
            }))
            .bind(&*imp.subtitle_label, "text", Some(supergroup));

        // Link
        if !supergroup.username().is_empty() {
            let row = new_property_row(
                &gettext("Link"),
                &format!("https://t.me/{}", &supergroup.username()),
            );
            self.make_row_copyable(&row);
            imp.info_list.append(&row);
        }

        self.update_info_list_visibility();

        // Full info
        utils::spawn(clone!(
            #[weak(rename_to = obj)]
            self,
            async move {
                let result =
                    tdlib::functions::get_supergroup_full_info(supergroup_id, client_id).await;
                match result {
                    Ok(tdlib::enums::SupergroupFullInfo::SupergroupFullInfo(full_info)) => {
                        obj.setup_supergroup_full_info(full_info);
                    }
                    Err(e) => {
                        log::warn!("Failed to get supergroup full info: {e:?}");
                    }
                }
            }
        ));
    }

    fn setup_supergroup_full_info(&self, supergroup_full_info: tdlib::types::SupergroupFullInfo) {
        let imp = self.imp();

        // Description
        if !supergroup_full_info.description.is_empty() {
            let row = new_property_row(&gettext("Description"), &supergroup_full_info.description);
            self.make_row_copyable(&row);
            imp.info_list.append(&row);
        }

        self.update_info_list_visibility();
    }

    fn update_info_list_visibility(&self) {
        let info_list = &self.imp().info_list;
        info_list.set_visible(info_list.first_child().is_some());
    }

    fn make_row_copyable(&self, action_row: &adw::ActionRow) {
        action_row.set_activatable(true);
        action_row.connect_activated(clone!(
            #[weak(rename_to = obj)]
            self,
            move |action_row| {
                let text = action_row
                    .subtitle()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| action_row.title());
                action_row.clipboard().set_text(&text);
                haptics::trigger("button-pressed");

                let toast = adw::Toast::new(&gettext("Copied to clipboard"));
                obj.imp().toast_overlay.add_toast(toast);
            }
        ));
    }

    pub(crate) fn chat(&self) -> Option<&model::Chat> {
        self.imp().chat.get()
    }
}

fn new_property_row(title: &str, subtitle: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(title)
        .subtitle(subtitle)
        .build();
    row.add_css_class("property");
    row
}

fn find_session_widget(widget: &gtk::Widget) -> Option<crate::ui::Session> {
    if let Some(s) = widget.downcast_ref::<crate::ui::Session>() {
        return Some(s.clone());
    }
    let mut child = widget.first_child();
    while let Some(c) = child {
        if let Some(s) = find_session_widget(&c) {
            return Some(s);
        }
        child = c.next_sibling();
    }
    None
}
