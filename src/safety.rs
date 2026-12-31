use crate::config::SafetyConfig;
use std::path::Path;
use unicode_normalization::UnicodeNormalization;

pub const EXCLUDED_DIR_NAMES: &[&str] = &[
    "node_modules",
    ".venv",
    "venv",
    "env",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".tox",
    ".nox",
    ".gradle",
    ".cargo",
    ".rustup",
    ".npm",
    ".pnpm-store",
    ".yarn",
    ".next",
    ".nuxt",
    ".svelte-kit",
    ".terraform",
    ".git",
    ".svn",
    ".hg",
    ".ssh",
    ".aws",
    ".gnupg",
    ".kube",
    "$recycle.bin",
    "system volume information",
    ".trash",
    ".trashes",
    ".spotlight-v100",
    ".fseventsd",
    "docker_volumes",
    "docker-volumes",
    ".tidy_ai",
    "target",
];

pub const PROTECTED_BUNDLE_SUFFIXES: &[&str] = &[
    ".app",
    ".pkg",
    ".framework",
    ".bundle",
    ".kext",
    ".xcodeproj",
    ".xcworkspace",
    ".photoslibrary",
];

pub const SYSTEM_ROOT_PREFIXES: &[&str] = &[
    "/system",
    "/library",
    "/applications",
    "/private/var/db",
    "/private/var/root",
    "/private/var/vm",
    "/private/var/run",
    "/private/var/log",
    "/private/etc",
    "/proc",
    "/sys",
    "/dev",
    "/etc",
    "/usr",
    "/bin",
    "/sbin",
    "/boot",
    "/lib",
    "/lib64",
    "/var/lib/docker",
    "/var/run",
    "/root",
    "/run",
];

pub const SYNC_FOLDER_MARKERS: &[&str] = &[
    "onedrive",
    "google drive",
    "googledrive",
    "dropbox",
    "icloud drive",
    "mobile documents",
    "cloudstorage",
    "box sync",
];

pub const SENSITIVE_FILENAMES: &[&str] = &[
    ".env",
    ".env.local",
    ".env.production",
    ".env.development",
    ".env.staging",
    "id_rsa",
    "id_ed25519",
    "id_ecdsa",
    "id_dsa",
    "authorized_keys",
    "known_hosts",
    "credentials",
    "credentials.json",
    "secrets.json",
    "secrets.yaml",
    "secrets.yml",
    ".npmrc",
    ".pypirc",
    ".netrc",
    ".pgpass",
    "kubeconfig",
    "terraform.tfstate",
    "terraform.tfstate.backup",
    "token.json",
];

pub const SENSITIVE_EXTENSIONS: &[&str] = &[
    ".pem", ".key", ".p12", ".pfx", ".jks", ".keystore", ".crt", ".cer", ".der", ".kdbx",
    ".ovpn", ".ppk", ".gpg", ".tfvars", ".tfstate",
];

pub const SAFE_ML_TOKENIZER_FILES: &[&str] = &[
    "tokenizer.json",
    "tokenizer_config.json",
    "special_tokens_map.json",
    "added_tokens.json",
    "vocab.json",
];

pub const EXECUTABLE_EXTENSIONS: &[&str] = &[
    ".app", ".command", ".tool", ".pkg", ".mpkg", ".dmg", ".sh", ".zsh", ".bash", ".csh",
    ".ksh", ".py", ".rb", ".pl", ".scpt", ".applescript", ".workflow", ".action", ".exe",
    ".bat", ".cmd", ".ps1", ".msi", ".jar", ".bin", ".run",
];

pub fn normalize_text_nfc(text: &str) -> String {
    text.nfc().collect()
}

pub fn is_system_path(path: &Path) -> bool {
    let resolved = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let norm = resolved.to_string_lossy().replace('\\', "/").to_lowercase();
    for prefix in SYSTEM_ROOT_PREFIXES {
        if norm == *prefix || norm.starts_with(&format!("{prefix}/")) {
            return true;
        }
    }
    let parts_lower: Vec<String> = resolved
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect();
    parts_lower.iter().any(|p| p == "docker")
        && parts_lower.iter().any(|p| p == "volumes" || p == "overlay2")
}

pub fn is_sensitive_dir(path: &Path) -> bool {
    path.components().any(|c| {
        let s = c.as_os_str().to_string_lossy().to_lowercase();
        matches!(s.as_str(), ".ssh" | ".aws" | ".gnupg" | ".kube")
    })
}

pub fn is_sync_folder(path: &Path) -> bool {
    let norm = path.to_string_lossy().replace('\\', "/").to_lowercase();
    SYNC_FOLDER_MARKERS.iter().any(|m| norm.contains(m))
}

pub fn is_git_repository_dir(dir: &Path) -> bool {
    dir.join(".git").exists()
}

pub fn has_git_ancestor(path: &Path, stop_at: Option<&Path>) -> bool {
    let start = if path.is_file() {
        path.parent().unwrap_or(path)
    } else {
        path
    };
    let mut cur = start.canonicalize().unwrap_or_else(|_| start.to_path_buf());
    let stop_res = stop_at.map(|s| s.canonicalize().unwrap_or_else(|_| s.to_path_buf()));
    loop {
        if is_git_repository_dir(&cur) {
            return true;
        }
        if let Some(ref st) = stop_res {
            if &cur == st {
                break;
            }
        }
        match cur.parent() {
            Some(p) if p != cur => cur = p.to_path_buf(),
            _ => break,
        }
    }
    false
}

