//! The ports that a check of one device asks, and what they offer.

use std::{net::IpAddr, ops::RangeInclusive};

use serde::{Deserialize, Serialize};

/// How the user can open a service.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OpenWith {
    /// The web browser, without encryption.
    Browser,
    /// The web browser, with encryption.
    SecureBrowser,
    /// The terminal.
    Ssh,
    /// The Finder, for files.
    Smb,
    /// The Finder, for files of older Mac computers.
    Afp,
    /// The app for the control of another screen.
    ScreenSharing,
}

impl OpenWith {
    /// Returns the name of the action for the user.
    pub const fn action(self) -> &'static str {
        match self {
            Self::Browser | Self::SecureBrowser => "Open in Browser",
            Self::Ssh => "Connect with SSH",
            Self::Smb | Self::Afp => "Show Files in Finder",
            Self::ScreenSharing => "Share Screen",
        }
    }

    const fn scheme(self) -> (&'static str, u16) {
        match self {
            Self::Browser => ("http", 80),
            Self::SecureBrowser => ("https", 443),
            Self::Ssh => ("ssh", 22),
            Self::Smb => ("smb", 445),
            Self::Afp => ("afp", 548),
            Self::ScreenSharing => ("vnc", 5900),
        }
    }

    /// Returns the address that macOS opens with the default app.
    pub fn url(self, address: IpAddr, port: u16) -> String {
        let (scheme, default_port) = self.scheme();
        let host = match address {
            IpAddr::V4(address) => address.to_string(),
            IpAddr::V6(address) => format!("[{address}]"),
        };
        if port == default_port {
            format!("{scheme}://{host}")
        } else {
            format!("{scheme}://{host}:{port}")
        }
    }
}

/// A TCP port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Port {
    /// The number.
    pub number: u16,
    /// What a device usually offers on the port. `None` for a number that has no
    /// widespread purpose.
    pub service: Option<&'static str>,
    /// How the user can open the service.
    pub open_with: Option<OpenWith>,
}

impl Port {
    /// Returns the port with its usual purpose.
    pub fn of(number: u16) -> Self {
        [&COMMON_PORTS[..], &OTHER_PORTS]
            .into_iter()
            .find_map(|ports| {
                let index = ports.binary_search_by_key(&number, |port| port.number);
                index.ok().map(|index| ports[index])
            })
            .unwrap_or(Self {
                number,
                service: None,
                open_with: None,
            })
    }
}

/// Which ports a check asks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PortScope {
    /// The ports of [`COMMON_PORTS`].
    #[default]
    Common,
    /// The ports that the IANA reserves for services of the system.
    WellKnown,
    /// Every port.
    All,
    /// The ports that the user entered.
    Own,
}

impl PortScope {
    /// All scopes in the order of the menu.
    pub const ALL: [Self; 4] = [Self::Common, Self::WellKnown, Self::All, Self::Own];

    /// Returns the name for the user.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Common => "Common ports",
            Self::WellKnown => "Ports 1 to 1,023",
            Self::All => "All ports",
            Self::Own => "Own ports",
        }
    }

    /// Returns the ports of the scope. `own` is the text for [`Self::Own`].
    ///
    /// The common ports come first. The user then sees the likely results early,
    /// and a device that answers only on a common port does not look silent.
    ///
    /// # Errors
    ///
    /// Returns an explanation if `own` is not valid. See [`parse_ports`].
    pub fn numbers(self, own: &str) -> Result<Vec<u16>, String> {
        // A long text can repeat the same large range. The table keeps the memory
        // independent of the text.
        let mut is_selected = vec![false; PORTS];
        let mut select = |ports: RangeInclusive<u16>| {
            is_selected[usize::from(*ports.start())..=usize::from(*ports.end())].fill(true);
        };
        match self {
            Self::Common => COMMON_PORTS
                .iter()
                .for_each(|port| select(port.number..=port.number)),
            Self::WellKnown => select(1..=LAST_WELL_KNOWN_PORT),
            Self::All => select(1..=u16::MAX),
            Self::Own => parse_ports(own)?.into_iter().for_each(select),
        }
        let is_common = |number: &u16| {
            let index = COMMON_PORTS.binary_search_by_key(number, |port| port.number);
            index.is_ok()
        };
        let common = COMMON_PORTS.iter().map(|port| port.number);
        let others = (1..=u16::MAX).filter(|number| !is_common(number));
        Ok(common
            .chain(others)
            .filter(|number| is_selected[usize::from(*number)])
            .collect())
    }
}

