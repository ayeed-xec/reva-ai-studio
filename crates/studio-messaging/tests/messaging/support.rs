use std::error::Error;
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::post;
use serde_json::Value;
use studio_messaging::config::{SmtpConfig, SmtpSecurity, TeamsChannelConfig};
use studio_ports::identity::EmailAddress;
use studio_ports::notifier::{ChannelName, Notification, Recipient};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

pub type TestResult<T = ()> = Result<T, Box<dyn Error>>;

pub const SENDER: &str = "REVA AI Studio <ai-studio@example.org>";

static NEXT_FILE: AtomicU32 = AtomicU32::new(0);

pub fn secret_file(contents: &str) -> TestResult<PathBuf> {
    let path = std::env::temp_dir().join(format!(
        "studio-messaging-{}-{}",
        std::process::id(),
        NEXT_FILE.fetch_add(1, Ordering::SeqCst)
    ));
    fs::write(&path, contents)?;
    fs::set_permissions(&path, Permissions::from_mode(0o600))?;
    Ok(path)
}

pub fn to_person(address: &str) -> TestResult<Notification> {
    Ok(Notification {
        recipient: Recipient::Email(EmailAddress::new(address)?),
        subject: "Booking confirmed".to_owned(),
        body: "S3, Thursday 14:00 to 16:00".to_owned(),
    })
}

pub fn to_channel(channel: &str) -> TestResult<Notification> {
    Ok(Notification {
        recipient: Recipient::Channel(ChannelName::new(channel)?),
        subject: "Drift on worker-1".to_owned(),
        body: "A pod runs on R2 without a booking.".to_owned(),
    })
}

#[derive(Clone, Copy)]
pub enum RecipientReply {
    Accept,
    NoSuchMailbox,
    TryLater,
}

impl RecipientReply {
    fn line(self) -> &'static str {
        match self {
            Self::Accept => "250 2.1.5 OK",
            Self::NoSuchMailbox => "550 5.1.1 No such mailbox",
            Self::TryLater => "451 4.3.0 Mailbox busy, try again later",
        }
    }
}

pub struct MailServer {
    pub port: u16,
    received: Arc<Mutex<Vec<String>>>,
}

impl MailServer {
    pub async fn start(reply: RecipientReply) -> TestResult<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let received = Arc::new(Mutex::new(Vec::new()));
        let store = Arc::clone(&received);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let store = Arc::clone(&store);
                tokio::spawn(async move { converse(stream, reply, &store).await });
            }
        });
        Ok(Self { port, received })
    }

    pub fn config(&self) -> SmtpConfig {
        SmtpConfig {
            host: "127.0.0.1".to_owned(),
            port: self.port,
            security: SmtpSecurity::Plain,
            sender: SENDER.to_owned(),
            credentials: None,
        }
    }

    pub fn received(&self) -> Vec<String> {
        self.received
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

async fn converse(
    stream: TcpStream,
    reply: RecipientReply,
    store: &Mutex<Vec<String>>,
) -> std::io::Result<()> {
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read).lines();
    write.write_all(b"220 mail.example.org ESMTP\r\n").await?;
    let mut data: Option<String> = None;
    while let Some(line) = lines.next_line().await? {
        if let Some(message) = data.as_mut() {
            if line == "." {
                store
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(std::mem::take(message));
                data = None;
                write.write_all(b"250 2.0.0 Queued\r\n").await?;
            } else {
                message.push_str(&line);
                message.push('\n');
            }
            continue;
        }
        let verb = line.get(..4).unwrap_or_default().to_ascii_uppercase();
        let answer = match verb.as_str() {
            "EHLO" => "250-mail.example.org\r\n250 8BITMIME",
            "RCPT" => reply.line(),
            "DATA" => {
                data = Some(String::new());
                "354 End data with <CR><LF>.<CR><LF>"
            }
            "QUIT" => {
                write.write_all(b"221 2.0.0 Bye\r\n").await?;
                return Ok(());
            }
            _ => "250 2.0.0 OK",
        };
        write.write_all(format!("{answer}\r\n").as_bytes()).await?;
    }
    Ok(())
}

pub async fn closed_port() -> TestResult<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    Ok(listener.local_addr()?.port())
}

#[derive(Clone)]
struct Hook {
    status: StatusCode,
    cards: Arc<Mutex<Vec<Value>>>,
}

pub struct TeamsServer {
    pub base: String,
    cards: Arc<Mutex<Vec<Value>>>,
}

impl TeamsServer {
    pub async fn start(status: StatusCode) -> TestResult<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let base = format!("http://{}", listener.local_addr()?);
        let cards = Arc::new(Mutex::new(Vec::new()));
        let hook = Hook {
            status,
            cards: Arc::clone(&cards),
        };
        let app = Router::new()
            .route("/webhook/{token}", post(receive))
            .with_state(hook);
        tokio::spawn(async move { axum::serve(listener, app).await });
        Ok(Self { base, cards })
    }

    pub fn channel(&self, channel: &str) -> TestResult<TeamsChannelConfig> {
        Ok(TeamsChannelConfig {
            channel: channel.to_owned(),
            webhook_file: secret_file(&format!("{}/webhook/{channel}-signature\n", self.base))?,
        })
    }

    pub fn cards(&self) -> Vec<Value> {
        self.cards
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

async fn receive(State(hook): State<Hook>, Json(card): Json<Value>) -> StatusCode {
    hook.cards
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(card);
    hook.status
}
