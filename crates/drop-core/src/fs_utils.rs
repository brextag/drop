use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

use uuid::Uuid;
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::protocol::{DropError, DropResult, FileManifestItem};

const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

#[derive(Debug, Clone)]
pub struct StagedFile {
    pub id: String,
    pub rel_path: String,
    pub abs_path: PathBuf,
    pub name: String,
    pub size: u64,
    pub mime_type: String,
}

fn sanitize_component(raw: &str) -> DropResult<String> {
    if raw.is_empty() || raw == "." || raw == ".." {
        return Err(DropError::InvalidPath(format!(
            "Illegal path segment: '{raw}'"
        )));
    }
    if raw.contains('\0') {
        return Err(DropError::InvalidPath("Path contains null byte".into()));
    }

    let mut cleaned: String = raw
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            _ => c,
        })
        .collect();

    // Trim trailing dots and spaces (invalid on Windows filesystems)
    while cleaned.ends_with('.') || cleaned.ends_with(' ') {
        cleaned.pop();
    }

    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        return Err(DropError::InvalidPath(format!(
            "Sanitized path segment became empty for '{raw}'"
        )));
    }

    // Avoid Windows reserved device names (e.g., CON, NUL.txt)
    let stem = cleaned
        .split('.')
        .next()
        .unwrap_or(&cleaned)
        .to_ascii_uppercase();
    if WINDOWS_RESERVED_NAMES.contains(&stem.as_str()) {
        cleaned = format!("_{cleaned}");
    }

    Ok(cleaned)
}

/// Validates and sanitizes a relative path sent over the network.
/// Rejects absolute paths, drive prefixes, UNC paths, null bytes, and `..` traversal.
pub fn sanitize_rel_path(rel_path: &str) -> DropResult<PathBuf> {
    if rel_path.trim().is_empty() {
        return Err(DropError::InvalidPath("Empty relative path".into()));
    }
    if rel_path.contains('\0') {
        return Err(DropError::InvalidPath("Path contains null byte".into()));
    }

    // Reject absolute POSIX, backslash-rooted, UNC, or Windows drive-letter paths
    if rel_path.starts_with('/') || rel_path.starts_with('\\') {
        return Err(DropError::InvalidPath(format!(
            "Absolute path rejected: '{rel_path}'"
        )));
    }
    let bytes = rel_path.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(DropError::InvalidPath(format!(
            "Drive-prefixed path rejected: '{rel_path}'"
        )));
    }

    // Normalize separators to forward slashes so Windows/macOS/Linux behave identically
    let normalized = rel_path.replace('\\', "/");
    let mut result = PathBuf::new();

    for segment in normalized.split('/') {
        if segment.is_empty() {
            continue;
        }
        if segment == ".." {
            return Err(DropError::InvalidPath(format!(
                "Path traversal rejected: '{rel_path}'"
            )));
        }
        if segment == "." {
            continue;
        }
        let safe_seg = sanitize_component(segment)?;
        result.push(safe_seg);
    }

    // Double check with std::path::Component
    if result.as_os_str().is_empty() {
        return Err(DropError::InvalidPath(format!(
            "No valid path components in '{rel_path}'"
        )));
    }
    for comp in result.components() {
        if !matches!(comp, Component::Normal(_)) {
            return Err(DropError::InvalidPath(format!(
                "Unsafe path component in '{rel_path}'"
            )));
        }
    }

    Ok(result)
}

/// Resolves a sanitized relative path strictly inside `base_dir`, rejecting symlink/traversal escapes.
pub fn resolve_inside_dir(base_dir: &Path, rel_path: &str) -> DropResult<PathBuf> {
    let safe_rel = sanitize_rel_path(rel_path)?;
    let joined = base_dir.join(&safe_rel);
    if !joined.starts_with(base_dir) {
        return Err(DropError::InvalidPath(format!(
            "Resolved path escaped download directory: '{rel_path}'"
        )));
    }
    Ok(joined)
}

/// Deduplicates a target file path by appending " (1)", " (2)", etc. if it already exists.
pub fn deduplicate_path(dest: &Path) -> PathBuf {
    if !dest.exists() {
        return dest.to_path_buf();
    }

    let parent = dest.parent().unwrap_or_else(|| Path::new("."));
    let stem = dest
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("file")
        .to_string();
    let ext = dest.extension().and_then(|e| e.to_str()).unwrap_or("");

    for counter in 1..10_000 {
        let candidate_name = if ext.is_empty() {
            format!("{stem} ({counter})")
        } else {
            format!("{stem} ({counter}).{ext}")
        };
        let candidate = parent.join(candidate_name);
        if !candidate.exists() {
            return candidate;
        }
    }

    parent.join(format!(
        "{}-{}",
        Uuid::new_v4(),
        dest.file_name().and_then(|n| n.to_str()).unwrap_or("file")
    ))
}

