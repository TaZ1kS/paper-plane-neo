use std::cell::RefCell;
use std::sync::OnceLock;

use gettextrs::gettext;
use glib::closure;
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::CompositeTemplate;

use crate::model;
use crate::ui;
use crate::ui::MessageBaseExt;
use crate::utils;

mod imp {
    use super::*;

    #[derive(Debug, Default, CompositeTemplate)]
    #[template(resource = "/app/drey/paper-plane/ui/session/content/message_row/text.ui")]
    pub(crate) struct MessageText {
        pub(super) bindings: RefCell<Vec<gtk::ExpressionWatch>>,
        pub(super) message: glib::WeakRef<glib::Object>,
        #[template_child]
        pub(super) message_bubble: TemplateChild<ui::MessageBubble>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for MessageText {
        const NAME: &'static str = "PaplMessageText";
        type Type = super::MessageText;
        type ParentType = ui::MessageBase;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for MessageText {
        fn properties() -> &'static [glib::ParamSpec] {
            static PROPERTIES: OnceLock<Vec<glib::ParamSpec>> = OnceLock::new();
            PROPERTIES.get_or_init(|| {
                vec![glib::ParamSpecObject::builder::<glib::Object>("message")
                    .explicit_notify()
                    .build()]
            })
        }

        fn set_property(&self, _id: usize, value: &glib::Value, pspec: &glib::ParamSpec) {
            let obj = self.obj();

            match pspec.name() {
                "message" => obj.set_message(value.get().unwrap()),
                _ => unimplemented!(),
            }
        }

        fn property(&self, _id: usize, pspec: &glib::ParamSpec) -> glib::Value {
            match pspec.name() {
                "message" => self.message.upgrade().to_value(),
                _ => unimplemented!(),
            }
        }
    }

    impl WidgetImpl for MessageText {}
    impl ui::MessageBaseImpl for MessageText {}
}

glib::wrapper! {
    pub(crate) struct MessageText(ObjectSubclass<imp::MessageText>)
        @extends gtk::Widget, ui::MessageBase;
}

impl ui::MessageBaseExt for MessageText {
    type Message = glib::Object;

