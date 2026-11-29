//! Application configuration.
//!
//! All settings come from environment variables (a local `.env` file is loaded
//! by `main.rs` in development). See `.env.example` for a template.
//!
//! | Variable             | Required | Default      | Meaning                                  |
//! |----------------------|----------|--------------|------------------------------------------|
//! | `DATABASE_URL`       | yes      | –            | PostgreSQL connection string             |
//! | `HOST`               | no       | `127.0.0.1`  | Interface to listen on                   |
//! | `PORT`               | no       | `3000`       | Port to listen on                        |
//! | `ISSUER_URL`         | yes      | –            | Public base URL, e.g. `https://auth.sharpnr.com` |
//! | `SIGNING_KEYS_DIR`   | no       | `keys`       | Directory with RSA private keys (`*.pem`) |
//! | `SIGNING_ACTIVE_KID` | no       | newest key   | Key ID used to sign new tokens           |
//! | `RUST_LOG`           | no       | `info`       | Log filter, e.g. `debug,sqlx=warn`       |
//!
//! Outgoing email (welcome emails) is optional. Without `SMTP_HOST` the server
//! runs normally and sends no email; with it, the rest become required:
//!
//! | Variable               | Required       | Default        | Meaning                                  |
//! |------------------------|----------------|----------------|------------------------------------------|
//! | `SMTP_HOST`            | no             | –              | SMTP server, e.g. `smtp.gmail.com`. Unset = email off |
//! | `SMTP_PORT`            | no             | `465` / `587`  | 465 for `ssl`, 587 for `starttls`        |
//! | `SMTP_ENCRYPTION`      | no             | `starttls`     | `ssl` (implicit TLS) or `starttls`. Port 465 always uses implicit TLS |
//! | `SMTP_USERNAME`        | with SMTP_HOST | –              | SMTP login                               |
//! | `SMTP_PASSWORD`        | with SMTP_HOST | –              | SMTP password (Gmail: an app password)   |
//! | `SMTP_CONNECT_TIMEOUT` | no             | `10s`          | Per network operation, e.g. `10s`, `500ms` |
//! | `SMTP_SEND_TIMEOUT`    | no             | `10s`          | Whole send of one email                  |
//! | `EMAIL_FROM`           | no             | `Sharpnr <SMTP_USERNAME>` | Sender, e.g. `Sharpnr <notifications@sharpnr.com>` |

use std::{path::PathBuf, time::Duration};

use anyhow::{Context, Result, bail};
use lettre::message::Mailbox;
use url::Url;

/// Runtime configuration.
///
/// `Debug` is intentionally not derived: `database_url` may contain a password
/// and we never want it to end up in a log line by accident.
#[derive(Clone)]
pub struct Config {
    pub database_url: String,
    pub host: String,
    pub port: u16,
    /// The OIDC issuer identifier, without a trailing slash.
    ///
    /// This exact string appears as the `iss` claim in every token and in the
    /// discovery document. Clients compare it byte-for-byte, so it must be
    /// stable and must match the public URL of the server.
    pub issuer: String,
    pub signing_keys_dir: PathBuf,
    pub signing_active_kid: Option<String>,
    /// SMTP settings, or `None` when `SMTP_HOST` is not set (email is off).
    pub mail: Option<MailConfig>,
}

/// Settings for sending email over SMTP.
///
/// Like [`Config`], deliberately not `Debug`: it holds the SMTP password.
#[derive(Clone)]
pub struct MailConfig {
    pub host: String,
    pub port: u16,
    pub encryption: SmtpEncryption,
    pub username: String,
    pub password: String,
    /// Limit for each network operation (connect, TLS handshake, each command).
    pub connect_timeout: Duration,
    /// Limit for sending one whole email, including any reconnect.
    pub send_timeout: Duration,
    /// The `From:` of every email, e.g. `Sharpnr <notifications@sharpnr.com>`.
    pub from: Mailbox,
}

/// How the SMTP connection is encrypted. Plain, unencrypted SMTP is not
/// supported: the SMTP password would cross the network in the clear.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmtpEncryption {
    /// TLS from the first byte (SMTPS, usually port 465).
    ImplicitTls,
    /// Plain connection upgraded with `STARTTLS` (usually port 587). The
    /// upgrade is required: if the server does not offer it, sending fails.
    StartTls,
}

