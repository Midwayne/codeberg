use crate::tools::canvas::{
    find_issues, mutate, validate_scene, ElementInput, Mutation, Scene, SceneInput,
};
use serde_json::Value;

#[test]
fn add_roles_labels_groups_arrows_and_layout_produce_valid_scene() {
    let mut scene = Scene::empty("arch", "2027-01-01T00:00:00.000Z");

    mutate(
        &mut scene,
        "add",
        &Mutation {
            elements: Some(vec![
                ElementInput {
                    id: Some("title".to_owned()),
                    role: Some("title".to_owned()),
                    text: Some("System Flow".to_owned()),
                    ..ElementInput::default()
                },
                ElementInput {
                    id: Some("backend".to_owned()),
                    role: Some("boundary".to_owned()),
                    text: Some("Backend".to_owned()),
                    ..ElementInput::default()
                },
                ElementInput {
                    id: Some("api".to_owned()),
                    role: Some("service".to_owned()),
                    group: Some("backend".to_owned()),
                    text: Some("API Server".to_owned()),
                    ..ElementInput::default()
                },
                ElementInput {
                    id: Some("worker".to_owned()),
                    role: Some("component".to_owned()),
                    group: Some("backend".to_owned()),
                    text: Some("Worker".to_owned()),
                    ..ElementInput::default()
                },
                ElementInput {
                    id: Some("db".to_owned()),
                    role: Some("datastore".to_owned()),
                    text: Some("Database".to_owned()),
                    ..ElementInput::default()
                },
                ElementInput {
                    id: Some("e1".to_owned()),
                    kind: Some("arrow".to_owned()),
                    from: Some("api".to_owned()),
                    to: Some("worker".to_owned()),
                    arrow_type: Some("elbow".to_owned()),
                    text: Some("enqueue".to_owned()),
                    ..ElementInput::default()
                },
                ElementInput {
                    id: Some("e2".to_owned()),
                    kind: Some("arrow".to_owned()),
                    from: Some("worker".to_owned()),
                    to: Some("db".to_owned()),
                    arrow_type: Some("curved".to_owned()),
                    ..ElementInput::default()
                },
                // Back-edge to verify cycle tolerance during flow layout.
                ElementInput {
                    id: Some("e3".to_owned()),
                    kind: Some("arrow".to_owned()),
                    from: Some("db".to_owned()),
                    to: Some("api".to_owned()),
                    ..ElementInput::default()
                },
            ]),
            ..Mutation::default()
        },
    )
    .unwrap();

    mutate(
        &mut scene,
        "layout",
        &Mutation {
            mode: Some("flow".to_owned()),
            ..Mutation::default()
        },
    )
    .unwrap();

    validate_scene(&scene).unwrap();
    assert!(find_issues(&scene.elements).is_empty());

    let x_of = |id: &str| {
        scene
            .elements
            .iter()
            .find(|el| el.get("id").and_then(Value::as_str) == Some(id))
            .and_then(|el| el.get("x"))
            .and_then(Value::as_f64)
            .unwrap()
    };

    assert!(x_of("api") < x_of("worker"));
    assert!(x_of("worker") < x_of("db"));
}

#[test]
fn svg_media_embeds_rejects_scripts_and_prunes_on_delete() {
    let mut scene = Scene::empty("media", "2027-01-01T00:00:00.000Z");

    for evil in [
        "<svg><script>alert(1)</script></svg>",
        r#"<svg onload="alert(1)"><rect width="10" height="10"/></svg>"#,
        r#"<svg><rect onclick = "alert(1)"/></svg>"#,
        "<svg><iframe src=\"https://evil.test\"/></svg>",
        "<svg><object data=\"x\"/></svg>",
        "<svg><embed src=\"x\"/></svg>",
    ] {
        let bad = mutate(
            &mut scene,
            "add",
            &Mutation {
                elements: Some(vec![ElementInput {
                    id: Some("xss".to_owned()),
                    kind: Some("image".to_owned()),
                    svg: Some(evil.to_owned()),
                    ..ElementInput::default()
                }]),
                ..Mutation::default()
            },
        );
        assert!(bad.is_err(), "expected SVG to be rejected: {evil}");
    }

    mutate(
        &mut scene,
        "add",
        &Mutation {
            elements: Some(vec![ElementInput {
                id: Some("icon".to_owned()),
                kind: Some("image".to_owned()),
                svg: Some(
                    r#"<svg viewBox="0 0 24 12"><rect width="24" height="12"/></svg>"#.to_owned(),
                ),
                ..ElementInput::default()
            }]),
            ..Mutation::default()
        },
    )
    .unwrap();

    assert_eq!(scene.files.len(), 1);
    validate_scene(&scene).unwrap();

    let icon = &scene.elements[0];
    assert_eq!(icon.get("width").and_then(Value::as_f64), Some(120.0));
    assert_eq!(icon.get("height").and_then(Value::as_f64), Some(60.0));

    mutate(
        &mut scene,
        "delete",
        &Mutation {
            ids: Some(vec!["icon".to_owned()]),
            ..Mutation::default()
        },
    )
    .unwrap();

    assert!(scene.files.is_empty());
}