/// Recursively collects files and folders into a manifest preserving folder names and nested trees.
pub fn collect_paths_manifest(
    paths: &[PathBuf],
) -> DropResult<(Vec<StagedFile>, Vec<FileManifestItem>, u64, bool)> {
    let mut staged = Vec::new();
    let mut manifest = Vec::new();
    let mut seen_rel_paths = HashSet::new();
    let mut total_size: u64 = 0;
    let mut has_folders = false;

    for raw_path in paths {
        if !raw_path.exists() {
            return Err(DropError::InvalidPath(format!(
                "Path does not exist: {}",
                raw_path.display()
            )));
        }

        let meta = fs::metadata(raw_path)?;
        if meta.is_file() {
            let file_name = raw_path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| DropError::InvalidPath("Invalid file name".into()))?
                .to_string();

            let mut rel_path = file_name.clone();
            if seen_rel_paths.contains(&rel_path) {
                let path_obj = Path::new(&file_name);
                let stem = path_obj
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("file");
                let ext = path_obj.extension().and_then(|e| e.to_str()).unwrap_or("");
                let mut i = 1;
                loop {
                    let candidate = if ext.is_empty() {
                        format!("{stem} ({i})")
                    } else {
                        format!("{stem} ({i}).{ext}")
                    };
                    if !seen_rel_paths.contains(&candidate) {
                        rel_path = candidate;
                        break;
                    }
                    i += 1;
                }
            }
            seen_rel_paths.insert(rel_path.clone());

            let size = meta.len();
            let mime_type = mime_guess::from_path(raw_path)
                .first_or_octet_stream()
                .essence_str()
                .to_string();
            let id = Uuid::new_v4().to_string();

            total_size = total_size.saturating_add(size);
            manifest.push(FileManifestItem {
                id: id.clone(),
                rel_path: rel_path.clone(),
                name: file_name.clone(),
                size,
                mime_type: mime_type.clone(),
                sha256: None,
            });
            staged.push(StagedFile {
                id,
                rel_path,
                abs_path: raw_path.clone(),
                name: file_name,
                size,
                mime_type,
            });
        } else if meta.is_dir() {
            has_folders = true;
            let root_name = raw_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("folder")
                .to_string();

            for entry in WalkDir::new(raw_path).follow_links(false) {
                let entry = entry.map_err(|e| DropError::Io(io::Error::other(e.to_string())))?;
                if !entry.file_type().is_file() {
                    continue;
                }
                let entry_path = entry.path();
                let relative = entry_path
                    .strip_prefix(raw_path)
                    .map_err(|e| DropError::InvalidPath(e.to_string()))?;

                let mut rel_parts = vec![root_name.clone()];
                for comp in relative.components() {
                    if let Component::Normal(os) = comp {
                        rel_parts.push(os.to_string_lossy().to_string());
                    }
                }
                let rel_path = rel_parts.join("/");
                if !seen_rel_paths.insert(rel_path.clone()) {
                    continue;
                }

                let file_name = entry_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("file")
                    .to_string();
                let size = entry
                    .metadata()
                    .map_err(|e| DropError::Io(io::Error::other(e.to_string())))?
                    .len();
                let mime_type = mime_guess::from_path(entry_path)
                    .first_or_octet_stream()
                    .essence_str()
                    .to_string();
                let id = Uuid::new_v4().to_string();

                total_size = total_size.saturating_add(size);
                manifest.push(FileManifestItem {
                    id: id.clone(),
                    rel_path: rel_path.clone(),
                    name: file_name.clone(),
                    size,
                    mime_type: mime_type.clone(),
                    sha256: None,
                });
                staged.push(StagedFile {
                    id,
                    rel_path,
                    abs_path: entry_path.to_path_buf(),
                    name: file_name,
                    size,
                    mime_type,
                });
            }
        }
    }

    if staged.is_empty() {
        return Err(DropError::InvalidPath(
            "No files found in the selected items".into(),
        ));
    }

    Ok((staged, manifest, total_size, has_folders))
}

fn should_store_uncompressed(mime_type: &str, name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    mime_type.starts_with("image/")
        || mime_type.starts_with("video/")
        || mime_type.starts_with("audio/")
        || lower.ends_with(".zip")
        || lower.ends_with(".gz")
        || lower.ends_with(".7z")
        || lower.ends_with(".rar")
        || lower.ends_with(".pdf")
}

/// Builds a ZIP archive of staged files, preserving POSIX relative paths.
/// Already-compressed media files use `Stored` for maximum LAN throughput.
pub fn build_zip_archive(files: &[StagedFile], dest_zip: &Path) -> DropResult<u64> {
    if let Some(parent) = dest_zip.parent() {
        fs::create_dir_all(parent)?;
    }
    let out_file = File::create(dest_zip)?;
    let mut writer = ZipWriter::new(out_file);
    let mut buf = vec![0u8; 64 * 1024];

    for file in files {
        let method = if should_store_uncompressed(&file.mime_type, &file.name) {
            CompressionMethod::Stored
        } else {
            CompressionMethod::Deflated
        };
        let options = SimpleFileOptions::default().compression_method(method);
        let safe_name = file.rel_path.replace('\\', "/");
        writer
            .start_file(&safe_name, options)
            .map_err(|e| DropError::Zip(e.to_string()))?;

        let mut src = File::open(&file.abs_path)?;
        loop {
            let n = src.read(&mut buf)?;
            if n == 0 {
                break;
            }
            writer.write_all(&buf[..n])?;
        }
    }

    let finished = writer.finish().map_err(|e| DropError::Zip(e.to_string()))?;
    drop(finished);
    Ok(fs::metadata(dest_zip)?.len())
}

/// Inspects paths quickly for UI staging previews (file count, total bytes, whether folders exist).
pub fn inspect_path_summary(path: &Path) -> DropResult<(String, bool, usize, u64)> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string());
    let meta = fs::metadata(path)?;
    if meta.is_file() {
        return Ok((name, false, 1, meta.len()));
    }
    let mut count = 0usize;
    let mut size = 0u64;
    for entry in WalkDir::new(path).follow_links(false).into_iter().flatten() {
        if entry.file_type().is_file() {
            count += 1;
            if let Ok(m) = entry.metadata() {
                size = size.saturating_add(m.len());
            }
        }
    }
    Ok((name, true, count, size))
}
