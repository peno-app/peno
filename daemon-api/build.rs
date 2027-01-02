use std::fs;
use std::path::{Path, PathBuf};

const FNV_OFFSET: u64 = 0xcbf29ce484222325;
const FNV_PRIME: u64 = 0x100000001b3;

fn hash_bytes(hash: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *hash ^= u64::from(*byte);
        *hash = hash.wrapping_mul(FNV_PRIME);
    }
}

fn collect_files(path: &Path, root: &Path, files: &mut Vec<(String, PathBuf)>) {
    let Ok(metadata) = fs::metadata(path) else {
        return;
    };
    if metadata.is_file() {
        let relative = path
            .strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        files.push((relative, path.to_path_buf()));
        return;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        collect_files(&entry.path(), root, files);
    }
}

fn main() {
    let manifest_dir = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let root = manifest_dir
        .parent()
        .expect("daemon-api crate lives under the repository root")
        .to_path_buf();
    // Keep this input list identical to daemon/build.rs so both crates compile
    // the same PENO_DAEMON_BUILD_ID fingerprint.
    let inputs = [
        "daemon/src",
        "daemon/build.rs",
        "daemon/Cargo.toml",
        "daemon-api/src",
        "daemon-api/build.rs",
        "daemon-api/Cargo.toml",
        "protocol/rust/src",
        "protocol/rust/Cargo.toml",
        "apps/peno-link/src",
        "apps/peno-link/Cargo.toml",
        "apps/peno-chat-presentation/src",
        "apps/peno-chat-presentation/Cargo.toml",
    ];
    let mut files = Vec::new();
    for input in inputs {
        let path = root.join(input);
        println!("cargo:rerun-if-changed={}", path.display());
        collect_files(&path, &root, &mut files);
    }
    println!(
        "cargo:rerun-if-changed={}",
        manifest_dir.join("build.rs").display()
    );
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hash = FNV_OFFSET;
    for (relative, path) in files {
        hash_bytes(&mut hash, relative.as_bytes());
        hash_bytes(&mut hash, &[0]);
        if let Ok(bytes) = fs::read(&path) {
            hash_bytes(&mut hash, &bytes);
        }
        hash_bytes(&mut hash, &[0xff]);
    }
    println!("cargo:rustc-env=PENO_DAEMON_BUILD_ID={hash:016x}");
}
