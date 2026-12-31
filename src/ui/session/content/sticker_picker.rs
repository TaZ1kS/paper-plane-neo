use std::cell::Cell;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glib::clone;
use gtk::gdk;
use gtk::gio;
use gtk::glib;

use crate::haptics;
use crate::model;
use crate::ui;
use crate::utils;

pub(crate) struct StickerPicker;

#[derive(Clone, PartialEq, Eq)]
enum ActiveTab {
    Recent,
    Favorites,
    Pack(i64),
    Search,
}

impl StickerPicker {
    pub(crate) fn present<F: Fn() + 'static>(
        parent: &gtk::Window,
        chat: &model::Chat,
        reply_to: i64,
        forum_topic_id: i32,
        on_sent: F,
    ) {
        let on_sent = Rc::new(on_sent);
        let session = chat.session_();
        let client_id = session.client_().id();
        let chat_id = chat.id();

        let dialog = adw::Dialog::builder()
            .title(gettext("Stickers & GIFs"))
            .content_width(350)
            .content_height(520)
            .follows_content_size(false)
            .build();
        dialog.add_css_class("sticker-picker-dialog");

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

        // ============================================================
        // Stickers Tab
        // ============================================================
        let stickers_vbox = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .build();

        let search_entry = gtk::SearchEntry::builder()
            .placeholder_text(gettext("Search stickers by emoji or word…"))
            .margin_top(6)
            .margin_start(10)
            .margin_end(10)
            .build();
        stickers_vbox.append(&search_entry);

        // Horizontal pack thumbnail strip
        let packs_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Automatic)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .min_content_height(48)
            .build();
        packs_scroll.add_css_class("sticker-pack-strip");
        let packs_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(4)
            .margin_start(8)
            .margin_end(8)
            .margin_top(4)
            .margin_bottom(4)
            .build();
        packs_scroll.set_child(Some(&packs_box));
        stickers_vbox.append(&packs_scroll);

        // Current pack title + count header
        let pack_header = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .margin_start(12)
            .margin_end(12)
            .build();
        pack_header.add_css_class("sticker-pack-header");
        let pack_title_label = gtk::Label::builder()
            .label(gettext("Recent"))
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .hexpand(true)
            .build();
        pack_title_label.add_css_class("caption-heading");
        let pack_count_label = gtk::Label::builder()
            .label("")
            .build();
        pack_count_label.add_css_class("caption");
        pack_count_label.add_css_class("dim-label");
        pack_count_label.add_css_class("numeric");
        pack_header.append(&pack_title_label);
        pack_header.append(&pack_count_label);
        stickers_vbox.append(&pack_header);

        let stickers_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        let stickers_container = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .margin_start(8)
            .margin_end(8)
            .margin_bottom(10)
            .build();
        let stickers_status = gtk::Label::builder()
            .label(gettext("Loading stickers…"))
            .margin_top(32)
            .build();
        stickers_status.add_css_class("dim-label");
        let stickers_flow = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .min_children_per_line(4)
            .max_children_per_line(5)
            .column_spacing(6)
            .row_spacing(6)
            .homogeneous(true)
            .valign(gtk::Align::Start)
            .build();
        stickers_container.append(&stickers_status);
        stickers_container.append(&stickers_flow);
        stickers_scroll.set_child(Some(&stickers_container));
        stickers_vbox.append(&stickers_scroll);

        stack.add_titled_with_icon(
            &stickers_vbox,
            Some("stickers"),
            &gettext("Stickers"),
            "emoji-objects-symbolic",
        );

        // ============================================================
        // GIFs Tab
        // ============================================================
        let gifs_vbox = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .build();

        let gif_search_entry = gtk::SearchEntry::builder()
            .placeholder_text(gettext("Filter saved GIFs…"))
            .margin_top(6)
            .margin_start(10)
            .margin_end(10)
            .build();
        gifs_vbox.append(&gif_search_entry);

        let gifs_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        let gifs_container = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .margin_start(8)
            .margin_end(8)
            .margin_bottom(10)
            .build();
        let gifs_status = gtk::Label::builder()
            .label(gettext("Loading saved GIFs…"))
            .margin_top(32)
            .build();
        gifs_status.add_css_class("dim-label");
        let gifs_flow = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .min_children_per_line(3)
            .max_children_per_line(4)
            .column_spacing(6)
            .row_spacing(6)
            .homogeneous(true)
            .valign(gtk::Align::Start)
            .build();
        gifs_container.append(&gifs_status);
        gifs_container.append(&gifs_flow);
        gifs_scroll.set_child(Some(&gifs_container));
        gifs_vbox.append(&gifs_scroll);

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

        // ============================================================
        // State & Helpers
        // ============================================================
        let pack_buttons: Rc<RefCell<Vec<(ActiveTab, gtk::Button)>>> =
            Rc::new(RefCell::new(Vec::new()));
        let active_tab: Rc<RefCell<ActiveTab>> = Rc::new(RefCell::new(ActiveTab::Recent));
        let last_non_search_tab: Rc<RefCell<ActiveTab>> = Rc::new(RefCell::new(ActiveTab::Recent));
        let fav_ids: Rc<RefCell<HashSet<i32>>> = Rc::new(RefCell::new(HashSet::new()));
        let load_gen: Rc<Cell<u32>> = Rc::new(Cell::new(0));

        let set_active_pack_style = {
            let pack_buttons = pack_buttons.clone();
            move |tab: &ActiveTab| {
                for (t, btn) in pack_buttons.borrow().iter() {
                    if t == tab {
                        btn.add_css_class("active");
                    } else {
                        btn.remove_css_class("active");
                    }
                }
            }
        };

        let send_sticker = {
            let dialog = dialog.clone();
            let toast_overlay = toast_overlay.clone();
            let on_sent = on_sent.clone();
            Rc::new(move |st: tdlib::types::Sticker| {
                let st_file_id = st.sticker.id;
                let st_w = st.width;
                let st_h = st.height;
                let emoji = st.emoji;
                let reply_opt = make_reply_to(reply_to);
                let dialog = dialog.clone();
                let toast_overlay = toast_overlay.clone();
                let on_sent = on_sent.clone();
                haptics::trigger("button-pressed");
                utils::spawn(async move {
                    let content = tdlib::enums::InputMessageContent::InputMessageSticker(
                        tdlib::types::InputMessageSticker {
                            sticker: tdlib::enums::InputFile::Id(tdlib::types::InputFileId {
                                id: st_file_id,
                            }),
                            thumbnail: None,
                            width: st_w,
                            height: st_h,
                            emoji,
                        },
                    );
                    match tdlib::functions::send_message(
                        chat_id,
                        make_message_topic(forum_topic_id),
                        reply_opt,
                        None,
                        content,
                        client_id,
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
            })
        };

        let show_sticker_preview = {
            let dialog = dialog.clone();
            let session = session.clone();
            let fav_ids = fav_ids.clone();
            let send_sticker = send_sticker.clone();
            let toast_overlay = toast_overlay.clone();
            Rc::new(move |st: tdlib::types::Sticker| {
                let preview = adw::Dialog::builder()
                    .title(st.emoji.as_str())
                    .content_width(280)
                    .content_height(320)
                    .build();
                let tv = adw::ToolbarView::new();
                tv.add_top_bar(&adw::HeaderBar::new());

                let vbox = gtk::Box::builder()
                    .orientation(gtk::Orientation::Vertical)
                    .spacing(14)
                    .valign(gtk::Align::Center)
                    .halign(gtk::Align::Center)
                    .margin_top(16)
                    .margin_bottom(20)
                    .margin_start(16)
                    .margin_end(16)
                    .build();

                let big_sticker: ui::Sticker = glib::Object::new();
                big_sticker.set_longer_side_size(160);
                big_sticker.set_halign(gtk::Align::Center);
                big_sticker.update_sticker(st.clone(), true, session.clone());
                big_sticker.connect_map(|s| {
                    s.play_animation();
                });
                vbox.append(&big_sticker);

                let actions = gtk::Box::builder()
                    .orientation(gtk::Orientation::Horizontal)
                    .spacing(10)
                    .halign(gtk::Align::Center)
                    .build();

                let st_id = st.sticker.id;
                let is_fav = fav_ids.borrow().contains(&st_id);
                let fav_btn = gtk::Button::builder()
                    .icon_name(if is_fav {
                        "starred-symbolic"
                    } else {
                        "non-starred-symbolic"
                    })
                    .tooltip_text(if is_fav {
                        gettext("Remove from Favorites")
                    } else {
                        gettext("Add to Favorites")
                    })
                    .build();
                fav_btn.add_css_class("circular");
                let fav_ids_c = fav_ids.clone();
                let toast_c = toast_overlay.clone();
                let fav_btn_weak = fav_btn.downgrade();
                fav_btn.connect_clicked(move |_| {
                    haptics::trigger("button-pressed");
                    let currently_fav = fav_ids_c.borrow().contains(&st_id);
                    let input = tdlib::enums::InputFile::Id(tdlib::types::InputFileId { id: st_id });
                    let fav_ids_inner = fav_ids_c.clone();
                    let toast_inner = toast_c.clone();
                    let btn_w = fav_btn_weak.clone();
                    utils::spawn(async move {
                        let res = if currently_fav {
                            tdlib::functions::remove_favorite_sticker(input, client_id).await
                        } else {
                            tdlib::functions::add_favorite_sticker(input, client_id).await
                        };
                        match res {
                            Ok(()) => {
                                if currently_fav {
                                    fav_ids_inner.borrow_mut().remove(&st_id);
                                    toast_inner.add_toast(adw::Toast::new(&gettext(
                                        "Removed from Favorites",
                                    )));
                                    if let Some(b) = btn_w.upgrade() {
                                        b.set_icon_name("non-starred-symbolic");
                                    }
                                } else {
                                    fav_ids_inner.borrow_mut().insert(st_id);
                                    toast_inner.add_toast(adw::Toast::new(&gettext(
                                        "Added to Favorites",
                                    )));
                                    if let Some(b) = btn_w.upgrade() {
                                        b.set_icon_name("starred-symbolic");
                                    }
                                }
                            }
                            Err(e) => toast_inner.add_toast(adw::Toast::new(&e.message)),
                        }
                    });
                });

                let send_btn = gtk::Button::builder().label(gettext("Send")).build();
                send_btn.add_css_class("pill");
                send_btn.add_css_class("suggested-action");
                let st_for_send = st.clone();
                let send_fn = send_sticker.clone();
                let preview_weak = preview.downgrade();
                send_btn.connect_clicked(move |_| {
                    if let Some(p) = preview_weak.upgrade() {
                        p.close();
                    }
                    send_fn(st_for_send.clone());
                });

                actions.append(&fav_btn);
                actions.append(&send_btn);
                vbox.append(&actions);

                tv.set_content(Some(&vbox));
                preview.set_child(Some(&tv));
                preview.present(Some(&dialog));
            })
        };

        let render_stickers = {
            let stickers_flow = stickers_flow.clone();
            let stickers_status = stickers_status.clone();
            let pack_title_label = pack_title_label.clone();
            let pack_count_label = pack_count_label.clone();
            let session = session.clone();
            let send_sticker = send_sticker.clone();
            let show_sticker_preview = show_sticker_preview.clone();
            Rc::new(
                move |title: String, stickers: Vec<tdlib::types::Sticker>, empty_msg: &str| {
                    while let Some(child) = stickers_flow.first_child() {
                        stickers_flow.remove(&child);
                    }
                    pack_title_label.set_label(&title);
                    if stickers.is_empty() {
                        pack_count_label.set_label("");
                        stickers_status.set_label(empty_msg);
                        stickers_status.set_visible(true);
                        return;
                    }
                    pack_count_label.set_label(&stickers.len().to_string());
                    stickers_status.set_visible(false);

                    for st in stickers.into_iter().take(64) {
                        let thumb_widget = make_sticker_thumb(&st, &session, 68);
                        let btn = gtk::Button::builder()
                            .child(&thumb_widget)
                            .has_frame(false)
                            .tooltip_text(&st.emoji)
                            .build();
                        btn.add_css_class("flat");
                        btn.add_css_class("sticker-cell");

                        let st_tap = st.clone();
                        let send_fn = send_sticker.clone();
                        btn.connect_clicked(move |_| {
                            send_fn(st_tap.clone());
                        });

                        // Long-press (touch) or right-click opens large preview + favorite toggle.
                        let lp = gtk::GestureLongPress::builder().touch_only(true).build();
                        let st_lp = st.clone();
                        let prev_lp = show_sticker_preview.clone();
                        lp.connect_pressed(move |g, _, _| {
                            g.set_state(gtk::EventSequenceState::Claimed);
                            haptics::trigger("button-pressed");
                            prev_lp(st_lp.clone());
                        });
                        btn.add_controller(lp);

                        let rc = gtk::GestureClick::builder().button(3).build();
                        let st_rc = st.clone();
                        let prev_rc = show_sticker_preview.clone();
                        rc.connect_pressed(move |g, _, _, _| {
                            g.set_state(gtk::EventSequenceState::Claimed);
                            prev_rc(st_rc.clone());
                        });
                        btn.add_controller(rc);

                        stickers_flow.insert(&btn, -1);
                    }
                },
            )
        };

        let load_tab = {
            let stickers_flow = stickers_flow.clone();
            let stickers_status = stickers_status.clone();
            let pack_title_label = pack_title_label.clone();
            let pack_count_label = pack_count_label.clone();
            let active_tab = active_tab.clone();
            let last_non_search_tab = last_non_search_tab.clone();
            let set_active_pack_style = set_active_pack_style.clone();
            let render_stickers = render_stickers.clone();
            let fav_ids = fav_ids.clone();
            let load_gen = load_gen.clone();
            Rc::new(move |tab: ActiveTab| {
                if tab != ActiveTab::Search {
                    last_non_search_tab.replace(tab.clone());
                }
                active_tab.replace(tab.clone());
                set_active_pack_style(&tab);

                let gen = load_gen.get().wrapping_add(1);
                load_gen.set(gen);

                while let Some(child) = stickers_flow.first_child() {
                    stickers_flow.remove(&child);
                }
                pack_count_label.set_label("");
                stickers_status.set_label(&gettext("Loading…"));
                stickers_status.set_visible(true);

                let render_stickers = render_stickers.clone();
                let stickers_status = stickers_status.clone();
                let pack_title_label = pack_title_label.clone();
                let load_gen = load_gen.clone();
                let fav_ids = fav_ids.clone();
                utils::spawn(async move {
                    match tab {
                        ActiveTab::Recent => {
                            pack_title_label.set_label(&gettext("Recent"));
                            let res = tdlib::functions::get_recent_stickers(false, client_id).await;
                            if load_gen.get() != gen {
                                return;
                            }
                            match res {
                                Ok(tdlib::enums::Stickers::Stickers(s)) => {
                                    render_stickers(
                                        gettext("Recent"),
                                        s.stickers,
                                        &gettext("No recent stickers yet"),
                                    );
                                }
                                Err(_) => {
                                    stickers_status.set_label(&gettext("Could not load recent stickers"));
                                }
                            }
                        }
                        ActiveTab::Favorites => {
                            pack_title_label.set_label(&gettext("Favorites"));
                            let res = tdlib::functions::get_favorite_stickers(client_id).await;
                            if load_gen.get() != gen {
                                return;
                            }
                            match res {
                                Ok(tdlib::enums::Stickers::Stickers(s)) => {
                                    {
                                        let mut set = fav_ids.borrow_mut();
                                        set.clear();
                                        for st in &s.stickers {
                                            set.insert(st.sticker.id);
                                        }
                                    }
                                    render_stickers(
                                        gettext("Favorites"),
                                        s.stickers,
                                        &gettext("Hold a sticker to add it to Favorites"),
                                    );
                                }
                                Err(_) => {
                                    stickers_status.set_label(&gettext("Could not load favorites"));
                                }
                            }
                        }
                        ActiveTab::Pack(set_id) => {
                            let res = tdlib::functions::get_sticker_set(set_id, client_id).await;
                            if load_gen.get() != gen {
                                return;
                            }
                            match res {
                                Ok(tdlib::enums::StickerSet::StickerSet(set)) => {
                                    render_stickers(
                                        set.title,
                                        set.stickers,
                                        &gettext("Empty sticker pack"),
                                    );
                                }
                                Err(_) => {
                                    stickers_status.set_label(&gettext("Could not load sticker pack"));
                                }
                            }
                        }
                        ActiveTab::Search => {}
                    }
                });
            })
        };

        // Preload favorite sticker IDs in background for accurate preview star state.
        {
            let fav_ids = fav_ids.clone();
            utils::spawn(async move {
                if let Ok(tdlib::enums::Stickers::Stickers(s)) =
                    tdlib::functions::get_favorite_stickers(client_id).await
                {
                    let mut set = fav_ids.borrow_mut();
                    set.clear();
                    for st in s.stickers {
                        set.insert(st.sticker.id);
                    }
                }
            });
        }

        // Fixed Recent + Favorites buttons in the pack strip.
        for (tab, icon_name, tooltip) in [
            (
                ActiveTab::Recent,
                "document-open-recent-symbolic",
                gettext("Recent Stickers"),
            ),
            (
                ActiveTab::Favorites,
                "starred-symbolic",
                gettext("Favorite Stickers"),
            ),
        ] {
            let btn = gtk::Button::builder()
                .icon_name(icon_name)
                .tooltip_text(&tooltip)
                .width_request(40)
                .height_request(40)
                .build();
            btn.add_css_class("flat");
            btn.add_css_class("sticker-pack-btn");
            let load_tab = load_tab.clone();
            let search_entry = search_entry.clone();
            let tab_click = tab.clone();
            btn.connect_clicked(move |_| {
                haptics::trigger("button-pressed");
                if !search_entry.text().is_empty() {
                    search_entry.set_text("");
                }
                load_tab(tab_click.clone());
            });
            pack_buttons.borrow_mut().push((tab, btn.clone()));
            packs_box.append(&btn);
        }

        // Load installed sticker packs with visual thumbnail buttons.
        {
            let session_for_packs = session.clone();
            let load_tab_for_packs = load_tab.clone();
            let pack_buttons = pack_buttons.clone();
            let search_entry_for_packs = search_entry.clone();
            utils::spawn(clone!(
                #[weak]
                packs_box,
                async move {
                    let res = tdlib::functions::get_installed_sticker_sets(
                        tdlib::enums::StickerType::Regular,
                        client_id,
                    )
                    .await;
                    let Ok(tdlib::enums::StickerSets::StickerSets(sets)) = res else {
                        load_tab_for_packs(ActiveTab::Recent);
                        return;
                    };
                    let first_pack_id = sets.sets.first().map(|s| s.id);
                    for info in sets.sets.into_iter().take(24) {
                        let set_id = info.id;
                        let icon_widget = make_pack_icon(&info, &session_for_packs);
                        let btn = gtk::Button::builder()
                            .child(&icon_widget)
                            .tooltip_text(&info.title)
                            .width_request(40)
                            .height_request(40)
                            .build();
                        btn.add_css_class("flat");
                        btn.add_css_class("sticker-pack-btn");
                        let load_tab = load_tab_for_packs.clone();
                        let search_entry = search_entry_for_packs.clone();
                        btn.connect_clicked(move |_| {
                            haptics::trigger("button-pressed");
                            if !search_entry.text().is_empty() {
                                search_entry.set_text("");
                            }
                            load_tab(ActiveTab::Pack(set_id));
                        });
                        pack_buttons
                            .borrow_mut()
                            .push((ActiveTab::Pack(set_id), btn.clone()));
                        packs_box.append(&btn);
                    }
                    // Open first installed pack immediately so the grid looks rich right away!
                    if let Some(pid) = first_pack_id {
                        load_tab_for_packs(ActiveTab::Pack(pid));
                    } else {
                        load_tab_for_packs(ActiveTab::Recent);
                    }
                }
            ));
        }

        // Debounced sticker search (250ms).
        {
            let search_timer: Rc<RefCell<Option<glib::SourceId>>> = Rc::new(RefCell::new(None));
            let load_gen = load_gen.clone();
            let render_stickers = render_stickers.clone();
            let load_tab = load_tab.clone();
            let last_non_search_tab = last_non_search_tab.clone();
            let set_active_pack_style = set_active_pack_style.clone();
            let stickers_status = stickers_status.clone();
            let pack_title_label = pack_title_label.clone();
            search_entry.connect_search_changed(move |entry| {
                if let Some(src) = search_timer.borrow_mut().take() {
                    src.remove();
                }
                let q = entry.text().trim().to_string();
                if q.is_empty() {
                    let prev = last_non_search_tab.borrow().clone();
                    load_tab(prev);
                    return;
                }
                let load_gen = load_gen.clone();
                let render_stickers = render_stickers.clone();
                let set_active_pack_style = set_active_pack_style.clone();
                let stickers_status = stickers_status.clone();
                let pack_title_label = pack_title_label.clone();
                let search_timer_inner = search_timer.clone();
                let src = glib::timeout_add_local_once(
                    std::time::Duration::from_millis(250),
                    move || {
                        search_timer_inner.borrow_mut().take();
                        let gen = load_gen.get().wrapping_add(1);
                        load_gen.set(gen);
                        set_active_pack_style(&ActiveTab::Search);
                        pack_title_label.set_label(&format!("{} “{}”", gettext("Results for"), q));
                        stickers_status.set_label(&gettext("Searching…"));
                        stickers_status.set_visible(true);
                        utils::spawn(async move {
                            let res = tdlib::functions::search_stickers(
                                tdlib::enums::StickerType::Regular,
                                q.clone(),
                                q,
                                vec![],
                                0,
                                40,
                                client_id,
                            )
                            .await;
                            if load_gen.get() != gen {
                                return;
                            }
                            match res {
                                Ok(tdlib::enums::Stickers::Stickers(s)) => {
                                    render_stickers(
                                        gettext("Search Results"),
                                        s.stickers,
                                        &gettext("No matching stickers found"),
                                    );
                                }
                                Err(_) => {
                                    stickers_status.set_label(&gettext("Search failed"));
                                }
                            }
                        });
                    },
                );
                search_timer.replace(Some(src));
            });
        }

        // ============================================================
        // Load Saved GIFs with async decoded thumbnails & filter
        // ============================================================
        let gif_rows: Rc<RefCell<Vec<(String, gtk::Widget)>>> = Rc::new(RefCell::new(Vec::new()));
        let gif_rows_for_filter = gif_rows.clone();
        gif_search_entry.connect_search_changed(move |entry| {
            let q = entry.text().trim().to_lowercase();
            for (haystack, widget) in gif_rows_for_filter.borrow().iter() {
                widget.set_visible(q.is_empty() || haystack.contains(&q));
            }
        });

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
                for anim in data.animations.into_iter().take(48) {
                    let anim_id = anim.animation.id;
                    let anim_dur = anim.duration;
                    let anim_w = anim.width;
                    let anim_h = anim.height;
                    let search_key = anim.file_name.to_lowercase();

                    let pic = gtk::Picture::builder()
                        .can_shrink(true)
                        .content_fit(gtk::ContentFit::Cover)
                        .width_request(108)
                        .height_request(84)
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
                        if matches!(
                            thumb.format,
                            tdlib::enums::ThumbnailFormat::Jpeg
                                | tdlib::enums::ThumbnailFormat::Png
                                | tdlib::enums::ThumbnailFormat::Webp
                        ) {
                            load_raster_into_picture(&pic, thumb.file, &session_for_gifs);
                        }
                    }

                    let btn = gtk::Button::builder()
                        .child(&pic)
                        .has_frame(false)
                        .build();
                    btn.add_css_class("flat");
                    btn.add_css_class("gif-cell");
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
                                        chat_id,
                                        make_message_topic(forum_topic_id),
                                        reply_opt,
                                        None,
                                        content,
                                        client_id,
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
                    gifs_flow.insert(&btn, -1);
                    if let Some(flow_child) = btn.parent() {
                        gif_rows.borrow_mut().push((search_key, flow_child));
                    }
                }
            }
        ));
    }
}

