//! Application-owned presentation roles built from GPUI Kit theme tokens.
//!
//! GPUI Kit's generic semantic tokens cover surfaces and text, while its color
//! families carry the status/category hues used here. Keeping the mapping in
//! one module prevents rows and navigation from inventing local colors.

use crate::model::Status;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{App, Hsla};

/// A quiet tinted surface with readable text and a subtle matching boundary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Tint {
    pub background: Hsla,
    pub foreground: Hsla,
    pub border: Hsla,
}

impl Tint {
    fn new(foreground: Hsla, background: Hsla) -> Self {
        Self {
            background,
            foreground,
            border: foreground.opacity(0.26),
        }
    }

    pub(crate) fn neutral(cx: &App) -> Self {
        Self::new(cx.theme().secondary_foreground, cx.theme().secondary)
    }

    fn blue(cx: &App) -> Self {
        Self::new(cx.theme().blue, cx.theme().blue_light)
    }

    fn green(cx: &App) -> Self {
        Self::new(cx.theme().green, cx.theme().green_light)
    }

    fn gold(cx: &App) -> Self {
        Self::new(cx.theme().yellow, cx.theme().yellow_light)
    }

    fn cyan(cx: &App) -> Self {
        Self::new(cx.theme().cyan, cx.theme().cyan_light)
    }

    fn purple(cx: &App) -> Self {
        Self::new(cx.theme().magenta, cx.theme().magenta_light)
    }

    fn danger(cx: &App) -> Self {
        Self::new(cx.theme().danger, cx.theme().red_light)
    }
}

/// Status color supports scanning, but the label remains the primary cue.
pub(crate) fn status_tint(status: &Status, cx: &App) -> Tint {
    match status {
        Status::Active => Tint::blue(cx),
        Status::Done => Tint::green(cx),
        Status::Paused => Tint::gold(cx),
        Status::Queued => Tint::cyan(cx),
        Status::Error => Tint::danger(cx),
        Status::Canceled | Status::Unknown(_) => Tint::neutral(cx),
    }
}

/// Broad file classes keep type recognition useful without giving every
/// extension its own color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FileKind {
    Media,
    Archive,
    Installer,
    Document,
    Other,
}

impl FileKind {
    pub(crate) fn from_extension(extension: &str) -> Self {
        let extension = extension.trim_start_matches('.').to_ascii_lowercase();
        match extension.as_str() {
            "mp4" | "mkv" | "avi" | "mov" | "webm" | "m4v" | "mp3" | "ogg" | "flac" | "wav"
            | "m4a" | "aac" | "opus" | "jpg" | "jpeg" | "png" | "gif" | "webp" | "svg" => {
                Self::Media
            }
            "zip" | "7z" | "rar" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "iso" | "img" => {
                Self::Archive
            }
            "apk" | "exe" | "msi" | "appimage" | "deb" | "rpm" | "dmg" | "pkg" => Self::Installer,
            "pdf" | "doc" | "docx" | "txt" | "md" | "rtf" | "odt" | "xls" | "xlsx" | "csv"
            | "ppt" | "pptx" => Self::Document,
            _ => Self::Other,
        }
    }

    pub(crate) fn tint(self, cx: &App) -> Tint {
        match self {
            Self::Media => Tint::purple(cx),
            Self::Archive => Tint::blue(cx),
            Self::Installer => Tint::cyan(cx),
            Self::Document | Self::Other => Tint::neutral(cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_kind_recognizes_categories_case_insensitively() {
        for extension in ["MP4", "mp3", ".PNG"] {
            assert_eq!(FileKind::from_extension(extension), FileKind::Media);
        }
        for extension in ["ZIP", "tar", "gz"] {
            assert_eq!(FileKind::from_extension(extension), FileKind::Archive);
        }
        for extension in ["APK", "AppImage", "deb"] {
            assert_eq!(FileKind::from_extension(extension), FileKind::Installer);
        }
        assert_eq!(FileKind::from_extension("PDF"), FileKind::Document);
        assert_eq!(FileKind::from_extension(""), FileKind::Other);
        assert_eq!(FileKind::from_extension("unknown"), FileKind::Other);
    }
}
