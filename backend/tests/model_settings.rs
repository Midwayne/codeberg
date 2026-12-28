use codeberg_d::ModelCatalog;
use serde_json::Value;

#[test]
fn matches_direct_agent_choices_without_exposing_saved_extensions() {
    let fixture: Value =
        serde_json::from_str(include_str!("fixtures/model-settings.json")).unwrap();
    let defaults = &fixture["defaults"];
    let catalog: ModelCatalog = serde_json::from_value(defaults.clone()).unwrap();

    assert_eq!(catalog.resolve(&Value::Null), *defaults);

    for case in fixture["cases"].as_array().unwrap() {
        let mut expected = case["expected"].clone();
        expected["models"] = defaults["models"].clone();
        expected["decisionModels"] = defaults["decisionModels"].clone();

        assert_eq!(catalog.resolve(&case["saved"]), expected);
    }
}
