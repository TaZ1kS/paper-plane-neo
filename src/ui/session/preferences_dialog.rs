use std::cell::OnceCell;
use std::sync::OnceLock;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::gettext;
use glib::clone;
use gtk::gio;
use gtk::glib;
use gtk::CompositeTemplate;

use crate::config;
use crate::strings;
use crate::ui;
use crate::utils;

const FONT_SCALES: &[&str] = &["small", "normal", "large"];
const QUICK_EMOJIS: &[&str] = &["❤️", "👍", "🔥", "😂", "😮", "😢", "🙏"];

mod imp {
    use super::*;

    #[derive(Debug, Default, CompositeTemplate)]
    #[template(resource = "/app/drey/paper-plane/ui/session/preferences_dialog.ui")]
    pub(crate) struct PreferencesDialog {
        pub(super) session: OnceCell<ui::Session>,
        #[template_child]
        pub(super) account_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub(super) follow_system_colors_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub(super) dark_theme_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub(super) oled_black_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub(super) font_scale_row: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub(super) compact_mode_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub(super) animated_background_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub(super) haptics_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub(super) swipe_to_reply_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub(super) swipe_to_back_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub(super) swipe_chat_actions_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub(super) double_tap_react_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub(super) quick_reaction_row: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub(super) autoplay_gifs_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub(super) auto_download_photos_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub(super) auto_download_videos_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub(super) send_by_enter_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub(super) app_pin_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub(super) notify_private_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub(super) notify_group_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub(super) notify_channel_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub(super) background_mode_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub(super) autostart_row: TemplateChild<adw::SwitchRow>,
        #[template_child]
        pub(super) cache_size_label: TemplateChild<gtk::Label>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for PreferencesDialog {
        const NAME: &'static str = "PaplPreferencesDialog";
        type Type = super::PreferencesDialog;
        type ParentType = adw::PreferencesDialog;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
            klass.bind_template_instance_callbacks();

            klass.install_action_async(
                "preferences.clear-cache",
                None,
                |widget, _, _| async move {
                    widget.clear_cache().await;
                },
            );
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for PreferencesDialog {
        fn properties() -> &'static [glib::ParamSpec] {
            static PROPERTIES: OnceLock<Vec<glib::ParamSpec>> = OnceLock::new();
            PROPERTIES.get_or_init(|| {
                vec![glib::ParamSpecObject::builder::<ui::Session>("session")
                    .construct_only()
                    .build()]
            })
        }

        fn set_property(&self, _id: usize, value: &glib::Value, pspec: &glib::ParamSpec) {
            match pspec.name() {
                "session" => self.session.set(value.get().unwrap()).unwrap(),
                _ => unimplemented!(),
            }
        }

        fn property(&self, _id: usize, pspec: &glib::ParamSpec) -> glib::Value {
            let obj = self.obj();

            match pspec.name() {
                "session" => obj.session().to_value(),
                _ => unimplemented!(),
            }
        }

        fn constructed(&self) {
            self.parent_constructed();

            let obj = self.obj();

            let style_manager = adw::StyleManager::default();
            if style_manager.system_supports_color_schemes() {
                let settings = gio::Settings::new(config::APP_ID);
                let follow_system_colors = settings.string("color-scheme") == "default";
                self.follow_system_colors_row
                    .set_active(follow_system_colors);
            } else {
                self.follow_system_colors_row.set_sensitive(false);
            }

            obj.setup_bindings();

            utils::spawn(clone!(
                #[weak]
                obj,
                async move {
                    obj.calculate_cache_size().await;
                }
            ));
        }
    }

