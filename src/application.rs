use std::cell::Cell;
use std::cell::OnceCell;
use std::cell::RefCell;

use adw::prelude::AdwDialogExt;
use adw::subclass::prelude::*;
use gettextrs::gettext;
use glib::clone;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;

use crate::config;
use crate::ui;

mod imp {
    use super::*;

    #[derive(Debug, Default)]
    pub(crate) struct Application {
        pub(super) window: OnceCell<glib::WeakRef<ui::Window>>,
        pub(super) bg_hold: RefCell<Option<gio::ApplicationHoldGuard>>,
        pub(super) tray: RefCell<Option<crate::tray::TrayService>>,
        pub(super) initial_bg_handled: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Application {
        const NAME: &'static str = "PaplApplication";
        type Type = super::Application;
        type ParentType = adw::Application;
    }

    impl ObjectImpl for Application {}

    impl ApplicationImpl for Application {
        fn activate(&self) {
            log::debug!("GtkApplication<Application>::activate");

            let obj = self.obj();

            if let Some(window) = self.window.get().and_then(|w| w.upgrade()) {
                window.set_visible(true);
                window.present();
                return;
            }

            let window = ui::Window::new(&obj);
            self.window
                .set(window.downgrade())
                .expect("Window already set.");

            obj.bind_appearance_settings();
            let tray = crate::tray::TrayService::start(&obj);
            self.tray.replace(tray);
            obj.setup_tray_unread_tracking(&window);

            let start_bg = crate::APPLICATION_OPTS
                .get()
                .is_some_and(|o| o.start_in_background);
            if start_bg && !self.initial_bg_handled.replace(true) {
                obj.set_background_hold(true);
                window.set_visible(false);
            } else {
                self.initial_bg_handled.set(true);
                window.present();
            }
        }

        fn startup(&self) {
            log::debug!("GtkApplication<Application>::startup");

            log::info!("Paper Plane Neo ({})", config::APP_ID);
            log::info!("Version: {} ({})", config::VERSION, config::PROFILE);
            log::info!("Datadir: {}", config::PKGDATADIR);

            self.parent_startup();

            let obj = self.obj();

            // Set icons for shell
            gtk::Window::set_default_icon_name(config::APP_ID);

            obj.setup_gactions();
            obj.setup_accels();
            obj.load_color_scheme();
        }
    }

    impl GtkApplicationImpl for Application {}
    impl AdwApplicationImpl for Application {}
}

glib::wrapper! {
    pub(crate) struct Application(ObjectSubclass<imp::Application>)
        @extends gio::Application, gtk::Application, adw::Application,
        @implements gio::ActionMap, gio::ActionGroup;
}

impl Default for Application {
    fn default() -> Self {
        Self::new()
    }
}

impl Application {
    pub(crate) fn new() -> Self {
        glib::Object::builder()
            .property("application-id", config::APP_ID)
            .property("resource-base-path", "/app/drey/paper-plane/")
            .build()
    }

    fn main_window(&self) -> ui::Window {
        self.imp().window.get().unwrap().upgrade().unwrap()
    }

    pub(crate) fn set_background_hold(&self, hold: bool) {
        let mut guard = self.imp().bg_hold.borrow_mut();
        if hold && guard.is_none() {
            *guard = Some(self.hold());
        } else if !hold {
            guard.take();
        }
    }

    pub(crate) fn toggle_window_visibility(&self) {
        let Some(window) = self.imp().window.get().and_then(|w| w.upgrade()) else {
            self.activate();
            return;
        };
        if window.is_visible() && window.is_active() {
            crate::audio_player::pause_active();
            self.set_background_hold(true);
            window.set_visible(false);
        } else {
            window.set_visible(true);
            window.present();
        }
    }

    pub(crate) fn update_tray_unread(&self, unread_chats: i32, unread_messages: i32) {
        if let Some(tray) = self.imp().tray.borrow().as_ref() {
            tray.update_unread(unread_chats, unread_messages);
        }
    }

