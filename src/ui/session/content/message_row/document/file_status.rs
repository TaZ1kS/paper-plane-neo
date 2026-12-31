use tdlib::types::File;
use FileStatus::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum FileStatus {
    Downloading(f64),
    Uploading(f64),
    CanBeDownloaded,
    Downloaded,
}

impl From<&File> for FileStatus {
    fn from(file: &File) -> Self {
        let local = &file.local;
        let remote = &file.remote;

        let size = file.size.max(file.expected_size).max(1) as f64;

        if local.is_downloading_active {
            let progress = (local.downloaded_size as f64 / size).clamp(0.0, 1.0);
            Downloading(progress)
        } else if remote.is_uploading_active {
            let progress = (remote.uploaded_size as f64 / size).clamp(0.0, 1.0);
            Uploading(progress)
        } else if crate::utils::is_valid_local_file(file) {
            Downloaded
        } else if local.can_be_downloaded {
            CanBeDownloaded
        } else {
            CanBeDownloaded
        }
    }
}
