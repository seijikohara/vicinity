//! Recognizes a service from the first bytes that a device sends.
//!
//! The device chooses all texts, so the module shortens each one and removes the
//! characters that change the display of other texts.

use encoding_rs::{Encoding, UTF_8};
use jiff::Timestamp;
use x509_parser::prelude::{FromDer as _, GeneralName, X509Certificate, X509Name};

use crate::{
    ports::{OpenWith, Port},
    protocol::http::{Response, parse_response},
    text,
};

/// The most characters of a text from a device.
const LONGEST_TEXT: usize = 200;
/// The most characters of the title in the page. An escaped character is longer
/// than its result, so the limit is far above the length of the shown text.
const LONGEST_TITLE: usize = 4_096;
/// The part of a page that can declare the encoding, as HTML defines.
const ENCODING_SEARCH: usize = 1_024;
const BAD_REQUEST: u16 = 400;

/// Printers print every byte that arrives on the ports.
const PRINTING_PORTS: std::ops::RangeInclusive<u16> = 9_100..=9_107;
/// Ports with TLS from the first byte, besides the ports of encrypted websites.
const ENCRYPTED_PORTS: [u16; 11] = [
    465, 636, 853, 990, 992, 993, 995, 5_061, 5_671, 5_986, 6_443,
];
/// The encrypted ports whose server speaks first, for mail and file transfers.
const ENCRYPTED_PORTS_WITH_GREETING: [u16; 4] = [465, 990, 993, 995];

/// What a service told about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identification {
    /// The product with its version, such as "OpenSSH 9.7", or the protocol.
    pub product: Option<String>,
    /// The text that the device sent, if the text names no known product.
    pub greeting: Option<String>,
    /// The answer to the web request.
    pub web: Option<WebPage>,
    /// The certificate of an encrypted service.
    pub certificate: Option<Certificate>,
    /// Why the other values are absent.
    pub note: Option<Note>,
}

/// The answer to a request for the start page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebPage {
    /// The status code, such as 200.
    pub status: u16,
    /// The title of the page.
    pub title: Option<String>,
}

/// The certificate of an encrypted service. Nobody checked the statements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Certificate {
    /// The name of the owner.
    pub name: String,
    /// The name of the organization that signed the certificate.
    pub issuer: String,
    /// The end of the validity. `None` for a certificate that never expires.
    pub valid_until: Option<Timestamp>,
    /// Whether the owner and the issuer are the same.
    pub is_self_signed: bool,
}

/// Why a service told nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    /// The service did not answer the request.
    NoAnswer,
    /// The service refused the connection.
    NoConnection,
    /// The service is encrypted, but the connection failed.
    NoEncryption,
    /// The request would waste paper.
    Printer,
}

impl Note {
    /// Returns the sentence for the user.
    pub const fn text(self) -> &'static str {
        match self {
            Self::NoAnswer => "The service told nothing about itself.",
            Self::NoConnection => "The port accepts no more connections.",
            Self::NoEncryption => {
                "The service is encrypted, but uses no version of TLS that Vicinity supports."
            }
            Self::Printer => "Vicinity sent nothing, because a printer prints each request.",
        }
    }
}

impl From<Note> for Identification {
    fn from(note: Note) -> Self {
        Self {
            note: Some(note),
            ..Self::default()
        }
    }
}

/// Returns whether a request to the port has no effect in the real world.
pub fn accepts_requests(port: u16) -> bool {
    !PRINTING_PORTS.contains(&port)
}

/// Returns whether services on the port usually start with TLS.
pub fn is_encrypted(port: u16) -> bool {
    ENCRYPTED_PORTS.contains(&port) || Port::of(port).open_with == Some(OpenWith::SecureBrowser)
}

/// Returns whether the server on an encrypted port sends the first text.
pub fn has_encrypted_greeting(port: u16) -> bool {
    ENCRYPTED_PORTS_WITH_GREETING.contains(&port)
}

/// Returns whether a server rejected an unencrypted request because it expects
/// TLS.
pub fn requires_encryption(answer: &[u8]) -> bool {
    /// The start of an alert: the type of the record, and the version 3.x.
    const ALERT: [u8; 2] = [0x15, 0x03];
    if answer.starts_with(&ALERT) {
        return true;
    }
    // Web servers explain the mistake on the page.
    parse_response(answer).is_some_and(|response| {
        let page = String::from_utf8_lossy(&response.body).to_ascii_lowercase();
        response.status == BAD_REQUEST && (page.contains("https") || page.contains("ssl-enabled"))
    })
}

