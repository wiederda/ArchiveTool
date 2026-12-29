use super::*;
use std::collections::{HashMap, HashSet};

enum Edit<'a> {
    Add(&'a [PathBuf]),
    Remove(&'a [String]),
    Rename(&'a str, &'a str),
    Replace(&'a str, &'a Path),
}

#[derive(Default)]
struct Changes {
    skip: HashSet<String>,
    names: HashMap<String, String>,
    replacement: Option<(String, PathBuf)>,
    additions: Vec<PlannedEntry>,
    report: UpdateReport,
}

fn key(name: &str) -> String {
    normalize_name(name).trim_end_matches('/').to_owned()
}

fn changes(entries: &[ArchiveEntry], edit: &Edit<'_>) -> Result<Changes> {
    let mut result = Changes::default();
    match edit {
        Edit::Add(inputs) => {
            result.additions = plan_inputs(inputs)?;
            for entry in entries {
                let name = key(&entry.name);
                if result.additions.iter().any(|add| {
                    let target = key(&add.name);
                    name == target || (add.is_directory && name.starts_with(&format!("{target}/")))
                }) {
                    result.skip.insert(name);
                    result.report.replaced += 1;
                }
            }
            result.report.added = result.additions.len();
        }
        Edit::Remove(names) => {
            let selection = Selection::new(names);
            for entry in entries {
                if selection.matches(&entry.name) {
                    result.skip.insert(key(&entry.name));
                    result.report.removed += 1;
                }
            }
        }
        Edit::Rename(from, to) => {
            let target = key(to);
            safe_relative_path(&target)?;
            let plan = RenamePlan::new(from);
            if plan.from == target {
                return Ok(result);
            }
            if plan.is_inside(&target) {
                return Err(ArchiveError::UnsupportedOperation(
                    "Ein Verzeichnis kann nicht in sich selbst verschoben werden".into(),
                ));
            }
            for entry in entries.iter().filter(|entry| plan.matches(&entry.name)) {
                let renamed = plan.rename(&entry.name, &target);
                let candidate = key(&renamed);
                if entries
                    .iter()
                    .filter(|other| !plan.matches(&other.name))
                    .any(|other| {
                        let other = key(&other.name);
                        other == candidate || other.starts_with(&format!("{candidate}/"))
                    })
                {
                    return Err(ArchiveError::EntryExists((*to).to_owned()));
                }
                result.names.insert(key(&entry.name), renamed);
                result.report.renamed += 1;
            }
            if result.report.renamed == 0 {
                return Err(ArchiveError::EntryNotFound((*from).to_owned()));
            }
        }
        Edit::Replace(name, source) => {
            if !source.is_file() {
                return Err(ArchiveError::InvalidPath(source.to_path_buf()));
            }
            let target = key(name);
            safe_relative_path(&target)?;
            let entry = entries
                .iter()
                .find(|entry| key(&entry.name) == target)
                .ok_or_else(|| ArchiveError::EntryNotFound((*name).to_owned()))?;
            if entries
                .iter()
                .filter(|entry| key(&entry.name) == target)
                .count()
                != 1
            {
                return Err(ArchiveError::UnsupportedOperation(
                    "Mehrfach vorhandene Einträge können nicht einzeln ersetzt werden".into(),
                ));
            }
            if entry.is_directory {
                return Err(ArchiveError::UnsupportedOperation(
                    "Ordner können nicht als Datei ersetzt werden".into(),
                ));
            }
            result.replacement = Some((target, source.to_path_buf()));
            result.report.replaced = 1;
        }
    }
    Ok(result)
}

fn temporary_archive(target: &Path, suffix: &str) -> Result<tempfile::TempPath> {
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    Ok(tempfile::Builder::new()
        .prefix(".archive-")
        .suffix(suffix)
        .tempfile_in(parent)?
        .into_temp_path())
}

fn commit(temp: &Path, target: &Path) -> Result<()> {
    if target.exists() {
        replace_archive(temp, target)
    } else {
        Ok(fs::rename(temp, target)?)
    }
}

fn write_tar_stream<W: Write>(
    writer: W,
    fill: impl FnOnce(&mut tar::Builder<W>) -> Result<()>,
) -> Result<W> {
    let mut builder = tar::Builder::new(writer);
    fill(&mut builder)?;
    Ok(builder.into_inner()?)
}

fn write_tar(
    path: &Path,
    compression: TarCompression,
    fill: impl FnOnce(&mut tar::Builder<&mut dyn Write>) -> Result<()>,
) -> Result<()> {
    let file = File::create(path)?;
    macro_rules! write_and_finish {
        ($encoder:expr, $finish:expr) => {{
            let mut encoder = $encoder;
            write_tar_stream(&mut encoder as &mut dyn Write, fill)?;
            $finish(encoder)?;
        }};
    }
    match compression {
        TarCompression::None => {
            let mut file = file;
            write_tar_stream(&mut file as &mut dyn Write, fill)?;
            file.flush()?;
        }
        TarCompression::Gzip => write_and_finish!(
            flate2::write::GzEncoder::new(file, flate2::Compression::default()),
            |encoder: flate2::write::GzEncoder<File>| encoder.finish().map(|_| ())
        ),
        TarCompression::Bzip2 => write_and_finish!(
            bzip2::write::BzEncoder::new(file, bzip2::Compression::default()),
            |encoder: bzip2::write::BzEncoder<File>| encoder.finish().map(|_| ())
        ),
        TarCompression::Xz => write_and_finish!(
            lzma_rust2::XzWriter::new(file, lzma_rust2::XzOptions::with_preset(6))?,
            |encoder: lzma_rust2::XzWriter<File>| encoder.finish().map(|_| ())
        ),
        TarCompression::Zstd => write_and_finish!(
            zstd::stream::write::Encoder::new(file, 3)?,
            |encoder: zstd::stream::write::Encoder<'_, File>| encoder.finish().map(|_| ())
        ),
        TarCompression::Lz4 => write_and_finish!(
            lz4_flex::frame::FrameEncoder::new(file),
            |encoder: lz4_flex::frame::FrameEncoder<File>| encoder
                .finish()
                .map(|_| ())
                .map_err(std::io::Error::other)
        ),
    }
    Ok(())
}

fn tar_suffix(compression: TarCompression) -> &'static str {
    match compression {
        TarCompression::None => ".tar",
        TarCompression::Gzip => ".tar.gz",
        TarCompression::Bzip2 => ".tar.bz2",
        TarCompression::Xz => ".tar.xz",
        TarCompression::Zstd => ".tar.zst",
        TarCompression::Lz4 => ".tar.lz4",
    }
}