    impl WidgetImpl for PreferencesDialog {}
    impl AdwDialogImpl for PreferencesDialog {}
    impl PreferencesDialogImpl for PreferencesDialog {}
}

glib::wrapper! {
    pub(crate) struct PreferencesDialog(ObjectSubclass<imp::PreferencesDialog>)
        @extends gtk::Widget, adw::Dialog, adw::PreferencesDialog;
}

impl From<&ui::Session> for PreferencesDialog {
    fn from(session: &ui::Session) -> Self {
        glib::Object::builder().property("session", session).build()
    }
}

#[gtk::template_callbacks]
impl PreferencesDialog {
    #[template_callback]
    fn on_edit_profile_activated(&self) {
        let Some(model) = self.session().model() else {
            return;
        };
        let Some(me) = model.me() else {
            return;
        };
        let client_id = model.client_().id();
        let my_id = me.id();

        let dialog = adw::Dialog::builder()
            .title(gettext("Edit Profile"))
            .content_width(340)
            .content_height(340)
            .build();

        let tv = adw::ToolbarView::new();
        let header = adw::HeaderBar::new();
        let save_btn = gtk::Button::builder().label(gettext("Save")).build();
        save_btn.add_css_class("suggested-action");
        header.pack_end(&save_btn);
        tv.add_top_bar(&header);

        let group = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .margin_top(16)
            .margin_bottom(16)
            .margin_start(16)
            .margin_end(16)
            .build();
        group.add_css_class("boxed-list");

        let first_row = adw::EntryRow::builder()
            .title(gettext("First Name"))
            .text(me.first_name())
            .build();
        let last_row = adw::EntryRow::builder()
            .title(gettext("Last Name"))
            .text(me.last_name())
            .build();
        let bio_row = adw::EntryRow::builder()
            .title(gettext("Bio"))
            .text("")
            .build();
        group.append(&first_row);
        group.append(&last_row);
        group.append(&bio_row);
        tv.set_content(Some(&group));
        dialog.set_child(Some(&tv));

        utils::spawn(clone!(
            #[weak]
            bio_row,
            async move {
                if let Ok(tdlib::enums::UserFullInfo::UserFullInfo(info)) =
                    tdlib::functions::get_user_full_info(my_id, client_id).await
                {
                    if let Some(bio) = info.bio {
                        bio_row.set_text(&bio.text);
                    }
                }
            }
        ));

        save_btn.connect_clicked(clone!(
            #[weak(rename_to = prefs)]
            self,
            #[weak]
            dialog,
            #[weak]
            first_row,
            #[weak]
            last_row,
            #[weak]
            bio_row,
            move |btn| {
                let first = first_row.text().trim().to_string();
                let last = last_row.text().trim().to_string();
                let bio = bio_row.text().trim().to_string();
                if first.is_empty() {
                    prefs.add_toast(adw::Toast::new(&gettext("First name cannot be empty")));
                    return;
                }
                btn.set_sensitive(false);
                let btn_weak = btn.downgrade();
                utils::spawn(clone!(
                    #[weak]
                    prefs,
                    #[weak]
                    dialog,
                    async move {
                        let name_res =
                            tdlib::functions::set_name(first.clone(), last.clone(), client_id)
                                .await;
                        let bio_res = tdlib::functions::set_bio(bio, client_id).await;
                        if let Some(b) = btn_weak.upgrade() {
                            b.set_sensitive(true);
                        }
                        match (name_res, bio_res) {
                            (Ok(()), Ok(())) => {
                                crate::haptics::trigger("button-pressed");
                                let full_name = if last.is_empty() {
                                    first
                                } else {
                                    format!("{first} {last}")
                                };
                                prefs.imp().account_row.set_title(&full_name);
                                prefs.add_toast(adw::Toast::new(&gettext("Profile updated")));
                                dialog.close();
                            }
                            (Err(e), _) | (_, Err(e)) => {
                                prefs.add_toast(adw::Toast::new(&e.message));
                            }
                        }
                    }
                ));
            }
        ));

        dialog.present(Some(self));
    }