/// Returns whether the bytes contain all that [`read_answer`] uses.
pub fn is_complete(answer: &[u8]) -> bool {
    const START: &[u8] = b"HTTP/";
    if answer.len() >= START.len() && !answer.starts_with(START) {
        return true;
    }
    parse_response(answer).is_some_and(|response| {
        let length = response.header("content-length");
        let length = length.and_then(|length| length.parse::<usize>().ok());
        length.is_some_and(|length| response.body.len() >= length)
            || find(&response.body, b"</title").is_some()
    })
}

/// Reads the answer to a web request. Another service can also answer, for
/// example with an error message.
pub fn read_answer(answer: &[u8]) -> Identification {
    let Some(response) = parse_response(answer) else {
        return clean(&String::from_utf8_lossy(answer)).map_or_else(
            || Note::NoAnswer.into(),
            |greeting| Identification {
                greeting: Some(greeting),
                ..Identification::default()
            },
        );
    };
    Identification {
        product: response.header("server").and_then(server_products),
        web: Some(WebPage {
            status: response.status,
            title: title(&response),
        }),
        ..Identification::default()
    }
}

/// Reads the text that a server sends before the first request.
pub fn read_greeting(port: u16, bytes: &[u8]) -> Identification {
    let text = String::from_utf8_lossy(bytes);
    let product = mysql(bytes)
        .or_else(|| ssh(&text))
        .or_else(|| screen_sharing(&text))
        .or_else(|| known_product(&text));
    if let Some(product) = product.as_deref().and_then(clean) {
        return Identification {
            product: Some(product),
            ..Identification::default()
        };
    }
    Identification {
        product: protocol(port, bytes, &text).map(str::to_owned),
        greeting: clean(&String::from_utf8_lossy(&without_telnet_commands(bytes))),
        ..Identification::default()
    }
}

/// Prepares a text of a device for the window.
fn clean(text: &str) -> Option<String> {
    text::clean(text, LONGEST_TEXT)
}

/// Reads "SSH-2.0-OpenSSH_9.7p1 Debian-7". Other lines can come first.
fn ssh(text: &str) -> Option<String> {
    let line = text.lines().find_map(|line| line.strip_prefix("SSH-"))?;
    let (_, software) = line.split_once('-')?;
    let software = software.split_whitespace().next()?;
    Some(software.replacen('_', " ", 1))
}

/// Reads "RFB 003.008".
fn screen_sharing(text: &str) -> Option<String> {
    let version = text.strip_prefix("RFB ")?.lines().next()?;
    let (major, minor) = version.split_once('.')?;
    let number = |digits: &str| digits.trim().parse::<u16>().ok();
    Some(format!(
        "VNC, protocol {}.{}",
        number(major)?,
        number(minor)?
    ))
}

/// Reads the first packet of MySQL and MariaDB: a length, a sequence number, the
/// version of the protocol, and the version of the server with a zero at the end.
fn mysql(bytes: &[u8]) -> Option<String> {
    const PROTOCOL: u8 = 10;
    const ERROR: u8 = 0xff;
    /// MariaDB adds the text for old clients.
    const COMPATIBILITY_PREFIX: &str = "5.5.5-";
    let (header, content) = bytes.split_first_chunk::<4>()?;
    let [low, middle, high, sequence] = *header;
    let length = usize::from(low) | usize::from(middle) << 8 | usize::from(high) << 16;
    if sequence != 0 || length == 0 || length > content.len() {
        return None;
    }
    match content.split_first()? {
        (&PROTOCOL, rest) => {
            let end = rest.iter().position(|byte| *byte == 0)?;
            let version = std::str::from_utf8(&rest[..end]).ok()?;
            let version = version
                .strip_prefix(COMPATIBILITY_PREFIX)
                .unwrap_or(version);
            Some(match version.split_once("-MariaDB") {
                Some((version, _)) => format!("MariaDB {version}"),
                None => format!("MySQL {version}"),
            })
        }
        // The server refuses the address of this Mac.
        (&ERROR, _) => Some("MySQL or MariaDB".to_owned()),
        _ => None,
    }
}

