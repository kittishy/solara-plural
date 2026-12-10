use serde_json::{Value, json};
use solara_store::import::{ImportError, import_bundle};
use sqlx::postgres::PgPoolOptions;

type MemberTuple = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    i32,
);

/// A synthetic Solara export bundle in the exact `export_system` shape
/// (version 5), owned by a hypothetical original system. Owner B starts
/// with one seeded row per section to prove the import never touches it.
fn export_bundle() -> Value {
    json!({
        "version": 5,
        "exportedAt": "2026-01-01T00:00:00.000Z",
        "system": {"id": "original-owner", "name": "Original", "description": null, "accountType": "system"},
        "members": [
            {
                "id": "old-1", "systemId": "original-owner", "name": "Alpha One",
                "pronouns": "she/her", "avatarUrl": "https://example.test/a.png",
                "description": "desc a", "color": "#aabbcc", "role": "host",
                "tags": ["calm", 5, "bright"], "notes": "a notes", "isArchived": 0,
                "createdAt": "2026-01-01T00:00:00.000Z", "updatedAt": "2026-01-02T00:00:00.000Z"
            },
            {
                "id": "old-2", "systemId": "original-owner", "name": "Archived A",
                "pronouns": null, "avatarUrl": null, "description": null, "color": null,
                "role": null, "tags": [], "notes": null, "isArchived": 1,
                "createdAt": "2026-01-01T00:00:00.000Z", "updatedAt": "2026-01-02T00:00:00.000Z"
            }
        ],
        "frontHistory": [
            {
                "id": "fe-old", "systemId": "original-owner",
                "memberIds": ["old-1", "old-2"],
                "memberTiers": "{\"old-1\":\"primary\"}",
                "startedAt": "2026-01-03T10:00:00.000Z", "endedAt": null,
                "note": "front note", "createdAt": "2026-01-03T10:00:00.000Z"
            }
        ],
        "notes": [
            {
                "id": "n-old", "systemId": "original-owner", "memberId": "old-1",
                "title": "Title A", "content": "content a", "category": "cat",
                "isPrivate": 1,
                "createdAt": "2026-01-04T00:00:00.000Z", "updatedAt": "2026-01-04T00:00:00.000Z"
            }
        ],
        "customFields": {
            "definitions": [
                {
                    "id": "cf-old", "systemId": "original-owner", "name": "Mood",
                    "description": null, "type": "select",
                    "options": [{"label": "Red", "value": "red"}],
                    "sortOrder": 0,
                    "createdAt": "2026-01-05T00:00:00.000Z", "updatedAt": "2026-01-05T00:00:00.000Z"
                }
            ],
            "memberValues": [
                {
                    "id": "v-old", "systemId": "original-owner", "memberId": "old-1",
                    "fieldId": "cf-old", "value": "red",
                    "createdAt": "2026-01-06T00:00:00.000Z", "updatedAt": "2026-01-06T00:00:00.000Z"
                }
            ]
        },
        "integrations": {
            "memberExternalLinks": [
                {
                    "id": "l-old", "systemId": "original-owner", "memberId": "old-1",
                    "provider": "discord", "externalId": "ext-a",
                    "externalSecondaryId": null, "externalName": "Ext A", "metadata": null,
                    "lastSyncedAt": "2026-01-07T00:00:00.000Z",
                    "createdAt": "2026-01-07T00:00:00.000Z", "updatedAt": "2026-01-07T00:00:00.000Z"
                }
            ]
        },
        "social": {"friendRequests": [], "friendships": [], "blocks": [], "memberSharing": []}
    })
}