    fn setup_tray_unread_tracking(&self, window: &ui::Window) {
        let cm = window.client_manager_view().client_manager().clone();
        let app_weak = self.downgrade();
        let recompute = {
            let cm = cm.clone();
            move || {
                let Some(app) = app_weak.upgrade() else {
                    return;
                };
                let mut total_chats = 0i32;
                let mut total_msgs = 0i32;
                for session in cm.sessions() {
                    let list = session.main_chat_list();
                    total_chats += list.unread_chat_count();
                    total_msgs += list.unread_message_count();
                }
                app.update_tray_unread(total_chats, total_msgs);
            }
        };

        let hooked = std::rc::Rc::new(std::cell::RefCell::new(std::collections::HashSet::<i32>::new()));
        let hook_session = {
            let hooked = hooked.clone();
            let recompute = recompute.clone();
            move |session: crate::model::ClientStateSession| {
                let cid = session.client_().id();
                if !hooked.borrow_mut().insert(cid) {
                    return;
                }
                let list = session.main_chat_list();
                let r1 = recompute.clone();
                list.connect_unread_chat_count_notify(move |_| r1());
                let r2 = recompute.clone();
                list.connect_unread_message_count_notify(move |_| r2());
                recompute();
            }
        };

        for session in cm.sessions() {
            hook_session(session);
        }
        cm.connect_client_logged_in(move |_, client| {
            if let Some(session) = client
                .state()
                .and_downcast::<crate::model::ClientStateSession>()
            {
                hook_session(session);
            }
        });
    }

    fn setup_gactions(&self) {
        // Quit
        let action_quit = gio::SimpleAction::new("quit", None);
        action_quit.connect_activate(clone!(
            #[weak(rename_to = app)]
            self,
            move |_, _| {
                app.imp().tray.take();
                app.set_background_hold(false);
                if let Some(window) = app.imp().window.get().and_then(|w| w.upgrade()) {
                    window.destroy();
                }
                app.quit();
            }
        ));
        self.add_action(&action_quit);

        // About
        let action_about = gio::SimpleAction::new("about", None);
        action_about.connect_activate(clone!(
            #[weak(rename_to = app)]
            self,
            move |_, _| {
                app.show_about_dialog();
            }
        ));
        self.add_action(&action_about);

        // Select chat
        let action_select_chat =
            gio::SimpleAction::new("select-chat", Some(glib::VariantTy::new("(ix)").unwrap()));
        action_select_chat.connect_activate(clone!(
            #[weak(rename_to = app)]
            self,
            move |_, data| {
                let (client_id, chat_id) = data.unwrap().get().unwrap();
                app.main_window().select_chat(client_id, chat_id);
            }
        ));
        self.add_action(&action_select_chat);

        // Mark chat as read (from notification action button)
        let action_mark_read = gio::SimpleAction::new(
            "mark-chat-read",
            Some(glib::VariantTy::new("(ix)").unwrap()),
        );
        action_mark_read.connect_activate(clone!(
            #[weak(rename_to = app)]
            self,
            move |_, data| {
                if let Some((client_id, chat_id)) = data.and_then(|d| d.get::<(i32, i64)>()) {
                    if let Some(session) = app
                        .main_window()
                        .client_manager_view()
                        .client_manager()
                        .session_by_client_id(client_id)
                    {
                        if let Some(chat) = session.try_chat(chat_id) {
                            crate::utils::spawn(async move {
                                if let Err(e) = chat.mark_as_read().await {
                                    log::warn!("Failed to mark chat as read: {e:?}");
                                }
                            });
                        }
                    }
                }
            }
        ));
        self.add_action(&action_mark_read);

        // New login on production server
        let action_new_login_production_server =
            gio::SimpleAction::new("new-login-production-server", None);
        action_new_login_production_server.connect_activate(clone!(
            #[weak(rename_to = app)]
            self,
            move |_, _| {
                app.main_window()
                    .client_manager_view()
                    .add_new_client(false);
            }
        ));
        self.add_action(&action_new_login_production_server);

        // New login on test server
        let action_new_login_test_server = gio::SimpleAction::new("new-login-test-server", None);
        action_new_login_test_server.connect_activate(clone!(
            #[weak(rename_to = app)]
            self,
            move |_, _| {
                app.main_window().client_manager_view().add_new_client(true);
            }
        ));
        self.add_action(&action_new_login_test_server);
    }