/// Finds a product that names itself in a sentence, such as
/// "220 (vsFTPd 3.0.5)".
fn known_product(text: &str) -> Option<String> {
    const PRODUCTS: [&str; 14] = [
        "vsFTPd",
        "ProFTPD",
        "Pure-FTPd",
        "FileZilla Server",
        "Microsoft FTP Service",
        "Microsoft ESMTP MAIL Service",
        "OpenSMTPD",
        "Postfix",
        "Exim",
        "Sendmail",
        "Dovecot",
        "Courier-IMAP",
        "Cyrus IMAP",
        "BusyBox",
    ];
    let lowercase = text.to_ascii_lowercase();
    PRODUCTS.into_iter().find_map(|product| {
        let start = lowercase.find(&product.to_ascii_lowercase())?;
        let rest = text[start + product.len()..].trim_start_matches([' ', '/', ',', ':']);
        let rest = rest.strip_prefix("version ").unwrap_or(rest);
        let rest = rest.strip_prefix(['v', 'V']).unwrap_or(rest);
        let is_version =
            |character: char| character.is_ascii_alphanumeric() || "._-".contains(character);
        let end = rest.find(|character| !is_version(character));
        let version = rest[..end.unwrap_or(rest.len())].trim_end_matches(['.', '-']);
        Some(
            if version.starts_with(|character: char| character.is_ascii_digit()) {
                format!("{product} {version}")
            } else {
                product.to_owned()
            },
        )
    })
}

/// Returns the name of the protocol for a greeting without a known product.
fn protocol(port: u16, bytes: &[u8], text: &str) -> Option<&'static str> {
    const MAIL_PORTS: [u16; 3] = [25, 465, 587];
    if is_telnet_command(bytes) {
        Some("Telnet")
    } else if text.starts_with("+OK") {
        Some("Mail server (POP3)")
    } else if text.starts_with("* OK") || text.starts_with("* BYE") {
        Some("Mail server (IMAP)")
    } else if text.starts_with("220") {
        let is_mail = MAIL_PORTS.contains(&port) || text.to_ascii_uppercase().contains("SMTP");
        Some(if is_mail {
            "Mail server (SMTP)"
        } else {
            "File server (FTP)"
        })
    } else {
        None
    }
}

/// The byte that starts a command of the protocol Telnet.
const TELNET_COMMAND: u8 = 0xff;
/// The commands with one more byte: will, will not, do, and do not.
const TELNET_OPTIONS: std::ops::RangeInclusive<u8> = 0xfb..=0xfe;

fn is_telnet_command(bytes: &[u8]) -> bool {
    matches!(bytes, [TELNET_COMMAND, option, ..] if TELNET_OPTIONS.contains(option))
}

/// Removes the commands before the text for the user, such as "login:".
fn without_telnet_commands(mut bytes: &[u8]) -> Vec<u8> {
    let mut text = Vec::with_capacity(bytes.len());
    while let Some((first, rest)) = bytes.split_first() {
        if is_telnet_command(bytes) {
            bytes = bytes.get(3..).unwrap_or_default();
        } else {
            text.push(*first);
            bytes = rest;
        }
    }
    text
}

/// Reads "Apache/2.4.57 (Debian) OpenSSL/3.0.11" as "Apache 2.4.57, OpenSSL
/// 3.0.11".
fn server_products(header: &str) -> Option<String> {
    let mut products: Vec<String> = Vec::new();
    let mut words: Vec<&str> = Vec::new();
    let mut depth = 0_usize;
    for word in header.split_whitespace() {
        let is_comment = depth > 0 || word.starts_with('(');
        depth = (depth + word.matches('(').count()).saturating_sub(word.matches(')').count());
        if is_comment {
            continue;
        }
        if let Some((name, version)) = word.split_once('/') {
            words.push(name);
            products.push(format!("{} {version}", words.join(" ")));
            words.clear();
        } else {
            words.push(word);
        }
    }
    if !words.is_empty() {
        products.push(words.join(" "));
    }
    clean(&products.join(", "))
}

