//! The mail engine: a queue in front of an SMTP connection pool.
//!
//! Request handlers never talk to the SMTP server. They hand a rendered
//! [`Email`] to [`Mailer::send`], which only puts it on a queue and returns;
//! a background task (the worker) takes emails off the queue and delivers
//! them. A slow or unreachable mail server therefore never delays or breaks a
//! sign-up.
//!
//! This is the design of sharpnr-engine's `sharp_mailer_engine` (`Enqueue` +
//! worker goroutines) in tokio terms: an `mpsc` channel instead of a Go
//! channel, `tokio::spawn` instead of `go`. lettre's transport keeps a pool of
//! SMTP connections and checks an idle one is still alive before reusing it,
//! so the worker does not have to.
//!
//! Delivery is best effort. If the queue is full, the SMTP server refuses the
//! email, or the process is killed with emails still queued, those emails are
//! dropped and logged. That is fine for a welcome email; an email that must
//! arrive (a password-reset link) should be recorded in the database first.

use std::time::Duration;

use anyhow::{Context, Result};
use lettre::{
    Address, AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    message::{Mailbox, MultiPart},
    transport::smtp::authentication::Credentials,
};
use tokio::{
    sync::{mpsc, oneshot},
    task::JoinHandle,
};
use uuid::Uuid;

use crate::config::{MailConfig, SmtpEncryption};

/// How many emails may wait for delivery before new ones are dropped.
const QUEUE_SIZE: usize = 100;

/// How long shutdown waits for queued emails to go out.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(10);

type SmtpTransport = AsyncSmtpTransport<Tokio1Executor>;

/// A rendered email, ready to send. Built by the functions in
/// [`super::emails`].
#[derive(Debug, Clone)]
pub struct Email {
    /// The recipient's address.
    pub to: String,
    pub subject: String,
    pub html: String,
    /// The same message as plain text, for mail clients that do not show
    /// HTML. Sending both also looks less like spam to filters.
    pub text: String,
    /// What kind of email this is (`"welcome"`), for logs.
    pub kind: &'static str,
    /// The account the email is about. Logs carry this ID, never the address,
    /// like the `audit` events do.
    pub user_id: Uuid,
}

/// Handle for sending email. Cheap to clone; lives in [`crate::AppState`].
#[derive(Clone)]
pub struct Mailer {
    /// `None` when email is off (no `SMTP_HOST`).
    queue: Option<mpsc::Sender<Email>>,
}

impl Mailer {
    /// A mailer that sends nothing, for when `SMTP_HOST` is not set.
    pub fn disabled() -> Self {
        Self { queue: None }
    }

    /// A mailer whose emails land in the returned receiver.
    ///
    /// [`Mailer::start`] hands the receiver to the SMTP worker. Tests keep it
    /// to see what would have been sent, without a mail server.
    pub fn queue(capacity: usize) -> (Self, mpsc::Receiver<Email>) {
        let (sender, receiver) = mpsc::channel(capacity);
        (
            Self {
                queue: Some(sender),
            },
            receiver,
        )
    }

    /// Starts the background worker that delivers email over SMTP.
    ///
    /// Must be called inside the tokio runtime. Keep the returned
    /// [`MailWorker`] and call [`MailWorker::finish`] on shutdown, so emails
    /// still in the queue go out before the process exits.
    pub fn start(config: &MailConfig) -> Result<(Self, MailWorker)> {
        let transport = smtp_transport(config)?;
        let (mailer, queue) = Self::queue(QUEUE_SIZE);
        let (stop, stop_signal) = oneshot::channel();
        let task = tokio::spawn(run_worker(
            transport,
            config.from.clone(),
            config.send_timeout,
            queue,
            stop_signal,
        ));
        Ok((mailer, MailWorker { stop, task }))
    }

    /// Queues `email` and returns immediately.
    ///
    /// Never fails and never waits: if email is off or the queue is full, the
    /// email is dropped and logged. Sending email must not be able to break
    /// the request that triggered it.
    pub fn send(&self, email: Email) {
        let Some(queue) = &self.queue else {
            tracing::debug!(
                kind = email.kind,
                user_id = %email.user_id,
                "email is off (SMTP_HOST is not set); not sending"
            );
            return;
        };

        if let Err(err) = queue.try_send(email) {
            let (reason, email) = match err {
                mpsc::error::TrySendError::Full(email) => ("the mail queue is full", email),
                mpsc::error::TrySendError::Closed(email) => ("the mailer has stopped", email),
            };
            tracing::error!(kind = email.kind, user_id = %email.user_id, reason, "email dropped");
        }
    }
}

