//! Bounded, receiver-driven journal transfer. Apply host permissions before invoking.
use crate::{read_frame, write_frame, StreamProtocol, MAX_FRAME};
use ai_native_evidence::{Journal, MAX_BYTES};
use futures::{AsyncRead, AsyncWrite};
use std::io::{self, Error, ErrorKind::InvalidData};

pub const SNAPSHOT: StreamProtocol = StreamProtocol::new("/ai-native/evidence/0.1");

pub async fn send<W: AsyncWrite + Unpin>(stream: &mut W, journal: &Journal) -> io::Result<()> {
    let bytes = journal.export().map_err(|e| Error::new(InvalidData, e))?;
    send_bytes(stream, &bytes).await
}

pub async fn serve<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    journal: &Journal,
) -> io::Result<usize> {
    let req = read_frame(stream).await?;
    if req.first() != Some(&1) || (req.len() - 1) % 32 != 0 {
        return Err(Error::new(InvalidData, "invalid heads"));
    }
    let (heads, _) = req[1..].as_chunks::<32>();
    let data = journal
        .delta(heads, MAX_BYTES)
        .map_err(|e| Error::new(InvalidData, e))?;
    send_bytes(stream, &data).await?;
    Ok(data.len())
}

pub async fn pull<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    journal: &mut Journal,
) -> io::Result<()> {
    let mut req = vec![1];
    for head in journal.heads() {
        if req.len() + 32 > MAX_FRAME {
            req.truncate(1);
            break;
        }
        req.extend_from_slice(head);
    }
    write_frame(stream, &req).await?;
    receive(stream, journal).await
}

async fn send_bytes<W: AsyncWrite + Unpin>(stream: &mut W, bytes: &[u8]) -> io::Result<()> {
    write_frame(stream, &(bytes.len() as u32).to_be_bytes()).await?;
    for chunk in bytes.chunks(MAX_FRAME) {
        write_frame(stream, chunk).await?;
    }
    Ok(())
}

pub async fn receive<R: AsyncRead + Unpin>(
    stream: &mut R,
    journal: &mut Journal,
) -> io::Result<()> {
    let size: [u8; 4] = read_frame(stream)
        .await?
        .try_into()
        .map_err(|_| Error::new(InvalidData, "expected snapshot length"))?;
    let size = u32::from_be_bytes(size) as usize;
    if !(2..=MAX_BYTES).contains(&size) {
        return Err(Error::new(InvalidData, "invalid snapshot length"));
    }
    let mut data = Vec::new();
    while data.len() < size {
        let chunk = read_frame(stream).await?;
        if chunk.len() != (size - data.len()).min(MAX_FRAME) {
            return Err(Error::new(InvalidData, "wrong chunk size"));
        }
        data.extend(chunk);
    }
    journal.merge(&data).map_err(|e| Error::new(InvalidData, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn interrupted_snapshot_never_commits() {
        let mut journal = Journal::default();
        for n in 0..150 {
            journal
                .append(&n.to_string(), include_str!("../../examples/split.json"))
                .unwrap();
        }
        let mut bytes = Vec::new();
        send(&mut bytes, &journal).await.unwrap();
        assert!(bytes.len() > MAX_FRAME);
        let mut target = Journal::default();
        assert!(receive(&mut &bytes[..bytes.len() - 1], &mut target)
            .await
            .is_err());
        assert!(target.checkpoint().is_none());
        receive(&mut bytes.as_slice(), &mut target).await.unwrap();
        assert_eq!(target.checkpoint(), journal.checkpoint());
    }
}