/// The number of open ports that the app shows, and that it identifies. Some
/// firewalls accept connections on every port, and thousands of rows make the
/// window slow.
pub const SHOWN_PORTS: usize = 200;
/// The number of all port numbers, with the invalid number 0.
const PORTS: usize = 1 << u16::BITS;
/// The last port that the IANA reserves for services of the system.
const LAST_WELL_KNOWN_PORT: u16 = 1_023;

/// Reads ports and ranges that commas or spaces separate, such as
/// "22, 80, 8000-8100".
///
/// # Errors
///
/// Returns an explanation that names the first wrong part, without a full stop.
pub fn parse_ports(text: &str) -> Result<Vec<RangeInclusive<u16>>, String> {
    // A dash with spaces around it still connects the two numbers of a range.
    let text = text.replace(['–', '—'], "-");
    let parts: Vec<&str> = text.split('-').map(str::trim).collect();
    let text = parts.join("-");
    let ranges: Vec<_> = text
        .split(|character: char| character == ',' || character.is_whitespace())
        .filter(|part| !part.is_empty())
        .map(parse_range)
        .collect::<Result<_, _>>()?;
    if ranges.is_empty() {
        return Err("Enter at least one port, such as 80 or 8000-8100".to_owned());
    }
    Ok(ranges)
}

fn parse_range(part: &str) -> Result<RangeInclusive<u16>, String> {
    let (first, last) = part.split_once('-').unwrap_or((part, part));
    let number = |text: &str| {
        let is_number = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
        if !is_number {
            return Err(format!(
                "“{part}” is not a port. Enter a number such as 80, or a range such as 8000-8100"
            ));
        }
        let number = text.parse().ok().filter(|number| *number > 0);
        number.ok_or_else(|| format!("“{text}” is not a port. Enter a number from 1 to 65535"))
    };
    let (first, last) = (number(first)?, number(last)?);
    if first > last {
        return Err(format!(
            "“{part}” ends before it starts. Enter {last}-{first}"
        ));
    }
    Ok(first..=last)
}

const fn port(number: u16, service: &'static str) -> Port {
    Port {
        number,
        service: Some(service),
        open_with: None,
    }
}

const fn open(number: u16, service: &'static str, open_with: OpenWith) -> Port {
    Port {
        number,
        service: Some(service),
        open_with: Some(open_with),
    }
}

use OpenWith::{Afp, Browser, ScreenSharing, SecureBrowser, Smb, Ssh};

