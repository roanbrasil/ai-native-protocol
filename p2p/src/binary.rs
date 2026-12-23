//! Each negotiated substream is scoped to one application profile.
use crate::{read_frame, write_frame, StreamProtocol};
use ai_native_protocol::binary::{Codec, Frame, Registry, HEADER, MAX_FRAME};
use futures::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use std::io::{self, Error, ErrorKind};

pub const DECISION: StreamProtocol = StreamProtocol::new("/ai-native/bin/decision/1");
pub const LIVE: StreamProtocol = StreamProtocol::new("/ai-native/bin/live/1");
pub const OFFER: StreamProtocol = StreamProtocol::new("/ai-native/bin/offer/1");

/// Both endpoints send their bounded capability document before reading.
pub async fn negotiate<'a, S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    registry: &'a Registry,
    code: u8,
    compress: bool,
) -> io::Result<Codec<'a>> {
    let hello = registry.advertise(code, compress).map_err(Error::other)?;
    write_frame(stream, hello.as_bytes()).await?;
    let remote = String::from_utf8(read_frame(stream).await?).map_err(Error::other)?;
    registry
        .negotiate(code, compress, &remote)
        .map_err(Error::other)
}
/// No flush here. The caller chooses the batch boundary.
pub async fn send<W: AsyncWrite + Unpin>(stream: &mut W, frame: &Frame<'_>) -> io::Result<()> {
    stream.write_all(&frame.header).await?;
    stream.write_all(&frame.body).await
}
/// Reuse a bounded receive buffer. Decode before reusing the buffer.
pub async fn receive<R: AsyncRead + Unpin>(stream: &mut R, buf: &mut Vec<u8>) -> io::Result<()> {
    buf.resize(HEADER, 0);
    stream.read_exact(buf).await?;
    let len = u32::from_be_bytes(buf[8..12].try_into().unwrap()) as usize;
    if !(1..=MAX_FRAME - HEADER).contains(&len) {
        return Err(Error::new(ErrorKind::InvalidData, "invalid length"));
    }
    buf.resize(HEADER + len, 0);
    stream.read_exact(&mut buf[HEADER..]).await
}

#[cfg(feature = "compact")]
pub mod v2 {
    use super::*;
    use ai_native_protocol::binary::compact::{Compact, Policy};
    pub const STREAMS: [StreamProtocol; 3] = [
        StreamProtocol::new("/ai-native/bin/decision/2"),
        StreamProtocol::new("/ai-native/bin/live/2"),
        StreamProtocol::new("/ai-native/bin/offer/2"),
    ];
    pub async fn negotiate<'a, S: AsyncRead + AsyncWrite + Unpin>(
        stream: &mut S,
        registry: &'a Registry,
        code: u8,
        policy: Policy,
    ) -> io::Result<Compact<'a>> {
        let hello = registry.propose(code, policy).map_err(Error::other)?;
        write_frame(stream, hello.as_bytes()).await?;
        let remote = String::from_utf8(read_frame(stream).await?).map_err(Error::other)?;
        registry
            .compact(code, policy, &remote)
            .map_err(Error::other)
    }
}
