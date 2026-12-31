use std::cell::RefCell;
use std::sync::OnceLock;

use adw::prelude::*;
use gettextrs::gettext;
use glib::clone;
use gtk::glib;
use gtk::subclass::prelude::*;

use crate::haptics;
use crate::model;
use crate::ui;
use crate::ui::MessageBaseExt;
use crate::utils;

mod imp {
    use super::*;

    #[derive(Debug, Default)]
    pub(crate) struct MessagePoll {
        pub(super) message: glib::WeakRef<model::Message>,
        pub(super) content_handler: RefCell<Option<glib::SignalHandlerId>>,
        pub(super) bubble: RefCell<Option<ui::MessageBubble>>,
        pub(super) container: RefCell<Option<gtk::Box>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for MessagePoll {
        const NAME: &'static str = "PaplMessagePoll";
        type Type = super::MessagePoll;
        type ParentType = ui::MessageBase;
    }

    impl ObjectImpl for MessagePoll {
        fn properties() -> &'static [glib::ParamSpec] {
            static PROPERTIES: OnceLock<Vec<glib::ParamSpec>> = OnceLock::new();
            PROPERTIES.get_or_init(|| {
                vec![glib::ParamSpecObject::builder::<glib::Object>("message")
                    .explicit_notify()
                    .build()]
            })
        }

        fn set_property(&self, _id: usize, value: &glib::Value, pspec: &glib::ParamSpec) {
            match pspec.name() {
                "message" => self.obj().set_message(value.get().unwrap()),
                _ => unimplemented!(),
            }
        }

        fn property(&self, _id: usize, pspec: &glib::ParamSpec) -> glib::Value {
            match pspec.name() {
                "message" => self.message.upgrade().to_value(),
                _ => unimplemented!(),
            }
        }

        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.set_layout_manager(Some(gtk::BinLayout::new()));

            let bubble: ui::MessageBubble = glib::Object::new();
            bubble.add_css_class("poll");

            let container = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(6)
                .margin_top(4)
                .margin_bottom(4)
                .width_request(240)
                .build();

            bubble.set_prefix(Some(container.upcast_ref()));
            bubble.set_parent(&*obj);

            self.bubble.replace(Some(bubble));
            self.container.replace(Some(container));
        }

        fn dispose(&self) {
            if let Some(bubble) = self.bubble.borrow_mut().take() {
                bubble.unparent();
            }
        }
    }

    impl WidgetImpl for MessagePoll {}
    impl ui::MessageBaseImpl for MessagePoll {}
}

glib::wrapper! {
    pub(crate) struct MessagePoll(ObjectSubclass<imp::MessagePoll>)
        @extends gtk::Widget, ui::MessageBase;
}

impl ui::MessageBaseExt for MessagePoll {
    type Message = model::Message;

    fn set_message(&self, message: &Self::Message) {
        let imp = self.imp();
        if imp.message.upgrade().as_ref() == Some(message) {
            return;
        }
        if let Some(old_msg) = imp.message.upgrade() {
            if let Some(handler) = imp.content_handler.borrow_mut().take() {
                old_msg.disconnect(handler);
            }
        }

        if let Some(bubble) = imp.bubble.borrow().as_ref() {
            bubble.update_from_message(message, false);
        }

        let handler = message.connect_content_notify(clone!(
            #[weak(rename_to = obj)]
            self,
            move |msg| {
                obj.update_poll(msg);
            }
        ));
        imp.content_handler.replace(Some(handler));
        imp.message.set(Some(message));
        self.update_poll(message);
        self.notify("message");
    }
}

impl MessagePoll {
    fn update_poll(&self, message: &model::Message) {
        let imp = self.imp();
        let Some(container) = imp.container.borrow().clone() else {
            return;
        };
        while let Some(child) = container.first_child() {
            container.remove(&child);
        }

        let tdlib::enums::MessageContent::MessagePoll(data) = message.content().0 else {
            return;
        };
        let poll = data.poll;

        let question = gtk::Label::builder()
            .label(&poll.question.text)
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .build();
        question.add_css_class("heading");
        container.append(&question);

        let kind = match poll.r#type {
            tdlib::enums::PollType::Quiz(_) => {
                if poll.is_anonymous {
                    gettext("Anonymous Quiz")
                } else {
                    gettext("Quiz")
                }
            }
            tdlib::enums::PollType::Regular(_) => {
                if poll.is_anonymous {
                    gettext("Anonymous Poll")
                } else {
                    gettext("Poll")
                }
            }
        };
        let meta = gtk::Label::builder()
            .label(format!("{} · {} votes", kind, poll.total_voter_count))
            .xalign(0.0)
            .build();
        meta.add_css_class("caption");
        meta.add_css_class("dim-label");
        container.append(&meta);

        let show_results =
            poll.is_closed || poll.options.iter().any(|o| o.is_chosen);
        let chat_id = message.chat_().id();
        let message_id = message.id();
        let client_id = message.chat_().session_().client_().id();

        for (idx, opt) in poll.options.iter().enumerate() {
            let inner = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(3)
                .hexpand(true)
                .build();

            let top = gtk::Box::builder()
                .orientation(gtk::Orientation::Horizontal)
                .spacing(6)
                .build();

            let prefix = if opt.is_chosen { "✓ " } else { "" };
            let opt_label = gtk::Label::builder()
                .label(format!("{}{}", prefix, opt.text.text))
                .xalign(0.0)
                .wrap(true)
                .hexpand(true)
                .build();
            top.append(&opt_label);

            if show_results {
                let pct = gtk::Label::builder()
                    .label(format!("{}%", opt.vote_percentage))
                    .build();
                pct.add_css_class("caption");
                pct.add_css_class("numeric");
                top.append(&pct);
            }

            inner.append(&top);

            if show_results {
                let bar = gtk::ProgressBar::builder()
                    .fraction((opt.vote_percentage as f64 / 100.0).clamp(0.0, 1.0))
                    .build();
                bar.add_css_class("poll-bar");
                inner.append(&bar);
            }

            let btn = gtk::Button::builder()
                .child(&inner)
                .sensitive(!poll.is_closed)
                .build();
            btn.add_css_class("flat");
            btn.add_css_class("poll-option");
            if opt.is_chosen {
                btn.add_css_class("suggested-action");
            }

            btn.connect_clicked(move |_| {
                haptics::trigger("button-pressed");
                let option_id = idx as i32;
                utils::spawn(async move {
                    if let Err(e) = tdlib::functions::set_poll_answer(
                        chat_id,
                        message_id,
                        vec![option_id],
                        client_id,
                    )
                    .await
                    {
                        log::warn!("Failed to vote in poll: {:?}", e);
                    }
                });
            });

            container.append(&btn);
        }
    }
}
