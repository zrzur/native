//! Files in the composer (the web's `FileCarousel` and `onFiles` in
//! `Composition.tsx`): adding from the file picker, a paste or a drop,
//! the size check, and the removable tiles above the message box.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    AnyElement, ClipboardEntry, ClipboardItem, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, StyledImage, div, img, px,
};
use gpui_component::{Icon, h_flex, v_flex};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::Arg;

use crate::state::{FileSource, OutgoingFile};
use crate::theme::Palette;

/// A file waiting in the composer, with its picture when it is an image.
#[derive(Clone)]
pub struct ComposerFile {
    pub file: OutgoingFile,
    /// Pasted image data, drawn without a file on disk.
    pub image: Option<Arc<gpui::Image>>,
}

impl ComposerFile {
    pub fn is_image(&self) -> bool {
        self.file.content_type.starts_with("image/")
    }
}

/// The MIME type by extension (the file server checks the real type).
pub fn content_type(name: &str) -> &'static str {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "mp3" => "audio/mpeg",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "m4a" => "audio/mp4",
        "txt" | "log" | "md" => "text/plain",
        "json" => "application/json",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

/// Files on disk to composer files (folders and unreadable paths skipped).
pub fn from_paths(paths: &[PathBuf]) -> Vec<ComposerFile> {
    paths
        .iter()
        .filter_map(|path| {
            let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
            let name = path.file_name()?.to_string_lossy().into_owned();
            Some(ComposerFile {
                file: OutgoingFile {
                    content_type: content_type(&name).to_owned(),
                    name,
                    size: meta.len(),
                    source: FileSource::Path(path.clone()),
                },
                image: None,
            })
        })
        .collect()
}

/// Images and files on the clipboard (a screenshot, copied files).
pub fn from_clipboard(item: &ClipboardItem) -> Vec<ComposerFile> {
    let mut out = Vec::new();
    for entry in item.entries() {
        match entry {
            // (G-026) a browser pastes a screenshot as `image.png`; Windows
            // hands over a bitmap (BMP, ten times the size), so anything
            // but PNG, JPEG, GIF and WebP is turned into a PNG first
            ClipboardEntry::Image(image) => {
                let (format, bytes, picture) = match pasted_as_png(image) {
                    Some(png) => {
                        let picture = gpui::Image::from_bytes(gpui::ImageFormat::Png, png.clone());
                        (gpui::ImageFormat::Png, png, picture)
                    }
                    None => (image.format(), image.bytes().to_vec(), image.clone()),
                };
                let bytes = Arc::new(bytes);
                out.push(ComposerFile {
                    file: OutgoingFile {
                        name: format!("image.{}", format.extension()),
                        size: bytes.len() as u64,
                        content_type: format.mime_type().to_owned(),
                        source: FileSource::Bytes(bytes),
                    },
                    image: Some(Arc::new(picture)),
                });
            }
            ClipboardEntry::ExternalPaths(paths) => out.extend(from_paths(paths.paths())),
            ClipboardEntry::String(_) => {}
        }
    }
    out
}

/// A pasted picture in a format the web would not get from a browser
/// (BMP, TIFF, ICO, PNM) as PNG bytes; `None` when it is already PNG, JPEG,
/// GIF, WebP or SVG, or cannot be read.
fn pasted_as_png(image: &gpui::Image) -> Option<Vec<u8>> {
    use gpui::ImageFormat as F;
    let format = match image.format() {
        F::Png | F::Jpeg | F::Gif | F::Webp | F::Svg => return None,
        F::Bmp => image::ImageFormat::Bmp,
        F::Tiff => image::ImageFormat::Tiff,
        F::Ico => image::ImageFormat::Ico,
        F::Pnm => image::ImageFormat::Pnm,
    };
    to_png(image.bytes(), format)
}

