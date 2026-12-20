use super::*;
use iso9660::{DirectoryEntry, ISO9660, ISODirectory};

fn visit(
    path: &Path,
    mut callback: impl FnMut(&str, bool, u64, Option<&mut dyn Read>) -> Result<()>,
) -> Result<()> {
    let image = ISO9660::new(File::open(path)?)?;
    let mut directories: Vec<(String, ISODirectory<File>)> =
        vec![(String::new(), image.root.clone())];
    let mut visited = HashSet::new();
    while let Some((prefix, directory)) = directories.pop() {
        for entry in directory.contents() {
            let entry = entry?;
            let identifier = entry.identifier();
            if identifier.is_empty()
                || identifier == "\0"
                || identifier == "\u{1}"
                || identifier == "."
                || identifier == ".."
            {
                continue;
            }
            let name = if prefix.is_empty() {
                identifier.to_owned()
            } else {
                format!("{prefix}/{identifier}")
            };
            match entry {
                DirectoryEntry::Directory(dir) => {
                    let extent = dir
                        .contents()
                        .next()
                        .transpose()?
                        .map(|entry| entry.header().extent_loc);
                    if let Some(extent) = extent {
                        if !visited.insert(extent) {
                            continue;
                        }
                    }
                    callback(&format!("{name}/"), true, 0, None)?;
                    directories.push((name, dir));
                }
                DirectoryEntry::File(file) => {
                    let mut reader = file.read();
                    callback(&name, false, u64::from(file.size()), Some(&mut reader))?;
                }
            }
        }
    }
    Ok(())
}

pub(super) fn list(path: &Path) -> Result<Vec<ArchiveEntry>> {
    let mut entries = Vec::new();
    visit(path, |name, is_directory, size, _| {
        entries.push(ArchiveEntry {
            name: name.to_owned(),
            size,
            compressed_size: None,
            is_directory,
        });
        Ok(())
    })?;
    Ok(entries)
}

pub(super) fn extract(
    path: &Path,
    destination: &Path,
    wanted: impl Fn(&str) -> bool,
) -> Result<OperationReport> {
    let mut report = OperationReport::default();
    visit(path, |name, directory, _, reader| {
        if !wanted(name) {
            return Ok(());
        }
        let result = (|| -> Result<()> {
            let target = destination.join(safe_relative_path(name)?);
            if directory {
                fs::create_dir_all(target)?;
            } else if let Some(reader) = reader {
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                std::io::copy(reader, &mut File::create(target)?)?;
            }
            Ok(())
        })();
        match result {
            Ok(()) => report.processed += 1,
            Err(error) => report.failures.push(EntryFailure {
                name: name.to_owned(),
                message: error.to_string(),
            }),
        }
        Ok(())
    })?;
    Ok(report)
}

pub(super) fn test(path: &Path) -> Result<OperationReport> {
    let mut report = OperationReport::default();
    visit(path, |_, _, _, reader| {
        if let Some(reader) = reader {
            std::io::copy(reader, &mut std::io::sink())?;
        }
        report.processed += 1;
        Ok(())
    })?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(extent: u32, size: u32, directory: bool, name: &[u8]) -> Vec<u8> {
        let length = 33 + name.len() + usize::from(name.len() % 2 == 0);
        let mut record = vec![0; length];
        record[0] = length as u8;
        record[2..6].copy_from_slice(&extent.to_le_bytes());
        record[6..10].copy_from_slice(&extent.to_be_bytes());
        record[10..14].copy_from_slice(&size.to_le_bytes());
        record[14..18].copy_from_slice(&size.to_be_bytes());
        record[18..25].copy_from_slice(&[126, 1, 1, 0, 0, 0, 0]);
        record[25] = if directory { 2 } else { 0 };
        record[28..32].copy_from_slice(&[1, 0, 0, 1]);
        record[32] = name.len() as u8;
        record[33..33 + name.len()].copy_from_slice(name);
        record
    }

    #[test]
    fn lists_and_extracts_iso9660() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("test.iso");
        let mut image = vec![0; 22 * 2048];
        let primary = &mut image[16 * 2048..17 * 2048];
        primary[..7].copy_from_slice(b"\x01CD001\x01");
        primary[128..132].copy_from_slice(&[0, 8, 8, 0]);
        primary[156..190].copy_from_slice(&record(20, 2048, true, &[0]));
        for start in [813, 830, 847, 864] {
            primary[start..start + 16].copy_from_slice(b"2026010100000000");
        }
        let terminator = &mut image[17 * 2048..];
        terminator[..7].copy_from_slice(b"\xffCD001\x01");
        let mut directory = Vec::new();
        directory.extend(record(20, 2048, true, &[0]));
        directory.extend(record(20, 2048, true, &[1]));
        directory.extend(record(21, 5, false, b"HELLO.TXT;1"));
        image[20 * 2048..20 * 2048 + directory.len()].copy_from_slice(&directory);
        image[21 * 2048..21 * 2048 + 5].copy_from_slice(b"hello");
        fs::write(&path, image).unwrap();

        assert_eq!(ArchiveFormat::detect(&path).unwrap(), ArchiveFormat::Iso);
        let entries = list(&path).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "HELLO.TXT");
        let output = temp.path().join("out");
        assert!(extract(&path, &output, |_| true).unwrap().is_success());
        assert_eq!(fs::read(output.join("HELLO.TXT")).unwrap(), b"hello");
        assert_eq!(test(&path).unwrap().processed, 1);
    }
}
