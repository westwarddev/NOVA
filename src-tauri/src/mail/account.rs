//! The mailboxes the user added: where they are, how NOVA connects and what may be trusted.
//! Passwords are never in here. They live in Windows Credential Manager, by the account's id.

use std::net::IpAddr;

use serde::{Deserialize, Serialize};

use crate::storage::{self, Database};

const KEY: &str = "nova.mail";
/// Plenty for one person; the list is asked one mailbox after the other.
pub const MOST_ACCOUNTS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Gmail,
    Proton,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Security {
    /// Encrypted from the first byte (IMAP 993, SMTP 465).
    Tls,
    /// Starts in the clear and switches before anything private is said (SMTP 587, the Bridge).
    Starttls,
    /// The fake server of the tests; no such thing exists in the app.
    #[cfg(test)]
    Plain,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    pub host: String,
    pub port: u16,
    pub security: Security,
}

/// What a server's certificate is checked against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trust {
    /// Like a browser: a certificate Windows trusts, for this very name.
    Windows,
    /// Proton Mail Bridge on this PC: its own certificate, the same one every time
    /// (`None`: the first connection, which then decides which one that is).
    Pinned(Option<String>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub kind: Kind,
    pub address: String,
    /// The name others see next to the address.
    #[serde(default)]
    pub name: String,
    /// What the server knows the user by; mostly the address.
    pub user: String,
    pub imap: Server,
    pub smtp: Server,
    /// The Bridge's certificates (SHA-256, hex) as they were when the account was added.
    #[serde(default)]
    pub imap_pin: Option<String>,
    #[serde(default)]
    pub smtp_pin: Option<String>,
    #[serde(default)]
    pub signature: String,
}

impl Account {
    /// SECURITY: an own certificate is only ever accepted from a server on this very PC. The
    /// address has to be the loopback number itself, so no name can lead somewhere else.
    pub fn trust(&self, server: &Server, pin: &Option<String>) -> Trust {
        if self.kind == Kind::Proton && is_loopback(&server.host) {
            Trust::Pinned(pin.clone())
        } else {
            Trust::Windows
        }
    }

    pub fn secret_target(&self) -> String {
        secret_target(&self.id)
    }

    /// "Luca <luca@example.com>", or the address alone.
    pub fn shown(&self) -> String {
        if self.name.trim().is_empty() {
            self.address.clone()
        } else {
            format!("{} <{}>", self.name.trim(), self.address)
        }
    }
}

pub fn secret_target(id: &str) -> String {
    format!("NOVA:mail:{id}")
}

pub fn is_loopback(host: &str) -> bool {
    host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// How NOVA should sound when it writes a mail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    #[default]
    Casual,
    Neutral,
    Formal,
    /// Like the user's own mails: short pieces of the last ones sent go along to the AI.
    Mine,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    pub accounts: Vec<Account>,
    /// Tell the user about new mail. Off until they want it.
    pub notify: bool,
    pub tone: Tone,
}

pub fn load(db: &Database) -> Prefs {
    db.with(|c| storage::kv_get(c, KEY)).ok().flatten().and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default()
}

pub fn save(db: &Database, prefs: &Prefs) -> Result<(), String> {
    let json = serde_json::to_string(prefs).map_err(|e| e.to_string())?;
    db.with(|c| storage::kv_set(c, KEY, &json))
}

/// What the setup sends. Debug is left out on purpose: the password must not end up in a log.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    pub kind: Kind,
    pub address: String,
    #[serde(default)]
    pub name: String,
    pub password: String,
    /// Only for another provider, and for the Bridge's ports.
    #[serde(default)]
    pub user: Option<String>,
    #[serde(default)]
    pub imap: Option<Server>,
    #[serde(default)]
    pub smtp: Option<Server>,
}

pub const BRIDGE_HOST: &str = "127.0.0.1";
pub const BRIDGE_IMAP: u16 = 1143;
pub const BRIDGE_SMTP: u16 = 1025;

