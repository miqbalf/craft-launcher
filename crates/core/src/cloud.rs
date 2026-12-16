//! Cloud files: the pure types and rules behind the Cloud page (no I/O).

use serde::{Deserialize, Serialize};

/// The `path` of the `Event::CloudListed` that answers `CloudShared`. Real folder paths start
/// with `/`, so this can't be one.
pub const SHARED_PATH: &str = "@shared";
/// The `path` of the `Event::CloudListed` that answers `CloudSearch`.
pub const SEARCH_PATH: &str = "@search";

/// The message of a listing or status refused because the sign-in is no longer valid (HTTP 401):
/// the UI offers Reconnect beside it.
pub const SIGN_IN_EXPIRED: &str = "Your cloud sign-in is no longer valid. Reconnect to continue.";

/// Catalog ids of the office apps a cloud file can open in.
pub const CLOUD_APPS: [&str; 4] = ["wordcraft", "gridcraft", "deckcraft", "pdfcraft"];

/// Catalog ids of the apps that can join a live editing session (`--live-session`): their cloud
/// files open live when the server offers it, and through the check-out otherwise.
pub const LIVE_APPS: [&str; 3] = ["wordcraft", "gridcraft", "deckcraft"];

/// What the launcher tells the user when a live-capable file opens through the check-out instead,
/// because the server offers no live session for it (no Craft Office app, no access, or its relay
/// is out of reach).
pub const LIVE_UNAVAILABLE: &str = "Live editing isn't available on this server; changes upload when you save.";

/// Extensions (lowercase) per app, in the order of [`CLOUD_APPS`].
const EXTENSIONS: [&[&str]; 4] =
    [&["docx", "doc", "dotx", "odt", "rtf", "txt", "md"], &["xlsx", "xls", "ods", "csv"], &["pptx", "ppt", "odp"], &["pdf"]];

/// The catalog app that opens `file_name`, chosen by its extension (any letter case).
pub fn app_for(file_name: &str) -> Option<&'static str> {
    let (_, ext) = file_name.rsplit_once('.')?;
    let ext = ext.to_ascii_lowercase();
    CLOUD_APPS.iter().zip(EXTENSIONS).find(|(_, exts)| exts.contains(&ext.as_str())).map(|(app, _)| *app)
}

/// Turns what the user typed or pasted into the server's base URL, with no trailing slash.
///
/// A missing scheme becomes `https://`. The sub-path of a server in a folder is kept, but a
/// pasted web-interface address (`/index.php/...`, `/apps/...`), query and fragment are dropped.
/// Plain `http://` is refused except for loopback (`127.0.0.1`, `::1`, `localhost`).
pub fn normalize_server(input: &str) -> Result<String, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Enter the address of your server".to_string());
    }
    let (scheme, rest) = if let Some(r) = strip_prefix_ci(input, "https://") {
        ("https", r)
    } else if let Some(r) = strip_prefix_ci(input, "http://") {
        ("http", r)
    } else if input.contains("://") {
        return Err("Use an https:// address".to_string());
    } else {
        ("https", input)
    };
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let (authority, path) = match rest.find('/') {
        Some(i) => rest.split_at(i),
        None => (rest, ""),
    };
    if authority.is_empty() || authority.contains(['@', ' ']) {
        return Err("That doesn't look like a server address".to_string());
    }
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => authority.rsplit_once(':').map_or(authority, |(h, _)| h),
    };
    if host.is_empty() {
        return Err("That doesn't look like a server address".to_string());
    }
    if scheme == "http" && !matches!(host.to_ascii_lowercase().as_str(), "127.0.0.1" | "::1" | "localhost") {
        return Err("Use an https:// address; plain http is only allowed for this computer".to_string());
    }
    let mut kept = String::new();
    for seg in path.split('/').filter(|s| !s.is_empty()) {
        if seg == "index.php" || seg == "apps" || seg == "remote.php" || seg == "login" {
            break;
        }
        kept.push('/');
        kept.push_str(seg);
    }
    Ok(format!("{scheme}://{authority}{kept}"))
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &s[prefix.len()..])
}

/// One file or folder in the user's cloud.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudEntry {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    /// Seconds since the Unix epoch.
    pub modified: i64,
    pub etag: String,
    pub shared: bool,
    /// Who has the file locked: `None` when it isn't. An empty name is a lock whose holder the
    /// server doesn't give, and the UI words it as "Locked" or "Someone".
    pub locked_by: Option<String>,
    /// The lock is held by an editing app on a person's behalf, not by a person.
    #[serde(default)]
    pub lock_by_app: bool,
    /// The user may change it. A read-only share still lists, but opens read-only.
    #[serde(default = "yes")]
    pub writable: bool,
    /// The server's file id, which a live session is asked for by. `None` when the listing
    /// didn't give one.
    #[serde(default)]
    pub file_id: Option<u64>,
}