fn append_planned<W: Write>(builder: &mut tar::Builder<W>, entries: &[PlannedEntry]) -> Result<()> {
    for entry in entries {
        builder.append_path_with_name(&entry.path, &entry.name)?;
    }
    Ok(())
}

/// Erstellt ein TAR mit der gewählten Kompression.
pub fn create_tar(output: &Path, inputs: &[PathBuf], compression: TarCompression) -> Result<()> {
    let planned = plan_inputs(inputs)?;
    let temp = temporary_archive(output, tar_suffix(compression))?;
    write_tar(&temp, compression, |builder| {
        append_planned(builder, &planned)
    })?;
    verify_count(&temp, planned.len())?;
    commit(&temp, output)
}

fn verify_count(path: &Path, expected: usize) -> Result<()> {
    let report = test_archive(path)?;
    if !report.is_success() || report.processed != expected {
        return Err(ArchiveError::Verification(format!(
            "erwartet {expected} Einträge, geprüft {}",
            report.processed
        )));
    }
    Ok(())
}

fn update_tar(path: &Path, compression: TarCompression, changes: Changes) -> Result<UpdateReport> {
    let temp = temporary_archive(path, tar_suffix(compression))?;
    let mut expected = 0;
    write_tar(&temp, compression, |builder| {
        let mut archive = open_tar(path, compression)?;
        for item in archive.entries()? {
            let mut item = item?;
            let name = tar_entry_name(&item)?;
            let id = key(&name);
            if changes.skip.contains(&id) {
                continue;
            }
            let mut header = item.header().clone();
            if tar_root_directory(&name, header.entry_type().is_dir()) {
                builder.append(&header, &mut item)?;
                expected += 1;
                continue;
            }
            let output_name = changes.names.get(&id).map(String::as_str).unwrap_or(&name);
            if let Some((_, source)) = changes
                .replacement
                .as_ref()
                .filter(|(target, _)| *target == id)
            {
                if !header.entry_type().is_file() {
                    return Err(ArchiveError::UnsupportedOperation(
                        "Nur reguläre TAR-Dateien können ersetzt werden".into(),
                    ));
                }
                let file = File::open(source)?;
                header.set_size(file.metadata()?.len());
                builder.append_data(&mut header, output_name, file)?;
            } else {
                builder.append_data(&mut header, output_name, &mut item)?;
            }
            expected += 1;
        }
        append_planned(builder, &changes.additions)?;
        expected += changes.additions.len();
        Ok(())
    })?;
    verify_count(&temp, expected)?;
    commit(&temp, path)?;
    Ok(changes.report)
}

