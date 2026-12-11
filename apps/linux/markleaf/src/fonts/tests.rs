use serde_json::Value;

use super::*;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures/optional-fonts")
}

fn read_cases(file: &str) -> Value {
    serde_json::from_slice(&fs::read(fixtures().join(file)).unwrap()).unwrap()
}

#[test]
fn shared_zip_cases() {
    let vectors = read_cases("zip-cases.json");
    for case in vectors["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let bytes = fs::read(fixtures().join("zip").join(format!("{name}.zip"))).unwrap();
        let archive = Archive::parse(&bytes);
        let expect = &case["expect"];
        if expect["error"] == true {
            assert!(archive.is_err(), "{name}");
            continue;
        }
        let archive = archive.unwrap_or_else(|_| panic!("cannot open {name}"));
        let expected = expect["entries"].as_array().unwrap();
        assert_eq!(archive.entries.len(), expected.len(), "{name}");
        for (entry, vector) in archive.entries.iter().zip(expected) {
            assert_eq!(Some(entry.name.as_str()), vector["name"].as_str(), "{name}");
            let data = entry.extract();
            match vector["data"].as_str() {
                Some(value) => assert_eq!(data.as_deref().unwrap(), value.as_bytes(), "{name}"),
                None => assert!(data.is_err(), "{name}: {}", entry.name),
            }
        }
    }
}

#[test]
fn shared_postscript_name_cases() {
    let vectors = read_cases("font-cases.json");
    for case in vectors["cases"].as_array().unwrap() {
        let name = case["file"].as_str().unwrap();
        let data = fs::read(fixtures().join("fonts").join(name)).unwrap();
        assert_eq!(
            names::postscript_name(&data).as_deref(),
            case["postScriptName"].as_str(),
            "{name}"
        );
    }
}

#[test]
fn shared_entry_validation_cases() {
    let vectors = read_cases("archive-cases.json");
    for case in vectors["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let pack = &vectors["packs"][case["pack"].as_str().unwrap_or("default")];
        let expect = &case["expect"];
        let expected: Vec<_> = pack["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|file| file["fileName"].as_str().unwrap())
            .collect();
        let entries: Vec<_> = case["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry.as_str().unwrap())
            .collect();
        if expect["error"] == "unavailable" {
            let pack = Pack {
                license: None,
                unavailable_reason: Some("License withheld"),
                ..PACKS[0]
            };
            assert!(matches!(
                install_bytes(Path::new(""), &pack, b""),
                Err(InstallError::Unavailable)
            ));
            continue;
        }
        let result = validate_entries(
            &expected,
            pack["license"]["fileName"].as_str(),
            entries.iter().copied(),
        );
        if expect["error"].is_string() {
            assert!(result.is_err(), "{name}");
        } else {
            let (fonts, license) = result.unwrap_or_else(|error| panic!("{name}: {error}"));
            let mut fonts: Vec<_> = fonts.keys().copied().collect();
            fonts.sort_unstable();
            let mut expected: Vec<_> = expect["fonts"]
                .as_array()
                .unwrap()
                .iter()
                .map(|file| file.as_str().unwrap())
                .collect();
            expected.sort_unstable();
            assert_eq!(fonts, expected, "{name}");
            assert_eq!(
                license.map(|index| entries[index]),
                expect["licenseEntry"].as_str(),
                "{name}"
            );
        }
    }
}

#[test]
fn checksum_failure_preserves_partial_installation() {
    let scratch = std::env::temp_dir().join(format!(
        "markleaf-font-test-{}",
        gtk::glib::uuid_string_random()
    ));
    fs::create_dir(&scratch).unwrap();
    let pack = &PACKS[0];
    assert_eq!(status_at(&scratch, pack), Status::Missing);
    let target = scratch.join(pack.id);
    fs::create_dir(&target).unwrap();
    let font = target.join(pack.files[0].name);
    fs::write(&font, b"partial").unwrap();
    assert_eq!(status_at(&scratch, pack), Status::Partial);
    assert!(matches!(
        install_bytes(&scratch, pack, b"bad data"),
        Err(InstallError::Checksum)
    ));
    assert_eq!(fs::read(&font).unwrap(), b"partial");
    assert_eq!(fs::read_dir(&scratch).unwrap().count(), 1);
    fs::remove_dir_all(scratch).unwrap();
}