#[tokio::test]
#[ignore = "requires SOLARA_TEST_DATABASE_URL for a disposable PostgreSQL database"]
async fn import_export_bundle_round_trips_into_the_session_owner()
-> Result<(), Box<dyn std::error::Error>> {
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&std::env::var("SOLARA_TEST_DATABASE_URL")?)
        .await?;
    sqlx::raw_sql(
        r#"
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
        INSERT INTO members (id, system_id, name, pronouns, avatar_url, description, color, role, tags, notes, is_archived, created_at, updated_at) VALUES
            ('m-b1', 'b', 'Beta One', 'he/him', NULL, NULL, NULL, NULL, '["secret"]', 'b notes', 0, '2026-01-01 00:00:00', '2026-01-02 00:00:00');
        INSERT INTO front_entries (id, system_id, member_ids, member_tiers, started_at, ended_at, note, created_at) VALUES
            ('fe-b', 'b', '["m-b1"]', NULL, '2026-01-03 11:00:00', '2026-01-03 12:00:00', NULL, '2026-01-03 11:00:00');
        INSERT INTO system_notes (id, system_id, member_id, title, content, category, is_private, created_at, updated_at) VALUES
            ('n-b', 'b', 'm-b1', NULL, 'content b', NULL, 0, '2026-01-04 00:00:00', '2026-01-04 00:00:00');
        INSERT INTO custom_fields (id, system_id, name, description, type, options, sort_order, created_at, updated_at) VALUES
            ('cf-b', 'b', 'Secret field', NULL, 'text', NULL, 0, '2026-01-05 00:00:00', '2026-01-05 00:00:00');
        INSERT INTO member_field_values (id, system_id, member_id, field_id, value, created_at, updated_at) VALUES
            ('v-b', 'b', 'm-b1', 'cf-b', 'hidden', '2026-01-06 00:00:00', '2026-01-06 00:00:00');
        INSERT INTO member_external_links (id, system_id, member_id, provider, external_id, external_secondary_id, external_name, metadata, last_synced_at, created_at, updated_at) VALUES
            ('l-b', 'b', 'm-b1', 'github', 'ext-b', NULL, NULL, NULL, '2026-01-07 00:00:00', '2026-01-07 00:00:00', '2026-01-07 00:00:00');
        "#,
    )
    .execute(&pool)
    .await?;

    let bundle = export_bundle();
    let raw = bundle.to_string();
    let summary = import_bundle(&pool, "a", raw.as_bytes()).await?;
    assert_eq!(
        serde_json::to_value(&summary)?,
        json!({
            "imported": 2,
            "updated": 0,
            "skipped": 0,
            "duplicatesDetected": 0,
            "names": ["Alpha One", "Archived A"],
            "importedNames": ["Alpha One", "Archived A"],
            "updatedNames": [],
            "skippedNames": [],
            "duplicateNames": []
        })
    );

    // Members round-trip under owner A with fresh ids; the bundle's system
    // and member ids never take ownership. Tags keep the export's verbatim
    // elements (including the non-string 5), and the archived flag survives.
    let members: Vec<MemberTuple> = sqlx::query_as(
        "SELECT id, name, pronouns, avatar_url, description, color, role, tags, notes, is_archived
             FROM members WHERE system_id = 'a' ORDER BY name ASC",
    )
    .fetch_all(&pool)
    .await?;
    assert_eq!(members.len(), 2);
    let (
        alpha_id,
        alpha_name,
        alpha_pronouns,
        alpha_avatar,
        alpha_desc,
        alpha_color,
        alpha_role,
        alpha_tags,
        alpha_notes,
        alpha_archived,
    ) = &members[0];
    assert_eq!(alpha_name, "Alpha One");
    assert_ne!(alpha_id, "old-1");
    assert_eq!(alpha_pronouns.as_deref(), Some("she/her"));
    assert_eq!(alpha_avatar.as_deref(), Some("https://example.test/a.png"));
    assert_eq!(alpha_desc.as_deref(), Some("desc a"));
    assert_eq!(alpha_color.as_deref(), Some("#aabbcc"));
    assert_eq!(alpha_role.as_deref(), Some("host"));
    assert_eq!(alpha_tags.as_deref(), Some("[\"calm\",5,\"bright\"]"));
    assert_eq!(alpha_notes.as_deref(), Some("a notes"));
    assert_eq!(*alpha_archived, 0);
    let (archived_id, archived_name, _, _, _, _, _, archived_tags, _, archived_flag) = &members[1];
    assert_eq!(archived_name, "Archived A");
    assert_ne!(archived_id, "old-2");
    assert_eq!(archived_tags.as_deref(), Some("[]"));
    assert_eq!(*archived_flag, 1);

    // Notes, front history, custom fields/values and external links are
    // restored with references remapped to the new member/field ids.
    let note: (
        String,
        Option<String>,
        Option<String>,
        String,
        Option<String>,
        i32,
    ) = sqlx::query_as(
        "SELECT id, member_id, title, content, category, is_private
             FROM system_notes WHERE system_id = 'a'",
    )
    .fetch_one(&pool)
    .await?;
    assert_ne!(note.0, "n-old");
    assert_eq!(note.1.as_deref(), Some(alpha_id.as_str()));
    assert_eq!(note.2.as_deref(), Some("Title A"));
    assert_eq!(note.3, "content a");
    assert_eq!(note.4.as_deref(), Some("cat"));
    assert_eq!(note.5, 1);

    let front: (String, String, Option<String>, String, Option<String>) = sqlx::query_as(
        "SELECT id, member_ids, member_tiers,
                to_char(started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS started_at,
                note
         FROM front_entries WHERE system_id = 'a'",
    )
    .fetch_one(&pool)
    .await?;
    assert_ne!(front.0, "fe-old");
    let front_member_ids: Value = serde_json::from_str(&front.1)?;
    assert_eq!(
        front_member_ids,
        json!([alpha_id.as_str(), archived_id.as_str()])
    );
    let tiers: Value = serde_json::from_str(front.2.as_deref().expect("memberTiers stored"))?;
    assert_eq!(tiers[alpha_id.as_str()], "primary");
    assert_eq!(front.3, "2026-01-03T10:00:00.000Z");
    assert_eq!(front.4.as_deref(), Some("front note"));

    let field: (String, String, String, Option<String>) =
        sqlx::query_as("SELECT id, name, type, options FROM custom_fields WHERE system_id = 'a'")
            .fetch_one(&pool)
            .await?;
    assert_ne!(field.0, "cf-old");
    assert_eq!(field.1, "Mood");
    assert_eq!(field.2, "select");
    let options: Value = serde_json::from_str(field.3.as_deref().expect("options stored"))?;
    assert_eq!(options, json!([{"label": "Red", "value": "red"}]));

    let member_value: (String, String, Option<String>) = sqlx::query_as(
        "SELECT member_id, field_id, value FROM member_field_values WHERE system_id = 'a'",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(member_value.0, *alpha_id);
    assert_eq!(member_value.1, field.0);
    assert_eq!(member_value.2.as_deref(), Some("red"));

    let link: (Option<String>, String, String, Option<String>) = sqlx::query_as(
        "SELECT member_id, provider, external_id, external_name
         FROM member_external_links WHERE system_id = 'a'",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(link.0.as_deref(), Some(alpha_id.as_str()));
    assert_eq!(link.1, "discord");
    assert_eq!(link.2, "ext-a");
    assert_eq!(link.3.as_deref(), Some("Ext A"));

    // Re-importing the same bundle dedupes by name (smart mode): both
    // members match their row and update in place; no new member appears.
    let again = import_bundle(&pool, "a", raw.as_bytes()).await?;
    assert_eq!(again.imported, 0);
    assert_eq!(again.updated, 2);
    assert_eq!(again.duplicates_detected, 2);
    let member_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM members WHERE system_id = 'a'")
            .fetch_one(&pool)
            .await?;
    assert_eq!(member_count, 2);

    // Malformed input is refused with the exact TS messages, before any
    // write: invalid JSON and a shape without a members array.
    let invalid_json = import_bundle(&pool, "a", b"not json").await.unwrap_err();
    assert!(matches!(invalid_json, ImportError::InvalidJson));
    assert_eq!(
        invalid_json.to_string(),
        "Invalid JSON file. Choose a Solara export or a member array."
    );
    let invalid_shape = import_bundle(&pool, "a", br#"{"hello": 1}"#)
        .await
        .unwrap_err();
    assert!(matches!(invalid_shape, ImportError::InvalidFormat));
    assert_eq!(
        invalid_shape.to_string(),
        "Invalid file format. Expected a Solara export ({ members: [...] }) or a bare member array ([...])."
    );
    let member_count_after: i64 =
        sqlx::query_scalar("SELECT count(*) FROM members WHERE system_id = 'a'")
            .fetch_one(&pool)
            .await?;
    assert_eq!(member_count_after, 2);

    // Owner B is completely untouched: exactly the seeded rows remain.
    for (table, expected_id) in [
        ("members", "m-b1"),
        ("front_entries", "fe-b"),
        ("system_notes", "n-b"),
        ("custom_fields", "cf-b"),
        ("member_field_values", "v-b"),
        ("member_external_links", "l-b"),
    ] {
        let rows: Vec<String> =
            sqlx::query_scalar(&format!("SELECT id FROM {table} WHERE system_id = 'b'"))
                .fetch_all(&pool)
                .await?;
        assert_eq!(rows, vec![expected_id.to_string()], "{table}");
    }
    let b_name: String = sqlx::query_scalar("SELECT name FROM members WHERE id = 'm-b1'")
        .fetch_one(&pool)
        .await?;
    assert_eq!(b_name, "Beta One");

    // A dependent write fails after members have already been inserted.
    sqlx::query("ALTER TABLE system_notes ADD CHECK (system_id <> 'rollback-test')")
        .execute(&pool)
        .await?;
    assert!(matches!(
        import_bundle(&pool, "rollback-test", raw.as_bytes()).await,
        Err(ImportError::Database(_))
    ));
    let partial: i64 =
        sqlx::query_scalar("SELECT count(*) FROM members WHERE system_id = 'rollback-test'")
            .fetch_one(&pool)
            .await?;
    assert_eq!(partial, 0, "failed bundle left partially imported members");

    Ok(())
}