/// Decodes `bytes` and writes them as PNG.
fn to_png(bytes: &[u8], format: image::ImageFormat) -> Option<Vec<u8>> {
    let picture = image::load_from_memory_with_format(bytes, format).ok()?;
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

#[cfg(test)]
mod paste_tests {
    use super::*;

    #[test]
    fn a_pasted_bitmap_becomes_png() {
        // a 2 x 1 picture written as BMP, the way Windows hands it over
        let picture = image::RgbImage::from_raw(2, 1, vec![255, 0, 0, 0, 0, 255]).unwrap();
        let mut bmp = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(picture)
            .write_to(&mut bmp, image::ImageFormat::Bmp)
            .unwrap();
        let png = pasted_as_png(&gpui::Image::from_bytes(
            gpui::ImageFormat::Bmp,
            bmp.into_inner(),
        ))
        .unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let back = image::load_from_memory_with_format(&png, image::ImageFormat::Png).unwrap();
        assert_eq!((back.width(), back.height()), (2, 1));
        // PNG stays as it is
        assert!(pasted_as_png(&gpui::Image::from_bytes(gpui::ImageFormat::Png, png)).is_none());
    }
}

/// Sizes as the web writes them (`humanFileSize`): decimal units, at
/// most two decimals, the language's decimal mark, Latin digits.
pub fn human_size(bytes: u64) -> String {
    let number = |v: f64| {
        let text = format!("{:.2}", v);
        let text = text.trim_end_matches('0').trim_end_matches('.').to_owned();
        match zrzur_i18n::locale().code() {
            "de" | "fr" | "es" | "ru" => text.replace('.', ","),
            _ => text,
        }
    };
    let b = bytes as f64;
    with_unit(if b >= 1e6 {
        format!("{} MB", number(b / 1e6))
    } else if b >= 1e3 {
        format!("{} KB", number(b / 1e3))
    } else {
        format!("{bytes} B")
    })
}

/// A size ("4 MB") with the unit as the language writes it, the same as in
/// the catalogs ("{0} Mo", "{0} МБ")
pub fn with_unit(size: String) -> String {
    unit_in(size, zrzur_i18n::locale().code())
}

fn unit_in(size: String, code: &str) -> String {
    let Some((number, unit)) = size.rsplit_once(' ') else {
        return size;
    };
    let Some(at) = ["B", "KB", "MB", "GB"]
        .iter()
        .position(|u| u.eq_ignore_ascii_case(unit))
    else {
        return size;
    };
    let units = match code {
        "ar" => ["بايت", "ك.ب", "م.ب", "ج.ب"],
        "fr" => ["o", "Ko", "Mo", "Go"],
        "ru" => ["Б", "КБ", "МБ", "ГБ"],
        _ => return size,
    };
    format!("{number} {}", units[at])
}

/// Splits files into those under the limit and the error for the rest,
/// with the web's title and words (`onFiles` in `Composition.tsx`).
pub fn check_sizes(
    files: Vec<ComposerFile>,
    max: u64,
) -> (Vec<ComposerFile>, Option<(String, String)>) {
    let (ok, rejected): (Vec<_>, Vec<_>) = files.into_iter().partition(|f| f.file.size <= max);
    let max_text = human_size(max);
    let error = match rejected.as_slice() {
        [] => None,
        [one] => Some((
            zrzur_i18n::t("File too large").into_owned(),
            zrzur_i18n::t_args(
                "\"{0}\" is {fileSize}. You can send files up to {maxSizeFormatted}. Make it smaller or share a link to it instead.",
                &[
                    ("0", super::arg(one.file.name.clone())),
                    ("fileSize", super::arg(human_size(one.file.size))),
                    ("maxSizeFormatted", super::arg(max_text)),
                ],
            ),
        )),
        many => Some((
            zrzur_i18n::t("Files too large").into_owned(),
            zrzur_i18n::t_args(
                "{0} files are larger than {maxSizeFormatted} and were not added. Make them smaller or share links to them instead.",
                &[
                    ("0", Arg::Int(many.len() as i64)),
                    ("maxSizeFormatted", super::arg(max_text)),
                ],
            ),
        )),
    };
    (ok, error)
}

/// The icon for a file by its type (the web's `fileIcon`).
pub fn file_icon(content_type: &str) -> L {
    if content_type.starts_with("image/") {
        L::FileImage
    } else if content_type.starts_with("video/") {
        L::FilePlay
    } else if content_type.starts_with("audio/") {
        L::FileMusic
    } else if content_type.starts_with("text/") {
        L::FileText
    } else {
        L::File
    }
}

/// The picture or icon of a composer file, `size` px square.
pub fn preview(file: &ComposerFile, size: f32, p: &Palette) -> AnyElement {
    let picture = match (&file.image, &file.file.source) {
        (Some(image), _) => Some(img(image.clone())),
        (None, FileSource::Path(path)) if file.is_image() => Some(img(path.clone())),
        _ => None,
    };
    match picture {
        Some(i) => i
            .size(px(size))
            .rounded(px(6.))
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        None => div()
            .size(px(size))
            .flex()
            .items_center()
            .justify_center()
            // no fill behind a bare type icon (Maher 2026-12-15: no icon tiles)
            .child(
                Icon::new(file_icon(&file.file.content_type))
                    .size(px(28.))
                    .text_color(p.fg_secondary),
            )
            .into_any_element(),
    }
}

/// One tile of the carousel: picture, name, size and a remove button.
pub fn tile(
    ix: usize,
    file: &ComposerFile,
    p: &Palette,
    on_remove: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let name = file.file.name.clone();
    v_flex()
        .id(SharedString::from(format!("composer-file:{ix}")))
        .relative()
        .w(px(132.))
        .p_2()
        .gap_1()
        .rounded(px(8.))
        .bg(p.card)
        .border_1()
        .border_color(p.border_soft)
        .child(div().flex().justify_center().child(preview(file, 116., p)))
        .child(
            div()
                .text_xs()
                .text_color(p.fg_primary)
                .truncate()
                .child(name.clone()),
        )
        .child(
            div()
                .text_xs()
                .text_color(p.fg_muted)
                .child(human_size(file.file.size)),
        )
        .child(
            div()
                .id(SharedString::from(format!("composer-file-remove:{ix}")))
                .absolute()
                .top(px(-6.))
                .right(px(-6.))
                .size(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.)) // (lane buttons) no icon in a circle
                .bg(p.boxed)
                .border_1()
                .border_color(p.float_border)
                .cursor_pointer()
                .hover(|d| d.bg(p.danger))
                .tooltip({
                    let label = super::tf("Remove {0}", &[super::arg(name)]);
                    move |window, cx| crate::ui::kit::tooltip::tooltip(label.clone())(window, cx)
                })
                .on_click(move |_, window, cx| on_remove(window, cx))
                .child(Icon::new(L::X).size(px(12.))),
        )
        .into_any_element()
}

/// The row of tiles above the message box.
pub fn carousel(tiles: Vec<AnyElement>, p: &Palette) -> impl IntoElement {
    h_flex() // ltr-ok: scroll row (GPUI cannot scroll a reversed row; see rtlfix report)
        .id("composer-files")
        .w_full()
        .gap_3()
        .px_3()
        .pt_3()
        .pb_2()
        .rounded_t(px(8.))
        .bg(p.bg_input)
        .border_b_1()
        .border_color(p.border_soft)
        .overflow_x_scroll()
        .children(tiles)
}

#[cfg(test)]
mod unit_tests {
    use super::unit_in;

    #[test]
    fn a_size_carries_the_unit_of_the_language() {
        let of = |code| unit_in("4 MB".to_owned(), code);
        assert_eq!((of("en"), of("de")), ("4 MB".to_owned(), "4 MB".to_owned()));
        assert_eq!(
            (of("fr"), of("ru"), of("ar")),
            ("4 Mo".to_owned(), "4 МБ".to_owned(), "4 م.ب".to_owned())
        );
        assert_eq!(unit_in("12 B".to_owned(), "fr"), "12 o");
        assert_eq!(unit_in("nothing".to_owned(), "fr"), "nothing");
    }
}
