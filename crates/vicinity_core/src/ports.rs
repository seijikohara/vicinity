//! The ports that a check of one device asks, and what they offer.

use std::net::IpAddr;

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

/// A TCP port with a known purpose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Port {
    /// The number.
    pub number: u16,
    /// What a device usually offers on the port.
    pub service: &'static str,
    /// How the user can open the service.
    pub open_with: Option<OpenWith>,
}

const fn port(number: u16, service: &'static str) -> Port {
    Port {
        number,
        service,
        open_with: None,
    }
}

const fn open(number: u16, service: &'static str, open_with: OpenWith) -> Port {
    Port {
        number,
        service,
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

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr};

    use super::*;

    #[test]
    fn has_each_port_once_in_ascending_order() {
        assert!(
            COMMON_PORTS
                .windows(2)
                .all(|pair| pair[0].number < pair[1].number)
        );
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
