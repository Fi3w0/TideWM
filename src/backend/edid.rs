//! Reads a monitor's identity and preferred timing from its EDID base block.
//!
//! The blob comes from the display over DDC, so it is untrusted: every read
//! is bounds-checked, the base block must carry the fixed header, EDID 1.x
//! and a valid checksum, and text fields are cut down to trimmed printable
//! ASCII. Extension blocks are ignored; everything read here lives in the
//! first 128 bytes.
//!
//! Make, model and serial follow libdisplay-info's rules (the ones wlroots
//! compositors and niri report), so tools such as kanshi see the same
//! description strings: the make is the manufacturer name for a known PNP
//! ID and the three-letter ID otherwise; the model is the display product
//! name descriptor, else the product code as `0x%04X`; the serial is the
//! serial descriptor, else the non-zero serial number field as `0x%08X`.

use std::fmt;

use super::pnp_vendors::manufacturer_name;

/// Length of one EDID block, including the base block.
const BLOCK_LEN: usize = 128;
/// Every EDID base block starts with these bytes.
const HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];
/// Where the four 18-byte descriptors start, and their size.
const DESCRIPTORS_OFFSET: usize = 54;
const DESCRIPTOR_LEN: usize = 18;
const DESCRIPTOR_COUNT: usize = 4;
/// Display descriptor tags.
const TAG_SERIAL: u8 = 0xFF;
const TAG_PRODUCT_NAME: u8 = 0xFC;
/// Feature support byte and its "first detailed timing is the preferred
/// timing" bit (EDID 1.3 and earlier).
const FEATURES: usize = 24;
const FEATURE_PREFERRED_TIMING: u8 = 0x02;
/// Longest string kept from any EDID text field.
const MAX_TEXT_LEN: usize = 64;

/// Why a blob was not accepted as EDID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EdidError {
    TooShort(usize),
    BadHeader,
    UnsupportedVersion(u8),
    BadChecksum,
}

impl fmt::Display for EdidError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort(len) => write!(f, "EDID is {len} bytes, shorter than one block"),
            Self::BadHeader => f.write_str("EDID header is missing"),
            Self::UnsupportedVersion(version) => write!(f, "EDID version {version} is not 1.x"),
            Self::BadChecksum => f.write_str("EDID base block checksum does not match"),
        }
    }
}

/// The first detailed timing descriptor, which EDID defines as the
/// display's preferred timing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DetailedTiming {
    pub pixel_clock_khz: u32,
    pub h_active: u16,
    /// Per field when `interlaced`, as EDID stores it.
    pub v_active: u16,
    pub h_total: u32,
    /// Per field when `interlaced`.
    pub v_total: u32,
    pub interlaced: bool,
}

impl DetailedTiming {
    /// Frame size in pixels, the way DRM lists the mode.
    pub(crate) fn size(&self) -> (i32, i32) {
        let height = u32::from(self.v_active) * if self.interlaced { 2 } else { 1 };
        (i32::from(self.h_active), height as i32)
    }

    /// Field rate in millihertz, the way Smithay reports DRM modes.
    pub(crate) fn refresh_mhz(&self) -> i32 {
        let pixels = u64::from(self.h_total) * u64::from(self.v_total);
        if pixels == 0 {
            return 0;
        }
        let mhz = u64::from(self.pixel_clock_khz) * 1_000_000 / pixels;
        i32::try_from(mhz).unwrap_or(i32::MAX)
    }
}

/// What TideWM reads from an EDID base block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Edid {
    /// The three-letter PNP manufacturer ID, when it decodes to letters.
    pub pnp_id: Option<String>,
    pub product_code: u16,
    pub serial_number: u32,
    pub product_name: Option<String>,
    pub serial_text: Option<String>,
    pub preferred_timing: Option<DetailedTiming>,
}