fn yes() -> bool {
    true
}

/// Where an open cloud file stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SyncStatus {
    Opening,
    Saved,
    Uploading,
    WaitingToUpload,
    ReconnectNeeded,
    Conflict,
    ReadOnly,
    CloseInAppFirst,
    /// Open in its app for live editing: the server saves every change, so the launcher holds no
    /// lock and uploads nothing. Ends when the app quits.
    Live,
}

/// How the user settles a file changed both here and in the cloud.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConflictChoice {
    KeepBoth,
    UseMine,
    UseTheirs,
    TheirsClosed,
}

/// The connected cloud account. Never holds a password.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudAccount {
    pub id: String,
    pub server: String,
    pub login: String,
    pub display: String,
}

/// A file the browser asked the launcher to open: `udincraft://open?server=…&path=…`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenLink {
    /// The server's address, normalized as [`normalize_server`] does.
    pub server: String,
    /// The file's absolute path in the user's cloud, as the Cloud page lists it.
    pub path: String,
}

/// How a browser link to a cloud file starts. Links for anything else are ignored.
pub const OPEN_LINK_PREFIX: &str = "udincraft://open?";

/// Reads a `udincraft://open?server=<percent-encoded>&path=<percent-encoded>` link.
///
/// `None` for any other link, a link with a missing, repeated or badly encoded value, a server
/// address [`normalize_server`] refuses, or a path that isn't absolute, names a folder, has a `.`
/// or `..` segment, or holds a control character (NUL, newline). Which app opens the file is not
/// checked here: the caller decides that as the Cloud page does.
pub fn parse_open_link(link: &str) -> Option<OpenLink> {
    let query = strip_prefix_ci(link.trim(), OPEN_LINK_PREFIX)?;
    let (mut server, mut path) = (None, None);
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (key, value) = pair.split_once('=')?;
        let slot = match key {
            "server" => &mut server,
            "path" => &mut path,
            _ => continue,
        };
        if slot.is_some() {
            return None;
        }
        *slot = Some(percent_decode(value)?);
    }
    let server = normalize_server(&server?).ok()?;
    let path = path?;
    let safe =
        path.starts_with('/') && !path.ends_with('/') && !path.chars().any(char::is_control) && !path.split('/').any(|seg| seg == ".." || seg == ".");
    safe.then_some(OpenLink { server, path })
}

/// Decodes `%XX` escapes; `None` for a broken escape or text that isn't UTF-8. A `+` stays a `+`.
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Whether a link's server (normalized) is the connected account's server. The scheme and host
/// are compared without regard to letter case. A link that names only the origin
/// (`https://host`) also matches an account on a server in a folder of that origin.
pub fn same_server(link_server: &str, account_server: &str) -> bool {
    fn split(server: &str) -> (String, &str) {
        let after_scheme = server.find("://").map_or(0, |i| i + 3);
        let end = server[after_scheme..].find('/').map_or(server.len(), |i| after_scheme + i);
        (server[..end].to_ascii_lowercase(), &server[end..])
    }
    let (link_origin, link_path) = split(link_server);
    let (account_origin, account_path) = split(account_server);
    link_origin == account_origin && (link_path == account_path || link_path.is_empty())
}

