//! Minimal SMTP submission client: implicit TLS or STARTTLS, AUTH PLAIN/LOGIN.

use std::time::Duration;

use base64::Engine;
use secrecy::{ExposeSecret, SecretString};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;

use crate::account::{Account, Security, Smtp};
use crate::mail::error::{MailError, Result};
use crate::mail::net;

const TIMEOUT: Duration = Duration::from_secs(60);
const EHLO_NAME: &str = "localhost";

/// Checks that the server is reachable and accepts the login, without sending anything.
pub async fn check(account: &Account, password: &SecretString) -> Result<()> {
    let smtp = account.outgoing();
    with_timeout(async {
        let mut conn = open(account, &smtp, password).await?;
        let _ = conn.command("QUIT").await;
        Ok(())
    })
    .await
}

/// Submits one message. `recipients` are envelope addresses (To, Cc and Bcc).
pub async fn send(
    account: &Account,
    password: &SecretString,
    from: &str,
    recipients: &[String],
    data: &[u8],
) -> Result<()> {
    let smtp = account.outgoing();
    with_timeout(async {
        let mut conn = open(account, &smtp, password).await?;
        submit(&mut conn, from, recipients, data).await?;
        let _ = conn.command("QUIT").await;
        Ok(())
    })
    .await
}

struct Reply {
    code: u16,
    lines: Vec<String>,
}

impl Reply {
    fn text(&self) -> String {
        self.lines.join(" ")
    }

    fn has_capability(&self, name: &str) -> bool {
        self.lines.iter().any(|line| {
            let mut words = line.split_whitespace();
            words
                .next()
                .is_some_and(|word| word.eq_ignore_ascii_case(name))
        })
    }

    fn auth_mechanisms(&self) -> Vec<String> {
        self.lines
            .iter()
            .filter_map(|line| {
                let mut words = line.split_whitespace();
                words
                    .next()
                    .filter(|word| word.eq_ignore_ascii_case("AUTH"))
                    .map(|_| words.map(str::to_uppercase).collect::<Vec<_>>())
            })
            .flatten()
            .collect()
    }
}

struct Conn<S> {
    stream: BufReader<S>,
}

impl<S: AsyncRead + AsyncWrite + Unpin> Conn<S> {
    fn new(stream: S) -> Self {
        Self {
            stream: BufReader::new(stream),
        }
    }

    async fn reply(&mut self) -> Result<Reply> {
        let mut lines = Vec::new();
        loop {
            let mut line = String::new();
            let read = self
                .stream
                .read_line(&mut line)
                .await
                .map_err(MailError::Connect)?;
            if read == 0 {
                return Err(MailError::Smtp("server closed the connection".into()));
            }
            let line = line.trim_end();
            let code: u16 = line
                .get(..3)
                .and_then(|digits| digits.parse().ok())
                .ok_or_else(|| MailError::Smtp(format!("unexpected reply: {line}")))?;
            lines.push(line.get(4..).unwrap_or("").to_owned());
            if line.as_bytes().get(3) != Some(&b'-') {
                return Ok(Reply { code, lines });
            }
        }
    }

    async fn write(&mut self, bytes: &[u8]) -> Result<()> {
        let stream = self.stream.get_mut();
        stream.write_all(bytes).await.map_err(MailError::Connect)?;
        stream.flush().await.map_err(MailError::Connect)
    }

    async fn command(&mut self, line: &str) -> Result<Reply> {
        self.write(format!("{line}\r\n").as_bytes()).await?;
        self.reply().await
    }

    /// Sends `line` and fails unless the reply code is one of `ok`.
    async fn expect(&mut self, line: &str, ok: &[u16]) -> Result<Reply> {
        let reply = self.command(line).await?;
        ensure_code(&reply, ok)?;
        Ok(reply)
    }
}

fn ensure_code(reply: &Reply, ok: &[u16]) -> Result<()> {
    if ok.contains(&reply.code) {
        Ok(())
    } else {
        Err(MailError::Smtp(format!("{} {}", reply.code, reply.text())))
    }
}

/// Connects, upgrades to TLS, says EHLO and logs in.
async fn open(
    account: &Account,
    smtp: &Smtp,
    password: &SecretString,
) -> Result<Conn<TlsStream<TcpStream>>> {
    let config = net::tls_config(account)?;
    let tcp = net::connect_tcp(&smtp.host, smtp.port).await?;
    let mut conn = match smtp.security {
        Security::Tls => {
            let tls = net::wrap_tls(&smtp.host, config, tcp).await?;
            let mut conn = Conn::new(tls);
            ensure_code(&conn.reply().await?, &[220])?;
            conn
        }
        Security::Starttls => {
            let mut plain = Conn::new(tcp);
            ensure_code(&plain.reply().await?, &[220])?;
            let caps = plain.expect(&format!("EHLO {EHLO_NAME}"), &[250]).await?;
            if !caps.has_capability("STARTTLS") {
                return Err(MailError::Smtp(
                    "server does not offer STARTTLS; refusing to send the password unencrypted"
                        .into(),
                ));
            }
            plain.expect("STARTTLS", &[220]).await?;
            let tcp = plain.stream.into_inner();
            Conn::new(net::wrap_tls(&smtp.host, config, tcp).await?)
        }
    };
    let caps = conn.expect(&format!("EHLO {EHLO_NAME}"), &[250]).await?;
    login(&mut conn, &caps, smtp.login(account), password).await?;
    Ok(conn)
}

