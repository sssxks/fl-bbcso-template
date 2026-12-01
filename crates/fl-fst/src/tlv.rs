//! Low-level encoder and parser for FL Studio `FLhd`/`FLdt` TLV event files (`.fst` and `.flp`).

#![forbid(unsafe_code)]

/// Header `format` codes used in `FLhd`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum FlFormat {
    /// Full FL Studio project file (`.flp`).
    Project = 0x0000,
    /// Channel state preset (`.fst` saved from Channel settings).
    ChannelState = 0x0020,
    /// Native or Wrapper plugin preset (`.fst` saved from Plugin menu).
    PluginState = 0x0030,
}

/// Typed FL Studio `FLdt` event record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FlEvent {
    /// `0..64`: 1-byte payload.
    Byte(u8, u8),
    /// `64..128`: 2-byte little-endian `u16` payload.
    Word(u8, u16),
    /// `128..192`: 4-byte little-endian `u32` payload.
    Dword(u8, u32),
    /// `192..256`: variable-length byte slice prefixed by base-128 varint length.
    Data(u8, Vec<u8>),
}

/// Incremental builder for `FLhd` + `FLdt` binary files.
#[derive(Clone, Debug)]
pub struct FlFileBuilder {
    format: FlFormat,
    flags_or_channels: u16,
    ppq: u16,
    data_buf: Vec<u8>,
}

impl FlFileBuilder {
    /// Starts a new `.fst` plugin preset (`format = 0x0030`, `sub = 0x0002`, `ppq = 96`).
    pub fn new_plugin_fst() -> Self {
        Self {
            format: FlFormat::PluginState,
            flags_or_channels: 0x0002,
            ppq: 96,
            data_buf: Vec::with_capacity(1024),
        }
    }

    /// Starts a new `.flp` project file (`format = 0x0000`, `channel_count`, `ppq = 96`).
    pub fn new_project_flp(channel_count: u16, ppq: u16) -> Self {
        Self {
            format: FlFormat::Project,
            flags_or_channels: channel_count,
            ppq,
            data_buf: Vec::with_capacity(16_384),
        }
    }

    /// Appends a 1-byte event (`id < 64`).
    #[inline(always)]
    pub fn push_byte(&mut self, id: u8, val: u8) {
        debug_assert!(id < 64);
        self.data_buf.push(id);
        self.data_buf.push(val);
    }

    /// Appends a 2-byte event (`64 <= id < 128`).
    #[inline(always)]
    pub fn push_word(&mut self, id: u8, val: u16) {
        debug_assert!((64..128).contains(&id));
        self.data_buf.push(id);
        self.data_buf.extend_from_slice(&val.to_le_bytes());
    }

    /// Appends a 4-byte event (`128 <= id < 192`).
    #[inline(always)]
    pub fn push_dword(&mut self, id: u8, val: u32) {
        debug_assert!((128..192).contains(&id));
        self.data_buf.push(id);
        self.data_buf.extend_from_slice(&val.to_le_bytes());
    }

    /// Appends a variable-length data event (`id >= 192`).
    #[inline]
    pub fn push_data(&mut self, id: u8, payload: &[u8]) {
        debug_assert!(id >= 192);
        self.data_buf.push(id);
        write_varint(&mut self.data_buf, payload.len());
        self.data_buf.extend_from_slice(payload);
    }

    /// Appends a NUL-terminated UTF-16LE text event (`id >= 192`), matching FL Studio 20+ strings.
    pub fn push_utf16le_nul(&mut self, id: u8, text: &str) {
        let mut bytes = Vec::with_capacity((text.len() + 1) * 2);
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        bytes.extend_from_slice(&0u16.to_le_bytes());
        self.push_data(id, &bytes);
    }

    /// Appends a NUL-terminated ASCII version event (`0xc7 = 199`).
    pub fn push_ascii_nul(&mut self, id: u8, text: &str) {
        let mut bytes = Vec::with_capacity(text.len() + 1);
        bytes.extend_from_slice(text.as_bytes());
        bytes.push(0);
        self.push_data(id, &bytes);
    }

    /// Appends raw pre-encoded `FLdt` event bytes directly.
    pub fn push_raw_events(&mut self, raw: &[u8]) {
        self.data_buf.extend_from_slice(raw);
    }

    /// Finalizes and returns the complete `FLhd` + `FLdt` file byte buffer.
    pub fn finish(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(22 + self.data_buf.len());
        out.extend_from_slice(b"FLhd");
        out.extend_from_slice(&6u32.to_le_bytes());
        out.extend_from_slice(&(self.format as u16).to_le_bytes());
        out.extend_from_slice(&self.flags_or_channels.to_le_bytes());
        out.extend_from_slice(&self.ppq.to_le_bytes());
        out.extend_from_slice(b"FLdt");
        out.extend_from_slice(&(self.data_buf.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.data_buf);
        out
    }
}

/// Appends a `(tag: u32, len: u64, payload)` chunk used inside Patcher, Control Surface, and Wrapper.
#[inline]
pub fn push_chunk(buf: &mut Vec<u8>, tag: u32, payload: &[u8]) {
    buf.extend_from_slice(&tag.to_le_bytes());
    buf.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    buf.extend_from_slice(payload);
}

/// Appends a UTF-16LE string WITHOUT trailing NUL inside a `(tag: u32, len: u64)` chunk (used by Patcher).
pub fn push_utf16_chunk(buf: &mut Vec<u8>, tag: u32, text: &str) {
    let mut tmp = Vec::with_capacity(text.len() * 2);
    for u in text.encode_utf16() {
        tmp.extend_from_slice(&u.to_le_bytes());
    }
    push_chunk(buf, tag, &tmp);
}

/// Encodes `len` in FL Studio's base-128 little-endian varint format.
#[inline]
pub fn write_varint(buf: &mut Vec<u8>, mut len: usize) {
    loop {
        let mut byte = (len & 0x7f) as u8;
        len >>= 7;
        if len != 0 {
            byte |= 0x80;
        }
        buf.push(byte);
        if len == 0 {
            break;
        }
    }
}