    // Sets up keyboard shortcuts
    fn setup_accels(&self) {
        self.set_accels_for_action("app.quit", &["<primary>q"]);
    }

    fn bind_appearance_settings(&self) {
        let window = self.main_window();
        let settings = gio::Settings::new(config::APP_ID);

        let apply = clone!(
            #[weak]
            window,
            move |s: &gio::Settings| {
                if s.boolean("oled-black") {
                    window.add_css_class("oled-black");
                } else {
                    window.remove_css_class("oled-black");
                }
                if s.boolean("compact-mode") {
                    window.add_css_class("compact-mobile");
                } else {
                    window.remove_css_class("compact-mobile");
                }
                window.remove_css_class("font-small");
                window.remove_css_class("font-large");
                match s.string("font-scale").as_str() {
                    "small" => window.add_css_class("font-small"),
                    "large" => window.add_css_class("font-large"),
                    _ => {}
                }
            }
        );

        apply(&settings);
        settings.connect_changed(None, move |s, key| {
            if matches!(key, "oled-black" | "compact-mode" | "font-scale") {
                apply(s);
            }
        });
    }

    fn load_color_scheme(&self) {
        let style_manager = adw::StyleManager::default();
        let settings = gio::Settings::new(config::APP_ID);
        match settings.string("color-scheme").as_ref() {
            "light" => style_manager.set_color_scheme(adw::ColorScheme::ForceLight),
            "dark" => style_manager.set_color_scheme(adw::ColorScheme::ForceDark),
            _ => style_manager.set_color_scheme(adw::ColorScheme::PreferLight),
        }
    }

    fn show_about_dialog(&self) {
        let about = adw::AboutDialog::builder()
            .application_name("Paper Plane Neo")
            .application_icon(config::APP_ID)
            .version(config::VERSION)
            .website("https://github.com/TaZ1kS/paper-plane-neo")
            .issue_url("https://github.com/TaZ1kS/paper-plane-neo/issues")
            .support_url("https://github.com/TaZ1kS/paper-plane-neo/issues")
            .developer_name(gettext("TaZ1kS & Paper Plane contributors"))
            .copyright("© 2021–2026 Marco Melorio, TaZ1kS")
            .license_type(gtk::License::Gpl30)
            .developers([
                "TaZ1kS https://github.com/TaZ1kS",
                "Karol Lademan https://github.com/karl0d",
                "Marco Melorio (orig. author) https://github.com/melix99",
                "Marcus Behrendt https://github.com/marhkb",
                "Yuri Izmer https://github.com/yuraiz",
            ])
            .designers([
                "Marco Melorio https://github.com/melix99",
                "Yuri Izmer https://github.com/yuraiz",
            ])
            .artists([
                "Mateus Santos https://github.com/swyknox",
                "noëlle https://github.com/jannuary",
            ])
            .build();

        about.add_acknowledgement_section(
            Some(&gettext("Sponsors")),
            &["Alisson Lauffer", "Jordan Maris"],
        );
        about.add_legal_section(
            "Maps",
            Some(&gettext(
                "<span size=\"small\">Map data by \
                <a href=\"https://www.openstreetmap.org\">OpenStreetMap</a> \
                and contributors</span>",
            )),
            gtk::License::Custom,
            Some(&gettext(
                "OpenStreetMap® is open data, licensed under the \
                <a href=\"https://opendatacommons.org/licenses/odbl\">\
                Open Data Commons Open Database License </a> (ODbL) by the \
                <a href=\"https://osmfoundation.org\">OpenStreetMap Foundation</a> (OSMF).",
            )),
        );

        about.present(Some(&self.main_window()));
    }
}