pub fn is_sensitive_file(path: &Path) -> bool {
    if is_sensitive_dir(path) {
        return true;
    }
    let name = normalize_text_nfc(&path.file_name().unwrap_or_default().to_string_lossy());
    let name_lower = name.to_lowercase();
    if path
        .components()
        .any(|c| c.as_os_str().to_string_lossy().eq_ignore_ascii_case(".docker"))
        && name_lower == "config.json"
    {
        return true;
    }
    if SENSITIVE_FILENAMES.contains(&name_lower.as_str()) {
        return true;
    }
    if name_lower.starts_with(".env.") {
        return true;
    }
    let ext_lower = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
        .unwrap_or_default();
    if SENSITIVE_EXTENSIONS.contains(&ext_lower.as_str()) {
        return true;
    }
    if SAFE_ML_TOKENIZER_FILES.contains(&name_lower.as_str()) {
        return false;
    }
    let cfg_ext = matches!(
        ext_lower.as_str(),
        ".json" | ".yaml" | ".yml" | ".toml" | ".txt" | ".ini"
    );
    if cfg_ext
        && (name_lower.contains("secret")
            || name_lower.contains("credential")
            || name_lower.contains("private_key")
            || name_lower.contains("private-key")
            || name_lower.contains("service_account")
            || name_lower.contains("service-account")
            || name_lower.contains("token"))
    {
        return true;
    }
    false
}

pub fn is_hidden_cache_path(path: &Path) -> bool {
    let posix = path.to_string_lossy().replace('\\', "/");
    if posix.contains("/.tidy_ai/demo_sandbox/") || posix.ends_with("/.tidy_ai/demo_sandbox") {
        return false;
    }
    let in_os_temp = posix.starts_with("/tmp/")
        || posix.starts_with("/private/tmp/")
        || posix.contains("/var/folders/");
    path.components().any(|c| {
        let s = c.as_os_str().to_string_lossy();
        if !s.starts_with('.') || s == "." || s == ".." {
            return false;
        }
        // Ignore OS TempDir container segments like /var/folders/.../T/.tmpXXXXXX
        if in_os_temp && s.starts_with(".tmp") {
            return false;
        }
        true
    })
}

pub fn is_executable_file(path: &Path) -> bool {
    let ext_lower = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
        .unwrap_or_default();
    if EXECUTABLE_EXTENSIONS.contains(&ext_lower.as_str()) {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = path.metadata() {
            if meta.is_file() && (meta.permissions().mode() & 0o111) != 0 {
                return true;
            }
        }
    }
    false
}

pub fn check_dir_exclusion(
    dir: &Path,
    safety: &SafetyConfig,
    skip_hidden: bool,
) -> Option<(&'static str, String)> {
    if !safety.follow_symlinks && dir.is_symlink() {
        return Some(("symlink", "Symlink excluded by policy".into()));
    }
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    let name_lower = name.to_lowercase();

    if skip_hidden && name.starts_with('.') {
        return Some(("excluded_dir", format!("Hidden directory excluded ({name})")));
    }
    if EXCLUDED_DIR_NAMES.contains(&name_lower.as_str())
        || safety
            .extra_excluded_dirs
            .iter()
            .any(|d| d.eq_ignore_ascii_case(&name_lower))
    {
        return Some(("excluded_dir", format!("Excluded directory ({name})")));
    }
    if PROTECTED_BUNDLE_SUFFIXES
        .iter()
        .any(|suf| name_lower.ends_with(suf))
    {
        return Some(("excluded_dir", format!("Protected macOS bundle ({name})")));
    }
    if is_system_path(dir) {
        return Some(("system_dir", "OS system folder protected".into()));
    }
    if safety.protect_git_repos && is_git_repository_dir(dir) {
        return Some(("git_project", "Git repository protected".into()));
    }
    None
}

pub fn check_file_exclusion(
    file_path: &Path,
    safety: &SafetyConfig,
    allow_large_metadata: bool,
) -> Option<(&'static str, String)> {
    if !safety.follow_symlinks && file_path.is_symlink() {
        return Some(("symlink", "Symlink excluded by policy".into()));
    }
    let name = file_path.file_name().unwrap_or_default().to_string_lossy();
    if matches!(name.as_ref(), ".DS_Store" | "Thumbs.db" | "desktop.ini") || name.starts_with("~$")
    {
        return Some(("excluded_dir", "OS/temp metadata file excluded".into()));
    }
    if is_system_path(file_path) {
        return Some(("system_dir", "OS system path protected".into()));
    }
    if safety.exclude_sensitive_content && is_sensitive_file(file_path) {
        return Some(("sensitive", "Sensitive file excluded from analysis".into()));
    }
    if name.starts_with('.') && !is_sensitive_file(file_path) {
        return Some(("excluded_dir", format!("Hidden file excluded ({name})")));
    }
    let meta = match file_path.metadata() {
        Ok(m) => m,
        Err(e) => return Some(("unreadable", format!("Unreadable file: {e}"))),
    };
    if !allow_large_metadata && meta.len() > safety.max_file_size_mb * 1024 * 1024 {
        return Some((
            "too_large",
            format!("Exceeds max file size ({}MB)", safety.max_file_size_mb),
        ));
    }
    None
}

pub fn sanitize_relative_folder(folder: &str) -> String {
    let parts: Vec<String> = folder
        .split(['/', '\\'])
        .map(str::trim)
        .filter(|p| !p.is_empty() && *p != "." && *p != "..")
        .map(|p| {
            let clean: String = normalize_text_nfc(p)
                .chars()
                .map(|c| {
                    if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
                        || c.is_control()
                    {
                        '_'
                    } else {
                        c
                    }
                })
                .collect();
            let trimmed = clean.trim_matches(|c: char| c.is_whitespace() || c == '.');
            if trimmed.is_empty() {
                "Misc".to_string()
            } else {
                trimmed.chars().take(64).collect()
            }
        })
        .collect();
    if parts.is_empty() {
        "MacKim/Documents".to_string()
    } else {
        parts.join("/")
    }
}
