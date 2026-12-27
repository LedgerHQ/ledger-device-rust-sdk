//! Generic TLV Parser
//!
//! Provides functions and types to parse TLV-encoded data.
mod tlv_core {

    use crate::io::Reply;

    /// Tag type
    pub type Tag = u32;

    /// TLV parsing errors
    #[derive(Copy, Clone, Debug, Eq, PartialEq)]
    pub enum TlvError {
        /// Unexpected end of input
        UnexpectedEof,
        /// Invalid DER length
        InvalidDerLength,
        /// Length overflow
        LengthOverflow,
        /// Unknown tag
        UnknownTag,
        /// Handler failed  
        HandlerFailed,
        /// Duplicate unique tag
        DuplicateUniqueTag,
        /// Signature verification failed
        SignatureVerificationFailed,
        /// Missing mandatory tag
        MissingMandatoryTag,
    }

    impl From<TlvError> for Reply {
        fn from(exc: TlvError) -> Reply {
            Reply(0x7000 + exc as u16)
        }
    }

    /// Result type for TLV operations
    pub type Result<T> = core::result::Result<T, TlvError>;

    /// TLV data structure
    #[derive(Copy, Clone, Debug)]
    pub struct TlvData<'a> {
        /// Tag
        pub tag: Tag,
        /// Value
        pub value: &'a [u8],
        /// Raw TLV bytes (including tag and length)
        pub raw: &'a [u8],
    }

    /// TLV handler function type
    /// Parses TLV data and outputs to Output structure
    /// Returns Ok(true) to continue parsing, Ok(false) to stop parsing
    pub type HandlerFn<O> = fn(&TlvData<'_>, &mut O) -> Result<bool>;

    /// TLV handler structure
    #[derive(Copy, Clone)]
    pub struct Handler<O> {
        /// Tag
        pub tag: Tag,
        /// Is unique tag
        pub unique: bool,
        /// Handler function
        pub func: Option<HandlerFn<O>>, // None means "accept but do nothing"
    }

    /// Received tags tracker
    pub struct Received {
        /// Received flags
        pub flags: u64,
        /// Tag to flag mapping function
        pub tag_to_flag: fn(Tag) -> u64,
    }

    /// Received tags tracker implementation
    impl Received {
        /// Create a new Received tracker
        pub const fn new(map: fn(Tag) -> u64) -> Self {
            Self {
                flags: 0,
                tag_to_flag: map,
            }
        }
        /// Reset the received tags tracker
        pub fn reset(&mut self) {
            self.flags = 0;
        }
    }

    /// Set a unique tag as received
    #[inline]
    fn set_unique(received: &mut Received, tag: Tag) -> Result<()> {
        let f = (received.tag_to_flag)(tag);
        // If the tag is not mapped to any flag, it is not unique
        if f == 0 {
            return Ok(());
        }
        if (received.flags & f) != 0 {
            return Err(TlvError::DuplicateUniqueTag);
        }
        received.flags |= f;
        Ok(())
    }

    /// Decode a DER-encoded unsigned integer
    fn der_u32(input: &[u8], off: &mut usize) -> Result<u32> {
        if *off >= input.len() {
            return Err(TlvError::UnexpectedEof);
        }
        let b0 = input[*off];
        *off += 1;
        if b0 & 0x80 == 0 {
            return Ok((b0 & 0x7F) as u32);
        }
        let n = (b0 & 0x7F) as usize;
        if n == 0 || n > 4 {
            return Err(TlvError::InvalidDerLength);
        }
        if *off + n > input.len() {
            return Err(TlvError::UnexpectedEof);
        }
        let mut v: u32 = 0;
        for _ in 0..n {
            v = (v << 8) | input[*off] as u32;
            *off += 1;
        }
        Ok(v)
    }

    /// TLV parsing configuration
    pub struct ParseCfg<'a, O> {
        /// Handlers
        handlers: &'a [Handler<O>],
        /// Common handler (called before specific)
        pub common: Option<HandlerFn<O>>,
    }

    /// ParseCfg implementation
    impl<'a, O> ParseCfg<'a, O> {
        /// Create a new ParseCfg
        pub const fn new(handlers: &'a [Handler<O>]) -> Self {
            Self {
                handlers,
                common: None,
            }
        }
    }

    /// Parse TLV-encoded data
    pub fn parse<'a, O>(
        cfg: &ParseCfg<'a, O>,
        payload: &'a [u8],
        tlv_out: &mut O,
        received: &mut Received,
    ) -> Result<()> {
        received.reset();

        let mut off = 0usize;
        while off < payload.len() {
            let tag_start = off;
            let tag = der_u32(payload, &mut off)?;
            let len = der_u32(payload, &mut off)? as usize;
            let end = off.checked_add(len).ok_or(TlvError::LengthOverflow)?;
            if end > payload.len() {
                return Err(TlvError::UnexpectedEof);
            }
            let val = &payload[off..end];
            let raw = &payload[tag_start..end];
            off = end;
            let data = TlvData {
                tag,
                value: val,
                raw,
            };
            if let Some(f) = cfg.common {
                // Call common handler
                if !f(&data, tlv_out)? {
                    break;
                }
            }
            let h = cfg
                .handlers
                .iter()
                .find(|h| h.tag == tag)
                .ok_or(TlvError::UnknownTag)?;
            if let Some(f) = h.func {
                // Call specific handler
                // break if handler returns false
                if !f(&data, tlv_out)? {
                    break;
                }
            }
            if h.unique {
                set_unique(received, tag)?;
            }
        }
        Ok(())
    }

    /// TlvData implementation
    impl<'a> TlvData<'a> {
        /// Get the value as a byte slice
        #[inline]
        pub fn as_bytes(&self) -> &'a [u8] {
            self.value
        }
        /// Get the value as a big-endian u64
        ///
        /// Any length from 1 to 8 bytes is accepted, as in the C SDK
        /// (`get_uint64_t_from_tlv_data`).
        pub fn as_u64_be(&self) -> Result<u64> {
            if self.value.is_empty() || self.value.len() > core::mem::size_of::<u64>() {
                return Err(TlvError::LengthOverflow);
            }
            Ok(self
                .value
                .iter()
                .fold(0u64, |acc, &b| (acc << 8) | u64::from(b)))
        }
        /// Get the value as a boolean
        pub fn as_bool(&self) -> Result<bool> {
            if self.value.len() != 1 {
                return Err(TlvError::LengthOverflow);
            }
            Ok(self.value[0] != 0)
        }
        /// Get the value as a UTF-8 string
        pub fn as_str(&self) -> Result<&'a str> {
            core::str::from_utf8(self.value).map_err(|_| TlvError::LengthOverflow)
        }
        /// Get the value as a byte slice with bounded length
        pub fn as_bounded(&self, min: usize, max: usize) -> Result<&'a [u8]> {
            if self.value.len() < min || self.value.len() > max {
                return Err(TlvError::LengthOverflow);
            }
            Ok(self.value)
        }
    }

    /// This macro generates a function that maps a TLV tag to a unique flag.
    /// ```rust
    /// tag_to_flag_u64!(TAG_0, TAG_1, TAG_2);
    /// ```
    #[macro_export]
    macro_rules! tag_to_flag_u64 {
        ($($tag:ident),+ $(,)?) => {
            const fn tag_to_flag_u64(t: Tag) -> u64 {
                let tags = [$($tag),+];
                let mut i = 0;
                while i < tags.len() {
                    if tags[i] == t {
                        return 1 << i;
                    }
                    i += 1;
                }
                0
            }
        };
    }
}
#[doc(inline)]
pub use tlv_core::*;

