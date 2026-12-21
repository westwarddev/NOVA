//! Reaching a mail server: encrypted always, and only with the right server at the other end.

use std::fmt::Debug;
use std::time::Duration;

use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::time::timeout;

use super::account::{is_loopback, Kind, Server, Trust};

const CONNECT: Duration = Duration::from_secs(15);

/// What can go wrong, without anything the server said: its answers can quote mails, and
/// the crates' errors can quote commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// Nobody answers: no internet, a wrong server, the Bridge not started.
    Unreachable,
    /// It answered, but its certificate is not one Windows trusts for this name.
    Certificate,
    /// The Bridge shows another certificate than the one NOVA remembered.
    OtherCertificate,
    /// No encryption on offer.
    NoEncryption,
    Login,
    Timeout,
    /// The connection broke off in the middle.
    Lost,
    /// The server didn't want to do it.
    Refused,
    /// The mail isn't there any more.
    Gone,
    /// Something newer was asked in the meantime.
    Superseded,
    Other(String),
}

impl Fault {
    /// In the user's words; what helps depends on the kind of mailbox.
    pub fn say(&self, kind: Kind) -> String {
        match (self, kind) {
            (Fault::Unreachable, Kind::Proton) => "Die Proton Mail Bridge antwortet nicht. Läuft sie, und stimmen die Anschlüsse?",
            (Fault::Unreachable, Kind::Gmail) => "Gmail ist gerade nicht erreichbar. Prüf kurz deine Internetverbindung.",
            (Fault::Unreachable, Kind::Other) => "Der Mail-Server ist nicht erreichbar. Prüf kurz das Internet und den Servernamen.",
            (Fault::Certificate, _) => "Der Server konnte nicht beweisen, dass er der richtige ist. NOVA hat darum nichts gesendet.",
            (Fault::OtherCertificate, _) => "Die Bridge zeigt einen anderen Ausweis als beim Einrichten. Hast du sie neu installiert, dann richte das Postfach noch einmal ein. Sonst schau lieber nach, was da läuft.",
            (Fault::NoEncryption, _) => "Der Server bietet keine Verschlüsselung an. NOVA hat dein Passwort darum nicht gesendet.",
            (Fault::Login, Kind::Gmail) => "Google hat das App-Passwort nicht angenommen. Erstell ein neues und trag es hier ein.",
            (Fault::Login, Kind::Proton) => "Die Bridge hat das Passwort nicht angenommen. Gemeint ist das Passwort, das die Bridge anzeigt, nicht dein Proton-Passwort.",
            (Fault::Login, Kind::Other) => "Der Server hat Benutzername oder Passwort nicht angenommen.",
            (Fault::Timeout, _) => "Das hat zu lange gedauert. Versuch es gleich noch einmal.",
            (Fault::Lost, _) => "Die Verbindung ist abgebrochen. Versuch es gleich noch einmal.",
            (Fault::Refused, _) => "Der Mail-Server hat das abgelehnt.",
            (Fault::Gone, _) => "Diese Mail ist nicht mehr dort, wo sie war.",
            (Fault::Superseded, _) => "Überholt.",
            (Fault::Other(text), _) => text,
        }
        .to_string()
    }
}

pub trait Io: AsyncRead + AsyncWrite + Unpin + Send + Sync + Debug {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send + Sync + Debug> Io for T {}
pub type Stream = Box<dyn Io>;

pub async fn reach(server: &Server) -> Result<Stream, Fault> {
    let stream = timeout(CONNECT, TcpStream::connect((server.host.as_str(), server.port))).await.map_err(|_| Fault::Unreachable)?.map_err(|_| Fault::Unreachable)?;
    let _ = stream.set_nodelay(true);
    Ok(Box::new(stream))
}

pub fn fingerprint(certificate: &[u8]) -> String {
    Sha256::digest(certificate).iter().map(|b| format!("{b:02x}")).collect()
}

/// SECURITY: the one place that decides about a certificate nobody vouches for. Only a
/// server on this PC, and only the certificate it had the first time.
pub fn check_pin(host: &str, certificate: &[u8], pin: &Option<String>) -> Result<String, Fault> {
    if !is_loopback(host) || certificate.is_empty() {
        return Err(Fault::Certificate);
    }
    let seen = fingerprint(certificate);
    match pin {
        Some(known) if *known != seen => Err(Fault::OtherCertificate),
        _ => Ok(seen),
    }
}

/// Encrypts a connection. For the Bridge it also says which certificate was seen, checked
/// before a single private byte is sent.
pub async fn encrypt(stream: Stream, host: &str, trust: &Trust) -> Result<(Stream, Option<String>), Fault> {
    let own = matches!(trust, Trust::Pinned(_)) && is_loopback(host);
    let mut builder = native_tls::TlsConnector::builder();
    builder.min_protocol_version(Some(native_tls::Protocol::Tlsv12));
    if own {
        builder.danger_accept_invalid_certs(true).danger_accept_invalid_hostnames(true);
    }
    let connector = tokio_native_tls::TlsConnector::from(builder.build().map_err(|_| Fault::Certificate)?);
    let tls = timeout(CONNECT, connector.connect(host, stream)).await.map_err(|_| Fault::Timeout)?.map_err(|_| Fault::Certificate)?;
    let Trust::Pinned(pin) = trust else { return Ok((Box::new(tls), None)) };
    let certificate = tls.get_ref().peer_certificate().ok().flatten().and_then(|c| c.to_der().ok()).ok_or(Fault::Certificate)?;
    let seen = check_pin(host, &certificate, pin)?;
    Ok((Box::new(tls), Some(seen)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_certificate_counts_and_only_on_this_pc() {
        let first = check_pin("127.0.0.1", b"bridge", &None).unwrap();
        assert_eq!(check_pin("127.0.0.1", b"bridge", &Some(first.clone())), Ok(first.clone()));
        assert_eq!(check_pin("127.0.0.1", b"another", &Some(first.clone())), Err(Fault::OtherCertificate));
        for far in ["192.168.1.4", "localhost", "imap.gmail.com", ""] {
            assert_eq!(check_pin(far, b"bridge", &Some(first.clone())), Err(Fault::Certificate), "{far}");
        }
        assert_eq!(check_pin("127.0.0.1", b"", &None), Err(Fault::Certificate));
    }
}
