//! Handing a finished mail to the account's server.

use std::time::Duration;

use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::transport::smtp::client::{SmtpConnection, TlsParameters};
use lettre::transport::smtp::extension::ClientId;
use lettre::transport::smtp::Error;

use super::account::{is_loopback, Account, Security, Trust};
use super::compose::Letter;
use super::net::{self, Fault};

const PATIENCE: Duration = Duration::from_secs(20);
/// After the text went over, a server may look at it for a while.
const DELIVERY: Duration = Duration::from_secs(90);

#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    pub fault: Fault,
    /// The connection broke after the mail was on its way: it may have gone out.
    pub unsure: bool,
}

fn fault(error: &Error) -> Fault {
    if error.is_tls() {
        return Fault::Certificate;
    }
    if error.is_timeout() {
        return Fault::Timeout;
    }
    // SECURITY: the answer's number says enough; its text stays here.
    match error.status().map(|code| code.to_string()).as_deref() {
        Some("530" | "534" | "535" | "538") => Fault::Login,
        Some("550" | "551" | "553") => Fault::Other("Der Server nimmt die Mail nicht an. Stimmen alle Adressen?".into()),
        Some("552") => Fault::Other("Die Mail ist dem Server zu groß.".into()),
        Some("554") => Fault::Other("Der Server hat die Mail abgelehnt, vielleicht hält er sie für Werbung.".into()),
        Some(code) if code.starts_with('4') => Fault::Other("Der Server nimmt gerade nichts an. Versuch es in ein paar Minuten noch einmal.".into()),
        Some(_) => Fault::Refused,
        None if error.is_client() => Fault::Refused,
        None => Fault::Lost,
    }
}

fn parameters(host: &str, trust: &Trust) -> Result<TlsParameters, Fault> {
    // SECURITY: unchecked only for the Bridge on this PC, whose certificate is compared
    // below, before the password goes out.
    let own = matches!(trust, Trust::Pinned(_)) && is_loopback(host);
    TlsParameters::builder(host.to_string()).dangerous_accept_invalid_certs(own).dangerous_accept_invalid_hostnames(own).build_native().map_err(|_| Fault::Certificate)
}

/// Connects and logs in. Also says which certificate the Bridge showed.
fn connect(account: &Account, password: &str) -> Result<(SmtpConnection, Option<String>), Fault> {
    let server = &account.smtp;
    let trust = account.trust(server, &account.smtp_pin);
    let (place, hello) = ((server.host.as_str(), server.port), ClientId::default());
    let reach = |tls: Option<&TlsParameters>| SmtpConnection::connect(place, Some(PATIENCE), &hello, tls, None).map_err(|e| if e.is_tls() { Fault::Certificate } else { Fault::Unreachable });
    let mut connection = match server.security {
        Security::Tls => reach(Some(&parameters(&server.host, &trust)?))?,
        Security::Starttls => {
            let mut connection = reach(None)?;
            if !connection.can_starttls() {
                connection.abort();
                return Err(Fault::NoEncryption);
            }
            connection.starttls(&parameters(&server.host, &trust)?, &hello).map_err(|e| fault(&e))?;
            connection
        }
        #[cfg(test)]
        Security::Plain => reach(None)?,
    };
    let seen = match &trust {
        Trust::Pinned(pin) => Some(net::check_pin(&server.host, &connection.peer_certificate().map_err(|_| Fault::Certificate)?, pin)?),
        Trust::Windows => None,
    };
    let credentials = Credentials::new(account.user.clone(), password.to_string());
    if let Err(error) = connection.auth(&[Mechanism::Plain, Mechanism::Login], &credentials) {
        connection.abort();
        return Err(if error.is_permanent() { Fault::Login } else { fault(&error) });
    }
    Ok((connection, seen))
}

/// For the setup: does this server take the password?
pub fn check(account: &Account, password: &str) -> Result<Option<String>, Fault> {
    let (mut connection, seen) = connect(account, password)?;
    let _ = connection.quit();
    Ok(seen)
}

pub fn send(account: &Account, password: &str, letter: &Letter) -> Result<(), Failure> {
    let (mut connection, _) = connect(account, password).map_err(|fault| Failure { fault, unsure: false })?;
    let _ = connection.set_timeout(Some(DELIVERY));
    match connection.send(&letter.envelope, &letter.raw) {
        Ok(_) => {
            let _ = connection.quit();
            Ok(())
        }
        Err(error) => {
            // An answer is a clear no. Silence is not: the mail may have been taken.
            let unsure = error.status().is_none() && !error.is_client();
            connection.abort();
            Err(Failure { fault: fault(&error), unsure })
        }
    }
}