#[cfg(test)]
mod tests {
    use super::{TlvData, TlvError};
    use crate::assert_eq_err as assert_eq;
    use crate::testing::TestType;
    use testmacro::test_item as test;

    fn as_u64(value: &[u8]) -> Result<u64, TlvError> {
        TlvData {
            tag: 0x23,
            value,
            raw: value,
        }
        .as_u64_be()
    }

    #[test]
    fn as_u64_be_accepts_one_to_eight_bytes() {
        let bytes = [0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08];
        let expected = [
            0x01,
            0x0102,
            0x010203,
            0x01020304,
            0x0102030405,
            0x010203040506,
            0x01020304050607,
            0x0102030405060708,
        ];
        for (i, &want) in expected.iter().enumerate() {
            assert_eq!(as_u64(&bytes[..i + 1]), Ok(want));
        }
        // Sepolia chain ID, 11155111, needs three bytes
        assert_eq!(as_u64(&[0xaa, 0x36, 0xa7]), Ok(11155111));
        assert_eq!(as_u64(&[0xff; 8]), Ok(u64::MAX));
    }

    #[test]
    fn as_u64_be_rejects_other_lengths() {
        assert_eq!(as_u64(&[]), Err(TlvError::LengthOverflow));
        assert_eq!(as_u64(&[0; 9]), Err(TlvError::LengthOverflow));
    }
}