fn make_pack_icon(info: &tdlib::types::StickerSetInfo, session: &model::ClientStateSession) -> gtk::Widget {
    if let Some(thumb) = info.thumbnail.as_ref() {
        if matches!(
            thumb.format,
            tdlib::enums::ThumbnailFormat::Jpeg
                | tdlib::enums::ThumbnailFormat::Png
                | tdlib::enums::ThumbnailFormat::Webp
        ) {
            let pic = gtk::Picture::builder()
                .can_shrink(true)
                .content_fit(gtk::ContentFit::Contain)
                .width_request(28)
                .height_request(28)
                .build();
            load_raster_into_picture(&pic, thumb.file.clone(), session);
            return pic.upcast();
        }
    }
    if let Some(cover) = info.covers.first() {
        return make_sticker_thumb(cover, session, 28);
    }
    let ch = info.title.chars().next().unwrap_or('★');
    let label = gtk::Label::builder().label(ch.to_string()).build();
    label.add_css_class("heading");
    label.upcast()
}

/// Renders a lightweight sticker thumbnail WITHOUT spawning any GStreamer pipelines.
fn make_sticker_thumb(
    st: &tdlib::types::Sticker,
    session: &model::ClientStateSession,
    size: i32,
) -> gtk::Widget {
    // 1. Prefer raster thumbnail (Jpeg/Png/Webp) for instant, zero-overhead rendering.
    if let Some(thumb) = st.thumbnail.as_ref() {
        if matches!(
            thumb.format,
            tdlib::enums::ThumbnailFormat::Jpeg
                | tdlib::enums::ThumbnailFormat::Png
                | tdlib::enums::ThumbnailFormat::Webp
        ) {
            let pic = gtk::Picture::builder()
                .can_shrink(true)
                .content_fit(gtk::ContentFit::Contain)
                .width_request(size)
                .height_request(size)
                .build();
            load_raster_into_picture(&pic, thumb.file.clone(), session);
            return pic.upcast();
        }
    }

    // 2. Direct WebP sticker image (also zero GStreamer overhead).
    if matches!(st.format, tdlib::enums::StickerFormat::Webp) {
        let pic = gtk::Picture::builder()
            .can_shrink(true)
            .content_fit(gtk::ContentFit::Contain)
            .width_request(size)
            .height_request(size)
            .build();
        load_raster_into_picture(&pic, st.sticker.clone(), session);
        return pic.upcast();
    }

    // 3. TGS vector sticker via rlottie (cached first frame / lightweight).
    if matches!(st.format, tdlib::enums::StickerFormat::Tgs) {
        let widget: ui::Sticker = glib::Object::new();
        widget.set_longer_side_size(size);
        widget.update_sticker(st.clone(), false, session.clone());
        return widget.upcast();
    }

    // 4. WebM without raster thumbnail: crisp emoji placeholder (NO GStreamer leak in picker!).
    let fallback_label = gtk::Label::builder()
        .label(if st.emoji.is_empty() {
            "🎭"
        } else {
            &st.emoji
        })
        .width_request(size)
        .height_request(size)
        .build();
    fallback_label.add_css_class("sticker-emoji-fallback");
    fallback_label.upcast()
}

