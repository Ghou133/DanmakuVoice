//! Navigation and session validation shared by the two official Doubao sign-in windows.
use danmakuvoice_engine::tts::dobao::validate_cookie_header;
use std::collections::BTreeMap;
use url::Url;
use zeroize::Zeroizing;

pub const LOGIN_URL: &str = "https://www.doubao.com/chat/";
pub const COOKIE_URL: &str = "https://www.doubao.com/";

const ALLOWED_HOST_SUFFIXES: &[&str] = &[
    "doubao.com",
    "douyin.com",
    "iesdouyin.com",
    "bytedance.com",
    "snssdk.com",
    "zijieapi.com",
    "volces.com",
    "toutiao.com",
    "byteimg.com",
    "zjbyte.com",
];

pub fn is_allowed_login_navigation(url: &Url) -> bool {
    if url.as_str() == "about:blank" {
        return true;
    }
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some_and(|port| port != 443)
    {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    ALLOWED_HOST_SUFFIXES
        .iter()
        .any(|suffix| host == *suffix || host.ends_with(&format!(".{suffix}")))
}

pub fn extract_doubao_cookie_header<'a, I>(cookies: I) -> Result<Option<Zeroizing<String>>, String>
where
    I: IntoIterator<Item = (&'a str, &'a str)>,
{
    let mut jar: BTreeMap<String, Zeroizing<String>> = BTreeMap::new();
    for (raw_name, raw_value) in cookies {
        let name = raw_name.trim();
        let value = raw_value.trim();
        if name.is_empty()
            || value.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
            || value
                .bytes()
                .any(|byte| byte <= 32 || byte == 127 || byte == b';')
        {
            continue;
        }
        jar.insert(name.to_owned(), Zeroizing::new(value.to_owned()));
    }
    let has_session = ["sessionid", "sessionid_ss"]
        .iter()
        .any(|key| jar.get(*key).is_some_and(|value| !value.is_empty()));
    if !has_session {
        return Ok(None);
    }
    let mut header = Zeroizing::new(String::new());
    for (key, value) in &jar {
        if !header.is_empty() {
            header.push_str("; ");
        }
        header.push_str(key);
        header.push('=');
        header.push_str(value.as_str());
    }
    let validated = validate_cookie_header(&header).map_err(|error| error.to_string())?;
    Ok(Some(validated))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_allowlist_permits_official_doubao_and_rejects_other_origins() {
        for allowed in [
            "about:blank",
            "https://www.doubao.com/chat/",
            "https://sso.doubao.com/login",
            "https://open.douyin.com/platform/oauth/connect/",
            "https://verify.snssdk.com/captcha",
        ] {
            assert!(
                is_allowed_login_navigation(&Url::parse(allowed).unwrap()),
                "should allow {allowed}"
            );
        }
        for rejected in [
            "http://www.doubao.com/chat/",
            "https://www.doubao.com:8443/chat/",
            "https://user@www.doubao.com/chat/",
            "https://doubao.com.evil.example/",
            "https://evil.example/",
            "tauri://localhost/index.html",
            "file:///C:/Windows/win.ini",
        ] {
            assert!(
                !is_allowed_login_navigation(&Url::parse(rejected).unwrap()),
                "should reject {rejected}"
            );
        }
    }

    #[test]
    fn cookie_extraction_requires_session_and_builds_valid_header() {
        assert_eq!(
            extract_doubao_cookie_header([("ttwid", "anon-1"), ("passport_csrf_token", "csrf")])
                .unwrap(),
            None
        );
        let header = extract_doubao_cookie_header([
            ("ttwid", "anon-1"),
            ("empty", ""),
            ("bad;key", "ignored"),
            ("badval", "a;b"),
            ("sessionid", "secret-session-123"),
            ("sid_guard", "guard-1"),
        ])
        .unwrap()
        .expect("should return validated cookie header");
        assert!(header.contains("sessionid=secret-session-123"));
        assert!(header.contains("sid_guard=guard-1"));
        assert!(header.contains("ttwid=anon-1"));
        assert!(!header.contains("empty="));
        assert!(!header.contains("badval"));
    }
}