#[test]
fn detects_overlap_text_overflow_and_group_escape_issues() {
    let mut scene = Scene::empty("issues", "2027-01-01T00:00:00.000Z");

    mutate(
        &mut scene,
        "add",
        &Mutation {
            elements: Some(vec![
                ElementInput {
                    id: Some("a".to_owned()),
                    x: Some(100.0),
                    y: Some(100.0),
                    width: Some(60.0),
                    height: Some(30.0),
                    text: Some("A very long label that overflows the tiny rectangle".to_owned()),
                    ..ElementInput::default()
                },
                ElementInput {
                    id: Some("b".to_owned()),
                    x: Some(120.0),
                    y: Some(110.0),
                    width: Some(100.0),
                    height: Some(60.0),
                    ..ElementInput::default()
                },
                ElementInput {
                    id: Some("grp".to_owned()),
                    role: Some("boundary".to_owned()),
                    x: Some(100.0),
                    y: Some(100.0),
                    width: Some(150.0),
                    height: Some(120.0),
                    ..ElementInput::default()
                },
            ]),
            ..Mutation::default()
        },
    )
    .unwrap();

    let kinds: Vec<String> = find_issues(&scene.elements)
        .into_iter()
        .map(|issue| issue.kind)
        .collect();

    assert!(kinds.contains(&"overlap".to_owned()));
    assert!(kinds.contains(&"text-overflow".to_owned()));
    assert!(kinds.contains(&"outside-group".to_owned()));
}

#[test]
fn scene_configuration_updates_defaults_and_restyles_existing_elements() {
    let mut scene = Scene::empty("style", "2027-01-01T00:00:00.000Z");

    mutate(
        &mut scene,
        "add",
        &Mutation {
            elements: Some(vec![
                ElementInput {
                    id: Some("box1".to_owned()),
                    text: Some("Service".to_owned()),
                    ..ElementInput::default()
                },
                ElementInput {
                    id: Some("heading".to_owned()),
                    kind: Some("text".to_owned()),
                    text: Some("Title".to_owned()),
                    ..ElementInput::default()
                },
            ]),
            ..Mutation::default()
        },
    )
    .unwrap();

    mutate(
        &mut scene,
        "scene",
        &Mutation {
            scene: Some(SceneInput {
                background: Some("#f8f9fa".to_owned()),
                grid: Some(true),
                grid_size: Some(20),
                roughness: Some(0),
                font_family: Some("nunito".to_owned()),
                roundness: Some("sharp".to_owned()),
                restyle: Some(true),
            }),
            ..Mutation::default()
        },
    )
    .unwrap();

    assert_eq!(
        scene
            .app_state
            .get("currentItemRoughness")
            .and_then(Value::as_i64),
        Some(0)
    );
    assert_eq!(
        scene
            .app_state
            .get("currentItemFontFamily")
            .and_then(Value::as_i64),
        Some(6)
    );

    let box_el = scene
        .elements
        .iter()
        .find(|el| el.get("id").and_then(Value::as_str) == Some("box1"))
        .unwrap();
    assert_eq!(box_el.get("roughness").and_then(Value::as_i64), Some(0));
    assert!(box_el.get("roundness").unwrap().is_null());

    let text_el = scene
        .elements
        .iter()
        .find(|el| el.get("id").and_then(Value::as_str) == Some("heading"))
        .unwrap();
    assert_eq!(text_el.get("fontFamily").and_then(Value::as_i64), Some(6));
}

#[test]
fn delete_cascades_to_attached_arrows_and_labels() {
    let mut scene = Scene::empty("cascade", "2027-01-01T00:00:00.000Z");

    mutate(
        &mut scene,
        "add",
        &Mutation {
            elements: Some(vec![
                ElementInput {
                    id: Some("n1".to_owned()),
                    text: Some("One".to_owned()),
                    ..ElementInput::default()
                },
                ElementInput {
                    id: Some("n2".to_owned()),
                    text: Some("Two".to_owned()),
                    ..ElementInput::default()
                },
                ElementInput {
                    id: Some("arr".to_owned()),
                    kind: Some("arrow".to_owned()),
                    from: Some("n1".to_owned()),
                    to: Some("n2".to_owned()),
                    text: Some("calls".to_owned()),
                    ..ElementInput::default()
                },
            ]),
            ..Mutation::default()
        },
    )
    .unwrap();

    mutate(
        &mut scene,
        "delete",
        &Mutation {
            ids: Some(vec!["n1".to_owned()]),
            ..Mutation::default()
        },
    )
    .unwrap();

    let live_ids: Vec<&str> = scene
        .elements
        .iter()
        .filter(|el| el.get("isDeleted").and_then(Value::as_bool) != Some(true))
        .filter_map(|el| el.get("id").and_then(Value::as_str))
        .collect();

    assert_eq!(live_ids, vec!["n2", "n2__label"]);
}

#[test]
fn nullable_arrowhead_json_clears_arrowhead_without_touching_omitted_fields() {
    let mut scene = Scene::empty("arrows", "2027-01-01T00:00:00.000Z");

    mutate(
        &mut scene,
        "add",
        &Mutation {
            elements: Some(vec![ElementInput {
                id: Some("a1".to_owned()),
                kind: Some("arrow".to_owned()),
                start_arrowhead: Some(Some("dot".to_owned())),
                end_arrowhead: Some(Some("arrow".to_owned())),
                ..ElementInput::default()
            }]),
            ..Mutation::default()
        },
    )
    .unwrap();

    let patch: Mutation = serde_json::from_value(serde_json::json!({
        "elements": [{ "id": "a1", "endArrowhead": null }]
    }))
    .unwrap();

    assert_eq!(patch.elements.as_ref().unwrap()[0].start_arrowhead, None);
    assert_eq!(
        patch.elements.as_ref().unwrap()[0].end_arrowhead,
        Some(None)
    );

    mutate(&mut scene, "update", &patch).unwrap();

    let arrow = &scene.elements[0];
    assert_eq!(arrow.get("startArrowhead"), Some(&serde_json::json!("dot")));
    assert_eq!(arrow.get("endArrowhead"), Some(&Value::Null));
}