/// The ports that devices at home and in an office use most.
pub const COMMON_PORTS: [Port; 100] = [
    port(20, "File transfer data (FTP)"),
    port(21, "File transfer (FTP)"),
    open(22, "Remote login (SSH)", Ssh),
    port(23, "Remote login without encryption (Telnet)"),
    port(25, "Mail transfer (SMTP)"),
    port(53, "Name server (DNS)"),
    port(79, "User information (Finger)"),
    open(80, "Website", Browser),
    open(81, "Website", Browser),
    port(88, "Sign-in (Kerberos)"),
    port(106, "Password change (POP3)"),
    port(110, "Mail (POP3)"),
    port(111, "Remote calls (RPC)"),
    port(113, "User information (Ident)"),
    port(119, "News (NNTP)"),
    port(135, "Windows remote calls (RPC)"),
    port(139, "Windows file sharing (NetBIOS)"),
    port(143, "Mail (IMAP)"),
    port(179, "Routing (BGP)"),
    port(199, "Device management (SMUX)"),
    port(389, "Directory (LDAP)"),
    port(427, "Service directory (SLP)"),
    open(443, "Encrypted website", SecureBrowser),
    open(445, "File sharing (SMB)", Smb),
    port(465, "Encrypted mail transfer (SMTP)"),
    port(515, "Printing (LPD)"),
    open(548, "File sharing (AFP)", Afp),
    port(554, "Video stream (RTSP)"),
    port(587, "Mail transfer (SMTP)"),
    open(631, "Printing (IPP)", Browser),
    port(636, "Encrypted directory (LDAP)"),
    port(853, "Encrypted name server (DNS)"),
    port(873, "File copy (rsync)"),
    port(902, "Virtual machines (VMware)"),
    port(990, "Encrypted file transfer (FTP)"),
    port(993, "Encrypted mail (IMAP)"),
    port(995, "Encrypted mail (POP3)"),
    port(1080, "Proxy (SOCKS)"),
    port(1433, "Database (SQL Server)"),
    port(1521, "Database (Oracle)"),
    port(1723, "VPN (PPTP)"),
    port(1883, "Smart home messages (MQTT)"),
    port(1935, "Video stream (RTMP)"),
    port(2049, "File sharing (NFS)"),
    port(2375, "Containers without encryption (Docker)"),
    port(2376, "Containers (Docker)"),
    port(3000, "Web app"),
    port(3128, "Proxy (Squid)"),
    port(3283, "Apple Remote Desktop"),
    port(3306, "Database (MySQL)"),
    port(3389, "Windows remote desktop (RDP)"),
    port(3689, "Music sharing (DAAP)"),
    port(4070, "Spotify Connect"),
    port(4444, "Remote control"),
    port(5000, "AirPlay or a web app"),
    port(5001, "Web app"),
    port(5060, "Internet telephony (SIP)"),
    port(5222, "Chat (XMPP)"),
    port(5357, "Windows device discovery (WSD)"),
    port(5432, "Database (PostgreSQL)"),
    port(5555, "Android debugging (ADB)"),
    port(5800, "Screen sharing in a browser (VNC)"),
    open(5900, "Screen sharing (VNC)", ScreenSharing),
    open(5901, "Screen sharing (VNC)", ScreenSharing),
    port(5985, "Windows management (WinRM)"),
    port(6379, "Database (Redis)"),
    port(6443, "Containers (Kubernetes)"),
    port(6881, "File exchange (BitTorrent)"),
    port(7000, "AirPlay"),
    port(7100, "AirPlay screen"),
    port(7547, "Management by the provider (TR-069)"),
    open(8000, "Website", Browser),
    open(8006, "Virtual machines (Proxmox)", SecureBrowser),
    open(8008, "Google Cast", Browser),
    port(8009, "Google Cast control"),
    open(8080, "Website", Browser),
    open(8081, "Website", Browser),
    open(8083, "Website", Browser),
    open(8086, "Database (InfluxDB)", Browser),
    open(8088, "Website", Browser),
    open(8096, "Media server (Jellyfin)", Browser),
    open(8123, "Smart home (Home Assistant)", Browser),
    open(8443, "Encrypted website", SecureBrowser),
    port(8554, "Video stream (RTSP)"),
    port(8883, "Encrypted smart home messages (MQTT)"),
    open(8888, "Website", Browser),
    open(9000, "Website", Browser),
    port(9001, "Web app"),
    open(9090, "Management website", Browser),
    port(9100, "Printing (JetDirect)"),
    port(9200, "Search (Elasticsearch)"),
    open(9443, "Encrypted website", SecureBrowser),
    open(10000, "Management website (Webmin)", SecureBrowser),
    port(11434, "Language models (Ollama)"),
    port(22000, "File synchronization (Syncthing)"),
    port(27017, "Database (MongoDB)"),
    open(32400, "Media server (Plex)", Browser),
    port(49152, "UPnP description"),
    port(55443, "Smart lamp (Yeelight)"),
    port(62078, "Synchronization of an iPhone or iPad"),
];