/// The running delivery task, returned by [`Mailer::start`].
pub struct MailWorker {
    stop: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

impl MailWorker {
    /// Stops the worker once it has sent what is already queued, waiting at
    /// most 10 seconds. Call it after the HTTP server has shut down, so no
    /// request can queue anything new.
    pub async fn finish(self) {
        // An error only means the worker has already stopped.
        let _ = self.stop.send(());

        match tokio::time::timeout(SHUTDOWN_GRACE, self.task).await {
            Ok(Ok(())) => {}
            Ok(Err(err)) => tracing::error!(error = %err, "the mail worker crashed"),
            Err(_) => tracing::warn!(
                grace = ?SHUTDOWN_GRACE,
                "emails were still queued at shutdown; they are dropped"
            ),
        }
    }
}

/// Builds the SMTP transport. Nothing connects yet.
fn smtp_transport(config: &MailConfig) -> Result<SmtpTransport> {
    let builder = match config.encryption {
        SmtpEncryption::ImplicitTls => SmtpTransport::relay(&config.host),
        SmtpEncryption::StartTls => SmtpTransport::starttls_relay(&config.host),
    }
    .with_context(|| format!("cannot set up TLS for SMTP_HOST {:?}", config.host))?;

    Ok(builder
        .port(config.port)
        .credentials(Credentials::new(
            config.username.clone(),
            config.password.clone(),
        ))
        // Applies to each network operation (connect, TLS, every SMTP
        // command), so a server that stops answering cannot hang the worker.
        .timeout(Some(config.connect_timeout))
        .build())
}

/// The worker loop: deliver each queued email, one at a time.
async fn run_worker(
    transport: SmtpTransport,
    from: Mailbox,
    send_timeout: Duration,
    mut queue: mpsc::Receiver<Email>,
    mut stop: oneshot::Receiver<()>,
) {
    check_connection(&transport, send_timeout).await;

    loop {
        tokio::select! {
            email = queue.recv() => match email {
                Some(email) => deliver(&transport, &from, send_timeout, email).await,
                // Every `Mailer` is gone, so nothing more can arrive.
                None => return,
            },
            // `MailWorker::finish` was called (or the `MailWorker` dropped).
            _ = &mut stop => break,
        }
    }

    // Refuse new emails, then send the ones already waiting.
    queue.close();
    while let Some(email) = queue.recv().await {
        deliver(&transport, &from, send_timeout, email).await;
    }
}

/// Connects and signs in once at startup, so a wrong host or password shows
/// up in the logs right after a deploy rather than at the first sign-up. A
/// failure here is only logged: the server runs anyway, and the next email
/// tries again.
async fn check_connection(transport: &SmtpTransport, timeout: Duration) {
    match tokio::time::timeout(timeout, transport.test_connection()).await {
        Ok(Ok(true)) => tracing::info!("SMTP server reachable; email is on"),
        Ok(Ok(false)) => tracing::warn!("SMTP server did not answer the connection check"),
        Ok(Err(err)) => tracing::warn!(error = %err, "cannot connect to the SMTP server"),
        Err(_) => tracing::warn!(?timeout, "SMTP connection check timed out"),
    }
}

async fn deliver(transport: &SmtpTransport, from: &Mailbox, send_timeout: Duration, email: Email) {
    let (kind, user_id) = (email.kind, email.user_id);

    let message = match build_message(from, email) {
        Ok(message) => message,
        Err(err) => {
            tracing::error!(kind, %user_id, error = %err, "cannot build email; not sending");
            return;
        }
    };

    match tokio::time::timeout(send_timeout, transport.send(message)).await {
        Ok(Ok(_)) => tracing::info!(kind, %user_id, "email sent"),
        Ok(Err(err)) => tracing::error!(kind, %user_id, error = %err, "email not sent"),
        Err(_) => {
            tracing::error!(kind, %user_id, timeout = ?send_timeout, "email not sent: timed out")
        }
    }
}

/// Turns an [`Email`] into a MIME message with an HTML and a plain-text part.
///
/// lettre writes and encodes every header itself, so a subject or address
/// cannot smuggle in extra headers with CR/LF the way hand-built messages can.
fn build_message(from: &Mailbox, email: Email) -> Result<Message> {
    let to: Address = email
        .to
        .parse()
        .context("the recipient is not a valid email address")?;

    Message::builder()
        .from(from.clone())
        .to(Mailbox::new(None, to))
        .subject(email.subject)
        .message_id(Some(message_id(from)))
        .multipart(MultiPart::alternative_plain_html(email.text, email.html))
        .context("cannot assemble the message")
}

/// `<unique-id@sending-domain>`. A Message-ID on the sender's own domain
/// (rather than the server's hostname) looks right to spam filters.
fn message_id(from: &Mailbox) -> String {
    format!("<{}@{}>", Uuid::now_v7().simple(), from.email.domain())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn email() -> Email {
        Email {
            to: "new@example.com".into(),
            subject: "Welcome to Sharpnr".into(),
            html: "<p>Hello</p>".into(),
            text: "Hello".into(),
            kind: "welcome",
            user_id: Uuid::now_v7(),
        }
    }

    fn from() -> Mailbox {
        "Sharpnr <notifications@sharpnr.com>".parse().unwrap()
    }

    #[test]
    fn message_has_html_and_text_parts_and_our_message_id() {
        let message =
            String::from_utf8(build_message(&from(), email()).unwrap().formatted()).unwrap();

        assert!(
            message.contains("From: Sharpnr <notifications@sharpnr.com>"),
            "{message}"
        );
        assert!(message.contains("To: new@example.com"), "{message}");
        assert!(message.contains("Subject: Welcome to Sharpnr"), "{message}");
        assert!(message.contains("multipart/alternative"), "{message}");
        assert!(message.contains("text/plain"), "{message}");
        assert!(message.contains("text/html"), "{message}");
        assert!(message.contains("@sharpnr.com>"), "{message}");
    }

    #[test]
    fn invalid_recipient_is_refused() {
        let mut email = email();
        email.to = "not an address".into();
        assert!(build_message(&from(), email).is_err());
    }

    #[tokio::test]
    async fn queued_email_reaches_the_receiver() {
        let (mailer, mut queue) = Mailer::queue(1);
        mailer.send(email());
        assert_eq!(queue.try_recv().unwrap().kind, "welcome");
    }

    #[tokio::test]
    async fn full_queue_drops_instead_of_waiting() {
        let (mailer, mut queue) = Mailer::queue(1);
        mailer.send(email());
        mailer.send(email()); // must return at once, not block the request
        assert!(queue.try_recv().is_ok());
        assert!(queue.try_recv().is_err());
    }
}
