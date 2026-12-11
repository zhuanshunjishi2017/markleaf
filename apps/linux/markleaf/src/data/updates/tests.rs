use super::*;
use serde_json::json;

fn release(tag: &str, assets: serde_json::Value) -> Release {
    Release::parse(&serde_json::to_vec(&json!({"tag_name":tag, "assets":assets})).unwrap()).unwrap()
}

#[test]
fn stable_versions_and_same_version_build_markers_are_numeric() {
    let update = release(
        "v1.7.10",
        json!([
            {"name":"MarkLeaf-build-999.txt", "size":1},
            {"name":"MarkLeaf-build-1000.txt", "size":1},
            {"name":"MarkLeaf-build-9999.txt.sig", "size":1},
        ]),
    );
    assert_eq!(update.availability("1.7.9.5", None), Availability::Update);
    assert_eq!(
        update.availability("1.7.10.0", Some(999)),
        Availability::Update
    );
    assert_eq!(
        update.availability("1.7.10", Some(1000)),
        Availability::Current
    );
    assert_eq!(
        update.availability("1.7.10", None),
        Availability::MissingBuild
    );
    assert_eq!(
        update.availability("1.7.11", Some(8)),
        Availability::Current
    );
    assert_eq!(
        release("1.7.10.2", json!([])).availability("1.7.10.1", None),
        Availability::Update
    );
    assert_eq!(
        release("1.7.10", json!([])).availability("1.7.10", Some(999)),
        Availability::MissingBuild
    );
}

#[test]
fn skip_is_scoped_to_the_version_and_release_urls_use_known_hosts() {
    let update = release("v1.7.10", json!([]));
    assert!(update.is_skipped(Some("1.7.10")));
    assert!(!update.is_skipped(Some("1.7.9")));
    assert!(!update.is_skipped(None));
    assert_eq!(update.page_url(), format!("{RELEASES}/tag/v1.7.10"));
    for tag in [
        "1.7.10-beta",
        "1..7",
        "1.7/../../1",
        "",
        "https://example.invalid",
    ] {
        let value = json!({"tag_name":tag});
        assert!(Release::parse(&serde_json::to_vec(&value).unwrap()).is_err());
    }
}

#[test]
fn only_matching_verified_appimages_are_offered() {
    let sha = format!("sha256:{}", "b".repeat(64));
    let update = release(
        "1.8.0",
        json!([
            {"name":"MarkLeaf-windows-x64.exe","size":1000,"digest":sha},
            {"name":"MarkLeaf-aarch64.AppImage","size":1000,"digest":sha},
            {"name":"MarkLeaf-x86_64.AppImage.sha256","size":34,"digest":sha},
            {"name":"MarkLeaf-../x86_64.AppImage","size":1000,"digest":sha},
            {"name":"MarkLeaf-unverified-x86_64.AppImage","size":1000},
            {"name":"MarkLeaf-1.8.0-x86_64.AppImage","size":1000,"digest":sha,"browser_download_url":"https://example.invalid/file"},
        ]),
    );
    let amd64 = update.appimage("x86_64").unwrap();
    assert_eq!(amd64.name, "MarkLeaf-1.8.0-x86_64.AppImage");
    assert_eq!(
        amd64.url,
        format!("{RELEASES}/download/1.8.0/{}", amd64.name)
    );
    assert_eq!(
        update.appimage("aarch64").unwrap().name,
        "MarkLeaf-aarch64.AppImage"
    );
    assert!(update.appimage("riscv64").is_none());
    assert!(release("1.8.0", json!([])).appimage("x86_64").is_none());
}

#[test]
fn download_verifies_before_publishing_and_never_overwrites_an_existing_file() {
    let temp = std::env::temp_dir().join(format!(
        "markleaf-update-test-{}",
        glib::uuid_string_random()
    ));
    fs::create_dir(&temp).unwrap();
    let bytes = b"fake AppImage contents";
    let asset = AppImage {
        name: "MarkLeaf-x86_64.AppImage".into(),
        url: String::new(),
        bytes: bytes.len() as u64,
        sha256: format!("{:x}", Sha256::digest(bytes)),
    };
    let existing = temp.join(&asset.name);
    fs::write(&existing, b"keep this").unwrap();

    for invalid in [
        &b"wrong"[..],
        &b"fake AppImage CONTEnts"[..],
        &b"fake AppImage contents trailing"[..],
    ] {
        assert!(matches!(
            asset.store(invalid, &temp),
            Err(DownloadError::Verification)
        ));
        assert_eq!(fs::read_dir(&temp).unwrap().count(), 1);
    }
    let saved = asset.store(bytes.as_slice(), &temp).unwrap();
    assert_eq!(saved.file_name().unwrap(), "MarkLeaf-x86_64 (1).AppImage");
    assert_eq!(fs::read(&saved).unwrap(), bytes);
    assert_eq!(
        fs::metadata(saved).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(fs::read(&existing).unwrap(), b"keep this");
    assert_eq!(fs::read_dir(&temp).unwrap().count(), 2);
    fs::remove_dir_all(temp).unwrap();
}

#[test]
fn retry_deadline_distinguishes_rate_limits_from_other_http_errors() {
    assert_eq!(
        rate_limit_deadline(403, Some("0"), None, Some(600), 500),
        Some(600)
    );
    assert_eq!(
        rate_limit_deadline(403, Some("0"), Some(200), Some(600), 500),
        Some(700)
    );
    assert_eq!(
        rate_limit_deadline(429, None, Some(5), None, 500),
        Some(505)
    );
    assert_eq!(rate_limit_deadline(403, Some("17"), None, None, 500), None);
    assert_eq!(
        rate_limit_deadline(200, Some("0"), None, Some(600), 500),
        None
    );
}