impl Edid {
    pub(crate) fn parse(blob: &[u8]) -> Result<Self, EdidError> {
        let base: &[u8; BLOCK_LEN] = blob
            .get(..BLOCK_LEN)
            .and_then(|block| block.try_into().ok())
            .ok_or(EdidError::TooShort(blob.len()))?;
        if base[..HEADER.len()] != HEADER {
            return Err(EdidError::BadHeader);
        }
        if base[18] != 1 {
            return Err(EdidError::UnsupportedVersion(base[18]));
        }
        if base.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte)) != 0 {
            return Err(EdidError::BadChecksum);
        }

        let mut product_name = None;
        let mut serial_text = None;
        for index in 0..DESCRIPTOR_COUNT {
            let start = DESCRIPTORS_OFFSET + index * DESCRIPTOR_LEN;
            let descriptor = &base[start..start + DESCRIPTOR_LEN];
            // A zero pixel clock marks a display descriptor.
            if descriptor[0] != 0 || descriptor[1] != 0 {
                continue;
            }
            let text = || sanitize_text(&descriptor[5..]);
            match descriptor[3] {
                TAG_PRODUCT_NAME if product_name.is_none() => product_name = text(),
                TAG_SERIAL if serial_text.is_none() => serial_text = text(),
                _ => {}
            }
        }

        Ok(Self {
            pnp_id: decode_pnp_id(u16::from_be_bytes([base[8], base[9]])),
            product_code: u16::from_le_bytes([base[10], base[11]]),
            serial_number: u32::from_le_bytes([base[12], base[13], base[14], base[15]]),
            product_name,
            serial_text,
            preferred_timing: has_preferred_timing(base)
                .then(|| detailed_timing(&base[DESCRIPTORS_OFFSET..][..DESCRIPTOR_LEN]))
                .flatten(),
        })
    }

    /// Manufacturer name for a known PNP ID, the ID itself otherwise.
    pub(crate) fn make(&self) -> Option<String> {
        let id = self.pnp_id.as_deref()?;
        Some(manufacturer_name(id).unwrap_or(id).to_owned())
    }

    /// Product name descriptor, else the product code.
    pub(crate) fn model(&self) -> String {
        self.product_name
            .clone()
            .unwrap_or_else(|| format!("0x{:04X}", self.product_code))
    }

    /// Serial descriptor, else the serial number field when it is set.
    pub(crate) fn serial(&self) -> Option<String> {
        self.serial_text
            .clone()
            .or_else(|| (self.serial_number != 0).then(|| format!("0x{:08X}", self.serial_number)))
    }
}

/// Whether the first descriptor holds the display's preferred timing. From
/// EDID 1.4 it always does (the feature bit then only says whether it is
/// also the native format); before 1.4 only when the feature bit is set.
/// This is the rule the kernel uses for `DRM_MODE_TYPE_PREFERRED`, so the
/// fallback picks the mode the kernel would have flagged.
fn has_preferred_timing(base: &[u8; BLOCK_LEN]) -> bool {
    base[19] >= 4 || base[FEATURES] & FEATURE_PREFERRED_TIMING != 0
}

/// Three five-bit letters, 1 = 'A', packed big-endian with the top bit
/// clear.
fn decode_pnp_id(packed: u16) -> Option<String> {
    if packed & 0x8000 != 0 {
        return None;
    }
    [10, 5, 0]
        .into_iter()
        .map(|shift| {
            let letter = ((packed >> shift) & 0x1F) as u8;
            (1..=26)
                .contains(&letter)
                .then(|| char::from(b'A' + letter - 1))
        })
        .collect()
}