fn update_7z(path: &Path, changes: Changes) -> Result<UpdateReport> {
    let metadata = sevenz_open(path, "")?;
    if (0..metadata.files.len()).any(|index| metadata.is_file_encrypted(index))
        || metadata.files.iter().any(|entry| entry.is_anti_item)
    {
        return Err(ArchiveError::UnsupportedOperation(
            "Verschlüsselte 7z-Archive und Anti-Einträge können nicht bearbeitet werden".into(),
        ));
    }
    let mut replacement = changes
        .replacement
        .as_ref()
        .map(|(_, source)| File::open(source))
        .transpose()?;
    let temp = temporary_archive(path, ".7z")?;
    let mut writer = sevenz_rust2::ArchiveWriter::create(&temp)
        .map_err(|error| ArchiveError::SevenZip(error.to_string()))?;
    let mut reader = ArchiveReader::open(path, Password::empty())
        .map_err(|error| ArchiveError::SevenZip(error.to_string()))?;
    let mut expected = 0;
    reader
        .for_each_entries(|entry, data| {
            let id = key(&entry.name);
            if changes.skip.contains(&id) {
                return Ok(true);
            }
            let mut output = entry.clone();
            if let Some(name) = changes.names.get(&id) {
                output.name = name.trim_end_matches('/').to_owned();
            }
            if output.is_directory {
                writer.push_archive_entry::<&[u8]>(output, None)?;
            } else if changes
                .replacement
                .as_ref()
                .is_some_and(|(name, _)| *name == id)
            {
                writer.push_archive_entry(output, replacement.as_mut())?;
            } else {
                writer.push_archive_entry(output, Some(data))?;
            }
            expected += 1;
            Ok(true)
        })
        .map_err(|error| ArchiveError::SevenZip(error.to_string()))?;
    drop(reader);
    for entry in &changes.additions {
        let metadata = sevenz_rust2::ArchiveEntry::from_path(&entry.path, entry.name.clone());
        if entry.is_directory {
            writer
                .push_archive_entry::<&[u8]>(metadata, None)
                .map_err(|error| ArchiveError::SevenZip(error.to_string()))?;
        } else {
            writer
                .push_archive_entry(metadata, Some(File::open(&entry.path)?))
                .map_err(|error| ArchiveError::SevenZip(error.to_string()))?;
        }
        expected += 1;
    }
    writer
        .finish()
        .map_err(|error| ArchiveError::SevenZip(error.to_string()))?;
    verify_count(&temp, expected)?;
    commit(&temp, path)?;
    Ok(changes.report)
}

fn update(path: &Path, edit: Edit<'_>) -> Result<UpdateReport> {
    let format = ArchiveFormat::detect(path)?;
    if format != ArchiveFormat::SevenZip && format.tar_compression().is_none() {
        return Err(ArchiveError::UnsupportedOperation(format!(
            "Bearbeiten für {format} wird nicht unterstützt"
        )));
    }
    let changes = changes(&list_entries(path)?, &edit)?;
    if changes.report.added == 0
        && changes.report.removed == 0
        && changes.report.renamed == 0
        && changes.report.replaced == 0
    {
        return Ok(changes.report);
    }
    if format == ArchiveFormat::SevenZip {
        update_7z(path, changes)
    } else {
        update_tar(path, format.tar_compression().unwrap(), changes)
    }
}

pub fn add_to_archive(path: &Path, inputs: &[PathBuf]) -> Result<UpdateReport> {
    if ArchiveFormat::detect(path)? == ArchiveFormat::Zip {
        add_to_zip(path, inputs)
    } else {
        update(path, Edit::Add(inputs))
    }
}

pub fn remove_entries_from_archive(path: &Path, entries: &[String]) -> Result<UpdateReport> {
    if ArchiveFormat::detect(path)? == ArchiveFormat::Zip {
        remove_entries_from_zip(path, entries)
    } else {
        update(path, Edit::Remove(entries))
    }
}

pub fn rename_entry_in_archive(path: &Path, entry: &str, name: &str) -> Result<UpdateReport> {
    if ArchiveFormat::detect(path)? == ArchiveFormat::Zip {
        rename_entry_in_zip(path, entry, name)
    } else {
        update(path, Edit::Rename(entry, name))
    }
}

