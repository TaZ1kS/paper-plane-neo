use std::cell::Cell;
use std::rc::Rc;

use gettextrs::gettext;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;

use crate::config;
use crate::Application;

const SNI_OBJECT_PATH: &str = "/StatusNotifierItem";
const SNI_INTERFACE: &str = "org.kde.StatusNotifierItem";
const MENU_OBJECT_PATH: &str = "/MenuBar";
const MENU_INTERFACE: &str = "com.canonical.dbusmenu";
const DBUS_PROPS_INTERFACE: &str = "org.freedesktop.DBus.Properties";
const WATCHER_BUS_NAME: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_OBJECT_PATH: &str = "/StatusNotifierWatcher";
const WATCHER_INTERFACE: &str = "org.kde.StatusNotifierWatcher";

const SNI_XML: &str = r#"
<node>
  <interface name="org.kde.StatusNotifierItem">
    <method name="ContextMenu">
      <arg name="x" type="i" direction="in"/>
      <arg name="y" type="i" direction="in"/>
    </method>
    <method name="Activate">
      <arg name="x" type="i" direction="in"/>
      <arg name="y" type="i" direction="in"/>
    </method>
    <method name="SecondaryActivate">
      <arg name="x" type="i" direction="in"/>
      <arg name="y" type="i" direction="in"/>
    </method>
    <method name="Scroll">
      <arg name="delta" type="i" direction="in"/>
      <arg name="orientation" type="s" direction="in"/>
    </method>
    <signal name="NewTitle"/>
    <signal name="NewIcon"/>
    <signal name="NewAttentionIcon"/>
    <signal name="NewOverlayIcon"/>
    <signal name="NewMenu"/>
    <signal name="NewToolTip"/>
    <signal name="NewStatus">
      <arg name="status" type="s"/>
    </signal>
    <property name="Category" type="s" access="read"/>
    <property name="Id" type="s" access="read"/>
    <property name="Title" type="s" access="read"/>
    <property name="Status" type="s" access="read"/>
    <property name="WindowId" type="u" access="read"/>
    <property name="IconName" type="s" access="read"/>
    <property name="IconThemePath" type="s" access="read"/>
    <property name="AttentionIconName" type="s" access="read"/>
    <property name="OverlayIconName" type="s" access="read"/>
    <property name="ItemIsMenu" type="b" access="read"/>
    <property name="Menu" type="o" access="read"/>
    <property name="ToolTip" type="(sa(iiay)ss)" access="read"/>
  </interface>
</node>
"#;

const DBUSMENU_XML: &str = r#"
<node>
  <interface name="com.canonical.dbusmenu">
    <method name="GetLayout">
      <arg name="parentId" type="i" direction="in"/>
      <arg name="recursionDepth" type="i" direction="in"/>
      <arg name="propertyNames" type="as" direction="in"/>
      <arg name="revision" type="u" direction="out"/>
      <arg name="layout" type="(ia{sv}av)" direction="out"/>
    </method>
    <method name="GetGroupProperties">
      <arg name="ids" type="ai" direction="in"/>
      <arg name="propertyNames" type="as" direction="in"/>
      <arg name="properties" type="a(ia{sv})" direction="out"/>
    </method>
    <method name="GetProperty">
      <arg name="id" type="i" direction="in"/>
      <arg name="name" type="s" direction="in"/>
      <arg name="value" type="v" direction="out"/>
    </method>
    <method name="Event">
      <arg name="id" type="i" direction="in"/>
      <arg name="eventId" type="s" direction="in"/>
      <arg name="data" type="v" direction="in"/>
      <arg name="timestamp" type="u" direction="in"/>
    </method>
    <method name="AboutToShow">
      <arg name="id" type="i" direction="in"/>
      <arg name="needUpdate" type="b" direction="out"/>
    </method>
    <signal name="LayoutUpdated">
      <arg name="revision" type="u"/>
      <arg name="parent" type="i"/>
    </signal>
    <property name="Version" type="u" access="read"/>
    <property name="TextDirection" type="s" access="read"/>
    <property name="Status" type="s" access="read"/>
    <property name="IconThemePath" type="as" access="read"/>
  </interface>
</node>
"#;

const SNI_PROP_NAMES: &[&str] = &[
    "Category",
    "Id",
    "Title",
    "Status",
    "WindowId",
    "IconName",
    "IconThemePath",
    "AttentionIconName",
    "OverlayIconName",
    "ItemIsMenu",
    "Menu",
    "ToolTip",
];

const MENU_PROP_NAMES: &[&str] = &["Version", "TextDirection", "Status", "IconThemePath"];

#[derive(Default, Debug)]
struct TrayState {
    unread_chats: Cell<i32>,
    unread_messages: Cell<i32>,
    menu_revision: Cell<u32>,
}

