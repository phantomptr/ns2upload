//! Who may talk to the engine. It can read every save and write to the console, so a web page the person
//! happens to visit must not reach it, and neither may a neighbour in the network.
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};

use crate::app::App;

const COOKIE: &str = "ns2upload_key";

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}
fn text(h: &HeaderMap, name: header::HeaderName) -> Option<&str> {
    h.get(name)?.to_str().ok()
}
/// "localhost:19410" without its port.
fn host_only(h: &str) -> &str {
    match h.rfind(':') {
        Some(i) if !h.ends_with(']') => &h[..i],
        _ => h,
    }
}

/// None: go on.
fn refuse(key: Option<&str>, h: &HeaderMap) -> Option<(StatusCode, &'static str)> {
    let host = text(h, header::HOST).unwrap_or_default();
    // A browser says which page a request comes from: only our own may.
    if let Some(origin) = text(h, header::ORIGIN) {
        if origin.split_once("://").map(|(_, o)| o) != Some(host) {
            return Some((StatusCode::FORBIDDEN, "requests from other pages are refused"));
        }
    }
    let Some(key) = key else {
        // Without a key only this computer can connect, but a page elsewhere can give its own name this
        // computer's address (DNS rebinding). Then the name is not one of these.
        let ours = ["localhost", "127.0.0.1", "[::1]"].contains(&host_only(host));
        return (!ours).then_some((StatusCode::FORBIDDEN, "open it as http://localhost"));
    };
    let cookies = text(h, header::COOKIE).unwrap_or_default();
    let given = cookies
        .split(';')
        .filter_map(|c| c.trim().split_once('='))
        .find(|(n, _)| *n == COOKIE)
        .map(|(_, v)| v)
        .or_else(|| text(h, header::AUTHORIZATION)?.strip_prefix("Bearer "));
    if given.is_some_and(|g| same(g, key)) {
        return None;
    }
    Some((StatusCode::UNAUTHORIZED, "Open NS2Upload with the link it printed when it was started: the link has the key."))
}

pub async fn guard(State(app): State<Arc<App>>, req: Request, next: Next) -> Response {
    // The link with the key: the key goes into a cookie and out of the address bar.
    let query = req.uri().query().unwrap_or_default();
    if let (Some(key), "/", Some(given)) = (&app.key, req.uri().path(), query.split('&').find_map(|p| p.strip_prefix("key="))) {
        if same(given, key) {
            let cookie = format!("{COOKIE}={key}; HttpOnly; SameSite=Strict; Path=/; Max-Age=31536000");
            return ([(header::SET_COOKIE, cookie)], Redirect::to("/")).into_response();
        }
    }
    if let Some(no) = refuse(app.key.as_deref(), req.headers()) {
        return no.into_response();
    }
    let mut r = next.run(req).await;
    let h = r.headers_mut();
    let csp = "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; frame-ancestors 'none'; base-uri 'none'";
    h.insert(header::CONTENT_SECURITY_POLICY, csp.parse().unwrap());
    h.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    h.insert(header::REFERRER_POLICY, "no-referrer".parse().unwrap());
    h.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(key: Option<&str>, headers: &[(header::HeaderName, &str)]) -> u16 {
        let h: HeaderMap = headers.iter().map(|(n, v)| (n.clone(), v.parse().unwrap())).collect();
        refuse(key, &h).map_or(200, |r| r.0.as_u16())
    }

    #[test]
    fn only_this_computer_and_our_own_page() {
        use header::{HOST, ORIGIN};
        assert_eq!(ask(None, &[(HOST, "localhost:19410")]), 200);
        assert_eq!(ask(None, &[(HOST, "127.0.0.1:19410"), (ORIGIN, "http://127.0.0.1:19410")]), 200);
        assert_eq!(ask(None, &[(HOST, "[::1]:19410")]), 200);
        assert_eq!(ask(None, &[(HOST, "evil.example:19410")]), 403); // rebinding
        assert_eq!(ask(None, &[(HOST, "localhost.evil.example")]), 403);
        assert_eq!(ask(None, &[(HOST, "localhost:19410"), (ORIGIN, "https://evil.example")]), 403);
        assert_eq!(ask(None, &[(HOST, "localhost:19410"), (ORIGIN, "http://localhost:3000")]), 403); // another program's page
        assert_eq!(ask(None, &[(HOST, "localhost:19410"), (ORIGIN, "null")]), 403);
        assert_eq!(ask(None, &[]), 403);
    }

    #[test]
    fn with_a_key_nothing_goes_without_it() {
        use header::{AUTHORIZATION, COOKIE as C, HOST, ORIGIN};
        let k = Some("abc123");
        let host = (HOST, "192.168.1.5:19410");
        assert_eq!(ask(k, std::slice::from_ref(&host)), 401);
        assert_eq!(ask(k, &[(HOST, "localhost:19410")]), 401); // this computer needs it as well: behind Docker all look local
        assert_eq!(ask(k, &[host.clone(), (C, "a=b; ns2upload_key=abc123")]), 200);
        assert_eq!(ask(k, &[host.clone(), (C, "ns2upload_key=abc124")]), 401);
        assert_eq!(ask(k, &[host.clone(), (C, "ns2upload_key=")]), 401);
        assert_eq!(ask(k, &[host.clone(), (AUTHORIZATION, "Bearer abc123")]), 200);
        assert_eq!(ask(k, &[host, (C, "ns2upload_key=abc123"), (ORIGIN, "http://evil.example")]), 403);
    }
}
