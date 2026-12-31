//! Reads answers of web servers.

use crate::diagnosis::Portal;

/// The page that Apple provides to detect networks with a sign-in page.
pub const PORTAL_HOST: &str = "captive.apple.com";
/// The path of the page.
pub const PORTAL_PATH: &str = "/hotspot-detect.html";
/// The text on the page if no network changed it.
const PORTAL_TEXT: &str = "Success";

const STATUS_OK: u16 = 200;
const REDIRECTIONS: std::ops::Range<u16> = 300..400;

/// The answer of a web server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    /// The status code, such as 200.
    pub status: u16,
    /// The names in lowercase letters, and the values.
    pub headers: Vec<(String, String)>,
    /// The content.
    pub body: Vec<u8>,
}

impl Response {
    /// Returns the value of a header. `name` has lowercase letters.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// Builds the request for a page. The server closes the connection after its
/// answer, so the end of the connection is the end of the page.
pub fn request(host: &str, path: &str) -> Vec<u8> {
    format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Vicinity\r\n\
         Accept: */*\r\nConnection: close\r\n\r\n"
    )
    .into_bytes()
}

/// Builds a request that sends `content` to a page. The server closes the
/// connection after its answer, as for [`request`].
pub fn post_request(host: &str, path: &str, content_type: &str, content: &[u8]) -> Vec<u8> {
    let headers = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Vicinity\r\n\
         Accept: */*\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n",
        content.len()
    );
    [headers.as_bytes(), content].concat()
}

/// Reads an answer. Returns `None` if the headers are incomplete.
pub fn parse_response(bytes: &[u8]) -> Option<Response> {
    const END: &[u8] = b"\r\n\r\n";
    let end = bytes.windows(END.len()).position(|window| window == END)?;
    let text = String::from_utf8_lossy(&bytes[..end]);
    let mut lines = text.split("\r\n");
    let mut status = lines.next()?.split_ascii_whitespace();
    status
        .next()
        .filter(|version| version.starts_with("HTTP/"))?;
    let mut response = Response {
        status: status.next()?.parse().ok()?,
        headers: lines
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
            .collect(),
        body: bytes[end + END.len()..].to_vec(),
    };
    let encoding = response.header("transfer-encoding");
    if encoding.is_some_and(|value| value.eq_ignore_ascii_case("chunked")) {
        response.body = join_chunks(&response.body);
    }
    Some(response)
}

/// Joins the parts of a page. Each part starts with a line that has its length.
fn join_chunks(mut bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    while let Some(end) = bytes.windows(2).position(|window| window == b"\r\n") {
        let line = String::from_utf8_lossy(&bytes[..end]);
        let digits = line.split(';').next().unwrap_or_default().trim();
        let Ok(length) = usize::from_str_radix(digits, 16) else {
            break;
        };
        let start = end + 2;
        let available = bytes.len() - start;
        body.extend(&bytes[start..start + length.min(available)]);
        // The line break after the part has two bytes.
        match length.checked_add(start + 2) {
            Some(next) if length > 0 && next <= bytes.len() => bytes = &bytes[next..],
            _ => break,
        }
    }
    body
}

/// Decides whether the network replaced the page of [`PORTAL_HOST`].
pub fn portal(response: &Response) -> Portal {
    let is_expected = response.status == STATUS_OK
        && String::from_utf8_lossy(&response.body).contains(PORTAL_TEXT);
    if is_expected {
        Portal::Open
    } else if response.status == STATUS_OK || REDIRECTIONS.contains(&response.status) {
        Portal::Captive {
            page: response.header("location").map(String::from),
        }
    } else {
        // The server of the page has a problem, which proves nothing.
        Portal::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn portal_of(text: &str) -> Portal {
        portal(&parse_response(text.as_bytes()).unwrap())
    }

    #[test]
    fn recognizes_the_expected_page() {
        assert_eq!(
            portal_of("HTTP/1.1 200 OK\r\n\r\n<HTML><BODY>Success</BODY></HTML>"),
            Portal::Open
        );
    }

    #[test]
    fn recognizes_a_sign_in_page() {
        assert_eq!(
            portal_of("HTTP/1.0 302 Found\r\nLocation: http://192.0.2.1/login\r\n\r\n"),
            Portal::Captive {
                page: Some("http://192.0.2.1/login".into())
            }
        );
        assert_eq!(
            portal_of("HTTP/1.1 200 OK\r\n\r\n<html>Welcome to the hotel</html>"),
            Portal::Captive { page: None }
        );
        assert_eq!(
            portal_of("HTTP/1.1 503 Service Unavailable\r\n\r\n"),
            Portal::Unknown
        );
    }

    #[test]
    fn joins_the_parts_of_a_page() {
        let response = parse_response(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nSucc\r\n3;x=y\r\ness\r\n0\r\n\r\n",
        )
        .unwrap();
        assert_eq!(response.body, b"Success");
        for body in ["ffffffffffffffff\r\nab", "9\r\nab", "zz\r\nab", "2\r\nab"] {
            let joined = join_chunks(body.as_bytes());
            assert!(joined.is_empty() || joined == b"ab");
        }
    }

    #[test]
    fn rejects_other_protocols() {
        assert_eq!(parse_response(b"SSH-2.0-OpenSSH\r\n\r\n"), None);
        assert_eq!(parse_response(b"HTTP/1.1 200 OK\r\nServer: x"), None);
        assert_eq!(parse_response(b""), None);
    }

    #[test]
    fn sends_content_with_its_length() {
        let request = post_request("192.0.2.7:5357", "/a", "text/plain", b"hello");
        let request = String::from_utf8(request).unwrap();
        assert!(request.starts_with("POST /a HTTP/1.1\r\nHost: 192.0.2.7:5357\r\n"));
        assert!(request.contains("Content-Type: text/plain\r\nContent-Length: 5\r\n"));
        assert!(request.ends_with("Connection: close\r\n\r\nhello"));
    }

    #[test]
    fn requests_one_page_per_connection() {
        let request = String::from_utf8(request("example.com", "/a")).unwrap();
        assert!(request.starts_with("GET /a HTTP/1.1\r\nHost: example.com\r\n"));
        assert!(request.contains("Connection: close\r\n"));
        assert!(request.ends_with("\r\n\r\n"));
    }
}