/// The folder that holds the file at `path`, as the Cloud page names folders: `/` at the top,
/// else without a trailing slash.
pub fn folder_of(path: &str) -> &str {
    match path.trim_end_matches('/').rfind('/') {
        Some(0) | None => "/",
        Some(i) => &path[..i],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_keeps_subpath() {
        assert_eq!(normalize_server("host/nextcloud/index.php/apps/files/?dir=/"), Ok("https://host/nextcloud".to_string()));
    }

    #[test]
    fn normalize_adds_https_and_trims_slash() {
        assert_eq!(normalize_server("cloud.example.com/"), Ok("https://cloud.example.com".to_string()));
    }

    #[test]
    fn normalize_refuses_plain_http_except_loopback() {
        assert!(normalize_server("http://cloud.example.com").is_err());
        assert_eq!(normalize_server("http://127.0.0.1:8080"), Ok("http://127.0.0.1:8080".to_string()));
        assert!(normalize_server("http://localhost").is_ok());
        assert!(normalize_server("http://[::1]:81").is_ok());
        assert!(normalize_server("http://127.0.0.1.evil.com").is_err());
        assert!(normalize_server("   ").is_err());
    }

    #[test]
    fn app_for_is_case_insensitive() {
        assert_eq!(app_for("Report.DOCX"), Some("wordcraft"));
        assert_eq!(app_for("a.pdf"), Some("pdfcraft"));
        assert_eq!(app_for("x.ods"), Some("gridcraft"));
        assert_eq!(app_for("y.odp"), Some("deckcraft"));
        assert_eq!(app_for("photo.jpg"), None);
        assert_eq!(app_for("noext"), None);
    }

    #[test]
    fn an_open_link_gives_its_server_and_path() {
        let link = parse_open_link("udincraft://open?server=https%3A%2F%2Fcloud.example.com&path=%2FDocs%2FQ3%20plan.docx").unwrap();
        assert_eq!(link.server, "https://cloud.example.com");
        assert_eq!(link.path, "/Docs/Q3 plan.docx");
        // Every byte escaped (what the macOS helper sends), any order, UTF-8 names.
        let link = parse_open_link("udincraft://open?path=%2f%c3%a9t%c3%a9.xlsx&server=%68%74%74%70%73%3a%2f%2f%63%6c%6f%75%64").unwrap();
        assert_eq!((link.server.as_str(), link.path.as_str()), ("https://cloud", "/été.xlsx"));
        assert_eq!(parse_open_link("udincraft://open?server=cloud.example.com&path=/a+b.pdf").map(|l| l.path), Some("/a+b.pdf".to_string()));
    }

    #[test]
    fn unusable_open_links_are_refused() {
        let ok = "udincraft://open?server=https%3A%2F%2Fcloud&path=%2Fa.docx";
        assert!(parse_open_link(ok).is_some());
        for bad in [
            "udincraft://talk?token=abc",
            "udincraft://file?server=https%3A%2F%2Fcloud&path=%2Fa.docx",
            "https://cloud/index.php/apps/files",
            "udincraft://open?server=https%3A%2F%2Fcloud",
            "udincraft://open?path=%2Fa.docx",
            "udincraft://open?server=https%3A%2F%2Fcloud&path=%2Fa.docx&path=%2Fb.docx",
            "udincraft://open?server=https%3A%2F%2Fcloud&path=%2Fa%ZZ.docx",
            "udincraft://open?server=https%3A%2F%2Fcloud&path=%2Fa%2",
            "udincraft://open?server=https%3A%2F%2Fcloud&path=%FF%FE.docx",
            "udincraft://open?server=http%3A%2F%2Fcloud&path=%2Fa.docx",
            "udincraft://open?server=https%3A%2F%2Fcloud&path=a.docx",
            "udincraft://open?server=https%3A%2F%2Fcloud&path=%2Fa%2F..%2Fb.docx",
            "udincraft://open?server=https%3A%2F%2Fcloud&path=%2F..",
            "udincraft://open?server=https%3A%2F%2Fcloud&path=%2F.%2Fa.docx",
            "udincraft://open?server=https%3A%2F%2Fcloud&path=%2Fa%00.docx",
            "udincraft://open?server=https%3A%2F%2Fcloud&path=%2Fa%0A.docx",
            "udincraft://open?server=https%3A%2F%2Fcloud&path=%2Fa%0D.docx",
            "udincraft://open?server=https%3A%2F%2Fcloud&path=%2FDocs%2F",
            "udincraft://open?server&path=%2Fa.docx",
        ] {
            assert_eq!(parse_open_link(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_link_matches_only_its_own_server() {
        assert!(same_server("https://cloud.example.com", "https://cloud.example.com"));
        assert!(same_server("https://Cloud.Example.com", "https://cloud.example.com"));
        assert!(same_server("https://host", "https://host/nextcloud"));
        assert!(same_server("https://host/nextcloud", "https://host/nextcloud"));
        assert!(!same_server("https://host/other", "https://host/nextcloud"));
        assert!(!same_server("https://evil.example.com", "https://cloud.example.com"));
        assert!(!same_server("https://cloud.example.com.evil", "https://cloud.example.com"));
        assert!(!same_server("https://cloud.example.com:8443", "https://cloud.example.com"));
        assert!(!same_server("http://localhost", "https://localhost"));
    }

    #[test]
    fn a_files_folder_is_named_as_the_cloud_page_names_folders() {
        assert_eq!(folder_of("/a.docx"), "/");
        assert_eq!(folder_of("/Docs/Team/a.docx"), "/Docs/Team");
    }
}
