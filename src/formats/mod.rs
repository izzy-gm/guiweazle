//! Every disk format `gw` knows, with friendly names and detection signatures.
mod table;
pub use table::FORMATS;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Media {
    Three,
    Five,
    Eight,
    Any,
}

impl Media {
    pub fn label(self) -> &'static str {
        match self {
            Media::Three => "3.5\"",
            Media::Five => "5.25\"",
            Media::Eight => "8\"",
            Media::Any => "Any size",
        }
    }
}

/// What a typical track of the format looks like on disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sig {
    Ibm { fm: bool, sectors: u8, first: u8, n: u8, cell_ns: u32 },
    Amiga { sectors: u8 },
    Gcr,
    Special,
    None,
}

#[derive(Debug)]
pub struct Format {
    pub id: &'static str,
    pub label: &'static str,
    pub media: Media,
    /// Usual file extension for a sector image of this format.
    pub ext: &'static str,
    /// Popularity, used to break ties when several formats look identical.
    pub weight: u8,
    pub cyls: u32,
    pub heads: u32,
    pub sectors: u32,
    pub rpm: u32,
    pub bytes: u32,
    pub sig: Sig,
}

impl Format {
    pub fn fits(&self, media: Media) -> bool {
        media == Media::Any || self.media == Media::Any || self.media == media
    }
    /// 40-track-class formats need two head steps per track in an 80-track drive.
    pub fn is_40_track(&self) -> bool {
        self.cyls <= 42
    }
}

pub fn find(id: &str) -> Option<&'static Format> {
    FORMATS.iter().find(|f| f.id == id)
}

pub fn label(id: &str) -> String {
    find(id).map_or_else(|| id.to_string(), |f| f.label.to_string())
}

/// Best guess at the format of an existing image, from its name and size.
pub fn guess_for_image(ext: &str, bytes: u64) -> Option<&'static Format> {
    let ext = ext.to_ascii_lowercase();
    let same = if ext == "ima" { "img" } else { ext.as_str() };
    let by_weight = |f: &&&Format| f.weight;
    FORMATS
        .iter()
        .filter(|f| f.ext == same && u64::from(f.bytes) == bytes && f.bytes > 0)
        .collect::<Vec<_>>()
        .iter()
        .max_by_key(by_weight)
        .copied()
        .or_else(|| match (same, bytes) {
            ("d64", _) => find("commodore.1541"),
            ("d71", _) => find("commodore.1571"),
            _ => None,
        })
}

/// File types that hold the disk's own signal or structure, so no format is needed to write them.
pub fn is_self_describing(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "scp" | "hfe" | "raw" | "ipf" | "ctr" | "a2r" | "imd" | "td0" | "dmk" | "edsk" | "msa" | "d88" | "nsi" | "dcp" | "dim" | "fdi" | "nfd"
    )
}

pub const IMAGE_EXTS: &[&str] = &[
    "2d", "a2r", "adf", "ads", "adm", "adl", "ctr", "d13", "d16", "d1m", "d2m", "d4m", "d64", "d71", "d81", "d88", "dcp", "dim",
    "dmk", "do", "dsd", "dsk", "edsk", "fd", "fdi", "hdm", "hfe", "ima", "img", "imd", "ipf", "mgt", "msa", "nfd", "nsi", "po",
    "raw", "scp", "sf7", "ssd", "st", "td0", "xdf",
];
