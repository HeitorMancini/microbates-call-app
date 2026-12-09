use super::UiOtaError;
#[cfg(any(not(dev), test))]
use super::UiSelection;
#[cfg(any(not(dev), test))]
use std::fs;
use std::path::{Path, PathBuf};
#[cfg(any(not(dev), test))]
use tauri::http::{header, Response, StatusCode};
#[cfg(not(dev))]
use tauri::Manager;
use tauri::WebviewUrl;

pub fn app_webview_url() -> WebviewUrl {
    WebviewUrl::App("index.html".into())
}

#[cfg(not(dev))]
pub fn register(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    // Override the built-in handler without changing the app origin or its WebView storage.
    builder.register_uri_scheme_protocol("tauri", |context, request| {
        if request.uri().host() != Some("localhost") {
            return response(StatusCode::NOT_FOUND, Vec::new(), "text/plain", None);
        }
        let app = context.app_handle();
        let selection = app.state::<UiSelection>();
        let csp = app
            .config()
            .app
            .security
            .csp
            .as_ref()
            .map(ToString::to_string);
        let resolver = app.asset_resolver();
        serve_selection(
            &selection,
            request.uri().path(),
            |path| {
                let wanted = format!("/{path}");
                resolver
                    .iter()
                    .any(|(key, _)| key.as_ref() == wanted.as_str())
            },
            |path| {
                resolver
                    .get(path.to_owned())
                    .map(|asset| (asset.bytes, asset.mime_type, asset.csp_header))
            },
            csp.as_deref(),
        )
    })
}

fn decode_path(path: &str) -> Result<String, UiOtaError> {
    let bytes = path.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let pair = bytes
                .get(index + 1..index + 3)
                .ok_or(UiOtaError::InvalidPath)?;
            let digit = |byte: u8| (byte as char).to_digit(16).map(|value| value as u8);
            let value = digit(pair[0])
                .zip(digit(pair[1]))
                .map(|(high, low)| high * 16 + low)
                .ok_or(UiOtaError::InvalidPath)?;
            if matches!(value, b'/' | b'\\' | b'.' | b':' | b'%') {
                return Err(UiOtaError::InvalidPath);
            }
            decoded.push(value);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).map_err(|_| UiOtaError::InvalidPath)
}

fn normalize_request_path(path: &str) -> Result<String, UiOtaError> {
    let path = decode_path(path)?;
    let relative = path.strip_prefix('/').ok_or(UiOtaError::InvalidPath)?;
    if relative.starts_with('/') || relative.contains('\\') || relative.contains("//") {
        return Err(UiOtaError::InvalidPath);
    }
    let mut parts = Vec::new();
    for part in relative.trim_end_matches('/').split('/') {
        if part.is_empty() {
            if relative.is_empty() {
                return Ok("index.html".into());
            }
            return Err(UiOtaError::InvalidPath);
        }
        if part == "."
            || part == ".."
            || part.contains(':')
            || part
                .chars()
                .any(|character| character.is_control() || matches!(character, '?' | '#'))
        {
            return Err(UiOtaError::InvalidPath);
        }
        parts.push(part);
    }
    if path.ends_with('/') {
        parts.push("index.html");
    }
    Ok(parts.join("/"))
}

pub fn resolve_cache_file(root: &Path, request_path: &str) -> Result<PathBuf, UiOtaError> {
    let relative = normalize_request_path(request_path)?;
    let file = root.join(relative);
    if file.is_dir() {
        Ok(file.join("index.html"))
    } else {
        Ok(file)
    }
}

#[cfg(any(not(dev), test))]
fn mime_for_path(path: &str) -> &'static str {
    let extension = Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "wasm" => "application/wasm",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(any(not(dev), test))]
fn response(
    status: StatusCode,
    bytes: Vec<u8>,
    mime: &str,
    csp: Option<&str>,
) -> Response<Vec<u8>> {
    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime);
    if let Some(csp) = csp {
        builder = builder.header(header::CONTENT_SECURITY_POLICY, csp);
    }
    builder.body(bytes).expect("valid local asset response")
}