fn load_raster_into_picture(
    pic: &gtk::Picture,
    file: tdlib::types::File,
    session: &model::ClientStateSession,
) {
    if !file.local.path.is_empty() {
        if let Some(tex) = utils::get_cached_small_texture(&file.local.path) {
            pic.set_paintable(Some(&tex));
            return;
        }
    }
    let file_id = file.id;
    let pic_weak = pic.downgrade();
    let session_weak = session.downgrade();
    utils::spawn(async move {
        let path = if utils::is_valid_local_file(&file) {
            Some(file.local.path)
        } else if let Some(s) = session_weak.upgrade() {
            s.download_file(file_id)
                .await
                .ok()
                .filter(utils::is_valid_local_file)
                .map(|f| f.local.path)
        } else {
            None
        };
        let Some(path) = path else {
            return;
        };
        let path_key = path.clone();
        let decoded = gio::spawn_blocking(move || utils::decode_image_from_path(&path))
            .await
            .ok()
            .and_then(Result::ok);
        if let Some(mem_tex) = decoded {
            let tex: gdk::Texture = mem_tex.upcast();
            utils::put_cached_small_texture(path_key, tex.clone());
            if let Some(pic) = pic_weak.upgrade() {
                pic.set_paintable(Some(&tex));
            }
        }
    });
}

fn make_message_topic(forum_topic_id: i32) -> Option<tdlib::enums::MessageTopic> {
    (forum_topic_id > 0).then(|| {
        tdlib::enums::MessageTopic::Forum(tdlib::types::MessageTopicForum { forum_topic_id })
    })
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
