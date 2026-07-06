use std::{
    fs,
    io::{Cursor, Read},
    path::{Component, Path, PathBuf},
};

use anyhow::{anyhow, Context, Result};
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use tar::{Archive, EntryType};

use crate::config::Config;

const RFS_SOURCE_PREFIX: &str = "rfs://sources/";

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

pub fn source_artifact_uri(source_sha256: &str) -> String {
    format!("{RFS_SOURCE_PREFIX}{source_sha256}")
}

pub fn source_artifact_path(config: &Config, source_sha256: &str) -> Result<PathBuf> {
    validate_sha256(source_sha256)?;
    Ok(PathBuf::from(&config.source_artifact_dir).join(format!("{source_sha256}.tar.gz")))
}

pub fn store_source_artifact(config: &Config, bytes: &[u8]) -> Result<(String, String, u64)> {
    validate_tarball(config, bytes)?;
    let source_sha256 = sha256_hex(bytes);
    let path = source_artifact_path(config, &source_sha256)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| {
            format!("failed to create source artifact dir {}", parent.display())
        })?;
    }
    fs::write(&path, bytes)
        .with_context(|| format!("failed to write source artifact {}", path.display()))?;

    Ok((
        source_sha256.clone(),
        source_artifact_uri(&source_sha256),
        bytes.len() as u64,
    ))
}

pub fn read_rfs_source_artifact(
    config: &Config,
    uri: &str,
    expected_sha256: &str,
) -> Result<Vec<u8>> {
    let source_sha256 = uri
        .strip_prefix(RFS_SOURCE_PREFIX)
        .ok_or_else(|| anyhow!("unsupported rfs source uri: {uri}"))?;
    validate_sha256(source_sha256)?;
    validate_sha256(expected_sha256)?;
    if source_sha256 != expected_sha256 {
        return Err(anyhow!(
            "rfs source uri hash mismatch: uri has {source_sha256}, expected {expected_sha256}"
        ));
    }

    let path = source_artifact_path(config, source_sha256)?;
    let bytes = fs::read(&path)
        .with_context(|| format!("failed to read source artifact {}", path.display()))?;
    let actual = sha256_hex(&bytes);
    if actual != expected_sha256 {
        return Err(anyhow!(
            "stored source artifact sha256 mismatch: expected {expected_sha256}, got {actual}"
        ));
    }

    Ok(bytes)
}

pub fn is_rfs_source_uri(uri: &str) -> bool {
    uri.starts_with(RFS_SOURCE_PREFIX)
}

pub fn validate_tarball(config: &Config, archive_bytes: &[u8]) -> Result<()> {
    inspect_archive(config, archive_bytes, None)
}

pub fn unpack_tarball(config: &Config, archive_bytes: &[u8], root: &Path) -> Result<()> {
    inspect_archive(config, archive_bytes, Some(root))
}

fn inspect_archive(
    config: &Config,
    archive_bytes: &[u8],
    unpack_root: Option<&Path>,
) -> Result<()> {
    let gzip_result = inspect_archive_reader(
        config,
        Archive::new(GzDecoder::new(Cursor::new(archive_bytes))),
        unpack_root,
    );
    match gzip_result {
        Ok(()) => Ok(()),
        Err(gzip_error) => inspect_archive_reader(
            config,
            Archive::new(Cursor::new(archive_bytes)),
            unpack_root,
        )
        .with_context(|| {
            format!("failed to read archive as gzip or plain tar; gzip error: {gzip_error}")
        }),
    }
}

fn inspect_archive_reader<R: Read>(
    config: &Config,
    mut archive: Archive<R>,
    unpack_root: Option<&Path>,
) -> Result<()> {
    let mut entries_seen = 0usize;
    let mut unpacked_bytes = 0u64;

    for entry in archive.entries().context("failed to read tar entries")? {
        let mut entry = entry.context("failed to read tar entry")?;
        entries_seen += 1;
        if entries_seen > config.max_tarball_entries {
            return Err(anyhow!(
                "tarball has too many entries: limit is {}",
                config.max_tarball_entries
            ));
        }

        let path = entry
            .path()
            .context("failed to read tar entry path")?
            .into_owned();
        validate_archive_path(&path)?;

        let entry_type = entry.header().entry_type();
        if entry_type.is_symlink() || entry_type.is_hard_link() {
            return Err(anyhow!("tarball must not contain symlinks or hard links"));
        }
        if !is_supported_entry_type(entry_type) {
            return Err(anyhow!("tarball contains unsupported entry type"));
        }

        let size = entry.header().size().unwrap_or(0);
        unpacked_bytes = unpacked_bytes.saturating_add(size);
        if unpacked_bytes > config.max_tarball_unpacked_bytes {
            return Err(anyhow!(
                "tarball unpacked size exceeds {} bytes",
                config.max_tarball_unpacked_bytes
            ));
        }

        if let Some(root) = unpack_root {
            let unpacked = entry
                .unpack_in(root)
                .with_context(|| format!("failed to unpack {}", path.display()))?;
            if !unpacked {
                return Err(anyhow!(
                    "tarball entry escaped target directory: {}",
                    path.display()
                ));
            }
        }
    }

    Ok(())
}

fn is_supported_entry_type(entry_type: EntryType) -> bool {
    entry_type.is_file() || entry_type.is_dir()
}

fn validate_archive_path(path: &Path) -> Result<()> {
    if path.as_os_str().is_empty()
        || path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(anyhow!(
            "tarball contains an unsafe path: {}",
            path.display()
        ));
    }

    Ok(())
}

