//! Minimal bounded RFC 6455 WebSocket server framing over any Tokio AsyncRead / AsyncWrite.

use std::io;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub(crate) const FRAME_CAP: usize = magi_ipc::MAX_FRAME_BYTES;

const OP_CONT: u8 = 0x0;
const OP_TEXT: u8 = 0x1;
const OP_BINARY: u8 = 0x2;
const OP_CLOSE: u8 = 0x8;
const OP_PING: u8 = 0x9;
const OP_PONG: u8 = 0xa;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Message {
    Text(String),
    Ping(Vec<u8>),
    Pong(Vec<u8>),
    Close,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum WsError {
    #[error("io: {0}")]
    Io(#[from] io::Error),
    #[error("protocol: {0}")]
    Protocol(&'static str),
    #[error("frame exceeds {FRAME_CAP} bytes")]
    TooLarge,
}

pub(crate) struct WsReader<R> {
    inner: R,
}

impl<R: AsyncRead + Unpin> WsReader<R> {
    pub(crate) fn new(inner: R) -> Self {
        Self { inner }
    }

    pub(crate) async fn read(&mut self) -> Result<Option<Message>, WsError> {
        let mut fragmented = Vec::new();
        let mut in_fragment = false;
        loop {
            let mut header = [0_u8; 2];
            match self.inner.read_exact(&mut header).await {
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
                Err(e) => return Err(WsError::Io(e)),
            }
            let fin = (header[0] & 0x80) != 0;
            let rsv = header[0] & 0x70;
            if rsv != 0 {
                return Err(WsError::Protocol("unexpected RSV bits"));
            }
            let opcode = header[0] & 0x0f;
            let masked = (header[1] & 0x80) != 0;
            if !masked {
                return Err(WsError::Protocol("client frame must be masked"));
            }
            let len7 = u64::from(header[1] & 0x7f);
            let payload_len: usize = match len7 {
                0..=125 => usize::try_from(len7).map_err(|_| WsError::TooLarge)?,
                126 => {
                    let mut ext = [0_u8; 2];
                    self.inner.read_exact(&mut ext).await?;
                    let n = usize::from(u16::from_be_bytes(ext));
                    if n > FRAME_CAP {
                        return Err(WsError::TooLarge);
                    }
                    n
                }
                127 => {
                    let mut ext = [0_u8; 8];
                    self.inner.read_exact(&mut ext).await?;
                    let raw = u64::from_be_bytes(ext);
                    let n = usize::try_from(raw).map_err(|_| WsError::TooLarge)?;
                    if (raw >> 63) != 0 || n > FRAME_CAP {
                        return Err(WsError::TooLarge);
                    }
                    n
                }
                _ => return Err(WsError::Protocol("invalid length")),
            };
            if payload_len > FRAME_CAP {
                return Err(WsError::TooLarge);
            }
            let mut mask = [0_u8; 4];
            self.inner.read_exact(&mut mask).await?;
            let mut payload = vec![0_u8; payload_len];
            self.inner.read_exact(&mut payload).await?;
            for (i, byte) in payload.iter_mut().enumerate() {
                if let Some(key) = mask.get(i & 3) {
                    *byte ^= *key;
                }
            }

            match opcode {
                OP_PING => {
                    if !fin || payload_len > 125 {
                        return Err(WsError::Protocol("invalid ping frame"));
                    }
                    return Ok(Some(Message::Ping(payload)));
                }
                OP_PONG => {
                    if !fin || payload_len > 125 {
                        return Err(WsError::Protocol("invalid pong frame"));
                    }
                    return Ok(Some(Message::Pong(payload)));
                }
                OP_CLOSE => return Ok(Some(Message::Close)),
                OP_TEXT | OP_BINARY => {
                    if in_fragment {
                        return Err(WsError::Protocol("nested data frame"));
                    }
                    if fin {
                        let text = String::from_utf8(payload)
                            .map_err(|_| WsError::Protocol("invalid utf-8 text frame"))?;
                        return Ok(Some(Message::Text(text)));
                    }
                    in_fragment = true;
                    fragmented.extend_from_slice(&payload);
                }
                OP_CONT => {
                    if !in_fragment {
                        return Err(WsError::Protocol("unexpected continuation frame"));
                    }
                    if fragmented.len().saturating_add(payload.len()) > FRAME_CAP {
                        return Err(WsError::TooLarge);
                    }
                    fragmented.extend_from_slice(&payload);
                    if fin {
                        let text = String::from_utf8(fragmented)
                            .map_err(|_| WsError::Protocol("invalid utf-8 text frame"))?;
                        return Ok(Some(Message::Text(text)));
                    }
                }
                _ => return Err(WsError::Protocol("unsupported opcode")),
            }
        }
    }
}

pub(crate) struct WsWriter<W> {
    inner: W,
}

impl<W: AsyncWrite + Unpin> WsWriter<W> {
    pub(crate) fn new(inner: W) -> Self {
        Self { inner }
    }

    pub(crate) async fn write_text(&mut self, text: &str) -> Result<(), WsError> {
        self.write_frame(OP_TEXT, text.as_bytes()).await
    }

    pub(crate) async fn write_pong(&mut self, data: &[u8]) -> Result<(), WsError> {
        let bounded = data.get(..data.len().min(125)).unwrap_or_default();
        self.write_frame(OP_PONG, bounded).await
    }

    pub(crate) async fn write_close(&mut self) -> Result<(), WsError> {
        self.write_frame(OP_CLOSE, &[]).await
    }

    async fn write_frame(&mut self, opcode: u8, payload: &[u8]) -> Result<(), WsError> {
        if payload.len() > FRAME_CAP {
            return Err(WsError::TooLarge);
        }
        let mut header = Vec::with_capacity(10);
        header.push(0x80 | (opcode & 0x0f));
        match payload.len() {
            0..=125 => {
                if let Ok(len) = u8::try_from(payload.len()) {
                    header.push(len);
                }
            }
            126..=65_535 if payload.len() <= FRAME_CAP => {
                header.push(126);
                if let Ok(len) = u16::try_from(payload.len()) {
                    header.extend_from_slice(&len.to_be_bytes());
                }
            }
            _ => {
                if payload.len() > FRAME_CAP {
                    return Err(WsError::TooLarge);
                }
                header.push(127);
                header.extend_from_slice(&(payload.len() as u64).to_be_bytes());
            }
        }
        self.inner.write_all(&header).await?;
        self.inner.write_all(payload).await?;
        self.inner.flush().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn write_masked<W: AsyncWrite + Unpin>(w: &mut W, opcode: u8, fin: bool, data: &[u8]) {
        let mask = [0x12_u8, 0x34, 0x56, 0x78];
        let mut frame = vec![if fin { 0x80 } else { 0 } | opcode];
        if data.len() <= 125 {
            frame.push(0x80 | (data.len() as u8));
        } else {
            frame.push(0x80 | 126);
            frame.extend_from_slice(&(data.len() as u16).to_be_bytes());
        }
        frame.extend_from_slice(&mask);
        for (i, b) in data.iter().enumerate() {
            frame.push(*b ^ mask[i & 3]);
        }
        w.write_all(&frame).await.ok();
        w.flush().await.ok();
    }

    #[tokio::test]
    async fn fragmented_text_and_control_frames_round_trip() {
        let (mut client, server) = tokio::io::duplex(4096);
        let mut reader = WsReader::new(server);
        write_masked(&mut client, OP_TEXT, false, b"hello ").await;
        write_masked(&mut client, OP_CONT, true, b"world").await;
        write_masked(&mut client, OP_PING, true, b"hi").await;
        write_masked(&mut client, OP_CLOSE, true, b"").await;

        assert_eq!(
            reader.read().await.ok().flatten(),
            Some(Message::Text("hello world".into()))
        );
        assert_eq!(
            reader.read().await.ok().flatten(),
            Some(Message::Ping(b"hi".to_vec()))
        );
        assert_eq!(reader.read().await.ok().flatten(), Some(Message::Close));
    }
}