    #[template_callback]
    fn on_app_pin_activated(&self) {
        let settings = gio::Settings::new(config::APP_ID);
        let has_pin = !settings.string("app-pin-hash").is_empty();

        let dialog = adw::Dialog::builder()
            .title(gettext("App PIN Lock"))
            .content_width(320)
            .content_height(260)
            .build();
        let tv = adw::ToolbarView::new();
        tv.add_top_bar(&adw::HeaderBar::new());

        let vbox = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(16)
            .margin_bottom(16)
            .margin_start(16)
            .margin_end(16)
            .build();

        let entry = gtk::PasswordEntry::builder()
            .show_peek_icon(true)
            .placeholder_text(gettext("Enter 4–8 digit PIN"))
            .build();

        let save_btn = gtk::Button::builder()
            .label(if has_pin {
                gettext("Change PIN")
            } else {
                gettext("Enable PIN")
            })
            .build();
        save_btn.add_css_class("suggested-action");
        save_btn.add_css_class("pill");
        save_btn.connect_clicked(clone!(
            #[weak(rename_to = prefs)]
            self,
            #[weak]
            dialog,
            #[weak]
            entry,
            move |_| {
                let pin = entry.text().trim().to_string();
                if pin.len() < 4 || pin.len() > 8 || !pin.chars().all(|c| c.is_ascii_digit()) {
                    prefs.add_toast(adw::Toast::new(&gettext("PIN must be 4–8 digits")));
                    return;
                }
                if let Some(mut hasher) = glib::Checksum::new(glib::ChecksumType::Sha256) {
                    hasher.update(format!("ppn:{pin}").as_bytes());
                    if let Some(hash) = hasher.string() {
                        let s = gio::Settings::new(config::APP_ID);
                        let _ = s.set_string("app-pin-hash", &hash);
                        prefs.imp().app_pin_row.set_subtitle(&gettext("Enabled"));
                        crate::haptics::trigger("button-pressed");
                        prefs.add_toast(adw::Toast::new(&gettext("App PIN updated")));
                        dialog.close();
                    }
                }
            }
        ));

        vbox.append(&entry);
        vbox.append(&save_btn);

        if has_pin {
            let disable_btn = gtk::Button::builder()
                .label(gettext("Remove PIN"))
                .build();
            disable_btn.add_css_class("destructive-action");
            disable_btn.add_css_class("pill");
            disable_btn.connect_clicked(clone!(
                #[weak(rename_to = prefs)]
                self,
                #[weak]
                dialog,
                move |_| {
                    let s = gio::Settings::new(config::APP_ID);
                    let _ = s.set_string("app-pin-hash", "");
                    prefs.imp().app_pin_row.set_subtitle(&gettext("Disabled"));
                    crate::haptics::trigger("button-pressed");
                    prefs.add_toast(adw::Toast::new(&gettext("App PIN removed")));
                    dialog.close();
                }
            ));
            vbox.append(&disable_btn);
        }

        tv.set_content(Some(&vbox));
        dialog.set_child(Some(&tv));
        dialog.present(Some(self));
    }

