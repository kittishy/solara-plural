use serde_json::{Value, json};
use solara_store::export::export_system;
use sqlx::postgres::PgPoolOptions;
use std::collections::BTreeSet;

fn ids(rows: &Value) -> BTreeSet<String> {
    rows.as_array()
        .expect("section is an array")
        .iter()
        .filter_map(|row| row["id"].as_str().map(str::to_owned))
        .collect()
}

fn id_set(expected: &[&str]) -> BTreeSet<String> {
    expected.iter().map(|id| (*id).to_owned()).collect()
}

#[tokio::test]
#[ignore = "requires SOLARA_TEST_DATABASE_URL for a disposable PostgreSQL database"]
async fn export_bundle_is_owner_scoped_and_matches_ts_shape()
-> Result<(), Box<dyn std::error::Error>> {
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&std::env::var("SOLARA_TEST_DATABASE_URL")?)
        .await?;
    sqlx::raw_sql(
        r#"
        CREATE TEMP TABLE systems (id text PRIMARY KEY, name text NOT NULL,
            description text, account_type text NOT NULL DEFAULT 'system');
        CREATE TEMP TABLE members (id text PRIMARY KEY, system_id text NOT NULL, name text NOT NULL,
            pronouns text, avatar_url text, description text, color text, role text, tags text,
            notes text, is_archived int NOT NULL DEFAULT 0, created_at timestamp, updated_at timestamp);
        CREATE TEMP TABLE front_entries (id text PRIMARY KEY, system_id text NOT NULL, member_ids text NOT NULL,
            member_tiers text, started_at timestamp NOT NULL, ended_at timestamp, note text,
            created_at timestamp);
        CREATE TEMP TABLE system_notes (id text PRIMARY KEY, system_id text NOT NULL, member_id text,
            title text, content text NOT NULL, category text, is_private int NOT NULL DEFAULT 1,
            created_at timestamp, updated_at timestamp);
        CREATE TEMP TABLE custom_fields (id text PRIMARY KEY, system_id text NOT NULL, name text NOT NULL,
            description text, type text NOT NULL DEFAULT 'text', options text,
            sort_order int NOT NULL DEFAULT 0, created_at timestamp, updated_at timestamp);
        CREATE TEMP TABLE member_field_values (id text PRIMARY KEY, system_id text NOT NULL,
            member_id text NOT NULL, field_id text NOT NULL, value text,
            created_at timestamp, updated_at timestamp);
        CREATE TEMP TABLE member_external_links (id text PRIMARY KEY, system_id text NOT NULL,
            member_id text NOT NULL, provider text NOT NULL, external_id text NOT NULL,
            external_secondary_id text, external_name text, metadata text,
            last_synced_at timestamp NOT NULL, created_at timestamp, updated_at timestamp);
        CREATE TEMP TABLE system_friend_requests (id text PRIMARY KEY, sender_system_id text NOT NULL,
            receiver_system_id text NOT NULL, status text NOT NULL DEFAULT 'pending', message text,
            created_at timestamp, responded_at timestamp);
        CREATE TEMP TABLE system_friendships (id text PRIMARY KEY, system_a_id text NOT NULL,
            system_b_id text NOT NULL, created_at timestamp);
        CREATE TEMP TABLE system_blocks (id text PRIMARY KEY, blocker_system_id text NOT NULL,
            blocked_system_id text NOT NULL, created_at timestamp);
        CREATE TEMP TABLE system_friend_member_shares (id text PRIMARY KEY, owner_system_id text NOT NULL,
            friend_system_id text NOT NULL, member_id text NOT NULL, visibility text NOT NULL DEFAULT 'profile',
            field_visibility text, created_at timestamp, updated_at timestamp);
        INSERT INTO systems (id, name, description, account_type) VALUES
            ('a', 'Alpha System', 'first system', 'system'),
            ('b', 'Beta System', NULL, 'system'),
            ('c', 'Gamma System', 'third system', 'system');
        INSERT INTO members (id, system_id, name, pronouns, avatar_url, description, color, role, tags, notes, is_archived, created_at, updated_at) VALUES
            ('m-a1', 'a', 'Alpha One', 'she/her', 'https://example.test/a.png', 'desc a', '#aabbcc', 'host', '["calm", 5]', 'a notes', 0, '2026-01-01 00:00:00', '2026-01-02 00:00:00'),
            ('m-a2', 'a', 'Archived A', NULL, NULL, NULL, NULL, NULL, 'not json', NULL, 1, '2026-01-01 00:00:00', '2026-01-02 00:00:00'),
            ('m-b1', 'b', 'Beta One', 'he/him', NULL, NULL, NULL, NULL, '["secret"]', 'b notes', 0, '2026-01-01 00:00:00', '2026-01-02 00:00:00');
        INSERT INTO front_entries (id, system_id, member_ids, member_tiers, started_at, ended_at, note, created_at) VALUES
            ('fe-a', 'a', '["m-a1","m-a2"]', '{"m-a1":"primary"}', '2026-01-03 10:00:00', NULL, 'front note', '2026-01-03 10:00:00'),
            ('fe-b', 'b', '["m-b1"]', NULL, '2026-01-03 11:00:00', '2026-01-03 12:00:00', NULL, '2026-01-03 11:00:00');
        INSERT INTO system_notes (id, system_id, member_id, title, content, category, is_private, created_at, updated_at) VALUES
            ('n-a', 'a', 'm-a1', 'Title A', 'content a', 'cat', 1, '2026-01-04 00:00:00', '2026-01-04 00:00:00'),
            ('n-b', 'b', NULL, NULL, 'content b', NULL, 0, '2026-01-04 00:00:00', '2026-01-04 00:00:00');
        INSERT INTO custom_fields (id, system_id, name, description, type, options, sort_order, created_at, updated_at) VALUES
            ('cf-a', 'a', 'Mood', NULL, 'select', '[{"label":"Red","value":"red"}]', 0, '2026-01-05 00:00:00', '2026-01-05 00:00:00'),
            ('cf-b', 'b', 'Secret field', NULL, 'text', NULL, 0, '2026-01-05 00:00:00', '2026-01-05 00:00:00');
        INSERT INTO member_field_values (id, system_id, member_id, field_id, value, created_at, updated_at) VALUES
            ('v-a', 'a', 'm-a1', 'cf-a', 'red', '2026-01-06 00:00:00', '2026-01-06 00:00:00'),
            ('v-b', 'b', 'm-b1', 'cf-b', 'hidden', '2026-01-06 00:00:00', '2026-01-06 00:00:00');
        INSERT INTO member_external_links (id, system_id, member_id, provider, external_id, external_secondary_id, external_name, metadata, last_synced_at, created_at, updated_at) VALUES
            ('l-a', 'a', 'm-a1', 'discord', 'ext-a', NULL, 'Ext A', NULL, '2026-01-07 00:00:00', '2026-01-07 00:00:00', '2026-01-07 00:00:00'),
            ('l-b', 'b', 'm-b1', 'github', 'ext-b', NULL, NULL, NULL, '2026-01-07 00:00:00', '2026-01-07 00:00:00', '2026-01-07 00:00:00');
        INSERT INTO system_friend_requests (id, sender_system_id, receiver_system_id, status, message, created_at, responded_at) VALUES
            ('fr-ab', 'a', 'b', 'pending', 'hi a', '2026-01-08 00:00:00', NULL),
            ('fr-bc', 'b', 'c', 'accepted', NULL, '2026-01-08 00:00:00', '2026-01-09 00:00:00'),
            ('fr-ac', 'a', 'c', 'pending', NULL, '2026-01-08 00:00:00', NULL);
        INSERT INTO system_friendships (id, system_a_id, system_b_id, created_at) VALUES
            ('fs-ab', 'a', 'b', '2026-01-10 00:00:00'),
            ('fs-bc', 'b', 'c', '2026-01-10 00:00:00');
        INSERT INTO system_blocks (id, blocker_system_id, blocked_system_id, created_at) VALUES
            ('bl-ab', 'a', 'b', '2026-01-11 00:00:00'),
            ('bl-ca', 'c', 'a', '2026-01-11 00:00:00'),
            ('bl-bc', 'b', 'c', '2026-01-11 00:00:00');
        INSERT INTO system_friend_member_shares (id, owner_system_id, friend_system_id, member_id, visibility, field_visibility, created_at, updated_at) VALUES
            ('sh-a-b', 'a', 'b', 'm-a1', 'profile', NULL, '2026-01-12 00:00:00', '2026-01-12 00:00:00'),
            ('sh-b-a', 'b', 'a', 'm-b1', 'full', '{"name":true}', '2026-01-12 00:00:00', '2026-01-12 00:00:00'),
            ('sh-b-c', 'b', 'c', 'm-b1', 'profile', NULL, '2026-01-12 00:00:00', '2026-01-12 00:00:00');
        "#,
    )
    .execute(&pool)
    .await?;

    assert!(export_system(&pool, "missing").await?.is_none());

    let bundle_a = export_system(&pool, "a").await?.expect("system a exists");
    let a = serde_json::to_value(&bundle_a)?;
    assert_eq!(a["version"], 5);
    let exported_at = a["exportedAt"].as_str().expect("exportedAt is a string");
    assert!(exported_at.ends_with('Z'), "exportedAt: {exported_at}");
    assert_eq!(
        a["system"],
        json!({"id": "a", "name": "Alpha System", "description": "first system", "accountType": "system"})
    );
    let top_level: BTreeSet<&str> = a
        .as_object()
        .expect("bundle is an object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        top_level,
        BTreeSet::from([
            "version",
            "exportedAt",
            "system",
            "members",
            "frontHistory",
            "notes",
            "customFields",
            "integrations",
            "social",
        ])
    );
    // TS object key order is preserved by the Serialize field order. Anchor
    // on the two-space indent so nested keys (e.g. a member's `notes`) do
    // not shadow the top-level ones.
    let serialized_a = serde_json::to_string(&bundle_a)?;
    let pretty_a = serde_json::to_string_pretty(&bundle_a)?;
    let keys = [
        "\"version\"",
        "\"exportedAt\"",
        "\"system\"",
        "\"members\"",
        "\"frontHistory\"",
        "\"notes\"",
        "\"customFields\"",
        "\"integrations\"",
        "\"social\"",
    ];
    let positions: Vec<usize> = keys
        .iter()
        .map(|key| {
            pretty_a
                .find(&format!("\n  {key}:"))
                .expect("top-level key present")
        })
        .collect();
    assert!(positions.windows(2).all(|window| window[0] < window[1]));

    // Owned sections contain only A's rows; archived members are included.
    assert_eq!(ids(&a["members"]), id_set(&["m-a1", "m-a2"]));
    let members = a["members"].as_array().expect("members is an array");
    let alpha = members
        .iter()
        .find(|member| member["id"] == "m-a1")
        .expect("m-a1 present");
    assert_eq!(alpha["tags"], json!(["calm", 5]));
    assert_eq!(alpha["isArchived"], 0);
    assert!(
        alpha["createdAt"]
            .as_str()
            .expect("createdAt")
            .ends_with('Z')
    );
    let archived = members
        .iter()
        .find(|member| member["id"] == "m-a2")
        .expect("archived member present");
    assert_eq!(archived["tags"], json!([]));
    assert_eq!(archived["isArchived"], 1);

    assert_eq!(ids(&a["frontHistory"]), id_set(&["fe-a"]));
    let front = &a["frontHistory"][0];
    assert_eq!(front["memberIds"], json!(["m-a1", "m-a2"]));
    // TS spreads memberTiers verbatim; only memberIds is parsed.
    assert_eq!(front["memberTiers"], json!("{\"m-a1\":\"primary\"}"));
    assert_eq!(front["endedAt"], Value::Null);
    assert!(
        front["startedAt"]
            .as_str()
            .expect("startedAt")
            .ends_with('Z')
    );

    assert_eq!(ids(&a["notes"]), id_set(&["n-a"]));
    assert_eq!(ids(&a["customFields"]["definitions"]), id_set(&["cf-a"]));
    assert_eq!(
        a["customFields"]["definitions"][0]["options"],
        json!([{"label": "Red", "value": "red"}])
    );
    assert_eq!(ids(&a["customFields"]["memberValues"]), id_set(&["v-a"]));
    assert_eq!(
        ids(&a["integrations"]["memberExternalLinks"]),
        id_set(&["l-a"])
    );

    // Social sections follow the TS OR filters: shared rows appear in both
    // owners' exports, rows between the other two systems never appear.
    assert_eq!(
        ids(&a["social"]["friendRequests"]),
        id_set(&["fr-ab", "fr-ac"])
    );
    assert_eq!(ids(&a["social"]["friendships"]), id_set(&["fs-ab"]));
    assert_eq!(ids(&a["social"]["blocks"]), id_set(&["bl-ab", "bl-ca"]));
    assert_eq!(
        ids(&a["social"]["memberSharing"]),
        id_set(&["sh-a-b", "sh-b-a"])
    );

    let bundle_b = export_system(&pool, "b").await?.expect("system b exists");
    let b = serde_json::to_value(&bundle_b)?;
    assert_eq!(b["system"]["id"], "b");
    assert_eq!(b["system"]["description"], Value::Null);
    assert_eq!(ids(&b["members"]), id_set(&["m-b1"]));
    assert_eq!(ids(&b["frontHistory"]), id_set(&["fe-b"]));
    assert_eq!(ids(&b["notes"]), id_set(&["n-b"]));
    assert_eq!(ids(&b["customFields"]["definitions"]), id_set(&["cf-b"]));
    assert_eq!(ids(&b["customFields"]["memberValues"]), id_set(&["v-b"]));
    assert_eq!(
        ids(&b["integrations"]["memberExternalLinks"]),
        id_set(&["l-b"])
    );
    assert_eq!(
        ids(&b["social"]["friendRequests"]),
        id_set(&["fr-ab", "fr-bc"])
    );
    assert_eq!(
        ids(&b["social"]["friendships"]),
        id_set(&["fs-ab", "fs-bc"])
    );
    assert_eq!(ids(&b["social"]["blocks"]), id_set(&["bl-ab", "bl-bc"]));
    assert_eq!(
        ids(&b["social"]["memberSharing"]),
        id_set(&["sh-a-b", "sh-b-a", "sh-b-c"])
    );

    // No B-private content leaks into A's bundle, and vice versa.
    for leaked in ["Beta One", "content b", "Secret field", "ext-b"] {
        assert!(
            !serialized_a.contains(leaked),
            "A export must not contain {leaked:?}"
        );
    }
    let serialized_b = serde_json::to_string(&bundle_b)?;
    for leaked in ["Alpha One", "content a", "ext-a"] {
        assert!(
            !serialized_b.contains(leaked),
            "B export must not contain {leaked:?}"
        );
    }
    Ok(())
}