impl TrayState {
    fn status(&self) -> &'static str {
        if self.unread_messages.get() > 0 || self.unread_chats.get() > 0 {
            "NeedsAttention"
        } else {
            "Active"
        }
    }

    fn summary_text(&self) -> String {
        let chats = self.unread_chats.get();
        let msgs = self.unread_messages.get();
        if msgs > 0 && chats > 0 {
            format!("{msgs} unread in {chats} chats")
        } else if chats > 0 {
            format!("{chats} unread chats")
        } else if msgs > 0 {
            format!("{msgs} unread messages")
        } else {
            gettext("No unread messages")
        }
    }

    fn tooltip_variant(&self) -> glib::Variant {
        let empty_pixmaps: Vec<(i32, i32, Vec<u8>)> = Vec::new();
        (
            config::APP_ID,
            empty_pixmaps,
            "Paper Plane Neo",
            self.summary_text(),
        )
            .to_variant()
    }

    fn sni_property(&self, name: &str) -> Option<glib::Variant> {
        let v = match name {
            "Category" => "Communications".to_variant(),
            "Id" => config::APP_ID.to_variant(),
            "Title" => "Paper Plane Neo".to_variant(),
            "Status" => self.status().to_variant(),
            "WindowId" => 0u32.to_variant(),
            "IconName" => config::APP_ID.to_variant(),
            "IconThemePath" => "".to_variant(),
            "AttentionIconName" => config::APP_ID.to_variant(),
            "OverlayIconName" => "".to_variant(),
            "ItemIsMenu" => false.to_variant(),
            "Menu" => glib::variant::ObjectPath::try_from(MENU_OBJECT_PATH)
                .unwrap()
                .to_variant(),
            "ToolTip" => self.tooltip_variant(),
            _ => return None,
        };
        Some(v)
    }

    fn menu_property(&self, name: &str) -> Option<glib::Variant> {
        let v = match name {
            "Version" => 3u32.to_variant(),
            "TextDirection" => "ltr".to_variant(),
            "Status" => "normal".to_variant(),
            "IconThemePath" => Vec::<String>::new().to_variant(),
            _ => return None,
        };
        Some(v)
    }

    fn menu_item_props(&self, id: i32) -> Option<glib::VariantDict> {
        let dict = glib::VariantDict::new(None);
        match id {
            0 => {
                dict.insert("children-display", "submenu");
                Some(dict)
            }
            1 => {
                dict.insert("label", gettext("Show / Hide Paper Plane Neo"));
                dict.insert("enabled", true);
                dict.insert("visible", true);
                Some(dict)
            }
            2 => {
                dict.insert("label", self.summary_text());
                dict.insert("enabled", false);
                dict.insert("visible", true);
                Some(dict)
            }
            3 => {
                dict.insert("type", "separator");
                dict.insert("visible", true);
                Some(dict)
            }
            4 => {
                dict.insert("label", gettext("Quit"));
                dict.insert("enabled", true);
                dict.insert("visible", true);
                Some(dict)
            }
            _ => None,
        }
    }

    fn layout_variant(&self, parent_id: i32, depth: i32) -> glib::Variant {
        let props = self
            .menu_item_props(parent_id)
            .map(|d| d.end())
            .unwrap_or_else(|| glib::VariantDict::new(None).end());
        let empty_av = glib::Variant::array_from_iter_with_type(
            glib::VariantTy::VARIANT,
            std::iter::empty::<glib::Variant>(),
        );
        let children_av = if parent_id == 0 && depth != 0 {
            let items: Vec<glib::Variant> = [1, 2, 3, 4]
                .into_iter()
                .map(|id| {
                    let item_props = self
                        .menu_item_props(id)
                        .map(|d| d.end())
                        .unwrap_or_else(|| glib::VariantDict::new(None).end());
                    glib::Variant::tuple_from_iter([
                        id.to_variant(),
                        item_props,
                        empty_av.clone(),
                    ])
                    .to_variant()
                })
                .collect();
            glib::Variant::array_from_iter_with_type(glib::VariantTy::VARIANT, items)
        } else {
            empty_av
        };
        glib::Variant::tuple_from_iter([parent_id.to_variant(), props, children_av])
    }
}

