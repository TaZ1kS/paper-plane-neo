use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::VecDeque;
use std::future::Future;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::OnceLock;

use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::graphene;
use gtk::prelude::*;
use image::ImageReader;
use regex::Regex;
use thiserror::Error;

use crate::config;
use crate::i18n::gettext_f;
use crate::APPLICATION_OPTS;
use crate::TEMP_DIR;

fn protocol_re() -> &'static Regex {
    static PROTOCOL_RE: OnceLock<Regex> = OnceLock::new();
    PROTOCOL_RE.get_or_init(|| Regex::new(r"^\w+://").unwrap())
}

#[derive(Debug)]
pub(crate) struct PaperPlaneSettings(gio::Settings);

impl Default for PaperPlaneSettings {
    fn default() -> Self {
        Self(gio::Settings::new(config::APP_ID))
    }
}

impl Deref for PaperPlaneSettings {
    type Target = gio::Settings;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

pub(crate) fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\'', "&apos;")
        .replace('"', "&quot;")
}

/// Replace variables in the given string with the given dictionary.
///
/// The expected format to replace is `{name}`, where `name` is the first string
/// in the dictionary entry tuple.
// Function taken from Fractal: https://gitlab.gnome.org/GNOME/fractal/-/blob/main/src/utils.rs
pub(crate) fn freplace(s: String, args: &[(&str, &str)]) -> String {
    let mut s = s;
    for (k, v) in args {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

pub(crate) fn linkify(text: &str) -> String {
    if !protocol_re().is_match(text) {
        format!("http://{text}")
    } else {
        text.to_string()
    }
}

pub(crate) fn convert_to_markup(text: String, entity: &tdlib::enums::TextEntityType) -> String {
    use tdlib::enums::TextEntityType::*;

    match entity {
        Url => format!("<a href='{}'>{}</a>", linkify(&text), text),
        EmailAddress => format!("<a href='mailto:{text}'>{text}</a>"),
        PhoneNumber => format!("<a href='tel:{text}'>{text}</a>"),
        Bold => format!("<b>{text}</b>"),
        Italic => format!("<i>{text}</i>"),
        Underline => format!("<u>{text}</u>"),
        Strikethrough => format!("<s>{text}</s>"),
        Spoiler => format!("<span background='#44888888' foreground='#99999999'>{text}</span>"),
        BlockQuote | ExpandableBlockQuote => format!("<i>❝ {text}</i>"),
        Code | Pre | PreCode(_) => format!("<tt>{text}</tt>"),
        TextUrl(data) => format!("<a href='{}'>{}</a>", escape(&data.url), text),
        _ => text,
    }
}

pub(crate) fn parse_formatted_text(formatted_text: tdlib::types::FormattedText) -> String {
    let mut entities = formatted_text.entities.iter();
    let mut entity = entities.next();
    let mut output = String::new();
    let mut buffer = String::new();
    let mut is_inside_entity = false;

    // This is the offset in utf16 code units of the text to parse. We need this variable
    // because tdlib stores the offset and length parameters as utf16 code units instead
    // of regular code points.
    let mut code_units_offset = 0;

    for c in formatted_text.text.chars() {
        if !is_inside_entity
            && entity.is_some()
            && code_units_offset >= entity.unwrap().offset as usize
        {
            is_inside_entity = true;

            if !buffer.is_empty() {
                output.push_str(&escape(&buffer));
                buffer = String::new();
            }
        }

        buffer.push(c);
        code_units_offset += c.len_utf16();

        if let Some(entity_) = entity {
            if code_units_offset >= (entity_.offset + entity_.length) as usize {
                buffer = escape(&buffer);

                entity = loop {
                    let entity = entities.next();

                    // Handle eventual nested entities
                    match entity {
                        Some(entity) => {
                            if entity.offset == entity_.offset {
                                buffer = convert_to_markup(buffer, &entity.r#type);
                            } else {
                                break Some(entity);
                            }
                        }
                        None => break None,
                    }
                };

                output.push_str(&convert_to_markup(buffer, &entity_.r#type));
                buffer = String::new();
                is_inside_entity = false;
            }
        }
    }

    // Add the eventual leftovers from the buffer to the output
    if !buffer.is_empty() {
        output.push_str(&escape(&buffer));
    }

    output
}

pub(crate) fn is_valid_local_file(file: &tdlib::types::File) -> bool {
    file.local.is_downloading_completed
        && !file.local.path.is_empty()
        && std::path::Path::new(&file.local.path).is_file()
}

pub(crate) fn safe_aspect_ratio(width: i32, height: i32) -> f64 {
    if width > 0 && height > 0 {
        (width as f64 / height as f64).clamp(0.2, 5.0)
    } else {
        1.0
    }
}

pub(crate) fn human_friendly_duration(mut seconds: i32) -> String {
    let hours = seconds / (60 * 60);
    if hours > 0 {
        seconds %= 60 * 60;
        let minutes = seconds / 60;
        if minutes > 0 {
            seconds %= 60;
            gettext_f(
                "{hours} h {minutes} min {seconds} s",
                &[
                    ("hours", &hours.to_string()),
                    ("minutes", &minutes.to_string()),
                    ("seconds", &seconds.to_string()),
                ],
            )
        } else {
            gettext_f(
                "{hours} h {seconds} s",
                &[
                    ("hours", &hours.to_string()),
                    ("seconds", &seconds.to_string()),
                ],
            )
        }
    } else {
        let minutes = seconds / 60;
        if minutes > 0 {
            seconds %= 60;
            if seconds > 0 {
                gettext_f(
                    "{minutes} min {seconds} s",
                    &[
                        ("minutes", &minutes.to_string()),
                        ("seconds", &seconds.to_string()),
                    ],
                )
            } else {
                gettext_f("{minutes} min", &[("minutes", &minutes.to_string())])
            }
        } else {
            gettext_f("{seconds} s", &[("seconds", &seconds.to_string())])
        }
    }
}

/// Returns the Paper Plane data directory (e.g. /home/bob/.local/share/paper-plane).
pub(crate) fn data_dir() -> &'static PathBuf {
    &APPLICATION_OPTS.get().unwrap().data_dir
}

/// Returns the Paper Plane temp directory (e.g. /tmp/paper-plane2-0).
pub(crate) fn temp_dir() -> Option<&'static PathBuf> {
    TEMP_DIR.get()
}

/// Spawn a future on the default `MainContext`
pub(crate) fn spawn<F: Future<Output = ()> + 'static>(fut: F) {
    let ctx = glib::MainContext::default();
    ctx.spawn_local(fut);
}

/// Run a future on the default `MainContext` and block until finished
pub(crate) fn block_on<F: Future>(fut: F) -> F::Output {
    let ctx = glib::MainContext::default();
    ctx.block_on(fut)
}

#[derive(Error, Debug)]
pub(crate) enum DecodeError {
    #[error("I/O error: {0:?}")]
    IoError(std::io::Error),
    #[error("Image decoding error: {0:?}")]
    ImageError(image::error::ImageError),
    #[error("Decoding for this image format is not currently implemented")]
    Unimplemented,
}

pub(crate) fn decode_image_from_path(path: &str) -> Result<gdk::MemoryTexture, DecodeError> {
    use image::DynamicImage::*;

    let dynamic_image = ImageReader::open(path)
        .map_err(DecodeError::IoError)?
        .with_guessed_format()
        .map_err(DecodeError::IoError)?
        .decode()
        .map_err(DecodeError::ImageError)?;
    let (memory_format, layout, data) = match dynamic_image {
        ImageLuma8(_) => {
            let buffer = dynamic_image.to_rgb8();
            (
                gdk::MemoryFormat::R8g8b8,
                buffer.sample_layout(),
                buffer.into_raw(),
            )
        }
        ImageLumaA8(_) => {
            let buffer = dynamic_image.to_rgba8();
            (
                gdk::MemoryFormat::R8g8b8a8,
                buffer.sample_layout(),
                buffer.into_raw(),
            )
        }
        ImageRgb8(buffer) => (
            gdk::MemoryFormat::R8g8b8,
            buffer.sample_layout(),
            buffer.into_raw(),
        ),
        ImageRgba8(buffer) => (
            gdk::MemoryFormat::R8g8b8a8,
            buffer.sample_layout(),
            buffer.into_raw(),
        ),
        _ => return Err(DecodeError::Unimplemented),
    };

    let bytes = glib::Bytes::from_owned(data);
    let texture = gdk::MemoryTexture::new(
        layout.width as i32,
        layout.height as i32,
        memory_format,
        &bytes,
        layout.height_stride,
    );

    Ok(texture)
}

pub(crate) fn snapshot_swipe_pill(
    widget: &impl IsA<gtk::Widget>,
    snapshot: &gtk::Snapshot,
    cx: f32,
    cy: f32,
    diameter: f32,
    bg_color: gdk::RGBA,
    icon_name: &str,
    icon_alpha: f32,
) {
    let rect = graphene::Rect::new(cx - diameter * 0.5, cy - diameter * 0.5, diameter, diameter);
    let rounded = gtk::gsk::RoundedRect::from_rect(rect, diameter * 0.5);
    snapshot.push_rounded_clip(&rounded);
    snapshot.append_color(&bg_color, &rect);
    snapshot.pop();

    let icon_size = (diameter * 0.56).round().max(12.0);
    let theme = gtk::IconTheme::for_display(&widget.display());
    let paintable = theme.lookup_icon(
        icon_name,
        &[],
        icon_size as i32,
        widget.scale_factor().max(1),
        widget.direction(),
        gtk::IconLookupFlags::FORCE_SYMBOLIC,
    );
    snapshot.save();
    snapshot.translate(&graphene::Point::new(
        cx - icon_size * 0.5,
        cy - icon_size * 0.5,
    ));
    paintable.snapshot_symbolic(
        snapshot,
        icon_size as f64,
        icon_size as f64,
        &[gdk::RGBA::new(1.0, 1.0, 1.0, icon_alpha.clamp(0.0, 1.0))],
    );
    snapshot.restore();
}

struct TextureLru {
    entries: HashMap<String, gdk::Texture>,
    order: VecDeque<String>,
    cap: usize,
}

impl TextureLru {
    fn new(cap: usize) -> Self {
        Self {
            entries: HashMap::with_capacity(cap),
            order: VecDeque::with_capacity(cap),
            cap,
        }
    }

    fn get(&self, key: &str) -> Option<gdk::Texture> {
        self.entries.get(key).cloned()
    }

    fn put(&mut self, key: String, texture: gdk::Texture) {
        if self.entries.contains_key(&key) {
            self.entries.insert(key, texture);
            return;
        }
        if self.entries.len() >= self.cap {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            }
        }
        self.order.push_back(key.clone());
        self.entries.insert(key, texture);
    }
}

thread_local! {
    static SMALL_TEXTURE_CACHE: RefCell<TextureLru> = RefCell::new(TextureLru::new(256));
    static MEDIA_TEXTURE_CACHE: RefCell<TextureLru> = RefCell::new(TextureLru::new(32));
}

pub(crate) fn get_cached_small_texture(key: &str) -> Option<gdk::Texture> {
    SMALL_TEXTURE_CACHE.with(|cache| cache.borrow().get(key))
}

pub(crate) fn put_cached_small_texture(key: String, texture: gdk::Texture) {
    SMALL_TEXTURE_CACHE.with(|cache| cache.borrow_mut().put(key, texture));
}

pub(crate) fn get_cached_media_texture(key: &str) -> Option<gdk::Texture> {
    MEDIA_TEXTURE_CACHE.with(|cache| cache.borrow().get(key))
}

pub(crate) fn put_cached_media_texture(key: String, texture: gdk::Texture) {
    MEDIA_TEXTURE_CACHE.with(|cache| cache.borrow_mut().put(key, texture));
}

pub(crate) fn release_media_file(media: gtk::MediaFile) {
    media.set_playing(false);
    media.clear();
}

pub(crate) fn app_settings() -> gio::Settings {
    thread_local! {
        static SETTINGS: std::cell::OnceCell<gio::Settings> = const { std::cell::OnceCell::new() };
    }
    SETTINGS.with(|cell| {
        cell.get_or_init(|| gio::Settings::new(config::APP_ID))
            .clone()
    })
}

pub(crate) fn show_toast<W: IsA<gtk::Widget>>(widget: &W, title: impl Into<glib::GString>) {
    if let Some(overlay) = widget
        .ancestor(adw::ToastOverlay::static_type())
        .and_downcast::<adw::ToastOverlay>()
    {
        overlay.add_toast(
            adw::Toast::builder()
                .title(title)
                .timeout(3)
                .priority(adw::ToastPriority::High)
                .build(),
        );
    }
}

pub(crate) fn ancestor<W: IsA<gtk::Widget>, T: IsA<gtk::Widget>>(widget: &W) -> T {
    widget
        .ancestor(T::static_type())
        .and_downcast::<T>()
        .unwrap()
}

pub(crate) fn unparent_children<W: IsA<gtk::Widget>>(widget: &W) {
    let mut child = widget.first_child();
    while let Some(child_) = child {
        child = child_.next_sibling();
        child_.unparent();
    }
}

pub(crate) struct ChildIter(Option<gtk::Widget>);
impl From<&gtk::Widget> for ChildIter {
    fn from(widget: &gtk::Widget) -> Self {
        Self(widget.first_child())
    }
}
impl Iterator for ChildIter {
    type Item = gtk::Widget;

    fn next(&mut self) -> Option<Self::Item> {
        let r = self.0.take();
        self.0 = r.as_ref().and_then(|widget| widget.next_sibling());
        r
    }
}
