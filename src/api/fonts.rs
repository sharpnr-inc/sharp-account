//! `GET /fonts/{file}`: Archivo, the brand's heading and wordmark face.
//!
//! The brand (assets/brand/README.md) sets the Sharp-Account wordmark in
//! Archivo ExtraBold. Few computers have Archivo installed, so without these
//! files every heading fell back to the system sans. The files are compiled
//! into the binary, like the stylesheets and the favicon, and served from our
//! own origin, which is all the CSP's `font-src 'self'` allows.
//!
//! Archivo is a variable font: one file per character subset covers every
//! weight the pages use (700 to 800). base.css declares both subsets with
//! `unicode-range`, so a page with only Latin text downloads one file.
//! Archivo is © The Archivo Project Authors, under the SIL Open Font License
//! (assets/fonts/OFL.txt).
//!
//! Only the files listed in [`FONTS`] exist; any other name is a 404, so the
//! path can never reach the filesystem.

use axum::{
    extract::Path,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};

/// Every font file, by the name it is served under.
const FONTS: &[(&str, &[u8])] = &[
    (
        "archivo-latin.woff2",
        include_bytes!("../../assets/fonts/archivo-latin.woff2"),
    ),
    (
        "archivo-latin-ext.woff2",
        include_bytes!("../../assets/fonts/archivo-latin-ext.woff2"),
    ),
];

pub async fn font(Path(file): Path<String>) -> Response {
    let Some((_, bytes)) = FONTS.iter().find(|(name, _)| *name == file) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    (
        [
            (header::CONTENT_TYPE, HeaderValue::from_static("font/woff2")),
            // A font file never changes under the same name (a new version
            // would get a new one), so browsers may keep it for a year.
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=31536000, immutable"),
            ),
        ],
        *bytes,
    )
        .into_response()
}