pub fn replace_entry_in_archive(path: &Path, entry: &str, source: &Path) -> Result<UpdateReport> {
    if ArchiveFormat::detect(path)? == ArchiveFormat::Zip {
        replace_entry_in_zip(path, entry, source)
    } else {
        update(path, Edit::Replace(entry, source))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tar_with_explicit_root_can_be_updated() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("root.tar");
        let mut builder = tar::Builder::new(File::create(&path).unwrap());
        let mut root = tar::Header::new_gnu();
        root.as_mut_bytes()[..2].copy_from_slice(b"./");
        root.set_entry_type(tar::EntryType::Directory);
        root.set_size(0);
        root.set_cksum();
        builder.append(&root, &[][..]).unwrap();
        let mut file = tar::Header::new_gnu();
        file.set_size(3);
        builder
            .append_data(&mut file, "./file.txt", &b"abc"[..])
            .unwrap();
        builder.finish().unwrap();
        drop(builder);

        assert_eq!(list_entries(&path).unwrap().len(), 1);
        rename_entry_in_archive(&path, "file.txt", "renamed.txt").unwrap();
        let output = temp.path().join("out");
        assert!(extract_all(&path, &output, None).unwrap().is_success());
        assert_eq!(fs::read(output.join("renamed.txt")).unwrap(), b"abc");
    }

    #[test]
    fn directory_updates_and_empty_archives() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path().join("docs");
        fs::create_dir(&directory).unwrap();
        fs::write(directory.join("note.txt"), "note").unwrap();
        for format in ["tar", "7z"] {
            let archive = temp.path().join(format!("test.{format}"));
            if format == "tar" {
                create_tar(
                    &archive,
                    std::slice::from_ref(&directory),
                    TarCompression::None,
                )
                .unwrap();
            } else {
                create_7z(&archive, std::slice::from_ref(&directory), None).unwrap();
            }
            rename_entry_in_archive(&archive, "docs", "notes").unwrap();
            let output = temp.path().join(format!("out-{format}"));
            assert!(extract_all(&archive, &output, None).unwrap().is_success());
            assert_eq!(fs::read(output.join("notes/note.txt")).unwrap(), b"note");
            remove_entries_from_archive(&archive, &["notes".into()]).unwrap();
            assert!(list_entries(&archive).unwrap().is_empty());
        }
    }

    #[test]
    fn tar_variants_and_7z_can_be_updated() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("hello.txt");
        fs::write(&source, "hello").unwrap();
        let extra = temp.path().join("extra.txt");
        fs::write(&extra, "extra").unwrap();
        let replacement = temp.path().join("replacement.txt");
        fs::write(&replacement, "updated").unwrap();

        for (name, compression) in [
            ("a.tar", TarCompression::None),
            ("a.tar.gz", TarCompression::Gzip),
            ("a.tar.bz2", TarCompression::Bzip2),
            ("a.tar.xz", TarCompression::Xz),
            ("a.tar.zst", TarCompression::Zstd),
            ("a.tar.lz4", TarCompression::Lz4),
        ] {
            let archive = temp.path().join(name);
            create_tar(&archive, std::slice::from_ref(&source), compression).unwrap();
            exercise(&archive, &extra, &replacement);
        }
        let archive = temp.path().join("a.7z");
        create_7z(&archive, std::slice::from_ref(&source), None).unwrap();
        exercise(&archive, &extra, &replacement);
    }

    fn exercise(archive: &Path, extra: &Path, replacement: &Path) {
        assert_eq!(
            add_to_archive(archive, &[extra.to_owned()]).unwrap().added,
            1
        );
        assert_eq!(
            rename_entry_in_archive(archive, "hello.txt", "renamed.txt")
                .unwrap()
                .renamed,
            1
        );
        assert_eq!(
            replace_entry_in_archive(archive, "renamed.txt", replacement)
                .unwrap()
                .replaced,
            1
        );
        assert_eq!(
            remove_entries_from_archive(archive, &["extra.txt".into()])
                .unwrap()
                .removed,
            1
        );
        let temp = tempfile::tempdir().unwrap();
        let report = extract_all(archive, temp.path(), None).unwrap();
        assert!(report.is_success(), "{:?}", report.failures);
        assert_eq!(
            fs::read_to_string(temp.path().join("renamed.txt")).unwrap(),
            "updated"
        );
        assert!(!temp.path().join("extra.txt").exists());
    }
}
