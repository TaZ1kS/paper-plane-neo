use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::gettext;
use glib::clone;
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::CompositeTemplate;

use crate::config;
use crate::model;
use crate::strings;
use crate::types::ChatId;
use crate::types::ClientId;
use crate::ui;
use crate::utils;
use crate::Application;

mod imp {
    use super::*;

    #[derive(Debug, Default, CompositeTemplate)]
    #[template(resource = "/app/drey/paper-plane/ui/window.ui")]
    pub(crate) struct Window {
        pub(super) settings: utils::PaperPlaneSettings,
        #[template_child]
        pub(super) client_manager_view: TemplateChild<ui::ClientManagerView>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Window {
        const NAME: &'static str = "PaplWindow";
        type Type = super::Window;
        type ParentType = adw::ApplicationWindow;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
            klass.bind_template_callbacks();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for Window {
        fn constructed(&self) {
            self.parent_constructed();

            let obj = &*self.obj();

            obj.client_manager_view()
                .client_manager()
                .connect_update_notification_group(clone!(
                    #[weak]
                    obj,
                    move |_, notification_group, session| {
                        obj.handle_notifications(notification_group, session);
                    }
                ));

            // Devel profile
            if config::PROFILE == "Devel" {
                obj.add_css_class("devel");
            }

            // Load latest window state
            obj.load_window_size();

            // Present local PIN lock screen if configured.
            let pin_hash = gio::Settings::new(config::APP_ID)
                .string("app-pin-hash")
                .to_string();
            if !pin_hash.is_empty() {
                let obj_clone = obj.clone();
                glib::idle_add_local_once(move || {
                    obj_clone.show_pin_lock_dialog(pin_hash);
                });
            }
        }
    }

    impl WidgetImpl for Window {}

    impl WindowImpl for Window {
        // Save window state on delete event
        fn close_request(&self) -> glib::Propagation {
            if let Err(err) = self.obj().save_window_size() {
                log::warn!("Failed to save window state, {}", &err);
            }

            if utils::app_settings().boolean("background-mode") {
                crate::audio_player::pause_active();
                if let Some(app) = self.obj().application().and_downcast::<Application>() {
                    app.set_background_hold(true);
                }
                self.obj().set_visible(false);
                return glib::Propagation::Stop;
            }

            // Pass close request on to the parent
            self.parent_close_request()
        }
    }

    impl ApplicationWindowImpl for Window {}
    impl AdwApplicationWindowImpl for Window {}

    #[gtk::template_callbacks]
    impl Window {
        #[template_callback]
        fn on_key_pressed(
            &self,
            key: gdk::Key,
            _: u32,
            modifier: gdk::ModifierType,
            _: &gtk::EventControllerKey,
        ) -> glib::Propagation {
            if key == gdk::Key::w && modifier == gdk::ModifierType::CONTROL_MASK {
                self.obj().close();
            }

            glib::Propagation::Proceed
        }

        #[template_callback]
        fn on_notify_is_active(&self) {
            self.obj().client_manager_view().set_active_client_online();
        }
    }
}

glib::wrapper! {
    pub(crate) struct Window(ObjectSubclass<imp::Window>)
        @extends gtk::Widget, gtk::Window, gtk::ApplicationWindow, adw::ApplicationWindow;
}

impl Window {
    pub(crate) fn new(app: &Application) -> Self {
        glib::Object::builder().property("application", app).build()
    }

    pub(crate) fn select_chat(&self, client_id: ClientId, chat_id: ChatId) {
        self.client_manager_view().select_chat(client_id, chat_id);
    }

    pub(crate) fn client_manager_view(&self) -> &ui::ClientManagerView {
        &self.imp().client_manager_view
    }

    fn handle_notifications(
        &self,
        notification_group: model::BoxedUpdateNotificationGroup,
        session: &model::ClientStateSession,
    ) {
        let app = self.application().unwrap();

        let chat = session.chat(notification_group.0.chat_id);

        for notification in notification_group.0.added_notifications {
            let notification_id = notification.id;

            let notification = match notification.r#type {
                tdlib::enums::NotificationType::NewMessage(data) => {
                    let message = model::Message::new(&chat, data.message);
                    let mut body = strings::message_content(&message);

                    // Add the sender's name to the body if the chat is a group
                    if matches!(chat.chat_type(), model::ChatType::BasicGroup(_))
                        || matches!(chat.chat_type(), model::ChatType::Supergroup(s) if !s.is_channel())
                    {
                        let sender_name = strings::message_sender(&message.sender(), true);
                        body.insert_str(0, &(sender_name + ": "));
                    }

                    let notification = gio::Notification::new(&chat.title());
                    notification.set_body(Some(&body));
                    notification.add_button_with_target_value(
                        &gettext("Mark as Read"),
                        "app.mark-chat-read",
                        Some(&(session.client_().id(), chat.id()).to_variant()),
                    );

                    Some(notification)
                }
                tdlib::enums::NotificationType::NewCall(_) => {
                    let body = gettext("Incoming call");
                    let notification = gio::Notification::new(&chat.title());
                    notification.set_body(Some(&body));
                    notification.add_button_with_target_value(
                        &gettext("Mark as Read"),
                        "app.mark-chat-read",
                        Some(&(session.client_().id(), chat.id()).to_variant()),
                    );

                    Some(notification)
                }
                _ => None,
            };

            if let Some(notification) = notification {
                notification.set_default_action_and_target_value(
                    "app.select-chat",
                    Some(&(session.client_().id(), chat.id()).to_variant()),
                );

                if let Some(avatar) = chat.avatar() {
                    let avatar_file = &avatar.0;
                    if utils::is_valid_local_file(avatar_file) {
                        if let Ok(texture) = gdk::Texture::from_filename(&avatar_file.local.path) {
                            notification.set_icon(&texture);
                        }
                        app.send_notification(Some(&notification_id.to_string()), &notification);
                    } else {
                        app.send_notification(Some(&notification_id.to_string()), &notification);

                        let file_id = avatar_file.id;
                        utils::spawn(clone!(
                            #[weak(rename_to = _obj)]
                            self,
                            #[weak]
                            session,
                            #[weak]
                            app,
                            async move {
                                match session.download_file(file_id).await {
                                    Ok(file) => {
                                        if let Ok(texture) =
                                            gdk::Texture::from_filename(&file.local.path)
                                        {
                                            notification.set_icon(&texture);
                                            app.send_notification(
                                                Some(&notification_id.to_string()),
                                                &notification,
                                            );
                                        }
                                    }
                                    Err(e) => {
                                        log::warn!("Failed to download an avatar: {e:?}");
                                    }
                                }
                            }
                        ));
                    }
                } else {
                    app.send_notification(Some(&notification_id.to_string()), &notification);
                }
            }
        }