#[cfg(any(not(dev), test))]
fn resolve_bundled_asset(path: &str, exists: impl Fn(&str) -> bool) -> Option<String> {
    if exists(path) {
        Some(path.to_owned())
    } else {
        let index = format!("{path}/index.html");
        exists(&index).then_some(index)
    }
}

#[cfg(any(not(dev), test))]
fn serve_selection(
    selection: &UiSelection,
    request_path: &str,
    bundle_exists: impl Fn(&str) -> bool,
    bundle_reader: impl FnOnce(&str) -> Option<(Vec<u8>, String, Option<String>)>,
    csp: Option<&str>,
) -> Response<Vec<u8>> {
    let relative = match normalize_request_path(request_path) {
        Ok(path) => path,
        Err(_) => return response(StatusCode::BAD_REQUEST, Vec::new(), "text/plain", None),
    };
    match selection {
        UiSelection::Cached(root) => {
            let file = match resolve_cache_file(root, request_path) {
                Ok(file) => file,
                Err(_) => return response(StatusCode::BAD_REQUEST, Vec::new(), "text/plain", None),
            };
            let canonical = match fs::canonicalize(&file) {
                Ok(file) if file.starts_with(root) && file.is_file() => file,
                _ => return response(StatusCode::NOT_FOUND, Vec::new(), "text/plain", None),
            };
            match fs::read(&canonical) {
                Ok(bytes) => {
                    let mime = mime_for_path(&canonical.to_string_lossy());
                    response(
                        StatusCode::OK,
                        bytes,
                        mime,
                        if mime.starts_with("text/html") {
                            csp
                        } else {
                            None
                        },
                    )
                }
                Err(_) => response(StatusCode::NOT_FOUND, Vec::new(), "text/plain", None),
            }
        }
        UiSelection::Bundled => match resolve_bundled_asset(&relative, bundle_exists)
            .and_then(|path| bundle_reader(&path))
        {
            Some((bytes, mime, asset_csp)) => {
                response(StatusCode::OK, bytes, &mime, asset_csp.as_deref())
            }
            None => response(StatusCode::NOT_FOUND, Vec::new(), "text/plain", None),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, fs, path::Path};

    fn cache_root() -> tempfile::TempDir {
        fs::create_dir_all("target").unwrap();
        tempfile::tempdir_in("target").unwrap()
    }

    #[test]
    fn maps_safe_paths_and_directory_indexes_within_root() {
        let cache = cache_root();
        let root = cache.path().canonicalize().unwrap();
        fs::create_dir(root.join("docs")).unwrap();
        assert_eq!(
            resolve_cache_file(&root, "/assets/main.js").unwrap(),
            root.join("assets/main.js")
        );
        assert_eq!(
            resolve_cache_file(&root, "/missing").unwrap(),
            root.join("missing")
        );
        assert_eq!(
            resolve_cache_file(&root, "/").unwrap(),
            root.join("index.html")
        );
        for directory in ["/docs", "/docs/"] {
            assert_eq!(
                resolve_cache_file(&root, directory).unwrap(),
                root.join("docs/index.html")
            );
        }
    }

    #[test]
    fn rejects_traversal_encodings_and_windows_path_forms() {
        let root = Path::new("C:\\ui");
        for path in [
            "/../secret",
            "/%2e%2e/secret",
            "/.%2e/secret",
            "/%252e%252e/secret",
            "/assets/%2fsecret",
            "/assets%5csecret",
            "/assets/%00secret",
            "/assets/./file",
            "/assets//file",
            "//server/share",
            "/C:/Windows/win.ini",
            "/C%3a/Windows",
            "/assets/file:stream",
            "/assets\\file",
            "C:\\Windows\\win.ini",
            "C:/Windows/win.ini",
            "\\\\?\\C:\\Windows",
        ] {
            assert!(resolve_cache_file(root, path).is_err(), "{path}");
        }
    }

    #[test]
    fn strips_url_query_and_fragment_before_resolving_and_decodes_safe_names() {
        let cache = cache_root();
        let root = cache.path().canonicalize().unwrap();
        let url = reqwest::Url::parse("tauri://localhost/assets/a%20b.js?v=2#part").unwrap();
        assert_eq!(
            resolve_cache_file(&root, url.path()).unwrap(),
            root.join("assets/a b.js")
        );
        let uri: tauri::http::Uri = "tauri://localhost/assets/main.js?v=2".parse().unwrap();
        assert_eq!(
            resolve_cache_file(&root, uri.path()).unwrap(),
            root.join("assets/main.js")
        );
    }

    #[test]
    fn assigns_content_types_with_safe_fallback() {
        for (file, expected) in [
            ("index.html", "text/html; charset=utf-8"),
            ("index.HTML", "text/html; charset=utf-8"),
            ("assets/main.js", "text/javascript; charset=utf-8"),
            ("assets/main.JS", "text/javascript; charset=utf-8"),
            ("assets/main.css", "text/css; charset=utf-8"),
            ("assets/main.CSS", "text/css; charset=utf-8"),
            ("assets/logo.svg", "image/svg+xml"),
            ("assets/font.woff2", "font/woff2"),
            ("assets/logo.png", "image/png"),
            ("assets/no-extension", "application/octet-stream"),
        ] {
            assert_eq!(mime_for_path(file), expected, "{file}");
        }
    }

    #[cfg(dev)]
    #[test]
    fn dev_windows_keep_the_tauri_app_url() {
        assert_eq!(app_webview_url(), WebviewUrl::App("index.html".into()));
    }

    #[cfg(not(dev))]
    #[test]
    fn bundled_windows_keep_the_tauri_app_origin() {
        assert_eq!(app_webview_url(), WebviewUrl::App("index.html".into()));
    }

    #[test]
    fn bundled_assets_use_the_normalized_path_and_original_headers() {
        let path_seen = RefCell::new(None);
        let response = serve_selection(
            &UiSelection::Bundled,
            "/assets/a%20b.js",
            |path| path == "assets/a b.js",
            |path| {
                path_seen.replace(Some(path.to_owned()));
                Some((
                    b"bundled javascript".to_vec(),
                    "text/javascript".to_owned(),
                    None,
                ))
            },
            None,
        );
        assert_eq!(path_seen.into_inner().as_deref(), Some("assets/a b.js"));
        assert_eq!(response.status(), tauri::http::StatusCode::OK);
        assert_eq!(response.body(), b"bundled javascript");
        assert_eq!(response.headers()["content-type"], "text/javascript");
        assert!(!response.headers().contains_key("content-security-policy"));
    }

    #[test]
    fn bundled_html_preserves_tauris_csp() {
        let response = serve_selection(
            &UiSelection::Bundled,
            "/",
            |path| path == "index.html",
            |path| {
                assert_eq!(path, "index.html");
                Some((
                    b"<h1>bundle</h1>".to_vec(),
                    "text/html".to_owned(),
                    Some("default-src 'self'".to_owned()),
                ))
            },
            None,
        );
        assert_eq!(response.body(), b"<h1>bundle</h1>");
        assert_eq!(
            response.headers()["content-security-policy"],
            "default-src 'self'"
        );
    }

    #[test]
    fn missing_bundled_javascript_cannot_be_served_as_html() {
        let response = serve_selection(
            &UiSelection::Bundled,
            "/assets/missing.js",
            |_| false,
            |path| {
                assert_eq!(path, "assets/missing.js");
                Some((
                    b"<html>index fallback</html>".to_vec(),
                    "text/html".to_owned(),
                    None,
                ))
            },
            None,
        );
        assert_eq!(response.status(), tauri::http::StatusCode::NOT_FOUND);
    }

    #[test]
    fn bundled_directory_index_must_exist_before_it_is_served() {
        let response = serve_selection(
            &UiSelection::Bundled,
            "/docs",
            |path| path == "docs/index.html",
            |path| {
                assert_eq!(path, "docs/index.html");
                Some((b"<h1>docs</h1>".to_vec(), "text/html".to_owned(), None))
            },
            None,
        );
        assert_eq!(response.status(), tauri::http::StatusCode::OK);
        assert_eq!(response.body(), b"<h1>docs</h1>");
    }

    #[test]
    fn a_missing_cached_asset_is_404_and_never_uses_bundle() {
        let cache = cache_root();
        let response = serve_selection(
            &UiSelection::Cached(cache.path().canonicalize().unwrap()),
            "/missing.js",
            |_| panic!("cache must not inspect bundled paths"),
            |_| panic!("cache must never fall back into the bundle"),
            None,
        );
        assert_eq!(response.status(), tauri::http::StatusCode::NOT_FOUND);
    }

    #[test]
    fn invalid_bundle_paths_never_reach_the_asset_resolver() {
        for path in [
            "/../secret",
            "/%2e%2e/secret",
            "/assets//main.js",
            "/C:/Windows",
        ] {
            let response = serve_selection(
                &UiSelection::Bundled,
                path,
                |_| panic!("invalid path must not inspect bundle"),
                |_| panic!("invalid path must not reach bundle reader"),
                None,
            );
            assert_eq!(response.status(), tauri::http::StatusCode::BAD_REQUEST);
        }
    }

    #[test]
    fn cached_html_uses_its_bytes_and_the_app_csp() {
        let cache = cache_root();
        fs::write(cache.path().join("index.html"), b"<h1>cached</h1>").unwrap();
        let response = serve_selection(
            &UiSelection::Cached(cache.path().canonicalize().unwrap()),
            "/",
            |_| panic!("cache must not inspect bundled paths"),
            |_| panic!("cache must never use bundle"),
            Some("default-src 'self'; connect-src 'self' ipc:"),
        );
        assert_eq!(response.status(), tauri::http::StatusCode::OK);
        assert_eq!(response.body(), b"<h1>cached</h1>");
        assert_eq!(
            response.headers()["content-type"],
            "text/html; charset=utf-8"
        );
        assert_eq!(
            response.headers()["content-security-policy"],
            "default-src 'self'; connect-src 'self' ipc:"
        );
    }

    #[test]
    fn cached_directory_without_a_trailing_slash_is_served_as_html() {
        let cache = cache_root();
        fs::create_dir(cache.path().join("docs")).unwrap();
        fs::write(cache.path().join("docs/index.html"), b"<h1>docs</h1>").unwrap();
        let response = serve_selection(
            &UiSelection::Cached(cache.path().canonicalize().unwrap()),
            "/docs",
            |_| panic!("cache must not inspect bundled paths"),
            |_| panic!("cache must never use bundle"),
            None,
        );
        assert_eq!(response.status(), tauri::http::StatusCode::OK);
        assert_eq!(response.body(), b"<h1>docs</h1>");
        assert_eq!(
            response.headers()["content-type"],
            "text/html; charset=utf-8"
        );
    }

    #[cfg(unix)]
    #[test]
    fn cached_symlink_outside_startup_root_is_not_served() {
        let cache = cache_root();
        let outside = cache_root();
        fs::write(outside.path().join("secret.js"), b"secret").unwrap();
        std::os::unix::fs::symlink(
            outside.path().join("secret.js"),
            cache.path().join("secret.js"),
        )
        .unwrap();
        let response = serve_selection(
            &UiSelection::Cached(cache.path().canonicalize().unwrap()),
            "/secret.js",
            |_| panic!("cache must not inspect bundled paths"),
            |_| panic!("cache must never use bundle"),
            None,
        );
        assert_eq!(response.status(), tauri::http::StatusCode::NOT_FOUND);
    }

    #[cfg(windows)]
    #[test]
    fn cached_junction_outside_startup_root_is_not_served() {
        let cache = cache_root();
        let outside = cache_root();
        fs::write(outside.path().join("secret.js"), b"secret").unwrap();
        let link = cache.path().join("linked");
        let quote = |path: &Path| path.display().to_string().replace('\'', "''");
        let command = format!(
            "New-Item -ItemType Junction -Path '{}' -Target '{}' -ErrorAction Stop | Out-Null",
            quote(&link),
            quote(outside.path())
        );
        assert!(std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &command])
            .status()
            .unwrap()
            .success());
        let response = serve_selection(
            &UiSelection::Cached(cache.path().canonicalize().unwrap()),
            "/linked/secret.js",
            |_| panic!("cache must not inspect bundled paths"),
            |_| panic!("cache must never use bundle"),
            None,
        );
        assert_eq!(response.status(), tauri::http::StatusCode::NOT_FOUND);
        fs::remove_dir(link).unwrap();
    }
}