fn handle_properties_call(
    method: &str,
    params: &glib::Variant,
    inv: gio::DBusMethodInvocation,
    prop_names: &[&str],
    get_prop: impl Fn(&str) -> Option<glib::Variant>,
) {
    match method {
        "Get" => {
            let prop_name: String = params.child_value(1).get().unwrap_or_default();
            match get_prop(&prop_name) {
                Some(val) => {
                    let reply = glib::Variant::tuple_from_iter([val.to_variant()]);
                    inv.return_value(Some(&reply));
                }
                None => {
                    inv.return_error(
                        gio::DBusError::UnknownProperty,
                        &format!("Unknown property: {prop_name}"),
                    );
                }
            }
        }
        "GetAll" => {
            let dict = glib::VariantDict::new(None);
            for &name in prop_names {
                if let Some(val) = get_prop(name) {
                    dict.insert_value(name, &val);
                }
            }
            let reply = glib::Variant::tuple_from_iter([dict.end()]);
            inv.return_value(Some(&reply));
        }
        "Set" => {
            inv.return_error(gio::DBusError::PropertyReadOnly, "Properties are read-only");
        }
        _ => {
            inv.return_error(
                gio::DBusError::UnknownMethod,
                &format!("Unknown method: {method}"),
            );
        }
    }
}

#[derive(Debug)]
pub(crate) struct TrayService {
    connection: gio::DBusConnection,
    sni_reg_id: Option<gio::RegistrationId>,
    menu_reg_id: Option<gio::RegistrationId>,
    watcher_sub_id: Option<gio::SignalSubscriptionId>,
    state: Rc<TrayState>,
}

impl TrayService {
    pub(crate) fn start(app: &Application) -> Option<Self> {
        let connection = app.dbus_connection()?;
        let state = Rc::new(TrayState {
            menu_revision: Cell::new(1),
            ..Default::default()
        });

        let sni_node = gio::DBusNodeInfo::for_xml(SNI_XML).ok()?;
        let sni_iface = sni_node.lookup_interface(SNI_INTERFACE)?;
        let menu_node = gio::DBusNodeInfo::for_xml(DBUSMENU_XML).ok()?;
        let menu_iface = menu_node.lookup_interface(MENU_INTERFACE)?;

        let app_weak = app.downgrade();
        let state_for_sni = state.clone();
        // Do NOT use `.property(...)` on gio 0.20.7: RegistrationBuilder::build() swaps
        // get_property and set_property closures upstream, so handle Properties directly here.
        let sni_reg_id = connection
            .register_object(SNI_OBJECT_PATH, &sni_iface)
            .method_call(move |_conn, _sender, _path, iface, method, params, inv| {
                if iface == Some(DBUS_PROPS_INTERFACE) {
                    handle_properties_call(method, &params, inv, SNI_PROP_NAMES, |name| {
                        state_for_sni.sni_property(name)
                    });
                    return;
                }
                match method {
                    "Activate" | "SecondaryActivate" => {
                        if let Some(app) = app_weak.upgrade() {
                            app.toggle_window_visibility();
                        }
                        inv.return_value(None);
                    }
                    "ContextMenu" | "Scroll" => {
                        inv.return_value(None);
                    }
                    _ => {
                        inv.return_error(
                            gio::DBusError::UnknownMethod,
                            &format!("Unknown method: {method}"),
                        );
                    }
                }
            })
            .build()
            .ok()?;

        let app_weak_menu = app.downgrade();
        let state_for_menu = state.clone();
        let menu_reg_id = connection
            .register_object(MENU_OBJECT_PATH, &menu_iface)
            .method_call(move |_conn, _sender, _path, iface, method, params, inv| {
                if iface == Some(DBUS_PROPS_INTERFACE) {
                    handle_properties_call(method, &params, inv, MENU_PROP_NAMES, |name| {
                        state_for_menu.menu_property(name)
                    });
                    return;
                }
                match method {
                    "GetLayout" => {
                        let parent_id: i32 = params.child_value(0).get().unwrap_or(0);
                        let depth: i32 = params.child_value(1).get().unwrap_or(-1);
                        let rev = state_for_menu.menu_revision.get();
                        let layout = state_for_menu.layout_variant(parent_id, depth);
                        let reply = glib::Variant::tuple_from_iter([rev.to_variant(), layout]);
                        inv.return_value(Some(&reply));
                    }
                    "GetGroupProperties" => {
                        let ids: Vec<i32> = params.child_value(0).get().unwrap_or_default();
                        let target_ids = if ids.is_empty() {
                            vec![0, 1, 2, 3, 4]
                        } else {
                            ids
                        };
                        let entries: Vec<glib::Variant> = target_ids
                            .into_iter()
                            .filter_map(|id| {
                                state_for_menu.menu_item_props(id).map(|d| {
                                    glib::Variant::tuple_from_iter([id.to_variant(), d.end()])
                                })
                            })
                            .collect();
                        let arr = glib::Variant::array_from_iter_with_type(
                            glib::VariantTy::new("(ia{sv})").unwrap(),
                            entries,
                        );
                        let reply = glib::Variant::tuple_from_iter([arr]);
                        inv.return_value(Some(&reply));
                    }
                    "GetProperty" => {
                        let id: i32 = params.child_value(0).get().unwrap_or(0);
                        let name: String = params.child_value(1).get().unwrap_or_default();
                        let val = state_for_menu
                            .menu_item_props(id)
                            .and_then(|d| d.lookup_value(&name, None))
                            .unwrap_or_else(|| "".to_variant());
                        let reply = glib::Variant::tuple_from_iter([val.to_variant()]);
                        inv.return_value(Some(&reply));
                    }
                    "Event" => {
                        let id: i32 = params.child_value(0).get().unwrap_or(0);
                        let event_id: String = params.child_value(1).get().unwrap_or_default();
                        if event_id == "clicked" {
                            if let Some(app) = app_weak_menu.upgrade() {
                                match id {
                                    1 => app.toggle_window_visibility(),
                                    4 => {
                                        let _ = app.activate_action("quit", None);
                                    }
                                    _ => {}
                                }
                            }
                        }
                        inv.return_value(None);
                    }
                    "AboutToShow" => {
                        inv.return_value(Some(&(false,).to_variant()));
                    }
                    _ => {
                        inv.return_error(
                            gio::DBusError::UnknownMethod,
                            &format!("Unknown method: {method}"),
                        );
                    }
                }
            })
            .build()
            .ok()?;

        // Register immediately if watcher is already running, and re-register if it restarts.
        register_with_watcher(&connection);
        let conn_for_watch = connection.clone();
        let watcher_sub_id = connection.signal_subscribe(
            Some("org.freedesktop.DBus"),
            Some("org.freedesktop.DBus"),
            Some("NameOwnerChanged"),
            Some("/org/freedesktop/DBus"),
            Some(WATCHER_BUS_NAME),
            gio::DBusSignalFlags::NONE,
            move |_conn, _sender, _path, _iface, _signal, params| {
                let new_owner: String = params.child_value(2).get().unwrap_or_default();
                if !new_owner.is_empty() {
                    register_with_watcher(&conn_for_watch);
                }
            },
        );

        log::info!("System tray StatusNotifierItem exported at {SNI_OBJECT_PATH}");
        Some(Self {
            connection,
            sni_reg_id: Some(sni_reg_id),
            menu_reg_id: Some(menu_reg_id),
            watcher_sub_id: Some(watcher_sub_id),
            state,
        })
    }