async fn login<S: AsyncRead + AsyncWrite + Unpin>(
    conn: &mut Conn<S>,
    caps: &Reply,
    user: &str,
    password: &SecretString,
) -> Result<()> {
    let b64 = |text: &str| base64::engine::general_purpose::STANDARD.encode(text);
    let mechanisms = caps.auth_mechanisms();
    if mechanisms.iter().any(|mechanism| mechanism == "PLAIN") {
        let blob = b64(&format!("\0{user}\0{}", password.expose_secret()));
        conn.expect(&format!("AUTH PLAIN {blob}"), &[235]).await?;
    } else if mechanisms.iter().any(|mechanism| mechanism == "LOGIN") {
        conn.expect("AUTH LOGIN", &[334]).await?;
        conn.expect(&b64(user), &[334]).await?;
        conn.expect(&b64(password.expose_secret()), &[235]).await?;
    } else {
        return Err(MailError::Smtp(
            "server offers no supported login method (PLAIN or LOGIN)".into(),
        ));
    }
    Ok(())
}

async fn submit<S: AsyncRead + AsyncWrite + Unpin>(
    conn: &mut Conn<S>,
    from: &str,
    recipients: &[String],
    data: &[u8],
) -> Result<()> {
    conn.expect(&format!("MAIL FROM:<{from}>"), &[250]).await?;
    for recipient in recipients {
        conn.expect(&format!("RCPT TO:<{recipient}>"), &[250, 251])
            .await?;
    }
    conn.expect("DATA", &[354]).await?;
    conn.write(&dot_stuff(data)).await?;
    ensure_code(&conn.reply().await?, &[250])
}

async fn with_timeout<T>(future: impl Future<Output = Result<T>>) -> Result<T> {
    tokio::time::timeout(TIMEOUT, future)
        .await
        .unwrap_or_else(|_| Err(MailError::Smtp("timed out".into())))
}

/// Escapes leading dots and appends the end-of-data marker.
fn dot_stuff(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 16);
    let mut line_start = true;
    for &byte in data {
        if line_start && byte == b'.' {
            out.push(b'.');
        }
        out.push(byte);
        line_start = byte == b'\n';
    }
    if !out.ends_with(b"\r\n") {
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(b".\r\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stuffs_dots_and_terminates() {
        assert_eq!(dot_stuff(b"a\r\n.b\r\n..\r\n"), b"a\r\n..b\r\n...\r\n.\r\n");
        assert_eq!(dot_stuff(b".x"), b"..x\r\n.\r\n");
    }

    async fn serve(server: tokio::io::DuplexStream, replies: &[&str]) -> String {
        let mut stream = BufReader::new(server);
        let mut seen = String::new();
        let mut in_data = false;
        let mut replies = replies.iter();
        loop {
            let mut line = String::new();
            if stream.read_line(&mut line).await.unwrap() == 0 {
                return seen;
            }
            seen.push_str(&line);
            if in_data {
                if line == ".\r\n" {
                    in_data = false;
                    stream
                        .get_mut()
                        .write_all(replies.next().unwrap().as_bytes())
                        .await
                        .unwrap();
                }
                continue;
            }
            in_data = line.starts_with("DATA");
            stream
                .get_mut()
                .write_all(replies.next().unwrap().as_bytes())
                .await
                .unwrap();
        }
    }

    #[tokio::test]
    async fn submits_a_message() {
        let (client, server) = tokio::io::duplex(4096);
        let fake = tokio::spawn(serve(
            server,
            &[
                "250 ok\r\n",
                "250 ok\r\n",
                "250 ok\r\n",
                "354 go\r\n",
                "250 queued\r\n",
            ],
        ));
        let mut conn = Conn::new(client);
        let rcpts = vec!["a@b.com".to_owned(), "c@d.org".to_owned()];
        submit(
            &mut conn,
            "me@x.org",
            &rcpts,
            b"Subject: hi\r\n\r\n.dot\r\n",
        )
        .await
        .unwrap();
        drop(conn);
        let seen = fake.await.unwrap();
        assert!(seen.starts_with(
            "MAIL FROM:<me@x.org>\r\nRCPT TO:<a@b.com>\r\nRCPT TO:<c@d.org>\r\nDATA\r\n"
        ));
        assert!(seen.ends_with("..dot\r\n.\r\n"));
    }

    #[tokio::test]
    async fn reports_rejections_and_logs_in() {
        let (client, server) = tokio::io::duplex(4096);
        let fake = tokio::spawn(serve(server, &["250 ok\r\n", "550 no such user\r\n"]));
        let mut conn = Conn::new(client);
        let err = submit(&mut conn, "me@x.org", &["a@b.com".to_owned()], b"x")
            .await
            .unwrap_err();
        assert!(err.to_string().contains("550 no such user"));
        drop(conn);
        fake.await.unwrap();

        let (client, server) = tokio::io::duplex(4096);
        let fake = tokio::spawn(serve(
            server,
            &["334 VXNlcm5hbWU6\r\n", "334 UGFzc3dvcmQ6\r\n", "235 ok\r\n"],
        ));
        let mut conn = Conn::new(client);
        let caps = Reply {
            code: 250,
            lines: vec!["AUTH LOGIN".into()],
        };
        login(&mut conn, &caps, "u", &SecretString::from("p".to_owned()))
            .await
            .unwrap();
        drop(conn);
        let seen = fake.await.unwrap();
        assert_eq!(seen, "AUTH LOGIN\r\ndQ==\r\ncA==\r\n");
    }

    #[test]
    fn reads_capabilities() {
        let reply = Reply {
            code: 250,
            lines: vec![
                "mail.example".into(),
                "STARTTLS".into(),
                "AUTH PLAIN login".into(),
            ],
        };
        assert!(reply.has_capability("starttls"));
        assert_eq!(reply.auth_mechanisms(), vec!["PLAIN", "LOGIN"]);
    }
}
