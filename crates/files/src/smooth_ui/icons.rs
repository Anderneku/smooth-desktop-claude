//! Smooth Desktop's Segoe Fluent Icons glyph vocabulary for Explorer.
//! Matches `crates/shell/src/ui.rs` (`g::*`) so every icon matches the bar and menus.
use std::path::Path;

pub const HOME: char = '\u{E80F}';
pub const DESKTOP: char = '\u{E7F4}';
pub const DOWNLOADS: char = '\u{E896}';
pub const DOCUMENTS: char = '\u{E8A5}';
pub const PICTURES: char = '\u{E8B9}';
pub const MUSIC: char = '\u{E8D6}';
pub const VIDEOS: char = '\u{E714}';
pub const ONEDRIVE: char = '\u{E753}';
#[allow(dead_code)]
pub const RECENT: char = '\u{E823}';
#[allow(dead_code)]
pub const STAR: char = '\u{E734}';
#[allow(dead_code)]
pub const STAR_FILL: char = '\u{E735}';
pub const TRASH: char = '\u{E74D}';
pub const PC: char = '\u{E7F4}';
pub const DISK: char = '\u{EDA2}';
pub const NET_DRIVE: char = '\u{E8CE}';
pub const NETWORK: char = '\u{E968}';
#[allow(dead_code)]
pub const PHONE: char = '\u{E8EA}';
pub const TERMINAL: char = '\u{E756}';
pub const CODE: char = '\u{E943}';

pub const BACK: char = '\u{E72B}';
pub const FORWARD: char = '\u{E72A}';
pub const UP: char = '\u{E74A}';
pub const REFRESH: char = '\u{E72C}';
pub const ADD: char = '\u{E710}';
pub const CUT: char = '\u{E8C6}';
pub const COPY: char = '\u{E8C8}';
pub const PASTE: char = '\u{E77F}';
pub const RENAME: char = '\u{E8AC}';
pub const DELETE: char = '\u{E74D}';
pub const SEARCH: char = '\u{E721}';
pub const VIEW_DETAILS: char = '\u{E8FD}';
pub const VIEW_GRID: char = '\u{E80A}';
pub const VIEW_LIST: char = '\u{E8FD}';
pub const INFO: char = '\u{E946}';
pub const MORE: char = '\u{E712}';
pub const SORT: char = '\u{E8CB}';

pub const CHEV_RIGHT: char = '\u{E76C}';
pub const CHEV_DOWN: char = '\u{E70D}';
pub const CHEV_UP: char = '\u{E70E}';
pub const CLOSE: char = '\u{E711}';
pub const CHECK: char = '\u{E73E}';
pub const MINIMIZE: char = '\u{E921}';
pub const MAXIMIZE: char = '\u{E922}';
pub const RESTORE: char = '\u{E923}';

pub const FOLDER: char = '\u{E8B7}';
pub const FOLDER_OPEN: char = '\u{E838}';
pub const FILE: char = '\u{E8A5}';
pub const ARCHIVE: char = '\u{F012}';
pub const LINK: char = '\u{E71B}';
pub const OPEN: char = '\u{E8A7}';
pub const OPEN_WITH: char = '\u{E7AC}';
pub const SHIELD: char = '\u{EA18}';
pub const EDIT: char = '\u{E70F}';
pub const PIN: char = '\u{E718}';
pub const UNPIN: char = '\u{E77A}';
pub const HIDE: char = '\u{ED1A}';
pub const EYE: char = '\u{E7B3}';
#[allow(dead_code)]
pub const SHARE: char = '\u{E72D}';
#[allow(dead_code)]
pub const CALC: char = '\u{E9D9}';
#[allow(dead_code)]
pub const CHECKSUM: char = '\u{E928}';
pub const SETTINGS: char = '\u{E713}';
#[allow(dead_code)]
pub const GLOBE: char = '\u{E774}';
#[allow(dead_code)]
pub const COLOR_TAG: char = '\u{E8EC}';

/// Semantic Fluent icon glyph for a sidebar known folder path.
pub fn known_folder_glyph(path: &Path, fallback_name: &str) -> char {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    let name = fallback_name.to_ascii_lowercase();
    if lower.ends_with("\\desktop") || name == "desktop" {
        DESKTOP
    } else if lower.ends_with("\\downloads") || name == "downloads" {
        DOWNLOADS
    } else if lower.ends_with("\\documents") || name == "documents" {
        DOCUMENTS
    } else if lower.ends_with("\\pictures") || name == "pictures" {
        PICTURES
    } else if lower.ends_with("\\music") || name == "music" {
        MUSIC
    } else if lower.ends_with("\\videos") || name == "videos" {
        VIDEOS
    } else if lower.contains("onedrive") {
        ONEDRIVE
    } else {
        FOLDER
    }
}

/// Fluent icon glyph for a file item by directory flag and extension.
pub fn file_glyph(name: &str, is_dir: bool) -> char {
    if is_dir {
        return FOLDER;
    }
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico" | "svg" | "tif" | "tiff" | "avif" | "heic" | "jxl" | "hdr" | "exr" | "psd" => PICTURES,
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "m4v" | "mpg" | "mpeg" | "ts" => VIDEOS,
        "mp3" | "wav" | "flac" | "ogg" | "opus" | "m4a" | "aac" | "wma" => MUSIC,
        "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "bz2" | "zst" => ARCHIVE,
        "rs" | "js" | "tsx" | "jsx" | "py" | "go" | "c" | "cpp" | "h" | "hpp" | "cs" | "java" | "json" | "toml" | "yaml" | "yml" | "xml" | "html" | "css" | "sql" | "sh" | "ps1" | "bat" | "cmd" => CODE,
        "exe" | "msi" | "appx" | "msix" => '\u{E756}',
        "lnk" | "url" => LINK,
        "pdf" | "doc" | "docx" | "rtf" | "odt" | "txt" | "md" | "log" | "csv" | "xls" | "xlsx" | "ppt" | "pptx" => FILE,
        _ => FILE,
    }
}

/// True if a file extension typically produces a real visual thumbnail.
pub fn wants_thumbnail(name: &str, is_dir: bool) -> bool {
    if is_dir {
        return false;
    }
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico" | "tif" | "tiff" | "avif" | "heic"
            | "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "m4v"
            | "pdf" | "svg"
    )
}