    #[template_callback]
    fn on_active_sessions_activated(&self) {
        let Some(model) = self.session().model() else {
            return;
        };
        let client_id = model.client_().id();

        let dialog = adw::Dialog::builder()
            .title(gettext("Active Sessions"))
            .content_width(360)
            .content_height(460)
            .build();

        let toolbar_view = adw::ToolbarView::new();
        toolbar_view.add_top_bar(&adw::HeaderBar::new());

        let scrolled = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        let outer = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();
        let list_box = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .build();
        list_box.add_css_class("boxed-list");
        let term_all_btn = gtk::Button::builder()
            .label(gettext("Terminate All Other Sessions"))
            .halign(gtk::Align::Center)
            .visible(false)
            .build();
        term_all_btn.add_css_class("destructive-action");
        term_all_btn.add_css_class("pill");
        outer.append(&list_box);
        outer.append(&term_all_btn);
        scrolled.set_child(Some(&outer));
        toolbar_view.set_content(Some(&scrolled));
        dialog.set_child(Some(&toolbar_view));

        let loading = adw::ActionRow::builder()
            .title(gettext("Loading sessions…"))
            .build();
        list_box.append(&loading);

        term_all_btn.connect_clicked(clone!(
            #[weak(rename_to = prefs)]
            self,
            #[weak]
            dialog,
            move |_| {
                let alert = adw::AlertDialog::builder()
                    .heading(gettext("Terminate Other Sessions?"))
                    .body(gettext("This will sign out all other devices."))
                    .build();
                alert.add_responses(&[("cancel", &gettext("Cancel")), ("ok", &gettext("Terminate"))]);
                alert.set_response_appearance("ok", adw::ResponseAppearance::Destructive);
                alert.set_default_response(Some("cancel"));
                alert.choose(
                    &dialog,
                    gio::Cancellable::NONE,
                    clone!(
                        #[weak]
                        prefs,
                        #[weak]
                        dialog,
                        move |resp| {
                            if resp == "ok" {
                                utils::spawn(clone!(
                                    #[weak]
                                    prefs,
                                    #[weak]
                                    dialog,
                                    async move {
                                        match tdlib::functions::terminate_all_other_sessions(client_id).await {
                                            Ok(()) => {
                                                crate::haptics::trigger("button-pressed");
                                                prefs.add_toast(adw::Toast::new(&gettext("Other sessions terminated")));
                                                dialog.close();
                                            }
                                            Err(e) => {
                                                prefs.add_toast(adw::Toast::new(&e.message));
                                            }
                                        }
                                    }
                                ));
                            }
                        }
                    ),
                );
            }
        ));

        utils::spawn(clone!(
            #[weak(rename_to = prefs)]
            self,
            #[weak]
            list_box,
            #[weak]
            term_all_btn,
            async move {
                let res = tdlib::functions::get_active_sessions(client_id).await;
                while let Some(child) = list_box.first_child() {
                    list_box.remove(&child);
                }
                match res {
                    Ok(tdlib::enums::Sessions::Sessions(data)) => {
                        let has_others = data.sessions.iter().any(|s| !s.is_current);
                        term_all_btn.set_visible(has_others);
                        for sess in data.sessions {
                            let is_current = sess.is_current;
                            let session_id = sess.id;
                            let title = if is_current {
                                format!("{} ({})", sess.device_model, gettext("Current"))
                            } else {
                                sess.device_model
                            };
                            let subtitle = format!(
                                "{} {} · {} · {}",
                                sess.application_name,
                                sess.application_version,
                                sess.platform,
                                sess.location
                            );
                            let row = adw::ActionRow::builder()
                                .title(title)
                                .subtitle(subtitle)
                                .build();
                            row.set_subtitle_lines(2);
                            if !is_current {
                                let term_btn = gtk::Button::builder()
                                    .icon_name("user-trash-symbolic")
                                    .tooltip_text(gettext("Terminate session"))
                                    .valign(gtk::Align::Center)
                                    .build();
                                term_btn.add_css_class("flat");
                                term_btn.add_css_class("circular");
                                term_btn.add_css_class("destructive-action");
                                term_btn.connect_clicked(clone!(
                                    #[weak]
                                    prefs,
                                    #[weak]
                                    list_box,
                                    #[weak]
                                    row,
                                    move |b| {
                                        b.set_sensitive(false);
                                        utils::spawn(clone!(
                                            #[weak]
                                            prefs,
                                            #[weak]
                                            list_box,
                                            #[weak]
                                            row,
                                            async move {
                                                match tdlib::functions::terminate_session(session_id, client_id).await {
                                                    Ok(()) => {
                                                        crate::haptics::trigger("button-pressed");
                                                        list_box.remove(&row);
                                                        prefs.add_toast(adw::Toast::new(&gettext("Session terminated")));
                                                    }
                                                    Err(e) => {
                                                        prefs.add_toast(adw::Toast::new(&e.message));
                                                    }
                                                }
                                            }
                                        ));
                                    }
                                ));
                                row.add_suffix(&term_btn);
                            }
                            list_box.append(&row);
                        }
                    }
                    Err(e) => {
                        let row = adw::ActionRow::builder()
                            .title(gettext("Failed to load sessions"))
                            .subtitle(e.message)
                            .build();
                        list_box.append(&row);
                    }
                }
            }
        ));

        dialog.present(Some(self));
    }

