use std::path::{Path, PathBuf};

// AppImage places the executable under usr/bin and Flatpak under /app/bin.
// Both install editor assets relative to the same prefix as the executable.
fn location(executable: &Path) -> PathBuf {
    let bin = executable.parent().unwrap_or(executable);
    // Installed packages must use their own assets, even on a build machine.
    if bin.ends_with("bin") {
        return bin.parent().unwrap_or(bin).join("share/markleaf/editor");
    }
    for relative in ["share/markleaf/editor", "../share/markleaf/editor", "../../share/markleaf/editor"] {
        let candidate = bin.join(relative);
        if candidate.join("index.html").is_file() {
            return candidate;
        }
    }
    development_root()
}

fn development_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/editor")
}

pub fn editor_root() -> PathBuf {
    if let Some(root) = std::env::var_os("MARKLEAF_EDITOR_ROOT").map(PathBuf::from) {
        if root.join("index.html").is_file() {
            return root;
        }
    }
    std::env::current_exe()
        .map(|exe| location(&exe))
        .unwrap_or_else(|_| development_root())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_assets_follow_the_executable_even_if_the_checkout_exists() {
        for prefix in ["/app", "/tmp/MarkLeaf AppDir/usr", "/usr/local"] {
            let root = Path::new(prefix);
            assert_eq!(
                location(&root.join("bin/markleaf")),
                root.join("share/markleaf/editor")
            );
        }
        assert!(location(Path::new("/project/target/debug/markleaf")).ends_with("resources/editor"));
    }
}
