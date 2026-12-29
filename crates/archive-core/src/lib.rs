mod archive;
mod entry;
mod error;
mod format;

pub use archive::{
    EntryFailure, OperationReport, UpdateReport, add_to_archive, add_to_zip, create_7z, create_tar,
    create_zip, extract_all, extract_entry, extract_entry_with_password, extract_selection,
    list_entries, list_entries_with_password, remove_entries_from_archive, remove_entries_from_zip,
    rename_entry_in_archive, rename_entry_in_zip, replace_entry_in_archive, replace_entry_in_zip,
    test_archive, test_archive_with_password,
};
pub use entry::ArchiveEntry;
pub use error::{ArchiveError, Result};
pub use format::{ArchiveFormat, TarCompression};
