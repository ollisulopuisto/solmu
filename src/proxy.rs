//! The proxy for updates, GIF search and the speech model.
//!
//! It comes from Settings, or from `ALL_PROXY` / `HTTPS_PROXY` when the
//! setting is empty. One that cannot be read stops the traffic it was chosen
//! for: nothing goes out directly instead. `http://`, `socks5://`, and `socks5h://` proxies
//! are supported, with an optional `user:password@`.

use std::sync::RwLock;

const ENV_VARS: [&str; 4] = ["ALL_PROXY", "all_proxy", "HTTPS_PROXY", "https_proxy"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scheme {
    Http,
    /// SOCKS5 with names resolved on this computer.
    Socks5,
    /// SOCKS5 with names resolved by the proxy.
    Socks5h,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Proxy {
    scheme: Scheme,
    host: String,
    port: u16,
    auth: Option<(String, String)>,
    /// Normalized URL for ureq and reqwest.
    url: String,
}

impl std::fmt::Debug for Proxy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.redacted())
    }
}

/// What is wrong with a proxy address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Unreadable,
    Scheme,
    NoHost,
    Path,
    Credentials,
}

impl Fault {
    pub fn text(self, locale: crate::i18n::Locale) -> std::borrow::Cow<'static, str> {
        use crate::i18n::gettext;
        match self {
            Self::Unreadable => {
                gettext(locale, "Enter a proxy address like socks5://127.0.0.1:1080")
            }
            Self::Scheme => gettext(locale, "Use an http://, socks5://, or socks5h:// proxy"),
            Self::NoHost => gettext(locale, "The proxy address needs a host"),
            Self::Path => gettext(locale, "A proxy address has no path"),
            Self::Credentials => {
                gettext(locale, "The proxy's user name or password cannot be read")
            }
        }
    }
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text(crate::i18n::Locale::English))
    }
}

impl Proxy {
    /// Parses a proxy URL. A bare `host:port` is an HTTP proxy.
    pub fn parse(value: &str) -> Result<Self, Fault> {
        let value = value.trim();
        let with_scheme = if value.contains("://") {
            value.to_owned()
        } else {
            format!("http://{value}")
        };
        let url = reqwest::Url::parse(&with_scheme).map_err(|_| Fault::Unreadable)?;
        let scheme = match url.scheme() {
            "http" => Scheme::Http,
            "socks5" | "socks" => Scheme::Socks5,
            "socks5h" => Scheme::Socks5h,
            _ => return Err(Fault::Scheme),
        };
        let host = url
            .host_str()
            .filter(|host| !host.is_empty())
            .ok_or(Fault::NoHost)?
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_owned();
        if !matches!(url.path(), "" | "/") || url.query().is_some() {
            return Err(Fault::Path);
        }
        let port = match scheme {
            Scheme::Http => url.port_or_known_default().unwrap_or(80),
            Scheme::Socks5 | Scheme::Socks5h => url.port().unwrap_or(1080),
        };
        let readable = |value: &str| percent_decode(value).ok_or(Fault::Credentials);
        let auth = match url.username() {
            "" => None,
            user => Some((readable(user)?, readable(url.password().unwrap_or(""))?)),
        };
        let scheme_name = match scheme {
            Scheme::Http => "http",
            Scheme::Socks5 => "socks5",
            Scheme::Socks5h => "socks5h",
        };
        let credentials = match url.password() {
            Some(password) if !url.username().is_empty() => {
                format!("{}:{password}@", url.username())
            }
            _ if !url.username().is_empty() => format!("{}@", url.username()),
            _ => String::new(),
        };
        let host_part = if host.contains(':') {
            format!("[{host}]")
        } else {
            host.clone()
        };
        Ok(Self {
            scheme,
            url: format!("{scheme_name}://{credentials}{host_part}:{port}"),
            host,
            port,
            auth,
        })
    }

    /// The URL without its password, for logs and Settings.
    pub fn redacted(&self) -> String {
        match (&self.auth, self.url.split_once('@')) {
            (Some((user, _)), Some((_, rest))) => {
                let scheme = self.url.split("://").next().unwrap_or("http");
                format!("{scheme}://{user}:***@{rest}")
            }
            _ => self.url.clone(),
        }
    }
}

/// The text behind the percent codes in `value`, unless it is not UTF-8.
fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && let Some(byte) = value
                .get(index + 1..index + 3)
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            out.push(byte);
            index += 3;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8(out).ok()
}

