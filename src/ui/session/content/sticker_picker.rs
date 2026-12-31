use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glib::clone;
use gtk::gdk;
use gtk::glib;

use crate::haptics;
use crate::model;
use crate::ui;
use crate::utils;

pub(crate) struct StickerPicker;

impl StickerPicker {
    pub(crate) fn present<F: Fn() + 'static>(
        parent: &gtk::Window,
        chat: &model::Chat,
        reply_to: i64,
        on_sent: F,
    ) {
        let on_sent = Rc::new(on_sent);

        let dialog = adw::Dialog::builder()
            .title(gettext("Stickers & GIFs"))
            .content_width(360)
            .content_height(460)
            .build();

        let toast_overlay = adw::ToastOverlay::new();
        let toolbar_view = adw::ToolbarView::new();
        let header = adw::HeaderBar::new();

        let stack = adw::ViewStack::new();
        let switcher = adw::ViewSwitcher::builder()
            .stack(&stack)
            .policy(adw::ViewSwitcherPolicy::Narrow)
            .build();
        header.set_title_widget(Some(&switcher));
        toolbar_view.add_top_bar(&header);

        // --- Stickers tab ---
        let stickers_vbox = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .margin_top(6)
            .margin_bottom(6)
            .margin_start(6)
            .margin_end(6)
            .build();

        let packs_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Automatic)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .build();
        let packs_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .build();
        packs_scroll.set_child(Some(&packs_box));
        stickers_vbox.append(&packs_scroll);

        let stickers_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        let stickers_flow = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .min_children_per_line(3)
            .max_children_per_line(5)
            .column_spacing(6)
            .row_spacing(6)
            .homogeneous(true)
            .valign(gtk::Align::Start)
            .build();
        stickers_scroll.set_child(Some(&stickers_flow));
        stickers_vbox.append(&stickers_scroll);

        let stickers_status = gtk::Label::builder()
            .label(gettext("Loading stickers…"))
            .visible(true)
            .build();
        stickers_status.add_css_class("dim-label");
        stickers_vbox.append(&stickers_status);

        stack.add_titled_with_icon(
            &stickers_vbox,
            Some("stickers"),
            &gettext("Stickers"),
            "emoji-people-symbolic",
        );

        // --- GIFs tab ---
        let gifs_vbox = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .margin_top(6)
            .margin_bottom(6)
            .margin_start(6)
            .margin_end(6)
            .build();

        let gifs_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        let gifs_flow = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .min_children_per_line(2)
            .max_children_per_line(4)
            .column_spacing(6)
            .row_spacing(6)
            .homogeneous(true)
            .valign(gtk::Align::Start)
            .build();
        gifs_scroll.set_child(Some(&gifs_flow));
        gifs_vbox.append(&gifs_scroll);

        let gifs_status = gtk::Label::builder()
            .label(gettext("Loading saved GIFs…"))
            .visible(true)
            .build();
        gifs_status.add_css_class("dim-label");
        gifs_vbox.append(&gifs_status);

        stack.add_titled_with_icon(
            &gifs_vbox,
            Some("gifs"),
            &gettext("GIFs"),
            "video-x-generic-symbolic",
        );

        toolbar_view.set_content(Some(&stack));
        toast_overlay.set_child(Some(&toolbar_view));
        dialog.set_child(Some(&toast_overlay));
        dialog.present(Some(parent));

        let session = chat.session_();
        let client_id = session.client_().id();
        let chat_id = chat.id();

        let load_set = {
            let stickers_flow = stickers_flow.clone();
            let stickers_status = stickers_status.clone();
            let session = session.clone();
            let dialog = dialog.clone();
            let toast_overlay = toast_overlay.clone();
            let on_sent = on_sent.clone();
            move |set_id: i64| {
                while let Some(child) = stickers_flow.first_child() {
                    stickers_flow.remove(&child);
                }
                stickers_status.set_label(&gettext("Loading…"));
                stickers_status.set_visible(true);

                let stickers_flow = stickers_flow.clone();
                let stickers_status = stickers_status.clone();
                let session = session.clone();
                let dialog = dialog.clone();
                let toast_overlay = toast_overlay.clone();
                let on_sent = on_sent.clone();
                utils::spawn(async move {
                    let res = tdlib::functions::get_sticker_set(set_id, client_id).await;
                    let Ok(tdlib::enums::StickerSet::StickerSet(set)) = res else {
                        stickers_status.set_label(&gettext("Could not load sticker pack"));
                        return;
                    };
                    stickers_status.set_visible(false);
                    for st in set.stickers.into_iter().take(48) {
                        let st_file_id = st.sticker.id;
                        let st_w = st.width;
                        let st_h = st.height;
                        let st_emoji = st.emoji.clone();

                        let widget: ui::Sticker = glib::Object::new();
                        widget.set_longer_side_size(72);
                        widget.update_sticker(st, true, session.clone());

                        let btn = gtk::Button::builder()
                            .child(&widget)
                            .has_frame(false)
                            .build();
                        btn.add_css_class("flat");
                        let dialog = dialog.clone();
                        let toast_overlay = toast_overlay.clone();
                        let on_sent = on_sent.clone();
                        btn.connect_clicked(move |_| {
                            haptics::trigger("button-pressed");
                            let emoji = st_emoji.clone();
                            let reply_opt = make_reply_to(reply_to);
                            let dialog = dialog.clone();
                            let toast_overlay = toast_overlay.clone();
                            let on_sent = on_sent.clone();
                            utils::spawn(async move {
                                let content = tdlib::enums::InputMessageContent::InputMessageSticker(
                                    tdlib::types::InputMessageSticker {
                                        sticker: tdlib::enums::InputFile::Id(
                                            tdlib::types::InputFileId { id: st_file_id },
                                        ),
                                        thumbnail: None,
                                        width: st_w,
                                        height: st_h,
                                        emoji,
                                    },
                                );
                                match tdlib::functions::send_message(
                                    chat_id, None, reply_opt, None, content, client_id,
                                )
                                .await
                                {
                                    Ok(_) => {
                                        on_sent();
                                        dialog.close();
                                    }
                                    Err(e) => {
                                        toast_overlay.add_toast(adw::Toast::new(&e.message));
                                    }
                                }
                            });
                        });
                        stickers_flow.append(&btn);
                    }
                });
            }
        };

        // Load installed sticker packs.
        utils::spawn(clone!(
            #[weak]
            packs_box,
            #[weak]
            stickers_status,
            async move {
                let res = tdlib::functions::get_installed_sticker_sets(
                    tdlib::enums::StickerType::Regular,
                    client_id,
                )
                .await;
                let Ok(tdlib::enums::StickerSets::StickerSets(sets)) = res else {
                    stickers_status.set_label(&gettext("No sticker packs found"));
                    return;
                };
                if sets.sets.is_empty() {
                    stickers_status.set_label(&gettext("No installed sticker packs"));
                    return;
                }
                let first_id = sets.sets[0].id;
                for info in sets.sets.into_iter().take(20) {
                    let set_id = info.id;
                    let title = if info.title.chars().count() > 14 {
                        format!("{}…", info.title.chars().take(13).collect::<String>())
                    } else {
                        info.title
                    };
                    let btn = gtk::Button::builder().label(&title).build();
                    btn.add_css_class("pill");
                    let load_set = load_set.clone();
                    btn.connect_clicked(move |_| {
                        haptics::trigger("button-pressed");
                        load_set(set_id);
                    });
                    packs_box.append(&btn);
                }
                load_set(first_id);
            }
        ));

        // Load saved GIFs.
        let session_for_gifs = session.clone();
        utils::spawn(clone!(
            #[weak]
            gifs_flow,
            #[weak]
            gifs_status,
            #[weak]
            dialog,
            #[weak]
            toast_overlay,
            async move {
                let res = tdlib::functions::get_saved_animations(client_id).await;
                let Ok(tdlib::enums::Animations::Animations(data)) = res else {
                    gifs_status.set_label(&gettext("Could not load saved GIFs"));
                    return;
                };
                if data.animations.is_empty() {
                    gifs_status.set_label(&gettext("No saved GIFs yet"));
                    return;
                }
                gifs_status.set_visible(false);
                for anim in data.animations.into_iter().take(36) {
                    let anim_id = anim.animation.id;
                    let anim_dur = anim.duration;
                    let anim_w = anim.width;
                    let anim_h = anim.height;

                    let pic = gtk::Picture::builder()
                        .can_shrink(true)
                        .content_fit(gtk::ContentFit::Cover)
                        .width_request(120)
                        .height_request(90)
                        .build();
                    pic.add_css_class("gif-picture");

                    if let Some(mini) = anim.minithumbnail {
                        if let Ok(tex) = gdk::Texture::from_bytes(&glib::Bytes::from_owned(
                            glib::base64_decode(&mini.data),
                        )) {
                            pic.set_paintable(Some(&tex));
                        }
                    }
                    if let Some(thumb) = anim.thumbnail {
                        if utils::is_valid_local_file(&thumb.file) {
                            pic.set_filename(Some(&thumb.file.local.path));
                        } else {
                            let s = session_for_gifs.clone();
                            let tid = thumb.file.id;
                            utils::spawn(clone!(
                                #[weak]
                                pic,
                                async move {
                                    if let Ok(f) = s.download_file(tid).await {
                                        if utils::is_valid_local_file(&f) {
                                            pic.set_filename(Some(&f.local.path));
                                        }
                                    }
                                }
                            ));
                        }
                    }

                    let btn = gtk::Button::builder()
                        .child(&pic)
                        .has_frame(false)
                        .build();
                    btn.add_css_class("flat");
                    let on_sent = on_sent.clone();
                    btn.connect_clicked(clone!(
                        #[weak]
                        dialog,
                        #[weak]
                        toast_overlay,
                        move |_| {
                            haptics::trigger("button-pressed");
                            let reply_opt = make_reply_to(reply_to);
                            let on_sent = on_sent.clone();
                            utils::spawn(clone!(
                                #[weak]
                                dialog,
                                #[weak]
                                toast_overlay,
                                async move {
                                    let content =
                                        tdlib::enums::InputMessageContent::InputMessageAnimation(
                                            tdlib::types::InputMessageAnimation {
                                                animation: tdlib::enums::InputFile::Id(
                                                    tdlib::types::InputFileId { id: anim_id },
                                                ),
                                                thumbnail: None,
                                                added_sticker_file_ids: vec![],
                                                duration: anim_dur,
                                                width: anim_w,
                                                height: anim_h,
                                                caption: None,
                                                show_caption_above_media: false,
                                                has_spoiler: false,
                                            },
                                        );
                                    match tdlib::functions::send_message(
                                        chat_id, None, reply_opt, None, content, client_id,
                                    )
                                    .await
                                    {
                                        Ok(_) => {
                                            on_sent();
                                            dialog.close();
                                        }
                                        Err(e) => {
                                            toast_overlay.add_toast(adw::Toast::new(&e.message));
                                        }
                                    }
                                }
                            ));
                        }
                    ));
                    gifs_flow.append(&btn);
                }
            }
        ));
    }
}

fn make_reply_to(reply_to: i64) -> Option<tdlib::enums::InputMessageReplyTo> {
    if reply_to != 0 {
        Some(tdlib::enums::InputMessageReplyTo::Message(
            tdlib::types::InputMessageReplyToMessage {
                message_id: reply_to,
                quote: None,
                checklist_task_id: 0,
            },
        ))
    } else {
        None
    }
}
