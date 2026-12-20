use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveFormat {
    Zip,
    SevenZip,
    Iso,
    Tar,
    TarGz,
    TarBz2,
    TarXz,
    TarZstd,
    TarLz4,
    Cpio,
    Cab,
}

/// Kompression einer TAR-Datei.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TarCompression {
    #[default]
    None,
    Gzip,
    Bzip2,
    Xz,
    Zstd,
    Lz4,
}

impl TarCompression {
    /// Erkennt die unterstützten TAR-Endungen auch für noch nicht existierende Dateien.
    pub fn from_path(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_str()?.to_ascii_lowercase();
        if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
            Some(Self::Gzip)
        } else if name.ends_with(".tar.bz2") || name.ends_with(".tbz2") || name.ends_with(".tbz") {
            Some(Self::Bzip2)
        } else if name.ends_with(".tar.xz") || name.ends_with(".txz") {
            Some(Self::Xz)
        } else if name.ends_with(".tar.zst") || name.ends_with(".tzst") {
            Some(Self::Zstd)
        } else if name.ends_with(".tar.lz4") || name.ends_with(".tlz4") {
            Some(Self::Lz4)
        } else if name.ends_with(".tar") {
            Some(Self::None)
        } else {
            None
        }
    }
}

impl ArchiveFormat {
    /// Ob Einträge hinzugefügt, gelöscht, umbenannt oder ersetzt werden können.
    pub fn supports_updates(self) -> bool {
        self == Self::Zip || self == Self::SevenZip || self.tar_compression().is_some()
    }

    pub fn detect(path: &Path) -> crate::Result<Self> {
        use std::io::Read;
        let mut file = std::fs::File::open(path)?;
        // 265 Byte reichen für ZIP-/7z-Signaturen und die ustar-Kennung an
        // Offset 257. Leere Archive werden zusätzlich über die Endung erkannt.
        let mut signature = [0u8; 265];
        let count = file.read(&mut signature)?;

        if count >= 4
            && (&signature[..4] == b"PK\x03\x04"
                || &signature[..4] == b"PK\x05\x06"
                || &signature[..4] == b"PK\x07\x08")
        {
            return Ok(Self::Zip);
        }

        if count >= 6 && &signature[..6] == b"7z\xBC\xAF\x27\x1C" {
            return Ok(Self::SevenZip);
        }

        // CPIO "newc" (SVR4) und die Variante mit Prüfsumme.
        if count >= 6 && (&signature[..6] == b"070701" || &signature[..6] == b"070702") {
            return Ok(Self::Cpio);
        }

        // Windows Cabinet.
        if count >= 4 && &signature[..4] == b"MSCF" {
            return Ok(Self::Cab);
        }

        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        // Der ISO-Volumendeskriptor beginnt bei Sektor 16.
        use std::io::{Seek, SeekFrom};
        if file.seek(SeekFrom::Start(16 * 2048 + 1)).is_ok() {
            let mut magic = [0; 5];
            if file.read_exact(&mut magic).is_ok() && &magic == b"CD001" {
                return Ok(Self::Iso);
            }
        }

        // Komprimierte TAR-Varianten werden an der Endung erkannt: Ihre
        // Signaturen (z. B. BZh, XZ oder Zstandard) unterscheiden nicht
        // zwischen einem TAR-Archiv und einer einzelnen komprimierten Datei.
        if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
            return Ok(Self::TarGz);
        }
        if name.ends_with(".tar.bz2") || name.ends_with(".tbz2") || name.ends_with(".tbz") {
            return Ok(Self::TarBz2);
        }
        if name.ends_with(".tar.xz") || name.ends_with(".txz") {
            return Ok(Self::TarXz);
        }
        if name.ends_with(".tar.zst") || name.ends_with(".tzst") {
            return Ok(Self::TarZstd);
        }
        if name.ends_with(".tar.lz4") || name.ends_with(".tlz4") {
            return Ok(Self::TarLz4);
        }

        // Endungen als Rückfallebene für CPIO-Altformate und leere Archive.
        if name.ends_with(".cpio") {
            return Ok(Self::Cpio);
        }

        if name.ends_with(".cab") {
            return Ok(Self::Cab);
        }

        if count >= 262 && &signature[257..262] == b"ustar" {
            return Ok(Self::Tar);
        }

        if name.ends_with(".tar") {
            return Ok(Self::Tar);
        }

        if count >= 2 && &signature[..2] == b"\x1F\x8B" {
            return Ok(Self::TarGz);
        }

        Err(crate::ArchiveError::UnsupportedFormat(
            path.extension()
                .and_then(|s| s.to_str())
                .unwrap_or("unbekannt")
                .to_string(),
        ))
    }

    /// Ob das Format beim Lesen und Entpacken unterstützt wird.
    pub fn supports_reading(&self) -> bool {
        matches!(
            self,
            Self::Zip
                | Self::SevenZip
                | Self::Iso
                | Self::Tar
                | Self::TarGz
                | Self::TarBz2
                | Self::TarXz
                | Self::TarZstd
                | Self::TarLz4
                | Self::Cpio
                | Self::Cab
        )
    }

    /// Kompression der TAR-Variante, falls das Format ein TAR-Archiv ist.
    pub fn tar_compression(&self) -> Option<TarCompression> {
        match self {
            Self::Tar => Some(TarCompression::None),
            Self::TarGz => Some(TarCompression::Gzip),
            Self::TarBz2 => Some(TarCompression::Bzip2),
            Self::TarXz => Some(TarCompression::Xz),
            Self::TarZstd => Some(TarCompression::Zstd),
            Self::TarLz4 => Some(TarCompression::Lz4),
            Self::Zip | Self::SevenZip | Self::Iso | Self::Cpio | Self::Cab => None,
        }
    }
}

impl std::fmt::Display for ArchiveFormat {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Zip => formatter.write_str("ZIP"),
            Self::SevenZip => formatter.write_str("7Z"),
            Self::Iso => formatter.write_str("ISO"),
            Self::Tar => formatter.write_str("TAR"),
            Self::TarGz => formatter.write_str("TAR.GZ"),
            Self::TarBz2 => formatter.write_str("TAR.BZ2"),
            Self::TarXz => formatter.write_str("TAR.XZ"),
            Self::TarZstd => formatter.write_str("TAR.ZST"),
            Self::TarLz4 => formatter.write_str("TAR.LZ4"),
            Self::Cpio => formatter.write_str("CPIO"),
            Self::Cab => formatter.write_str("CAB"),
        }
    }
}
