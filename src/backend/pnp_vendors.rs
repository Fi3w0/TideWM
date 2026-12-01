//! Manufacturer names for the PNP IDs common on monitors and laptop panels.
//!
//! The names are the ones in the hwdata `pnp.ids` list, which
//! libdisplay-info builds in, so a known monitor gets the same make string
//! here as under wlroots compositors and niri. An ID missing from this
//! short table is reported as the three-letter ID itself, which
//! libdisplay-info also does for IDs it does not know.

/// The manufacturer behind a three-letter PNP ID, when the table has it.
pub(crate) fn manufacturer_name(pnp_id: &str) -> Option<&'static str> {
    Some(match pnp_id {
        "ACR" => "Acer Technologies",
        "AMR" => "AmTRAN Technology Co., Ltd.",
        "APP" => "Apple Computer Inc",
        "AUO" => "AU Optronics",
        "AUS" => "ASUSTek COMPUTER INC",
        "BOE" => "BOE",
        "CMN" => "Chimei Innolux Corporation",
        "CMO" => "Chi Mei Optoelectronics corp.",
        "DEL" => "Dell Inc.",
        "ENC" => "Eizo Nanao Corporation",
        "FUS" => "Fujitsu Siemens Computers GmbH",
        "GBT" => "GIGA-BYTE TECHNOLOGY CO., LTD.",
        "GSM" => "LG Electronics",
        "HEC" => "Hisense Electric Co., Ltd.",
        "HKC" => "HKC OVERSEAS LIMITED",
        "HPN" => "HP Inc.",
        "HSD" => "HannStar Display Corp",
        "HWP" => "Hewlett Packard",
        "IVM" => "Iiyama North America",
        "IVO" => "InfoVision Optoelectronics (Kunshan) Co.,Ltd China",
        "LEN" => "Lenovo Group Limited",
        "LGD" => "LG Display",
        "LPL" => "LG Philips",
        "MEI" => "Panasonic Industry Company",
        "MSI" => "Microstep",
        "NEC" => "NEC Corporation",
        "PHL" => "Philips Consumer Electronics Company",
        "SAM" => "Samsung Electric Company",
        "SDC" => "Samsung Display Corp.",
        "SEC" => "Seiko Epson Corporation",
        "SHP" => "Sharp Corporation",
        "SNY" => "Sony",
        "TOS" => "Dynabook Inc.",
        "VIZ" => "VIZIO, Inc",
        "VSC" => "ViewSonic Corporation",
        "XMI" => "Xiaomi Corporation",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::manufacturer_name;

    #[test]
    fn known_and_unknown_ids() {
        assert_eq!(manufacturer_name("GSM"), Some("LG Electronics"));
        assert_eq!(manufacturer_name("ZZQ"), None);
        assert_eq!(manufacturer_name(""), None);
    }
}