/// More ports from the registry of the IANA. A check of the common ports does not
/// ask them, because few devices use them.
const OTHER_PORTS: [Port; 52] = [
    port(7, "Echo"),
    port(9, "Discard"),
    port(13, "Date and time (Daytime)"),
    port(19, "Test characters (Chargen)"),
    port(37, "Time"),
    port(43, "Domain owners (Whois)"),
    port(49, "Sign-in (TACACS)"),
    port(70, "Documents (Gopher)"),
    port(102, "Industrial control (S7)"),
    port(161, "Device management (SNMP)"),
    port(194, "Chat (IRC)"),
    port(464, "Password change (Kerberos)"),
    port(502, "Industrial control (Modbus)"),
    port(512, "Remote commands (rexec)"),
    port(513, "Remote login without encryption (rlogin)"),
    port(514, "Remote commands (rsh)"),
    port(593, "Windows remote calls (RPC over HTTP)"),
    port(749, "Sign-in administration (Kerberos)"),
    port(860, "Network disks (iSCSI)"),
    port(992, "Encrypted remote login (Telnet)"),
    port(1194, "VPN (OpenVPN)"),
    port(1352, "Groupware (Notes)"),
    port(1900, "UPnP discovery"),
    port(2181, "Coordination of servers (ZooKeeper)"),
    port(2379, "Coordination of servers (etcd)"),
    port(3260, "Network disks (iSCSI)"),
    port(3268, "Directory (Active Directory)"),
    port(3269, "Encrypted directory (Active Directory)"),
    port(3478, "Connection aid (STUN)"),
    port(3493, "Power supply (NUT)"),
    port(3690, "Source code (Subversion)"),
    port(4369, "Erlang services"),
    port(4840, "Industrial control (OPC UA)"),
    port(5061, "Encrypted Internet telephony (SIP)"),
    port(5269, "Chat between servers (XMPP)"),
    port(5671, "Encrypted messages (AMQP)"),
    port(5672, "Messages (AMQP)"),
    port(5984, "Database (CouchDB)"),
    port(5986, "Encrypted Windows management (WinRM)"),
    port(6000, "Display server (X11)"),
    port(6566, "Scanning (SANE)"),
    port(6667, "Chat (IRC)"),
    port(9101, "Backup (Bacula)"),
    port(9102, "Backup (Bacula)"),
    port(9103, "Backup (Bacula)"),
    port(9418, "Source code (Git)"),
    port(10050, "Monitoring (Zabbix)"),
    port(11211, "Memory cache (memcached)"),
    port(17500, "Synchronization (Dropbox)"),
    port(25565, "Game server (Minecraft)"),
    port(44818, "Industrial control (EtherNet/IP)"),
    port(47808, "Building control (BACnet)"),
];

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr};

    use super::*;

    #[test]
    fn has_each_port_once_in_ascending_order() {
        for ports in [&COMMON_PORTS[..], &OTHER_PORTS] {
            let mut pairs = ports.windows(2);
            assert!(pairs.all(|pair| pair[0].number < pair[1].number));
        }
        let mut others = OTHER_PORTS.iter();
        assert!(others.all(|other| !COMMON_PORTS.iter().any(|port| port.number == other.number)));
    }

    #[test]
    fn names_only_the_ports_with_a_purpose() {
        assert_eq!(Port::of(22), COMMON_PORTS[2]);
        assert_eq!(Port::of(502).service, Some("Industrial control (Modbus)"));
        assert_eq!(Port::of(8_099).service, None);
        assert_eq!(Port::of(8_099).number, 8_099);
    }

    #[test]
    fn a_scope_starts_with_the_common_ports() {
        let numbers = |scope: PortScope| scope.numbers("8099, 80, 1-22, 22").unwrap();
        assert_eq!(numbers(PortScope::Common).len(), 100);
        assert_eq!(numbers(PortScope::WellKnown).len(), 1_023);
        let mut all = numbers(PortScope::All);
        assert!(
            all[..100]
                .iter()
                .copied()
                .eq(COMMON_PORTS.iter().map(|port| port.number))
        );
        all.sort_unstable();
        assert!(all.into_iter().eq(1..=u16::MAX));
        let own = numbers(PortScope::Own);
        assert_eq!(own[..5], [20, 21, 22, 80, 1]);
        assert_eq!(own.len(), 24);
    }

    #[test]
    fn repeated_ranges_need_no_more_memory() {
        let text = "1-65535 ".repeat(200);
        let numbers = PortScope::Own.numbers(&text).unwrap();
        assert_eq!(numbers.len(), PORTS - 1);
        assert!(numbers.capacity() <= PORTS * 2, "{}", numbers.capacity());
    }

    #[test]
    fn reads_ports_and_ranges() {
        assert_eq!(
            parse_ports("22, 80, 8000-8100"),
            Ok(vec![22..=22, 80..=80, 8000..=8100])
        );
        assert_eq!(
            parse_ports(" 22 80\t1 – 3,,"),
            Ok(vec![22..=22, 80..=80, 1..=3])
        );
        assert_eq!(parse_ports("65535").map(|ranges| ranges.len()), Ok(1));
    }

    #[test]
    fn names_the_wrong_part() {
        for (text, part) in [
            ("22, http", "“http”"),
            ("22, 0", "“0”"),
            ("80, 65536", "“65536”"),
            ("99999999999", "“99999999999”"),
            ("80-", "“80-”"),
            ("-80", "“-80”"),
            ("1-2-3", "“1-2-3”"),
            ("+80", "“+80”"),
            ("90-80", "Enter 80-90"),
            (" , ", "at least one port"),
        ] {
            let problem = parse_ports(text).unwrap_err();
            assert!(problem.contains(part), "{text}: {problem}");
        }
    }

    #[test]
    fn builds_addresses_for_the_default_apps() {
        let address = Ipv4Addr::new(192, 0, 2, 1).into();
        assert_eq!(Browser.url(address, 80), "http://192.0.2.1");
        assert_eq!(Browser.url(address, 8080), "http://192.0.2.1:8080");
        assert_eq!(SecureBrowser.url(address, 443), "https://192.0.2.1");
        assert_eq!(ScreenSharing.url(address, 5901), "vnc://192.0.2.1:5901");
        assert_eq!(Smb.url(Ipv6Addr::LOCALHOST.into(), 445), "smb://[::1]");
    }
}