/// Returns the title of a page.
fn title(response: &Response) -> Option<String> {
    let page = decode(response);
    let lowercase = page.to_ascii_lowercase();
    let start = lowercase.find("<title")?;
    let start = start + lowercase[start..].find('>')? + 1;
    let end = lowercase[start..].find("</title")?;
    let title = &page[start..start + end];
    let rest = title.char_indices().nth(LONGEST_TITLE);
    let end = rest.map_or(title.len(), |(index, _)| index);
    clean(&decode_entities(&title[..end]))
}

/// Converts a page to text. Old devices use other encodings than UTF-8.
fn decode(response: &Response) -> String {
    let start = &response.body[..response.body.len().min(ENCODING_SEARCH)];
    let declarations = [
        response.header("content-type").map(str::to_owned),
        Some(String::from_utf8_lossy(start).into_owned()),
    ];
    let encoding = declarations.iter().flatten().find_map(|text| {
        let start = find(text.as_bytes(), b"charset=")? + "charset=".len();
        let label = text.get(start..)?.trim_start_matches(['"', '\'']);
        let end = label.find(|character: char| "\"'; />".contains(character));
        Encoding::for_label(&label.as_bytes()[..end.unwrap_or(label.len())])
    });
    let (text, _, _) = encoding.unwrap_or(UTF_8).decode(&response.body);
    text.into_owned()
}

/// Returns the position of `word`, which has lowercase letters.
fn find(bytes: &[u8], word: &[u8]) -> Option<usize> {
    let mut windows = bytes.windows(word.len());
    windows.position(|window| window.eq_ignore_ascii_case(word))
}

/// Replaces the escaped characters that titles contain, such as `&amp;`.
fn decode_entities(text: &str) -> String {
    /// The longest name between the ampersand and the semicolon.
    const LONGEST_NAME: usize = 8;
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        decoded.push_str(&rest[..start]);
        rest = &rest[start..];
        // A device can send thousands of ampersands. A search in the whole rest
        // for each of them would block the thread for seconds.
        let mut near = rest.bytes().take(LONGEST_NAME + 1);
        let end = near.position(|byte| byte == b';');
        let character = end.and_then(|end| entity(&rest[1..end]));
        if let (Some(end), Some(character)) = (end, character) {
            decoded.push(character);
            rest = &rest[end + 1..];
        } else {
            decoded.push('&');
            rest = &rest[1..];
        }
    }
    decoded + rest
}

fn entity(name: &str) -> Option<char> {
    let code = |digits: &str, radix| {
        u32::from_str_radix(digits, radix)
            .ok()
            .and_then(char::from_u32)
    };
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some(' '),
        "ndash" => Some('–'),
        "mdash" => Some('—'),
        "copy" => Some('©'),
        "reg" => Some('®'),
        "trade" => Some('™'),
        _ => {
            let digits = name.strip_prefix('#')?;
            match digits.strip_prefix(['x', 'X']) {
                Some(digits) => code(digits, 16),
                None => code(digits, 10),
            }
        }
    }
}

impl Certificate {
    /// Reads the certificate in the binary format DER. Returns `None` if the
    /// certificate is not valid.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let (_, certificate) = X509Certificate::from_der(bytes).ok()?;
        let extension = certificate.subject_alternative_name().ok().flatten();
        let other_name = extension.and_then(|extension| {
            let mut names = extension.value.general_names.iter();
            names.find_map(|name| match name {
                GeneralName::DNSName(name) => clean(name),
                _ => None,
            })
        });
        let until = certificate.validity().not_after.timestamp();
        Some(Self {
            name: common_name(certificate.subject())
                .or(other_name)
                .or_else(|| clean(&certificate.subject().to_string()))
                .unwrap_or_else(|| "No name".to_owned()),
            issuer: common_name(certificate.issuer())
                .or_else(|| clean(&certificate.issuer().to_string()))
                .unwrap_or_else(|| "No name".to_owned()),
            // The end 99991231235959Z stands for no end, and is later than the
            // latest timestamp.
            valid_until: Timestamp::from_second(until).ok(),
            is_self_signed: certificate.subject().as_raw() == certificate.issuer().as_raw(),
        })
    }
}