        for notification_id in notification_group.0.removed_notification_ids {
            app.withdraw_notification(&notification_id.to_string());
        }
    }

    fn save_window_size(&self) -> Result<(), glib::BoolError> {
        let imp = self.imp();

        let (width, height) = self.default_size();
        imp.settings.set_int("window-width", width)?;
        imp.settings.set_int("window-height", height)?;

        imp.settings
            .set_boolean("is-maximized", self.is_maximized())?;

        Ok(())
    }

    fn show_pin_lock_dialog(&self, expected_hash: String) {
        use std::cell::RefCell;
        use std::rc::Rc;

        let dialog = adw::Dialog::builder()
            .can_close(false)
            .content_width(320)
            .content_height(460)
            .build();
        dialog.add_css_class("pin-lock-dialog");

        let vbox = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(16)
            .valign(gtk::Align::Center)
            .halign(gtk::Align::Center)
            .margin_top(24)
            .margin_bottom(24)
            .margin_start(24)
            .margin_end(24)
            .build();

        let icon = gtk::Image::builder()
            .icon_name("system-lock-screen-symbolic")
            .pixel_size(48)
            .build();
        let title = gtk::Label::builder().label(gettext("Enter PIN")).build();
        title.add_css_class("title-2");
        let dots = gtk::Label::builder().label(" ").build();
        dots.add_css_class("title-1");

        let entered = Rc::new(RefCell::new(String::new()));
        let update_dots = {
            let entered = entered.clone();
            let dots = dots.clone();
            move || {
                let n = entered.borrow().len();
                dots.set_label(&if n == 0 {
                    " ".to_string()
                } else {
                    "● ".repeat(n).trim_end().to_string()
                });
            }
        };

        let check_pin = {
            let entered = entered.clone();
            let title = title.clone();
            let dialog = dialog.clone();
            let expected_hash = expected_hash.clone();
            let update_dots = update_dots.clone();
            move || {
                let pin = entered.borrow().clone();
                if let Some(mut hasher) = glib::Checksum::new(glib::ChecksumType::Sha256) {
                    hasher.update(format!("ppn:{pin}").as_bytes());
                    if hasher.string().is_some_and(|h| h.as_str() == expected_hash) {
                        crate::haptics::trigger("button-pressed");
                        dialog.force_close();
                        return;
                    }
                }
                entered.borrow_mut().clear();
                update_dots();
                title.set_label(&gettext("Wrong PIN"));
                crate::haptics::trigger("dialog-error");
            }
        };

        let grid = gtk::Grid::builder()
            .row_spacing(12)
            .column_spacing(12)
            .halign(gtk::Align::Center)
            .build();
        let keys = [
            "1", "2", "3", "4", "5", "6", "7", "8", "9", "⌫", "0", "✓",
        ];
        for (i, label) in keys.iter().enumerate() {
            let btn = gtk::Button::builder().label(*label).build();
            btn.add_css_class("circular");
            btn.add_css_class("pin-keypad-button");
            if *label == "✓" {
                btn.add_css_class("suggested-action");
            }
            let entered = entered.clone();
            let update_dots = update_dots.clone();
            let check_pin = check_pin.clone();
            let title = title.clone();
            let key = *label;
            btn.connect_clicked(move |_| {
                crate::haptics::trigger("button-pressed");
                match key {
                    "⌫" => {
                        entered.borrow_mut().pop();
                        update_dots();
                    }
                    "✓" => {
                        check_pin();
                    }
                    d => {
                        if entered.borrow().len() < 8 {
                            title.set_label(&gettext("Enter PIN"));
                            entered.borrow_mut().push_str(d);
                            update_dots();
                        }
                    }
                }
            });
            grid.attach(&btn, (i % 3) as i32, (i / 3) as i32, 1, 1);
        }

        vbox.append(&icon);
        vbox.append(&title);
        vbox.append(&dots);
        vbox.append(&grid);
        dialog.set_child(Some(&vbox));
        dialog.present(Some(self));
    }

    fn load_window_size(&self) {
        let imp = self.imp();

        let width = imp.settings.int("window-width");
        let height = imp.settings.int("window-height");
        self.set_default_size(width, height);

        let is_maximized = imp.settings.boolean("is-maximized");
        if is_maximized {
            self.maximize();
        }
    }
}
