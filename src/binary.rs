//! Native binary framing for validated profile records.
use crate::{Profile, Result, LIMIT, PARENT, PROFILES};
use flate2::{write::ZlibEncoder, Compression, Decompress, FlushDecompress, Status};
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, collections::BTreeMap, io::Write};

pub const HEADER: usize = 16;
pub const MAX_FRAME: usize = LIMIT;
#[derive(Default)]
pub struct Registry(BTreeMap<u8, Profile>);
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Hello {
    version: u8,
    code: u8,
    parent: String,
    profile: String,
    operation: String,
    requires: Vec<String>,
    max_bytes: usize,
    zlib: bool,
}

impl Registry {
    pub fn standard() -> Result<Self> {
        let mut registry = Self::default();
        for (i, name) in PROFILES.into_iter().enumerate() {
            registry.0.insert(i as u8 + 1, Profile::named(name)?);
        }
        Ok(registry)
    }
    /// Private codes require explicit coordination. A remote offer never registers code.
    pub fn register(&mut self, code: u8, profile: Profile) -> Result<()> {
        if !(64..=127).contains(&code)
            || self.0.contains_key(&code)
            || self.0.values().any(|p| {
                p.manifest.profile == profile.manifest.profile
                    && p.manifest.operation == profile.manifest.operation
            })
        {
            return Err("adapter_conflict");
        }
        self.0.insert(code, profile);
        Ok(())
    }
    pub fn get(&self, code: u8) -> Result<&Profile> {
        self.0.get(&code).ok_or("unknown_adapter")
    }
    pub fn advertise(&self, code: u8, zlib: bool) -> Result<String> {
        let p = self.get(code)?;
        let h = Hello {
            version: 1,
            code,
            parent: PARENT.into(),
            profile: p.manifest.profile.clone(),
            operation: p.manifest.operation.clone(),
            requires: p.required().into_iter().map(str::to_owned).collect(),
            max_bytes: p.manifest.max_bytes.min(MAX_FRAME - HEADER),
            zlib,
        };
        let document = serde_json::to_string(&h).map_err(|_| "invalid_offer")?;
        if document.len() > LIMIT {
            return Err("record_too_large");
        }
        Ok(document)
    }
    pub fn negotiate(&self, code: u8, zlib: bool, remote: &str) -> Result<Codec<'_>> {
        if remote.len() > LIMIT || !remote.trim_start().starts_with('{') {
            return Err("invalid_offer");
        }
        let h: Hello = serde_json::from_str(remote).map_err(|_| "invalid_offer")?;
        let p = self.get(code)?;
        if h.version != 1
            || h.code != code
            || h.parent != PARENT
            || h.profile != p.manifest.profile
            || h.operation != p.manifest.operation
            || h.requires != p.required()
            || h.max_bytes == 0
            || h.max_bytes > MAX_FRAME - HEADER
        {
            return Err("incompatible_offer");
        }
        Ok(Codec {
            profile: p,
            code,
            zlib: zlib && h.zlib,
            limit: p.manifest.max_bytes.min(h.max_bytes),
        })
    }
}

pub struct Codec<'a> {
    profile: &'a Profile,
    code: u8,
    zlib: bool,
    limit: usize,
}
pub struct Frame<'a> {
    pub header: [u8; HEADER],
    pub body: Cow<'a, [u8]>,
}
impl Frame<'_> {
    pub fn append_to(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.header);
        out.extend_from_slice(&self.body)
    }
}
impl Codec<'_> {
    pub fn compression(&self) -> bool {
        self.zlib
    }
    pub fn encode<'a>(&self, channel: u32, data: &'a str) -> Result<Frame<'a>> {
        if channel == 0 || data.is_empty() || data.len() > self.limit {
            return Err("invalid_size_or_channel");
        }
        self.profile.check(data)?;
        let mut body = Cow::Borrowed(data.as_bytes());
        let mut tag = self.code;
        if self.zlib && data.len() >= 256 {
            let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
            enc.write_all(data.as_bytes())
                .map_err(|_| "compression_failed")?;
            let compressed = enc.finish().map_err(|_| "compression_failed")?;
            if compressed.len() < data.len() {
                body = Cow::Owned(compressed);
                tag |= 128
            }
        }
        let mut header = [0; HEADER];
        header[..4].copy_from_slice(&[b'A', b'N', 1, tag]);
        header[4..8].copy_from_slice(&channel.to_be_bytes());
        header[8..12].copy_from_slice(&(body.len() as u32).to_be_bytes());
        header[12..].copy_from_slice(&(data.len() as u32).to_be_bytes());
        Ok(Frame { header, body })
    }
    pub fn decode<'a>(&self, channel: u32, frame: &'a [u8]) -> Result<Cow<'a, str>> {
        if frame.len() < HEADER
            || frame.len() > MAX_FRAME
            || frame[..3] != *b"AN\x01"
            || frame[3] & 127 != self.code
            || channel == 0
            || frame[4..8] != channel.to_be_bytes()
        {
            return Err("invalid_header");
        }
        let raw = u32::from_be_bytes(frame[12..16].try_into().unwrap()) as usize;
        let body = &frame[HEADER..];
        if raw == 0
            || raw > self.limit
            || body.is_empty()
            || frame[8..12] != (body.len() as u32).to_be_bytes()
        {
            return Err("invalid_size");
        }
        let data = if frame[3] & 128 != 0 {
            if !self.zlib || body.len() >= raw {
                return Err("invalid_compression");
            }
            let mut buf = vec![0; raw + 1];
            let mut decoder = Decompress::new(true);
            let status = decoder
                .decompress(body, &mut buf, FlushDecompress::Finish)
                .map_err(|_| "invalid_zlib")?;
            if status != Status::StreamEnd
                || decoder.total_out() != raw as u64
                || decoder.total_in() != body.len() as u64
            {
                return Err("invalid_zlib");
            }
            buf.truncate(raw);
            Cow::Owned(String::from_utf8(buf).map_err(|_| "invalid_utf8")?)
        } else {
            if body.len() != raw {
                return Err("invalid_size");
            }
            Cow::Borrowed(std::str::from_utf8(body).map_err(|_| "invalid_utf8")?)
        };
        self.profile.check(&data)?;
        Ok(data)
    }
}

#[cfg(feature = "compact")]
pub mod compact;
