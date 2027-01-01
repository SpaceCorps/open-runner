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

/// Whether a cache at this path in the container belongs to the folder a job was sent from. All inside the sent folder
/// (/work) does: it was made from that folder's files, and jobs of two worktrees would mix their results in it. So does
/// a cargo target folder anywhere ("target", "cargo-target"), named as `drop_build` on the box names it: cargo would
/// make jobs of different folders wait for each other.
pub fn is_per_folder(path: &str) -> bool {
    let last = path.rsplit('/').next().unwrap_or_default();
    // The box cleans a cache's name: all but letters and digits become "_".
    let last = last.replace(|c: char| !c.is_ascii_alphanumeric(), "_");
    path.starts_with("/work/") || last == "target" || last.ends_with("_target")
}

/// The folder, among a project's caches, for those of jobs sent from `folder` on the computer `sender`.
pub fn build_folder(sender: &str, folder: &str) -> String {
    format!("folder-{:016x}", hash(&format!("{sender}\n{folder}")))
}

/// FNV-1a.
pub fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}