/// Returns the part of a name that people recognize.
fn common_name(name: &X509Name<'_>) -> Option<String> {
    let common = name.iter_common_name().chain(name.iter_organization());
    common
        .filter_map(|attribute| attribute.as_str().ok())
        .find_map(clean)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn product(port: u16, greeting: &[u8]) -> String {
        read_greeting(port, greeting).product.unwrap_or_default()
    }

    fn page(answer: &str) -> (Option<String>, u16, Option<String>) {
        let identification = read_answer(answer.as_bytes());
        let web = identification.web.unwrap();
        (identification.product, web.status, web.title)
    }

    #[test]
    fn reads_the_versions_of_servers_that_speak_first() {
        for (port, greeting, expected) in [
            (22, "SSH-2.0-OpenSSH_9.7\r\n", "OpenSSH 9.7"),
            (
                22,
                "Welcome\r\nSSH-2.0-dropbear_2022.83\r\n",
                "dropbear 2022.83",
            ),
            (22, "SSH-2.0-OpenSSH_9.6p1 Ubuntu-3\r\n", "OpenSSH 9.6p1"),
            (5900, "RFB 003.008\n", "VNC, protocol 3.8"),
            (21, "220 (vsFTPd 3.0.5)\r\n", "vsFTPd 3.0.5"),
            (
                21,
                "220 ProFTPD Server (Archive) [192.0.2.1]\r\n",
                "ProFTPD",
            ),
            (
                21,
                "220-FileZilla Server version 1.8.\r\n220 Hi\r\n",
                "FileZilla Server 1.8",
            ),
            (21, "220 Ready\r\n", "File server (FTP)"),
            (25, "220 mail.example ESMTP Postfix (Debian)\r\n", "Postfix"),
            (25, "220 mail.example ESMTP Exim 4.97 Tue\r\n", "Exim 4.97"),
            (2525, "220 mail.example ESMTP\r\n", "Mail server (SMTP)"),
            (110, "+OK Hello\r\n", "Mail server (POP3)"),
            (
                143,
                "* OK [CAPABILITY IMAP4rev1] Dovecot ready.\r\n",
                "Dovecot",
            ),
        ] {
            assert_eq!(product(port, greeting.as_bytes()), expected, "{greeting}");
        }
    }

    #[test]
    fn reads_the_first_packet_of_a_database() {
        let packet = |version: &str| {
            let mut content = vec![10];
            content.extend(version.bytes());
            content.extend([0, 1, 2, 3, 4]);
            let mut packet = vec![content.len() as u8, 0, 0, 0];
            packet.extend(content);
            packet
        };
        assert_eq!(product(3306, &packet("8.0.36")), "MySQL 8.0.36");
        let version = "5.5.5-10.11.6-MariaDB-0+deb12u1";
        assert_eq!(product(3306, &packet(version)), "MariaDB 10.11.6");
        assert_eq!(product(3306, b"\x03\0\0\0\xff\x6a\x04"), "MySQL or MariaDB");
        // The packet is longer than the data.
        assert_eq!(product(3306, b"\xff\0\0\0\x0a8.0\0"), "");
    }

    #[test]
    fn reads_a_terminal_without_its_commands() {
        let identification = read_greeting(23, b"\xff\xfd\x18\xff\xfb\x01\r\nrouter login: ");
        assert_eq!(identification.product.as_deref(), Some("Telnet"));
        assert_eq!(identification.greeting.as_deref(), Some("router login:"));
        assert_eq!(read_greeting(23, b"\xff\xfd").greeting, None);
    }

    #[test]
    fn reads_the_server_and_the_title() {
        assert_eq!(
            page(
                "HTTP/1.1 200 OK\r\nServer: nginx/1.27\r\n\r\n<html><TITLE lang=en>\n R&amp;D &#8211; Archive\n</TITLE>"
            ),
            (Some("nginx 1.27".into()), 200, Some("R&D – Archive".into()))
        );
        let server = "Apache/2.4.57 (Debian; x) mod_ssl/2.4 Boa Web";
        assert_eq!(
            page(&format!(
                "HTTP/1.0 401 Unauthorized\r\nServer: {server}\r\n\r\n"
            )),
            (
                Some("Apache 2.4.57, mod_ssl 2.4, Boa Web".into()),
                401,
                None
            )
        );
        assert_eq!(
            page("HTTP/1.1 200 OK\r\n\r\n<title>&;&x;&"),
            (None, 200, None)
        );
        assert_eq!(
            decode_entities("&;&x; &#xffffffff; &amp"),
            "&;&x; &#xffffffff; &amp"
        );
    }

    #[test]
    fn limits_the_work_for_the_title_of_a_page() {
        const LARGEST_PAGE: usize = 256 * 1024;
        let ampersands = "&".repeat(LARGEST_PAGE);
        let page = format!("HTTP/1.1 200 OK\r\n\r\n<title>{ampersands}</title>");
        let start = Instant::now();
        let title = read_answer(page.as_bytes()).web.unwrap().title.unwrap();
        let time = start.elapsed();
        assert_eq!(title.chars().count(), LONGEST_TEXT);
        assert!(time < Duration::from_millis(50), "{time:?}");
        // The text after the limit is not part of the title.
        let spaces = " ".repeat(LONGEST_TITLE);
        let page = format!("HTTP/1.1 200 OK\r\n\r\n<title>é{spaces}end</title>");
        let title = read_answer(page.as_bytes()).web.unwrap().title;
        assert_eq!(title.as_deref(), Some("é"));
    }

    #[test]
    fn looks_for_the_end_of_an_entity_only_near_its_start() {
        assert_eq!(decode_entities("&#x1F600;"), "\u{1f600}");
        assert_eq!(decode_entities("&#000065;&#0000065;"), "A&#0000065;");
        assert_eq!(decode_entities("&é&é日本語;&amp;"), "&é&é日本語;&");
    }

    #[test]
    fn reads_the_title_of_an_old_page() {
        let title = [0x83, 0x8b, 0x81, 0x5b, 0x83, 0x5e];
        for (header, page) in [
            ("Content-Type: text/html; charset=Shift_JIS\r\n", "<title>"),
            (
                "",
                "<meta http-equiv=x content=\"text/html; charset=x-sjis\"><title>",
            ),
        ] {
            let mut answer = format!("HTTP/1.0 200 OK\r\n{header}\r\n{page}").into_bytes();
            answer.extend(title);
            answer.extend(b"</title>");
            let web = read_answer(&answer).web.unwrap();
            assert_eq!(web.title.as_deref(), Some("ルータ"));
        }
    }

    #[test]
    fn accepts_any_answer() {
        assert_eq!(read_answer(b"").note, Some(Note::NoAnswer));
        assert_eq!(read_answer(&[0x80; 50]).note, Some(Note::NoAnswer));
        let answer = read_answer(b"-ERR unknown command\r\n");
        assert_eq!(answer.greeting.as_deref(), Some("-ERR unknown command"));
        for length in 0..40 {
            for byte in [0, 0x0a, 0xff, b'&', b'<', b'-'] {
                let _ = read_greeting(1, &vec![byte; length]);
                let _ = Certificate::read(&vec![byte; length]);
            }
        }
    }

    #[test]
    fn recognizes_the_need_for_encryption() {
        assert!(requires_encryption(b"\x15\x03\x01\x00\x02\x02\x46"));
        assert!(requires_encryption(
            b"HTTP/1.1 400 Bad Request\r\n\r\nThe plain HTTP request was sent to HTTPS port"
        ));
        assert!(!requires_encryption(b"HTTP/1.1 400 Bad Request\r\n\r\nBad"));
        assert!(!requires_encryption(
            b"HTTP/1.1 200 OK\r\n\r\nhttps://example.com"
        ));
        assert!(is_encrypted(443) && is_encrypted(8443) && is_encrypted(993));
        assert!(!is_encrypted(80) && !is_encrypted(12_345));
        assert!(!accepts_requests(9100) && accepts_requests(631));
    }

    #[test]
    fn knows_when_an_answer_is_complete() {
        for (answer, expected) in [
            (&b"HTT"[..], false),
            (b"HTTP/1.1 200 OK\r\nServer: x", false),
            (b"HTTP/1.1 200 OK\r\n\r\n<title>a", false),
            (b"HTTP/1.1 200 OK\r\n\r\n<title>a</TITLE>", true),
            (b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\na", false),
            (b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nab", true),
            (b"-ERR unknown", true),
        ] {
            assert_eq!(is_complete(answer), expected, "{answer:?}");
        }
    }
}