    fn setup_bindings(&self) {
        let imp = self.imp();
        let settings = gio::Settings::new(config::APP_ID);

        // Account summary row
        if let Some(model) = self.session().model() {
            if let Some(me) = model.me() {
                let name = strings::user_display_name(&me, true);
                imp.account_row.set_title(&name);
                let phone = me.phone_number();
                let subtitle = if !phone.is_empty() {
                    format!("+{}", phone)
                } else {
                    gettext("Signed in")
                };
                imp.account_row.set_subtitle(&subtitle);
            }
        }

        // Theme switches
        imp.follow_system_colors_row
            .connect_active_notify(|row| {
                let style_manager = adw::StyleManager::default();
                let settings = gio::Settings::new(config::APP_ID);
                if row.is_active() {
                    style_manager.set_color_scheme(adw::ColorScheme::PreferLight);
                    let _ = settings.set_string("color-scheme", "default");
                } else {
                    style_manager.set_color_scheme(adw::ColorScheme::ForceLight);
                    let _ = settings.set_string("color-scheme", "light");
                }
            });

        let follow_row = &*imp.follow_system_colors_row;
        imp.dark_theme_row.connect_active_notify(clone!(
            #[weak]
            follow_row,
            move |row| {
                if !follow_row.is_active() {
                    let style_manager = adw::StyleManager::default();
                    let settings = gio::Settings::new(config::APP_ID);
                    if row.is_active() {
                        style_manager.set_color_scheme(adw::ColorScheme::ForceDark);
                        let _ = settings.set_string("color-scheme", "dark");
                    } else {
                        style_manager.set_color_scheme(adw::ColorScheme::ForceLight);
                        let _ = settings.set_string("color-scheme", "light");
                    }
                }
            }
        ));

        imp.follow_system_colors_row
            .bind_property("active", &*imp.dark_theme_row, "sensitive")
            .flags(glib::BindingFlags::SYNC_CREATE | glib::BindingFlags::INVERT_BOOLEAN)
            .build();

        let style_manager = adw::StyleManager::default();
        style_manager
            .bind_property("dark", &*imp.dark_theme_row, "active")
            .flags(glib::BindingFlags::SYNC_CREATE)
            .build();

        // Direct GSettings boolean bindings
        for (key, row) in [
            ("oled-black", &*imp.oled_black_row),
            ("compact-mode", &*imp.compact_mode_row),
            ("animated-background", &*imp.animated_background_row),
            ("haptics-enabled", &*imp.haptics_row),
            ("swipe-to-reply", &*imp.swipe_to_reply_row),
            ("swipe-to-back", &*imp.swipe_to_back_row),
            ("swipe-chat-actions", &*imp.swipe_chat_actions_row),
            ("double-tap-react", &*imp.double_tap_react_row),
            ("autoplay-gifs", &*imp.autoplay_gifs_row),
            ("auto-download-photos", &*imp.auto_download_photos_row),
            ("auto-download-videos", &*imp.auto_download_videos_row),
            ("send-by-enter", &*imp.send_by_enter_row),
            ("background-mode", &*imp.background_mode_row),
            ("autostart-in-background", &*imp.autostart_row),
        ] {
            settings.bind(key, row, "active").build();
        }
        imp.autostart_row.connect_active_notify(|row| {
            sync_autostart_desktop_file(row.is_active());
        });
        imp.background_mode_row.connect_active_notify(|row| {
            if !row.is_active() {
                if let Some(app) = row
                    .root()
                    .and_downcast::<gtk::Window>()
                    .and_then(|w| w.application())
                    .and_downcast::<crate::Application>()
                {
                    app.set_background_hold(false);
                }
            }
        });
        let pin_status = if settings.string("app-pin-hash").is_empty() {
            gettext("Disabled")
        } else {
            gettext("Enabled")
        };
        imp.app_pin_row.set_subtitle(&pin_status);

        // Font scale combo
        let current_scale = settings.string("font-scale");
        let scale_idx = FONT_SCALES
            .iter()
            .position(|&s| s == current_scale.as_str())
            .unwrap_or(1) as u32;
        imp.font_scale_row.set_selected(scale_idx);
        imp.font_scale_row.connect_selected_notify(|row| {
            let idx = row.selected() as usize;
            if let Some(&val) = FONT_SCALES.get(idx) {
                let settings = gio::Settings::new(config::APP_ID);
                let _ = settings.set_string("font-scale", val);
            }
        });

        // Quick reaction emoji combo
        let current_emoji = settings.string("quick-reaction-emoji");
        let emoji_idx = QUICK_EMOJIS
            .iter()
            .position(|&e| e == current_emoji.as_str())
            .unwrap_or(0) as u32;
        imp.quick_reaction_row.set_selected(emoji_idx);
        imp.quick_reaction_row.connect_selected_notify(|row| {
            let idx = row.selected() as usize;
            if let Some(&val) = QUICK_EMOJIS.get(idx) {
                let settings = gio::Settings::new(config::APP_ID);
                let _ = settings.set_string("quick-reaction-emoji", val);
            }
        });

        // Scope notification toggles
        if let Some(model) = self.session().model() {
            let client_id = model.client_().id();
            let priv_unmuted = model.private_chats_notification_settings().0.mute_for == 0;
            let grp_unmuted = model.group_chats_notification_settings().0.mute_for == 0;
            let ch_unmuted = model.channel_chats_notification_settings().0.mute_for == 0;

            imp.notify_private_row.set_active(priv_unmuted);
            imp.notify_group_row.set_active(grp_unmuted);
            imp.notify_channel_row.set_active(ch_unmuted);

            for (row, scope, base_settings) in [
                (
                    &*imp.notify_private_row,
                    tdlib::enums::NotificationSettingsScope::PrivateChats,
                    model.private_chats_notification_settings().0,
                ),
                (
                    &*imp.notify_group_row,
                    tdlib::enums::NotificationSettingsScope::GroupChats,
                    model.group_chats_notification_settings().0,
                ),
                (
                    &*imp.notify_channel_row,
                    tdlib::enums::NotificationSettingsScope::ChannelChats,
                    model.channel_chats_notification_settings().0,
                ),
            ] {
                row.connect_active_notify(move |r| {
                    let mut s = base_settings.clone();
                    s.mute_for = if r.is_active() { 0 } else { i32::MAX / 2 };
                    let scope = scope.clone();
                    utils::spawn(async move {
                        if let Err(e) = tdlib::functions::set_scope_notification_settings(
                            scope, s, client_id,
                        )
                        .await
                        {
                            log::warn!("Failed to update notification settings: {:?}", e);
                        }
                    });
                });
            }
        }
    }