/// Whether `NO_PROXY` exempts `host`.
fn bypassed(host: &str, no_proxy: &str) -> bool {
    no_proxy.split(',').map(str::trim).any(|entry| {
        let entry = entry.trim_start_matches("*.").trim_start_matches('.');
        entry == "*"
            || (!entry.is_empty() && (host == entry || host.ends_with(&format!(".{entry}"))))
    })
}

fn from_env(host: &str) -> Option<Proxy> {
    let no_proxy = std::env::var("NO_PROXY")
        .or_else(|_| std::env::var("no_proxy"))
        .unwrap_or_default();
    if bypassed(host, &no_proxy) {
        return None;
    }
    ENV_VARS
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.trim().is_empty())
        .and_then(|value| match Proxy::parse(&value) {
            Ok(proxy) => Some(proxy),
            Err(error) => {
                log::warn!("ignoring the proxy environment variable: {error}");
                None
            }
        })
}

/// The Settings value in use.
static CONFIGURED: RwLock<String> = RwLock::new(String::new());

/// Applies the Settings value. Settings checks what is typed there; a file
/// changed by hand can still hold anything.
pub fn configure(setting: &str) {
    *CONFIGURED.write().unwrap_or_else(|e| e.into_inner()) = setting.trim().to_owned();
}

/// The proxy chosen in Settings, if any.
///
/// # Errors
///
/// When there is one and it cannot be read.
fn from_settings() -> Result<Option<Proxy>, String> {
    let setting = CONFIGURED.read().unwrap_or_else(|e| e.into_inner()).clone();
    if setting.is_empty() {
        return Ok(None);
    }
    Proxy::parse(&setting).map(Some).map_err(|_| {
        "The proxy address in Settings cannot be read. Correct it or clear it, then try again."
            .to_owned()
    })
}

/// The proxy from the environment, for Settings to name.
pub fn for_downloads() -> Option<Proxy> {
    from_env("github.com")
}

/// Refuses an environment that asks for a proxy only in ways `usable` cannot
/// read; the clients would go without one.
fn check_environment(
    values: impl IntoIterator<Item = String>,
    usable: impl Fn(&str) -> bool,
) -> Result<(), String> {
    let mut asked = values
        .into_iter()
        .filter(|value| !value.trim().is_empty())
        .peekable();
    if asked.peek().is_none() || asked.any(|value| usable(&value)) {
        return Ok(());
    }
    Err("The proxy address in ALL_PROXY or HTTPS_PROXY cannot be read.".to_owned())
}

fn environment() -> Vec<String> {
    let no_proxy = std::env::var("NO_PROXY")
        .or_else(|_| std::env::var("no_proxy"))
        .unwrap_or_default();
    if no_proxy.split(',').any(|entry| entry.trim() == "*") {
        return Vec::new();
    }
    ENV_VARS
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .collect()
}

/// The proxy for ureq: from Settings, then the environment.
///
/// # Errors
///
/// When a proxy was chosen and cannot be used.
pub fn ureq_proxy() -> Result<Option<ureq::Proxy>, String> {
    if let Some(proxy) = from_settings()? {
        return ureq::Proxy::new(&proxy.url)
            .map(Some)
            .map_err(|_| "The proxy in Settings cannot be used for downloads.".to_owned());
    }
    check_environment(environment(), |value| ureq::Proxy::new(value).is_ok())?;
    Ok(ureq::Proxy::try_from_env())
}