    fn set_message(&self, message: &Self::Message) {
        let imp = self.imp();

        if imp.message.upgrade().as_ref() == Some(message) {
            return;
        }

        let mut bindings = imp.bindings.borrow_mut();

        while let Some(binding) = bindings.pop() {
            binding.unwatch();
        }

        if let Some(message) = message.downcast_ref::<model::Message>() {
            imp.message_bubble.update_from_message(message, false);

            // Set content label expression
            let text_binding = model::Message::this_expression("content")
                .chain_closure::<String>(closure!(
                    |_: model::Message, content: model::BoxedMessageContent| {
                        format_message_content_text(content.0)
                    }
                ))
                .bind(&*imp.message_bubble, "label", Some(message));
            bindings.push(text_binding);

            // Rich link preview card if attached.
            if let tdlib::enums::MessageContent::MessageText(ref data) = message.content().0 {
                if let Some(ref lp) = data.link_preview {
                    let card = gtk::Box::builder()
                        .orientation(gtk::Orientation::Horizontal)
                        .spacing(8)
                        .margin_top(4)
                        .build();
                    card.add_css_class("link-preview-card");

                    let bar = gtk::Box::builder().width_request(3).build();
                    bar.add_css_class("link-preview-bar");
                    card.append(&bar);

                    let info = gtk::Box::builder()
                        .orientation(gtk::Orientation::Vertical)
                        .spacing(2)
                        .hexpand(true)
                        .build();
                    if !lp.site_name.is_empty() {
                        let site = gtk::Label::builder()
                            .label(&lp.site_name)
                            .xalign(0.0)
                            .ellipsize(gtk::pango::EllipsizeMode::End)
                            .build();
                        site.add_css_class("caption-heading");
                        site.add_css_class("accent");
                        info.append(&site);
                    }
                    if !lp.title.is_empty() {
                        let title = gtk::Label::builder()
                            .label(&lp.title)
                            .xalign(0.0)
                            .wrap(true)
                            .lines(2)
                            .ellipsize(gtk::pango::EllipsizeMode::End)
                            .build();
                        title.add_css_class("heading");
                        info.append(&title);
                    }
                    if !lp.description.text.is_empty() {
                        let desc = gtk::Label::builder()
                            .label(&lp.description.text)
                            .xalign(0.0)
                            .wrap(true)
                            .lines(2)
                            .ellipsize(gtk::pango::EllipsizeMode::End)
                            .build();
                        desc.add_css_class("caption");
                        desc.add_css_class("dim-label");
                        info.append(&desc);
                    }
                    card.append(&info);

                    let url = lp.url.clone();
                    let click = gtk::GestureClick::builder().button(1).build();
                    let bubble_weak = imp.message_bubble.downgrade();
                    click.connect_released(move |gesture, _, _, _| {
                        gesture.set_state(gtk::EventSequenceState::Claimed);
                        if let Some(b) = bubble_weak.upgrade() {
                            if let Some(session) = b
                                .ancestor(ui::Session::static_type())
                                .and_downcast::<ui::Session>()
                            {
                                if session.open_telegram_link(&url) {
                                    return;
                                }
                            }
                            let win = b.root().and_downcast::<gtk::Window>();
                            gtk::UriLauncher::new(&url).launch(
                                win.as_ref(),
                                gtk::gio::Cancellable::NONE,
                                |_| {},
                            );
                        }
                    });
                    card.add_controller(click);
                    imp.message_bubble.set_suffix(Some(card.upcast_ref()));
                } else {
                    imp.message_bubble.set_suffix(None);
                }
            } else {
                imp.message_bubble.set_suffix(None);
            }
        } else if let Some(sponsored_message) = message.downcast_ref::<model::SponsoredMessage>() {
            imp.message_bubble.set_suffix(None);
            imp.message_bubble
                .update_from_sponsored_message(sponsored_message);

            // Set content label expression
            let text_binding = model::SponsoredMessage::this_expression("content")
                .chain_closure::<String>(closure!(
                    |_: model::SponsoredMessage, content: model::BoxedMessageContent| {
                        format_message_content_text(content.0)
                    }
                ))
                .bind(&*imp.message_bubble, "label", Some(sponsored_message));
            bindings.push(text_binding);
        } else {
            unreachable!("Unexpected message type: {:?}", message);
        }

        imp.message.set(Some(message));
        self.notify("message");
    }
}

fn format_message_content_text(content: tdlib::enums::MessageContent) -> String {
    use tdlib::enums::MessageContent::*;
    match content {
        MessageText(content) => utils::parse_formatted_text(content.text),
        MessageContact(c) => format!(
            "<b>👤 {} {}</b>\n{}",
            glib::markup_escape_text(&c.contact.first_name),
            glib::markup_escape_text(&c.contact.last_name),
            glib::markup_escape_text(&c.contact.phone_number)
        ),
        MessageCall(c) => {
            let icon = if c.is_video { "📹" } else { "📞" };
            let label = if c.duration > 0 {
                format!(
                    "{} {} ({})",
                    icon,
                    gettext("Call"),
                    utils::human_friendly_duration(c.duration)
                )
            } else {
                format!("{} {}", icon, gettext("Missed / canceled call"))
            };
            format!("<i>{}</i>", label)
        }
        MessageDice(d) => format!("<span size='xx-large'>{}</span>  <b>{}</b>", d.emoji, d.value),
        MessageStory(_) => format!("<i>📖 {}</i>", gettext("Story (open in mobile/official app)")),
        MessagePaidMedia(p) => format!(
            "<i>⭐ {} ({} ★)</i>",
            gettext("Paid media"),
            p.star_count
        ),
        MessageInvoice(inv) => format!(
            "<b>🧾 {}</b>\n{}",
            glib::markup_escape_text(&inv.product_info.title),
            glib::markup_escape_text(&inv.product_info.description.text)
        ),
        MessageChecklist(list) => {
            let mut out = format!("<b>☑ {}</b>", glib::markup_escape_text(&list.list.title.text));
            for task in list.list.tasks.iter().take(12) {
                let mark = if task.completion_date > 0 { "✓" } else { "○" };
                out.push_str(&format!(
                    "\n{} {}",
                    mark,
                    glib::markup_escape_text(&task.text.text)
                ));
            }
            out
        }
        MessageGiveaway(_) | MessageGiveawayWinners(_) => {
            format!("<i>🎁 {}</i>", gettext("Telegram Giveaway"))
        }
        MessageGame(g) => format!("<b>🎮 {}</b>", glib::markup_escape_text(&g.game.title)),
        _ => format!("<i>{}</i>", gettext("This message is unsupported")),
    }
}
