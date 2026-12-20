//! A small SMTP client for the "email me new messages" preference.
//!
//! It speaks the minimum a relay on the same host needs: EHLO, MAIL, RCPT, DATA, QUIT. There is
//! deliberately no TLS or AUTH — those need a certificate story and a stored password, and a
//! local relay is the deployment this service describes. The caller decides whether email is
//! enabled at all.

use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

use crate::settings::EmailSettings;

const TIMEOUT: Duration = Duration::from_secs(20);

/// Send one plain-text email. The subject and body come from the service, the address from the
/// recipient's own preference row.
pub async fn send(
    settings: &EmailSettings,
    to: &str,
    subject: &str,
    body: &str,
) -> Result<(), String> {
    if !settings.enabled {
        return Ok(());
    }
    let to = header_safe(to);
    if to.is_empty() || !to.contains('@') {
        return Err("the recipient address is not usable".to_string());
    }
    let from = header_safe(&settings.from_address);
    if from.is_empty() || !from.contains('@') {
        return Err("the configured From address is not usable".to_string());
    }

    let subject = header_safe(subject);
    let conversation = async {
        let stream = TcpStream::connect((settings.smtp_host.as_str(), settings.smtp_port))
            .await
            .map_err(|error| format!("could not reach the SMTP relay: {error}"))?;
        let (read_half, mut write_half) = stream.into_split();
        let mut reader = BufReader::new(read_half);

        expect(&mut reader, 220).await?;
        command(&mut write_half, &format!("EHLO {}\r\n", hostname())).await?;
        expect(&mut reader, 250).await?;

        command(&mut write_half, &format!("MAIL FROM:<{from}>\r\n")).await?;
        expect(&mut reader, 250).await?;

        command(&mut write_half, &format!("RCPT TO:<{to}>\r\n")).await?;
        let code = read_response(&mut reader).await?;
        if code / 100 != 2 {
            return Err(format!("the relay refused the recipient (SMTP {code})"));
        }

        command(&mut write_half, "DATA\r\n").await?;
        expect(&mut reader, 354).await?;
        command(&mut write_half, &data_block(&from, &to, &subject, body)).await?;
        expect(&mut reader, 250).await?;
        command(&mut write_half, "QUIT\r\n").await?;
        Ok(())
    };

    tokio::time::timeout(TIMEOUT, conversation)
        .await
        .map_err(|_| "the SMTP relay did not answer in time".to_string())?
}

async fn command(writer: &mut tokio::net::tcp::OwnedWriteHalf, line: &str) -> Result<(), String> {
    writer
        .write_all(line.as_bytes())
        .await
        .map_err(|error| format!("could not write to the SMTP relay: {error}"))
}

/// Read an SMTP reply, including the continuation lines of a multi-line one, and return the
/// numeric code. `250-first line` is followed by `250 last line`.
async fn read_response(reader: &mut BufReader<tokio::net::tcp::OwnedReadHalf>) -> Result<u16, String> {
    loop {
        let mut line = String::new();
        let read = reader
            .read_line(&mut line)
            .await
            .map_err(|error| format!("could not read the SMTP reply: {error}"))?;
        if read == 0 {
            return Err("the SMTP relay closed the connection".to_string());
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.len() < 3 {
            continue;
        }
        let code: u16 = trimmed[..3]
            .parse()
            .map_err(|_| format!("the SMTP relay answered something unreadable: {trimmed}"))?;
        // A '-' after the code means another line follows.
        if trimmed.as_bytes().get(3) != Some(&b'-') {
            return Ok(code);
        }
    }
}

async fn expect(reader: &mut BufReader<tokio::net::tcp::OwnedReadHalf>, wanted: u16) -> Result<(), String> {
    let code = read_response(reader).await?;
    if code == wanted {
        Ok(())
    } else {
        Err(format!("the SMTP relay answered {code}, expected {wanted}"))
    }
}

/// Strip anything that could end a header or a line. Addresses and subjects come from this
/// service and from the user's own preference row, but a newline there must never reach the
/// wire as a new SMTP command.
fn header_safe(value: &str) -> String {
    value
        .chars()
        .filter(|character| !matches!(character, '\r' | '\n' | '\0'))
        .take(500)
        .collect::<String>()
        .trim()
        .to_string()
}

fn hostname() -> String {
    std::env::var("HOSTNAME").unwrap_or_else(|_| "chat-server".to_string())
}

fn data_block(from: &str, to: &str, subject: &str, body: &str) -> String {
    let mut data = String::new();
    data.push_str(&format!("From: {from}\r\n"));
    data.push_str(&format!("To: {to}\r\n"));
    data.push_str(&format!("Subject: {subject}\r\n"));
    data.push_str("MIME-Version: 1.0\r\n");
    data.push_str("Content-Type: text/plain; charset=utf-8\r\n");
    data.push_str("Content-Transfer-Encoding: 8bit\r\n");
    data.push_str("\r\n");
    for line in body.replace("\r\n", "\n").split('\n') {
        // Dot-stuffing: a line that begins with '.' would otherwise end DATA.
        if line.starts_with('.') {
            data.push('.');
        }
        data.push_str(line);
        data.push_str("\r\n");
    }
    data.push_str(".\r\n");
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_leading_dot_in_the_body_is_stuffed() {
        let data = data_block("a@example.test", "b@example.test", "Hi", ".not a command");
        assert!(data.contains("\r\n..not a command\r\n"));
    }

    #[test]
    fn newlines_cannot_enter_a_header() {
        assert_eq!(header_safe("a@example.test\r\nBcc: victim@example.test"), "a@example.testBcc: victim@example.test");
    }

    #[test]
    fn the_data_block_ends_with_the_single_dot_line() {
        let data = data_block("a@example.test", "b@example.test", "Hi", "one\ntwo");
        assert!(data.ends_with("\r\n.\r\n"));
    }
}
