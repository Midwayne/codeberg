use codeberg_d::session_search::Query;
use serde_json::json;

#[test]
fn matches_only_conversation_text_and_preserves_the_original_message_index() {
    let query = Query::new("\u{feff}RÉSUMÉ σος\n").unwrap();
    let mut message = json!({"role":"assistant", "id":"", "parts":[
        {"type":"text", "text":"Some\t\nRésumé"},
        {"type":"reasoning","text":"secret"},
        {"type":"text", "text":"ΣΟΣ"}
    ]});

    let hit = query.message(&message, 7).unwrap();
    assert_eq!(
        hit,
        Some(json!({"messageId":"assistant-7","role":"assistant","snippet":"Some Résumé ΣΟΣ"}))
    );
    assert!(Query::new("secret")
        .unwrap()
        .message(&message, 7)
        .unwrap()
        .is_none());

    message["role"] = json!("system");
    assert!(query.message(&message, 7).unwrap().is_none());
    assert!(Query::new(" \t\u{feff}").is_none());
}

#[test]
fn uses_utf16_offsets_and_declines_a_window_bisecting_a_surrogate_pair() {
    let query = Query::new("match").unwrap();
    let prefix = "a".repeat(60);
    let text = format!("{prefix}🐾🐾MATCH{}", "b".repeat(96));
    let mut message = json!({"role":"user","id":"m","parts":[{"type":"text","text":text}]});
    let hit = query.message(&message, 0).unwrap().unwrap();
    assert_eq!(
        hit["snippet"],
        format!("…{}🐾🐾MATCH{}…", "a".repeat(51), "b".repeat(95))
    );

    message["parts"][0]["text"] = json!(format!("🐾{}match", "a".repeat(54)));
    assert!(query.message(&message, 0).is_err());
}