/// The descriptor as a detailed timing, or `None` when it is a display
/// descriptor or describes an empty mode.
fn detailed_timing(descriptor: &[u8]) -> Option<DetailedTiming> {
    let [clock_lo, clock_hi, h_active_lo, h_blank_lo, h_hi, v_active_lo, v_blank_lo, v_hi, ..] =
        *descriptor
    else {
        return None;
    };
    let pixel_clock_khz = u32::from(u16::from_le_bytes([clock_lo, clock_hi])) * 10;
    let h_active = u16::from(h_active_lo) | (u16::from(h_hi >> 4) << 8);
    let h_blank = u16::from(h_blank_lo) | (u16::from(h_hi & 0x0F) << 8);
    let v_active = u16::from(v_active_lo) | (u16::from(v_hi >> 4) << 8);
    let v_blank = u16::from(v_blank_lo) | (u16::from(v_hi & 0x0F) << 8);
    let flags = *descriptor.get(17)?;
    if pixel_clock_khz == 0 || h_active == 0 || v_active == 0 {
        return None;
    }
    Some(DetailedTiming {
        pixel_clock_khz,
        h_active,
        v_active,
        h_total: u32::from(h_active) + u32::from(h_blank),
        v_total: u32::from(v_active) + u32::from(v_blank),
        interlaced: flags & 0x80 != 0,
    })
}

