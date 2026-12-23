//! Explicit v2 opt-in. Compression is scoped to one message.
use super::{Codec, Frame, Hello, Registry, HEADER, MAX_FRAME};
use crate::{Result, LIMIT};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub msgpack: bool,
    pub lz4: bool,
    pub zstd: bool,
}
impl Policy {
    pub const AUTO: Self = Self {
        msgpack: true,
        lz4: true,
        zstd: true,
    };
    pub const PACKED: Self = Self {
        msgpack: true,
        lz4: false,
        zstd: false,
    };
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposal {
    version: u8,
    profile: Hello,
    formats: Policy,
}

pub struct Compact<'a> {
    base: Codec<'a>,
    policy: Policy,
}
impl Registry {
    pub fn propose(&self, code: u8, formats: Policy) -> Result<String> {
        if !(1..=3).contains(&code) {
            return Err("unsupported_profile");
        }
        let profile =
            serde_json::from_str(&self.advertise(code, false)?).map_err(|_| "invalid_offer")?;
        serde_json::to_string(&Proposal {
            version: 2,
            profile,
            formats,
        })
        .map_err(|_| "invalid_offer")
    }
    pub fn compact(&self, code: u8, local: Policy, document: &str) -> Result<Compact<'_>> {
        if !(1..=3).contains(&code)
            || document.len() > LIMIT
            || !document.trim_start().starts_with('{')
        {
            return Err("invalid_offer");
        }
        let offer: Proposal = serde_json::from_str(document).map_err(|_| "invalid_offer")?;
        if offer.version != 2 || offer.profile.zlib {
            return Err("incompatible_offer");
        }
        let profile = serde_json::to_string(&offer.profile).map_err(|_| "invalid_offer")?;
        let base = self.negotiate(code, false, &profile)?;
        let remote = offer.formats;
        Ok(Compact {
            base,
            policy: Policy {
                msgpack: local.msgpack && remote.msgpack,
                lz4: local.lz4 && remote.lz4,
                zstd: local.zstd && remote.zstd,
            },
        })
    }
}
const PACKED: u8 = 32;
const LZ4: u8 = 64;
const ZSTD: u8 = 128;
impl Compact<'_> {
    pub fn encode<'a>(&self, channel: u32, text: &'a str) -> Result<Frame<'a>> {
        if channel == 0 || text.is_empty() || text.len() > self.base.limit {
            return Err("invalid_size_or_channel");
        }
        let live = self.policy.msgpack && self.base.code == 2;
        if !live {
            self.base.profile.check(text)?;
        }
        let mut tag = self.base.code;
        let mut body = Cow::Borrowed(text.as_bytes());
        if live {
            // Identifiers and kinds are ASCII and all numbers are unsigned.
            // The normalized JSON cannot expand past the validated input.
            let packed = crate::live::pack(text)?;
            if packed.len() < body.len() {
                tag |= PACKED;
                body = Cow::Owned(packed)
            }
        } else if self.policy.msgpack {
            let value: serde_json::Value =
                serde_json::from_str(text).map_err(|_| "invalid_json")?;
            let packed = rmp_serde::to_vec(&value).map_err(|_| "invalid_messagepack")?;
            if packed.len() < body.len() {
                // The normalized record must fit the receiver's JSON limit too.
                let json = value.to_string();
                if json.len() <= self.base.limit && self.base.profile.check(&json).is_ok() {
                    tag |= PACKED;
                    body = Cow::Owned(packed)
                }
            }
        }
        let size = body.len();
        let candidate = match size {
            4096.. if self.policy.zstd => Some((
                ZSTD,
                zstd::bulk::compress(&body, 1).map_err(|_| "compression_failed")?,
            )),
            512.. if self.policy.lz4 => Some((LZ4, lz4_flex::block::compress(&body))),
            _ => None,
        };
        if let Some((flag, data)) = candidate {
            if data.len() + size.div_ceil(16) <= size {
                tag |= flag;
                body = Cow::Owned(data)
            }
        }
        let mut header = [0; HEADER];
        header[..4].copy_from_slice(&[65, 78, 2, tag]);
        header[4..8].copy_from_slice(&channel.to_be_bytes());
        header[8..12].copy_from_slice(&(body.len() as u32).to_be_bytes());
        header[12..].copy_from_slice(&(size as u32).to_be_bytes());
        Ok(Frame { header, body })
    }
    pub fn decode<'a>(&self, channel: u32, frame: &'a [u8]) -> Result<Cow<'a, str>> {
        if !(HEADER + 1..=MAX_FRAME).contains(&frame.len())
            || frame[..3] != *b"AN\x02"
            || channel == 0
            || frame[4..8] != channel.to_be_bytes()
        {
            return Err("invalid_header");
        }
        let tag = frame[3];
        if tag & 31 != self.base.code || tag & PACKED != 0 && !self.policy.msgpack {
            return Err("invalid_format");
        }
        let body = &frame[HEADER..];
        let raw = u32::from_be_bytes(frame[12..16].try_into().unwrap()) as usize;
        if raw == 0 || raw > self.base.limit || frame[8..12] != (body.len() as u32).to_be_bytes() {
            return Err("invalid_size");
        }
        let bytes = match tag & (ZSTD | LZ4) {
            0 if body.len() == raw => Cow::Borrowed(body),
            LZ4 if self.policy.lz4 && body.len() < raw => {
                let mut decoded = vec![0; raw];
                if lz4_flex::block::decompress_into(body, &mut decoded)
                    .map_err(|_| "invalid_lz4")?
                    != raw
                {
                    return Err("invalid_lz4");
                }
                Cow::Owned(decoded)
            }
            ZSTD if self.policy.zstd && body.len() < raw => {
                if zstd::zstd_safe::find_frame_compressed_size(body) != Ok(body.len()) {
                    return Err("invalid_zstd");
                }
                let data = zstd::bulk::decompress(body, raw).map_err(|_| "invalid_zstd")?;
                if data.len() != raw {
                    return Err("invalid_zstd");
                }
                Cow::Owned(data)
            }
            _ => return Err("invalid_compression"),
        };
        if tag & PACKED != 0 && self.base.code == 2 {
            let text = crate::live::unpack(&bytes)?;
            if text.len() > self.base.limit {
                return Err("payload_too_large");
            }
            return Ok(Cow::Owned(text));
        }
        let text = if tag & PACKED != 0 {
            let mut decoder = rmp_serde::Deserializer::from_read_ref(bytes.as_ref());
            decoder.set_max_depth(32);
            let v =
                serde_json::Value::deserialize(&mut decoder).map_err(|_| "invalid_messagepack")?;
            if rmp_serde::to_vec(&v).map_err(|_| "invalid_messagepack")? != bytes.as_ref() {
                return Err("noncanonical_messagepack");
            }
            Cow::Owned(v.to_string())
        } else {
            match bytes {
                Cow::Borrowed(data) => {
                    Cow::Borrowed(std::str::from_utf8(data).map_err(|_| "invalid_utf8")?)
                }
                Cow::Owned(data) => {
                    Cow::Owned(String::from_utf8(data).map_err(|_| "invalid_utf8")?)
                }
            }
        };
        if text.len() > self.base.limit {
            return Err("payload_too_large");
        }
        self.base.profile.check(&text)?;
        Ok(text)
    }
}