/// A reqwest client on the proxy from Settings. Without one, reqwest reads the
/// environment itself.
///
/// # Errors
///
/// When a proxy was chosen and cannot be used.
pub fn client_builder() -> Result<reqwest::blocking::ClientBuilder, String> {
    let builder = reqwest::blocking::Client::builder();
    if let Some(proxy) = from_settings()? {
        return reqwest::Proxy::all(&proxy.url)
            .map(|proxy| builder.proxy(proxy))
            .map_err(|_| "The proxy in Settings cannot be used.".to_owned());
    }
    check_environment(environment(), |value| reqwest::Proxy::all(value).is_ok())?;
    Ok(builder)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `check` with `setting` as the proxy from Settings, one test at a
    /// time, and clears it afterwards.
    fn with_setting<T>(setting: &str, check: impl FnOnce() -> T) -> T {
        static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
        struct Clear;
        impl Drop for Clear {
            fn drop(&mut self) {
                configure("");
            }
        }
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
        let _clear = Clear;
        configure(setting);
        check()
    }

    /// Settings saved by hand are not checked before Solmu reads them.
    #[test]
    fn an_unreadable_proxy_stops_the_update_check() {
        let checks = |setting| with_setting(setting, || crate::updates::updater(false).is_ok());
        assert!(checks("socks5h://127.0.0.1:9050"), "a readable proxy");
        assert!(!checks("socks4://127.0.0.1:9050"), "an unknown kind");
        assert!(!checks("http://127.0.0.1:port"), "no port number");
    }

    #[test]
    fn an_unreadable_proxy_stops_the_speech_model() {
        assert!(with_setting("socks5h://127.0.0.1:9050", ureq_proxy).is_ok_and(|p| p.is_some()));
        assert!(with_setting("socks4://127.0.0.1:9050", ureq_proxy).is_err());
    }

    #[test]
    fn an_unreadable_proxy_stops_the_gif_search() {
        let client = crate::backend::linked_media::client;
        assert!(with_setting("socks5h://127.0.0.1:9050", client).is_ok());
        assert!(with_setting("socks4://127.0.0.1:9050", client).is_err());
    }

    /// The search and the GIF itself go to the proxy, not to GIPHY.
    #[test]
    fn a_gif_client_asks_the_proxy() {
        use std::io::{BufRead, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let asked = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            std::io::BufReader::new(stream.try_clone().unwrap())
                .read_line(&mut line)
                .unwrap();
            let _ = stream.write_all(b"HTTP/1.1 502 Synthetic\r\n\r\n");
            line
        });
        let client = with_setting(&format!("http://{address}"), || {
            crate::backend::linked_media::client()
        })
        .unwrap();
        // A name that never resolves, so only the proxy can hear of it.
        assert!(client.get("https://gif.invalid/").send().is_err());
        assert_eq!(
            asked.join().unwrap(),
            "CONNECT gif.invalid:443 HTTP/1.1\r\n"
        );
    }

    #[test]
    fn an_environment_with_only_unreadable_proxies_is_refused() {
        let check = |values: &[&str]| {
            check_environment(values.iter().map(|value| (*value).to_owned()), |value| {
                Proxy::parse(value).is_ok()
            })
        };
        assert!(check(&[]).is_ok());
        assert!(check(&["", " "]).is_ok());
        assert!(check(&["socks4://proxy.lan", "http://proxy.lan:3128"]).is_ok());
        assert!(check(&["", "socks4://proxy.lan"]).is_err());
    }

    #[test]
    fn a_user_name_or_password_must_be_readable() {
        assert!(Proxy::parse("http://me:p%C3%A4ss@proxy.lan:3128").is_ok());
        assert!(Proxy::parse("http://me:p%E4ss@proxy.lan:3128").is_err());
        assert!(Proxy::parse("http://m%E4:pass@proxy.lan:3128").is_err());
    }

    #[test]
    fn parses_supported_schemes() {
        let proxy = Proxy::parse("socks5h://me:p%40ss@127.0.0.1:9050").unwrap();
        assert_eq!(proxy.scheme, Scheme::Socks5h);
        assert_eq!(proxy.port, 9050);
        assert_eq!(proxy.auth, Some(("me".to_owned(), "p@ss".to_owned())));
        assert_eq!(proxy.redacted(), "socks5h://me:***@127.0.0.1:9050");
        assert!(!format!("{proxy:?}").contains("p%40ss"));

        let proxy = Proxy::parse("proxy.lan:3128").unwrap();
        assert_eq!(proxy.scheme, Scheme::Http);
        assert_eq!(proxy.url, "http://proxy.lan:3128");
        assert_eq!(
            Proxy::parse("socks5://[::1]").unwrap().url,
            "socks5://[::1]:1080"
        );
        assert!(Proxy::parse("ftp://proxy.lan").is_err());
        assert!(Proxy::parse("http://proxy.lan/path").is_err());
        assert!(Proxy::parse("").is_err());
    }

    #[test]
    fn no_proxy_matches_domains() {
        assert!(bypassed("web.whatsapp.com", "localhost, .whatsapp.com"));
        assert!(bypassed("web.whatsapp.com", "*"));
        assert!(bypassed("web.whatsapp.com", "web.whatsapp.com"));
        assert!(!bypassed("web.whatsapp.com", "app.com,,"));
        assert!(!bypassed("web.whatsapp.com", ""));
    }
}