/// Text up to the 0x0A terminator (or a NUL, which some displays use
/// instead), keeping printable ASCII only, trimmed and capped at
/// [`MAX_TEXT_LEN`]. `None` when nothing is left.
pub(crate) fn sanitize_text(bytes: &[u8]) -> Option<String> {
    let text: String = bytes
        .iter()
        .take_while(|byte| **byte != b'\n' && **byte != 0)
        .filter(|byte| (0x20..=0x7E).contains(*byte))
        .map(|byte| char::from(*byte))
        .collect();
    let trimmed = text.trim();
    let capped = &trimmed[..trimmed.len().min(MAX_TEXT_LEN)];
    let capped = capped.trim_end();
    (!capped.is_empty()).then(|| capped.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A synthetic EDID 1.4 base block from a made-up vendor.
    struct Builder {
        block: [u8; BLOCK_LEN],
    }

    impl Builder {
        fn new() -> Self {
            let mut block = [0u8; BLOCK_LEN];
            block[..8].copy_from_slice(&HEADER);
            block[18] = 1;
            block[19] = 4;
            Self { block }
        }

        fn pnp(mut self, id: &str) -> Self {
            let letters: Vec<u16> = id.bytes().map(|b| u16::from(b - b'A' + 1)).collect();
            let packed = (letters[0] << 10) | (letters[1] << 5) | letters[2];
            self.block[8..10].copy_from_slice(&packed.to_be_bytes());
            self
        }

        fn raw_pnp(mut self, packed: u16) -> Self {
            self.block[8..10].copy_from_slice(&packed.to_be_bytes());
            self
        }

        fn product(mut self, code: u16, serial: u32) -> Self {
            self.block[10..12].copy_from_slice(&code.to_le_bytes());
            self.block[12..16].copy_from_slice(&serial.to_le_bytes());
            self
        }

        fn text(mut self, slot: usize, tag: u8, text: &[u8]) -> Self {
            let start = DESCRIPTORS_OFFSET + slot * DESCRIPTOR_LEN;
            let descriptor = &mut self.block[start..start + DESCRIPTOR_LEN];
            descriptor.fill(0);
            descriptor[3] = tag;
            let body = &mut descriptor[5..];
            body.fill(b' ');
            let len = text.len().min(body.len());
            body[..len].copy_from_slice(&text[..len]);
            if len < body.len() {
                body[len] = b'\n';
            }
            self
        }

        /// 2560x1440, 241.5 MHz pixel clock, 2720x1481 total: 59.95 Hz.
        fn timing(mut self, slot: usize, interlaced: bool) -> Self {
            let start = DESCRIPTORS_OFFSET + slot * DESCRIPTOR_LEN;
            let d = &mut self.block[start..start + DESCRIPTOR_LEN];
            d[0..2].copy_from_slice(&24150u16.to_le_bytes());
            let (h_active, h_blank, v_active, v_blank) = (2560u16, 160u16, 1440u16, 41u16);
            d[2] = h_active as u8;
            d[3] = h_blank as u8;
            d[4] = (((h_active >> 8) as u8) << 4) | (h_blank >> 8) as u8;
            d[5] = v_active as u8;
            d[6] = v_blank as u8;
            d[7] = (((v_active >> 8) as u8) << 4) | (v_blank >> 8) as u8;
            d[17] = if interlaced { 0x80 } else { 0x18 };
            self
        }

        fn build(mut self) -> Vec<u8> {
            self.block[127] = 0;
            let sum = self.block.iter().fold(0u8, |s, b| s.wrapping_add(*b));
            self.block[127] = sum.wrapping_neg();
            self.block.to_vec()
        }
    }

    #[test]
    fn reads_identity_from_descriptors() {
        let blob = Builder::new()
            .pnp("DEL")
            .product(0xA0B1, 0x1234_5678)
            .timing(0, false)
            .text(1, TAG_SERIAL, b"SN-0001")
            .text(2, TAG_PRODUCT_NAME, b"TEST PANEL 27")
            .build();
        let edid = Edid::parse(&blob).unwrap();
        assert_eq!(edid.make().as_deref(), Some("Dell Inc."));
        assert_eq!(edid.model(), "TEST PANEL 27");
        assert_eq!(edid.serial().as_deref(), Some("SN-0001"));
    }

    #[test]
    fn falls_back_to_codes_without_descriptors() {
        let blob = Builder::new()
            .pnp("ZZQ")
            .product(0x00AB, 0x0000_BEEF)
            .build();
        let edid = Edid::parse(&blob).unwrap();
        assert_eq!(edid.make().as_deref(), Some("ZZQ"));
        assert_eq!(edid.model(), "0x00AB");
        assert_eq!(edid.serial().as_deref(), Some("0x0000BEEF"));
        assert_eq!(edid.preferred_timing, None);
    }

    #[test]
    fn zero_serial_number_means_no_serial() {
        let blob = Builder::new().pnp("ZZQ").product(1, 0).build();
        assert_eq!(Edid::parse(&blob).unwrap().serial(), None);
    }

    #[test]
    fn invalid_pnp_letters_give_no_make() {
        // Top bit set.
        let blob = Builder::new()
            .raw_pnp(0x8000 | (1 << 10) | (1 << 5) | 1)
            .build();
        assert_eq!(Edid::parse(&blob).unwrap().make(), None);
        // A zero letter.
        let blob = Builder::new().raw_pnp((1 << 10) | 1).build();
        assert_eq!(Edid::parse(&blob).unwrap().make(), None);
        // A letter past 'Z'.
        let blob = Builder::new().raw_pnp((27 << 10) | (1 << 5) | 1).build();
        assert_eq!(Edid::parse(&blob).unwrap().make(), None);
    }

    #[test]
    fn edid_before_1_4_needs_the_preferred_timing_bit() {
        let mut builder = Builder::new().pnp("ZZQ").timing(0, false);
        builder.block[19] = 3;
        builder.block[24] = 0;
        assert_eq!(
            Edid::parse(&builder.build()).unwrap().preferred_timing,
            None
        );

        let mut builder = Builder::new().pnp("ZZQ").timing(0, false);
        builder.block[19] = 3;
        builder.block[24] = 0x02;
        assert!(Edid::parse(&builder.build())
            .unwrap()
            .preferred_timing
            .is_some());

        // From 1.4 the first detailed timing is always the preferred one;
        // the bit only says whether it is also the native format.
        let mut builder = Builder::new().pnp("ZZQ").timing(0, false);
        builder.block[24] = 0;
        assert!(Edid::parse(&builder.build())
            .unwrap()
            .preferred_timing
            .is_some());
    }

    #[test]
    fn reads_first_detailed_timing() {
        let blob = Builder::new().pnp("ZZQ").timing(0, false).build();
        let timing = Edid::parse(&blob).unwrap().preferred_timing.unwrap();
        assert_eq!(timing.size(), (2560, 1440));
        assert_eq!(timing.refresh_mhz(), 59_950);
        assert!(!timing.interlaced);
    }

    #[test]
    fn interlaced_timing_doubles_height() {
        let blob = Builder::new().pnp("ZZQ").timing(0, true).build();
        let timing = Edid::parse(&blob).unwrap().preferred_timing.unwrap();
        assert_eq!(timing.size(), (2560, 2880));
        assert!(timing.interlaced);
    }

    #[test]
    fn only_the_first_descriptor_is_the_preferred_timing() {
        let blob = Builder::new()
            .pnp("ZZQ")
            .text(0, TAG_PRODUCT_NAME, b"NAME")
            .timing(1, false)
            .build();
        assert_eq!(Edid::parse(&blob).unwrap().preferred_timing, None);
    }

    #[test]
    fn rejects_short_garbled_and_corrupt_blobs() {
        assert_eq!(Edid::parse(&[]), Err(EdidError::TooShort(0)));
        let good = Builder::new().pnp("ZZQ").build();
        assert_eq!(Edid::parse(&good[..127]), Err(EdidError::TooShort(127)));
        let mut bad_header = good.clone();
        bad_header[0] = 0x12;
        assert_eq!(Edid::parse(&bad_header), Err(EdidError::BadHeader));
        let mut bad_version = good.clone();
        bad_version[18] = 2;
        assert_eq!(
            Edid::parse(&bad_version),
            Err(EdidError::UnsupportedVersion(2))
        );
        let mut bad_sum = good.clone();
        bad_sum[20] ^= 0x01;
        assert_eq!(Edid::parse(&bad_sum), Err(EdidError::BadChecksum));
        assert_eq!(Edid::parse(&[0xFF; 128]), Err(EdidError::BadHeader));
    }

    #[test]
    fn ignores_extension_blocks_and_oversized_blobs() {
        let mut blob = Builder::new()
            .pnp("ZZQ")
            .text(1, TAG_PRODUCT_NAME, b"BIG")
            .build();
        blob.extend(std::iter::repeat_n(0xA5, 64 * 1024));
        assert_eq!(Edid::parse(&blob).unwrap().model(), "BIG");
    }

    #[test]
    fn never_panics_on_arbitrary_blocks() {
        // A valid header and checksum around pseudo-random bytes.
        let mut seed = 0x2545_F491_u32;
        for _ in 0..2000 {
            let mut builder = Builder::new();
            for byte in &mut builder.block[8..127] {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                *byte = seed as u8;
            }
            builder.block[18] = 1;
            let blob = builder.build();
            let edid = Edid::parse(&blob).unwrap();
            let _ = (edid.make(), edid.model(), edid.serial());
            if let Some(timing) = edid.preferred_timing {
                let _ = (timing.size(), timing.refresh_mhz());
            }
            for text in [edid.product_name, edid.serial_text].into_iter().flatten() {
                assert!(text.bytes().all(|b| (0x20..=0x7E).contains(&b)));
                assert!(!text.is_empty() && text.len() <= MAX_TEXT_LEN);
            }
        }
    }

    #[test]
    fn sanitizes_text() {
        assert_eq!(
            sanitize_text(b"  MON\x07ITOR \n junk"),
            Some("MONITOR".into())
        );
        assert_eq!(sanitize_text(b"\xFF\xFE\x00"), None);
        // A NUL ends the text too; what follows it is stale.
        assert_eq!(sanitize_text(b"PANEL\x00STALE12"), Some("PANEL".into()));
        assert_eq!(sanitize_text(b"   \n"), None);
        assert_eq!(
            sanitize_text(&[b'A'; 200]).map(|s| s.len()),
            Some(MAX_TEXT_LEN)
        );
    }
}
