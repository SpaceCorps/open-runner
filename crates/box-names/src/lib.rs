//! The names of folders on the box: a job's project, and where its build output is kept.

/// A name that is safe as a folder on the box.
pub fn project_name(name: &str) -> String {
    let name = name.to_lowercase();
    let safe: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let safe = safe.trim_matches('-');
    if safe.is_empty() { "folder".into() } else { safe.into() }
}

/// The project of a job sent from a folder: its GitHub repository ("owner/name", "" when unknown), and only without
/// one the folder's own name. "owner--name" keeps owners apart, as an owner on GitHub has no "--". Where cleaning the
/// name lost something ("a.b" and "a-b"), a hash keeps them apart.
pub fn folder_project(repository: &str, folder: &str) -> String {
    let Some((owner, name)) = repository.split_once('/') else {
        return project_name(folder);
    };
    let (safe_owner, safe_name) = (project_name(owner), project_name(name));
    let plain = format!("{safe_owner}--{safe_name}");
    let lower = repository.to_lowercase();
    if safe_owner == owner.to_lowercase() && !safe_owner.contains("--") && safe_name == name.to_lowercase() {
        plain
    } else {
        format!("{plain}-{:08x}", hash(&lower) as u32)
    }
}

/// Whether a cache at this path in the container holds what was built from one folder's files. Jobs of different folders
/// must not share it: cargo would make them wait for each other, and two installs would break node_modules.
pub fn is_build_output(path: &str) -> bool {
    let last = path.rsplit('/').next().unwrap_or_default();
    last == "target" || (last == "node_modules" && path.starts_with("/work/"))
}

/// The folder, among a project's caches, for the build output of jobs sent from `folder` on the computer `sender`.
pub fn build_folder(sender: &str, folder: &str) -> String {
    format!("folder-{:016x}", hash(&format!("{sender}\n{folder}")))
}

/// FNV-1a.
pub fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}