fn validate_sha256(value: &str) -> Result<()> {
    if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(anyhow!("expected 64-character sha256 hex, got {value:?}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::GzEncoder, Compression};
    use tempfile::TempDir;

    fn test_config(source_artifact_dir: String) -> Config {
        Config {
            bind_addr: "127.0.0.1:0".parse().expect("bind addr"),
            database_url: None,
            redis_url: None,
            object_store_bucket: None,
            public_base_url: None,
            local_verifier_id: "test-verifier".to_owned(),
            require_trusted_build_image: false,
            require_digest_pinned_build_image: true,
            trusted_build_images: Vec::new(),
            default_build_image: "registry.example.com/stellar-cli@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
            default_build_command: "stellar contract build --locked".to_owned(),
            build_timeout_secs: 30,
            build_cpus: "1".to_owned(),
            build_memory: "512m".to_owned(),
            build_disable_network: true,
            soroban_rpc_url_testnet: "http://127.0.0.1:0".to_owned(),
            soroban_rpc_url_mainnet: None,
            private_source_dir: None,
            source_artifact_dir,
            max_source_upload_bytes: 50 * 1024 * 1024,
            max_tarball_entries: 20_000,
            max_tarball_unpacked_bytes: 250 * 1024 * 1024,
            ipfs_gateway_url: "https://ipfs.io/ipfs/".to_owned(),
            allow_unsigned_verifier_results: true,
            write_api_key: None,
            write_rate_limit_per_minute: 120,
        }
    }

    #[test]
    fn stores_and_reads_content_addressed_tarball() {
        let dir = TempDir::new().expect("tempdir");
        let config = test_config(dir.path().display().to_string());
        let tarball = valid_tarball();

        let (source_sha256, source_uri, size_bytes) =
            store_source_artifact(&config, &tarball).expect("store source artifact");
        let restored =
            read_rfs_source_artifact(&config, &source_uri, &source_sha256).expect("read source");

        assert_eq!(source_uri, source_artifact_uri(&source_sha256));
        assert_eq!(size_bytes, tarball.len() as u64);
        assert_eq!(restored, tarball);
    }

    #[test]
    fn rejects_path_traversal_entries() {
        let dir = TempDir::new().expect("tempdir");
        let config = test_config(dir.path().display().to_string());
        let tarball = raw_tarball_with_file("../evil.txt", b"evil");

        let error = validate_tarball(&config, &tarball).expect_err("unsafe path");
        let error_text = format!("{error:?}");

        assert!(error_text.contains("unsafe path"), "{error_text}");
    }

    #[test]
    fn rejects_symlink_entries() {
        let dir = TempDir::new().expect("tempdir");
        let config = test_config(dir.path().display().to_string());
        let tarball = tarball_with_symlink();

        let error = validate_tarball(&config, &tarball).expect_err("symlink");

        assert!(error.to_string().contains("symlinks"));
    }

    fn valid_tarball() -> Vec<u8> {
        tarball_with_file(
            "source/Cargo.toml",
            b"[package]\nname='fixture'\nversion='0.1.0'\n",
        )
    }

    fn tarball_with_file(path: &str, contents: &[u8]) -> Vec<u8> {
        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        {
            let mut builder = tar::Builder::new(&mut gz);
            let mut header = tar::Header::new_gnu();
            header.set_size(contents.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            builder
                .append_data(&mut header, path, contents)
                .expect("append file");
            builder.finish().expect("finish tar");
        }
        gz.finish().expect("finish gzip")
    }

    fn tarball_with_symlink() -> Vec<u8> {
        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        {
            let mut builder = tar::Builder::new(&mut gz);
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(tar::EntryType::Symlink);
            header.set_size(0);
            header.set_mode(0o777);
            header.set_link_name("Cargo.toml").expect("link name");
            header.set_cksum();
            builder
                .append_data(&mut header, "source/link", std::io::empty())
                .expect("append symlink");
            builder.finish().expect("finish tar");
        }
        gz.finish().expect("finish gzip")
    }

    fn raw_tarball_with_file(path: &str, contents: &[u8]) -> Vec<u8> {
        let mut tarball = Vec::new();
        let mut header = [0u8; 512];
        copy_bytes(&mut header[0..100], path.as_bytes());
        write_octal(&mut header[100..108], 0o644);
        write_octal(&mut header[108..116], 0);
        write_octal(&mut header[116..124], 0);
        write_octal(&mut header[124..136], contents.len() as u64);
        write_octal(&mut header[136..148], 0);
        header[148..156].fill(b' ');
        header[156] = b'0';
        copy_bytes(&mut header[257..263], b"ustar\0");
        copy_bytes(&mut header[263..265], b"00");
        let checksum: u32 = header.iter().map(|byte| *byte as u32).sum();
        write_checksum(&mut header[148..156], checksum);

        tarball.extend_from_slice(&header);
        tarball.extend_from_slice(contents);
        let padding = (512 - contents.len() % 512) % 512;
        tarball.resize(tarball.len() + padding, 0);
        tarball.extend_from_slice(&[0u8; 1024]);
        tarball
    }

    fn copy_bytes(destination: &mut [u8], source: &[u8]) {
        let len = source.len().min(destination.len());
        destination[..len].copy_from_slice(&source[..len]);
    }

    fn write_octal(destination: &mut [u8], value: u64) {
        let text = format!("{value:0width$o}\0", width = destination.len() - 1);
        copy_bytes(destination, text.as_bytes());
    }

    fn write_checksum(destination: &mut [u8], value: u32) {
        let text = format!("{value:06o}\0 ");
        copy_bytes(destination, text.as_bytes());
    }
}