    async fn calculate_cache_size(&self) {
        let client_id = self.session().model().unwrap().client_().id();
        match tdlib::functions::get_storage_statistics(0, client_id).await {
            Ok(tdlib::enums::StorageStatistics::StorageStatistics(data)) => {
                let size = glib::format_size(data.size as u64);
                self.imp()
                    .cache_size_label
                    .set_label(&format!("{} ({} files)", size, data.count));
            }
            Err(e) => {
                log::warn!("Error getting the storage statistics: {e:?}");
            }
        }
    }

    async fn clear_cache(&self) {
        let client_id = self.session().model().unwrap().client_().id();
        match tdlib::functions::optimize_storage(
            0,
            0,
            0,
            0,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            false,
            0,
            client_id,
        )
        .await
        {
            Ok(tdlib::enums::StorageStatistics::StorageStatistics(data)) => {
                let size = glib::format_size(data.size as u64);
                self.imp()
                    .cache_size_label
                    .set_label(&format!("{} ({} files)", size, data.count));

                self.add_toast(adw::Toast::new(&gettext("Cache cleared")));
            }
            Err(e) => {
                log::warn!("Error optimizing the storage: {e:?}");
            }
        }
    }

    pub(crate) fn session(&self) -> &ui::Session {
        self.imp().session.get().unwrap()
    }
}

fn sync_autostart_desktop_file(enabled: bool) {
    let autostart_dir = glib::user_config_dir().join("autostart");
    let desktop_path = autostart_dir.join(format!("{}.desktop", config::APP_ID));
    if enabled {
        if let Err(e) = std::fs::create_dir_all(&autostart_dir) {
            log::warn!("Failed to create autostart directory: {e}");
            return;
        }
        let content = format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Name=Paper Plane Neo\n\
             Comment=Modern mobile- and touchscreen-first Telegram client\n\
             Exec=paper-plane-neo --background\n\
             Icon={}\n\
             Terminal=false\n\
             X-GNOME-Autostart-enabled=true\n\
             X-Purism-FormFactor=Workstation;Mobile;\n",
            config::APP_ID
        );
        if let Err(e) = std::fs::write(&desktop_path, content) {
            log::warn!("Failed to write autostart file: {e}");
        }
    } else if desktop_path.exists() {
        if let Err(e) = std::fs::remove_file(&desktop_path) {
            log::warn!("Failed to remove autostart file: {e}");
        }
    }
}