/// The setup as an account and its password, or what is wrong with it in plain words.
pub fn from_setup(setup: Setup) -> Result<(Account, String), String> {
    let address = setup.address.trim().to_string();
    if address.parse::<lettre::Address>().is_err() {
        return Err("Das ist keine vollständige Mail-Adresse.".into());
    }
    let name: String = super::text::one_line(&setup.name).chars().take(80).collect();
    let (password, user, imap, smtp) = match setup.kind {
        Kind::Gmail => {
            let server = |host: &str, port, security| Server { host: host.into(), port, security };
            // Google shows the app password in four groups with spaces between them.
            let password = setup.password.split_whitespace().collect::<String>();
            if password.len() != 16 || !password.bytes().all(|b| b.is_ascii_alphabetic()) {
                return Err("Ein App-Passwort von Google hat genau 16 Buchstaben. Dein normales Passwort gehört hier nicht hin.".into());
            }
            (password.to_lowercase(), address.clone(), server("imap.gmail.com", 993, Security::Tls), server("smtp.gmail.com", 465, Security::Tls))
        }
        Kind::Proton => {
            let part = |given: Option<Server>, port| {
                let given = given.unwrap_or(Server { host: BRIDGE_HOST.into(), port, security: Security::Starttls });
                // Whatever the page sends: the Bridge is on this PC.
                Server { host: BRIDGE_HOST.into(), ..given }
            };
            let user = setup.user.filter(|u| !u.trim().is_empty()).unwrap_or_else(|| address.clone());
            (setup.password.trim().to_string(), user.trim().to_string(), part(setup.imap, BRIDGE_IMAP), part(setup.smtp, BRIDGE_SMTP))
        }
        Kind::Other => {
            let part = |given: Option<Server>, what: &str| -> Result<Server, String> {
                let server = given.ok_or_else(|| format!("Es fehlt der Server für {what}."))?;
                let host = server.host.trim().trim_end_matches('.').to_lowercase();
                if !is_host(&host) || server.port == 0 {
                    return Err(format!("Der Server für {what} stimmt nicht, zum Beispiel „imap.anbieter.de“."));
                }
                Ok(Server { host, ..server })
            };
            let user = setup.user.filter(|u| !u.trim().is_empty()).unwrap_or_else(|| address.clone());
            (setup.password.clone(), user.trim().to_string(), part(setup.imap, "den Empfang")?, part(setup.smtp, "das Senden")?)
        }
    };
    if password.is_empty() || password.len() > 256 || password.chars().any(char::is_control) {
        return Err("Es fehlt das Passwort.".into());
    }
    if user.chars().any(char::is_control) || user.len() > 256 {
        return Err("Der Benutzername stimmt nicht.".into());
    }
    let account = Account { id: new_id(&address), kind: setup.kind, address, name, user, imap, smtp, imap_pin: None, smtp_pin: None, signature: String::new() };
    Ok((account, password))
}

/// The same address always gets the same id, so adding it again replaces it.
fn new_id(address: &str) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(address.to_lowercase().as_bytes());
    hash.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn is_host(host: &str) -> bool {
    host.contains('.') && host.len() <= 253 && host.split('.').all(|part| !part.is_empty() && part.len() <= 63 && part.chars().all(|c| c.is_alphanumeric() || c == '-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(kind: Kind, password: &str) -> Setup {
        Setup { kind, address: " Luca@Example.com ".into(), name: "Luca\r\nBcc: x".into(), password: password.into(), user: None, imap: None, smtp: None }
    }

    #[test]
    fn gmail_takes_the_app_password_as_google_shows_it_and_nothing_else() {
        let (account, password) = from_setup(setup(Kind::Gmail, "abcd efgh ijkl mnop")).unwrap();
        assert_eq!(password, "abcdefghijklmnop");
        assert_eq!((account.imap.host.as_str(), account.smtp.port), ("imap.gmail.com", 465));
        assert_eq!(account.name, "Luca Bcc: x", "no second header line through the name");
        // The user's real password must not even be tried.
        assert!(from_setup(setup(Kind::Gmail, "Sommer2026!")).err().unwrap().contains("16 Buchstaben"));
    }

    #[test]
    fn only_the_bridge_on_this_pc_may_bring_its_own_certificate() {
        let mut bridge = setup(Kind::Proton, "bridge-secret");
        bridge.imap = Some(Server { host: "evil.example".into(), port: 2143, security: Security::Starttls });
        let (account, _) = from_setup(bridge).unwrap();
        assert_eq!((account.imap.host.as_str(), account.imap.port, account.smtp.port), ("127.0.0.1", 2143, 1025));
        assert_eq!(account.trust(&account.imap, &None), Trust::Pinned(None));
        // A stored account someone tampered with, and every other kind: checked like a browser does.
        let far = Server { host: "10.0.0.5".into(), ..account.imap.clone() };
        assert_eq!(account.trust(&far, &Some("aa".into())), Trust::Windows);
        let named = Server { host: "localhost".into(), ..account.imap.clone() };
        assert_eq!(account.trust(&named, &None), Trust::Windows);
        let gmail = Account { kind: Kind::Gmail, ..account.clone() };
        assert_eq!(gmail.trust(&account.imap, &None), Trust::Windows);
    }

    #[test]
    fn another_provider_needs_real_servers() {
        let other = |host: &str| {
            let server = |host: &str| Some(Server { host: host.into(), port: 993, security: Security::Tls });
            from_setup(Setup { imap: server(host), smtp: server("smtp.web.de"), ..setup(Kind::Other, "x") })
        };
        assert_eq!(other(" IMAP.web.de. ").unwrap().0.imap.host, "imap.web.de");
        for bad in ["", "server", "a b.de", "imap.web.de/pfad", "x..de"] {
            assert!(other(bad).is_err(), "accepted {bad}");
        }
        assert!(from_setup(setup(Kind::Other, "x")).is_err());
    }

    #[test]
    fn the_password_is_nowhere_in_what_is_kept() {
        let (account, password) = from_setup(setup(Kind::Proton, "geheim-123")).unwrap();
        let db = Database::in_memory_for_tests();
        save(&db, &Prefs { accounts: vec![account.clone()], notify: true, tone: Tone::Mine }).unwrap();
        let raw = db.with(|c| storage::kv_get(c, KEY)).unwrap().unwrap();
        assert!(!raw.contains(&password));
        assert_eq!(load(&db).accounts, [account]);
        assert_eq!(load(&Database::in_memory_for_tests()), Prefs::default());
    }
}