    pub(crate) fn update_unread(&self, unread_chats: i32, unread_messages: i32) {
        let prev_chats = self.state.unread_chats.replace(unread_chats);
        let prev_msgs = self.state.unread_messages.replace(unread_messages);
        if prev_chats == unread_chats && prev_msgs == unread_messages {
            return;
        }
        let rev = self.state.menu_revision.get().wrapping_add(1);
        self.state.menu_revision.set(rev);

        let status = self.state.status();
        let _ = self.connection.emit_signal(
            None,
            SNI_OBJECT_PATH,
            SNI_INTERFACE,
            "NewStatus",
            Some(&(status,).to_variant()),
        );
        let _ = self.connection.emit_signal(
            None,
            SNI_OBJECT_PATH,
            SNI_INTERFACE,
            "NewTitle",
            None,
        );
        let _ = self.connection.emit_signal(
            None,
            SNI_OBJECT_PATH,
            SNI_INTERFACE,
            "NewToolTip",
            None,
        );
        let _ = self.connection.emit_signal(
            None,
            MENU_OBJECT_PATH,
            MENU_INTERFACE,
            "LayoutUpdated",
            Some(&(rev, 0i32).to_variant()),
        );
    }
}

fn register_with_watcher(connection: &gio::DBusConnection) {
    let Some(unique_name) = connection.unique_name() else {
        return;
    };
    let params = (unique_name.as_str(),).to_variant();
    connection.call(
        Some(WATCHER_BUS_NAME),
        WATCHER_OBJECT_PATH,
        WATCHER_INTERFACE,
        "RegisterStatusNotifierItem",
        Some(&params),
        None,
        gio::DBusCallFlags::NONE,
        5000,
        gio::Cancellable::NONE,
        |res| {
            if let Err(e) = res {
                log::debug!("StatusNotifierWatcher registration skipped/failed: {e}");
            } else {
                log::info!("Registered Paper Plane Neo with StatusNotifierWatcher");
            }
        },
    );
}

impl Drop for TrayService {
    fn drop(&mut self) {
        if let Some(id) = self.watcher_sub_id.take() {
            self.connection.signal_unsubscribe(id);
        }
        if let Some(id) = self.sni_reg_id.take() {
            let _ = self.connection.unregister_object(id);
        }
        if let Some(id) = self.menu_reg_id.take() {
            let _ = self.connection.unregister_object(id);
        }
    }
}