impl Config {
    /// Reads configuration from the process environment.
    pub fn from_env() -> Result<Self> {
        let database_url = required("DATABASE_URL")?;
        let host = optional("HOST").unwrap_or_else(|| "127.0.0.1".to_owned());
        let port = match optional("PORT") {
            Some(port) => port
                .parse()
                .context("PORT must be a number between 0 and 65535")?,
            None => 3000,
        };
        let issuer = normalize_issuer(&required("ISSUER_URL")?)?;

        Ok(Self {
            database_url,
            host,
            port,
            issuer,
            signing_keys_dir: Self::signing_keys_dir_from_env(),
            signing_active_kid: optional("SIGNING_ACTIVE_KID"),
            mail: MailConfig::from_env()?,
        })
    }

    /// The key directory on its own, for commands that do not need a database.
    pub fn signing_keys_dir_from_env() -> PathBuf {
        optional("SIGNING_KEYS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("keys"))
    }

    /// Whether cookies should carry the `Secure` attribute.
    ///
    /// Derived from the issuer: when the public URL is HTTPS, browsers must
    /// never send our session cookie over plain HTTP. For `http://localhost`
    /// development we have to allow it or the cookie would never be sent.
    pub fn secure_cookies(&self) -> bool {
        self.issuer.starts_with("https://")
    }

    /// Builds an absolute URL for a path on this server, e.g. `/oauth/token`.
    pub fn url(&self, path: &str) -> String {
        format!("{}{}", self.issuer, path)
    }
}

impl MailConfig {
    /// Reads the `SMTP_*` and `EMAIL_FROM` variables. `Ok(None)` when
    /// `SMTP_HOST` is unset; an error when it is set but the rest is incomplete,
    /// so a half-configured mailer is caught at startup, not at the first sign-up.
    fn from_env() -> Result<Option<Self>> {
        let Some(host) = optional("SMTP_HOST") else {
            return Ok(None);
        };

        let port = optional("SMTP_PORT")
            .map(|port| {
                port.parse::<u16>()
                    .context("SMTP_PORT must be a number between 0 and 65535")
            })
            .transpose()?;
        let encryption = smtp_encryption(optional("SMTP_ENCRYPTION").as_deref(), port)?;
        let port = port.unwrap_or(match encryption {
            SmtpEncryption::ImplicitTls => 465,
            SmtpEncryption::StartTls => 587,
        });

        let username = required("SMTP_USERNAME")?;
        let password = required("SMTP_PASSWORD")?;
        let from = email_from(optional("EMAIL_FROM").as_deref(), &username)?;

        Ok(Some(Self {
            host,
            port,
            encryption,
            username,
            password,
            connect_timeout: duration_or("SMTP_CONNECT_TIMEOUT", Duration::from_secs(10))?,
            send_timeout: duration_or("SMTP_SEND_TIMEOUT", Duration::from_secs(10))?,
            from,
        }))
    }
}

/// `EMAIL_FROM`, or `Sharpnr <SMTP_USERNAME>` when it is unset.
///
/// The default suits Gmail and Google Workspace, which only send as the
/// signed-in account (or an alias verified in its settings) and quietly
/// rewrite any other `From:`. Providers whose login is not an address (SES,
/// SendGrid, …) must set `EMAIL_FROM`.
fn email_from(setting: Option<&str>, smtp_username: &str) -> Result<Mailbox> {
    match setting {
        Some(from) => from.parse().with_context(|| {
            format!(
                "EMAIL_FROM {from:?} is not an email address; \
                 expected e.g. \"Sharpnr <notifications@sharpnr.com>\""
            )
        }),
        None => match smtp_username.parse() {
            Ok(address) => Ok(Mailbox::new(Some("Sharpnr".to_owned()), address)),
            Err(_) => bail!(
                "EMAIL_FROM is required because SMTP_USERNAME is not an email address; \
                 set it to e.g. \"Sharpnr <notifications@sharpnr.com>\""
            ),
        },
    }
}

/// `SMTP_ENCRYPTION` → [`SmtpEncryption`].
///
/// Port 465 always means implicit TLS, whatever `SMTP_ENCRYPTION` says:
/// nothing speaks STARTTLS on 465. This matches sharpnr-engine's mailer, so
/// the same SMTP settings work for both services.
fn smtp_encryption(setting: Option<&str>, port: Option<u16>) -> Result<SmtpEncryption> {
    let encryption = match setting.map(str::to_ascii_lowercase).as_deref() {
        None | Some("starttls") => SmtpEncryption::StartTls,
        Some("ssl" | "tls") => SmtpEncryption::ImplicitTls,
        Some(other) => bail!("SMTP_ENCRYPTION is {other:?}; expected \"ssl\" or \"starttls\""),
    };
    Ok(if port == Some(465) {
        SmtpEncryption::ImplicitTls
    } else {
        encryption
    })
}

/// Reads a duration such as `10s`, `500ms` or `2m`. A bare number is seconds.
fn duration_or(name: &str, default: Duration) -> Result<Duration> {
    match optional(name) {
        None => Ok(default),
        Some(value) => parse_duration(&value)
            .with_context(|| format!("{name} is {value:?}; expected e.g. \"10s\" or \"500ms\"")),
    }
}

fn parse_duration(value: &str) -> Option<Duration> {
    let value = value.trim();
    let split = value
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(value.len());
    let (number, unit) = value.split_at(split);
    let number: u64 = number.parse().ok()?;
    let duration = match unit.trim() {
        "ms" => Duration::from_millis(number),
        "" | "s" => Duration::from_secs(number),
        "m" => Duration::from_secs(number.checked_mul(60)?),
        _ => return None,
    };
    (!duration.is_zero()).then_some(duration)
}

/// Validates `ISSUER_URL` and strips a trailing slash.
///
/// OpenID Connect Discovery requires the issuer to be an `https` URL with no
/// query or fragment. We additionally allow `http://localhost` (and loopback
/// IPs) so the server can be developed without TLS.
pub fn normalize_issuer(raw: &str) -> Result<String> {
    let url = Url::parse(raw).context("ISSUER_URL must be an absolute URL")?;

    if url.query().is_some() || url.fragment().is_some() {
        bail!("ISSUER_URL must not contain a query string or fragment");
    }
    match url.scheme() {
        "https" => {}
        "http" if is_loopback_host(&url) => {}
        _ => bail!("ISSUER_URL must use https (http is only allowed for localhost)"),
    }

    Ok(raw.trim_end_matches('/').to_owned())
}

/// True for `localhost`, `127.0.0.1` and `[::1]`.
pub fn is_loopback_host(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(domain)) => domain == "localhost",
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

fn required(name: &str) -> Result<String> {
    optional(name).with_context(|| format!("environment variable {name} is required"))
}

fn optional(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issuer_trailing_slash_is_removed() {
        assert_eq!(
            normalize_issuer("https://auth.sharpnr.com/").unwrap(),
            "https://auth.sharpnr.com"
        );
    }

    #[test]
    fn http_issuer_is_only_allowed_for_loopback() {
        assert!(normalize_issuer("http://localhost:3000").is_ok());
        assert!(normalize_issuer("http://127.0.0.1:3000").is_ok());
        assert!(normalize_issuer("http://auth.sharpnr.com").is_err());
    }

    #[test]
    fn issuer_with_query_or_fragment_is_rejected() {
        assert!(normalize_issuer("https://auth.sharpnr.com/?a=b").is_err());
        assert!(normalize_issuer("https://auth.sharpnr.com/#x").is_err());
    }

    #[test]
    fn smtp_encryption_follows_setting_but_port_465_is_always_implicit_tls() {
        use SmtpEncryption::*;
        assert_eq!(smtp_encryption(None, None).unwrap(), StartTls);
        assert_eq!(
            smtp_encryption(Some("starttls"), Some(587)).unwrap(),
            StartTls
        );
        assert_eq!(smtp_encryption(Some("SSL"), None).unwrap(), ImplicitTls);
        assert_eq!(
            smtp_encryption(Some("starttls"), Some(465)).unwrap(),
            ImplicitTls
        );
        assert!(smtp_encryption(Some("none"), None).is_err());
    }

    #[test]
    fn email_from_defaults_to_the_smtp_login() {
        let default = email_from(None, "mailer@sharpnr.com").unwrap();
        assert_eq!(default.to_string(), "Sharpnr <mailer@sharpnr.com>");

        let set = email_from(Some("Sharpnr <notifications@sharpnr.com>"), "x").unwrap();
        assert_eq!(set.email.to_string(), "notifications@sharpnr.com");

        assert!(email_from(None, "apikey").is_err());
        assert!(email_from(Some("not an address"), "mailer@sharpnr.com").is_err());
    }

    #[test]
    fn durations_accept_seconds_milliseconds_and_minutes() {
        assert_eq!(parse_duration("10s"), Some(Duration::from_secs(10)));
        assert_eq!(parse_duration("10"), Some(Duration::from_secs(10)));
        assert_eq!(parse_duration("500ms"), Some(Duration::from_millis(500)));
        assert_eq!(parse_duration("2m"), Some(Duration::from_secs(120)));
        for bad in ["", "s", "0s", "-1s", "10h", "1.5s"] {
            assert_eq!(parse_duration(bad), None, "{bad:?} must be rejected");
        }
    }
}
