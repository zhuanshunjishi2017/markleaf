use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn main() {
    println!("cargo:rerun-if-env-changed=MARKLEAF_BUILD_NUMBER");
    // 发布流水线和无 Git 的远程构建由调用方提供构建号。浅克隆的提交数不可靠。
    if std::env::var_os("MARKLEAF_BUILD_NUMBER").is_some()
        || git(&["rev-parse", "--is-shallow-repository"]).as_deref() != Some("false")
    {
        return;
    }

    // 分支切换会修改 HEAD，分支上的新提交则只更新对应的引用。
    let branch = git(&["symbolic-ref", "-q", "HEAD"]);
    for name in ["HEAD", "packed-refs"].into_iter().chain(branch.as_deref()) {
        if let Some(path) = git(&["rev-parse", "--git-path", name]) {
            if std::path::Path::new(&path).exists() {
                println!("cargo:rerun-if-changed={path}");
            }
        }
    }
    if let Some(count) = git(&["rev-list", "--count", "HEAD"]).and_then(|s| s.parse::<u64>().ok()) {
        println!("cargo:rustc-env=MARKLEAF_BUILD_NUMBER={count}");
    }
}
