#![cfg(unix)]

use codeberg_d::settings_file::Destination;
use codeberg_d::tool_settings::propose;
use serde_json::json;
use std::fs;
use std::os::unix::fs::PermissionsExt;

#[test]
fn repairs_only_the_observed_tools_document_and_preserves_model_choices() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let tools = home.join("tool-settings.json");
    let models = home.join("model-settings.json");
    fs::write(&models, b"{}").unwrap();
    fs::write(&tools, b"broken").unwrap();

    let repair = propose(Some("broken"), &json!({"webSearch":false}))
        .ok()
        .unwrap();
    let document = repair.document().unwrap();

    let commit = || {
        Destination::Tools
            .publish_if(home, document.as_bytes(), |prior| prior == Some(b"broken"))
            .unwrap()
    };
    fs::write(&tools, b"external change").unwrap();
    assert!(!commit());
    assert_eq!(fs::read(&tools).unwrap(), b"external change");

    fs::write(&tools, b"broken").unwrap();
    assert!(commit());
    assert_eq!(fs::read_to_string(&tools).unwrap(), document);
    assert_eq!(
        fs::metadata(&tools).unwrap().permissions().mode() & 0o777,
        0o600
    );

    assert_eq!(fs::read(&models).unwrap(), b"{}");
    assert_eq!(fs::read_dir(home).unwrap().count(), 2);
}
