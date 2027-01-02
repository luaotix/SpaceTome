// Adapted with modifications from QcClip (mosheng1/QcClip), Apache-2.0.
// Upstream dff0f507b13b2c8b505b09362cdbf540e446621c. See vendor/qcclip for notices.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ClipboardFormatConfig {
    pub all: bool,
    pub names: Vec<String>,
}

impl Default for ClipboardFormatConfig {
    fn default() -> Self {
        Self {
            all: false,
            names: [
                "CF_UNICODETEXT",
                "CF_TEXT",
                "CF_OEMTEXT",
                "CF_HDROP",
                "HTML Format",
                "Rich Text Format",
                "PNG",
                "APNG",
                "AVIF",
                "image/avif",
                "image/apng",
                "WEBP",
                "JPEG",
                "JPG",
                "GIF",
                "BMP",
                "TIFF",
                "TIF",
                "ICO",
                "CF_DIBV5",
                "CF_DIB",
                "CF_TIFF",
                "JFIF",
                "text/html",
                "text/plain",
                "text/plain;charset=utf-8",
                "UniformResourceLocatorW",
                "UniformResourceLocator",
                "text/uri-list",
                "text/x-moz-url",
                "text/rtf",
                "application/rtf",
                "image/png",
                "image/webp",
                "image/jpeg",
                "image/bmp",
                "image/tiff",
                "image/gif",
                "image/x-icon",
                "image/vnd.microsoft.icon",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        }
    }
}

impl ClipboardFormatConfig {
    pub fn includes(&self, native_name: &str) -> bool {
        self.all
            || self
                .names
                .iter()
                .any(|name| name.eq_ignore_ascii_case(native_name))
    }
}
