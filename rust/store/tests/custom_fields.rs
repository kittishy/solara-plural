use serde_json::json;
use solara_store::custom_fields::{
    CustomFieldOption, NewCustomField, create, delete, get, list,
    normalize_custom_field_description, normalize_custom_field_name, parse_custom_field_options,
    parse_custom_field_type, parse_stored_custom_field_options, serialize_custom_field_options,
    update,
};
use sqlx::postgres::PgPoolOptions;

#[test]
fn normalization_and_option_parsing_match_ts() {
    // normalizeCustomFieldName
    assert_eq!(
        normalize_custom_field_name(Some(&json!("  Hello \t\n World  "))).as_deref(),
        Some("Hello World")
    );
    assert_eq!(normalize_custom_field_name(Some(&json!(""))), None);
    assert_eq!(normalize_custom_field_name(Some(&json!("   "))), None);
    assert_eq!(normalize_custom_field_name(Some(&json!(42))), None);
    assert_eq!(normalize_custom_field_name(Some(&json!(null))), None);
    assert_eq!(normalize_custom_field_name(None), None);
    assert!(normalize_custom_field_name(Some(&json!("a".repeat(80)))).is_some());
    assert_eq!(
        normalize_custom_field_name(Some(&json!("a".repeat(81)))),
        None
    );
    // JS length is UTF-16 code units: 40 emoji are 80 units, 41 are 82.
    assert!(normalize_custom_field_name(Some(&json!("😀".repeat(40)))).is_some());
    assert_eq!(
        normalize_custom_field_name(Some(&json!("😀".repeat(41)))),
        None
    );

    // normalizeCustomFieldDescription
    assert_eq!(
        normalize_custom_field_description(Some(&json!("  hi there "))).as_deref(),
        Some("hi there")
    );
    assert_eq!(
        normalize_custom_field_description(Some(&json!("   "))),
        None
    );
    assert_eq!(normalize_custom_field_description(Some(&json!(null))), None);
    assert_eq!(normalize_custom_field_description(Some(&json!(42))), None);
    let long = normalize_custom_field_description(Some(&json!("x".repeat(200)))).unwrap();
    assert_eq!(long.encode_utf16().count(), 180);

    // parseCustomFieldType
    assert_eq!(
        parse_custom_field_type(Some("long_text")),
        Some("long_text")
    );
    assert_eq!(parse_custom_field_type(Some("bogus")), None);
    assert_eq!(parse_custom_field_type(Some("TEXT")), None);
    assert_eq!(parse_custom_field_type(None), None);

    // parseCustomFieldOptions over an array: strings and {label} objects,
    // trimmed, deduped by slug, non-string labels dropped.
    let parsed = parse_custom_field_options(Some(&json!([
        "First Choice",
        "second",
        "SECOND",
        "",
        "  spaced  out ",
        {"label": "From Object"},
        {"label": 12},
        {"nope": true},
        42,
        null,
        true,
    ])));
    assert_eq!(
        parsed,
        vec![
            CustomFieldOption {
                label: "First Choice".into(),
                value: "first-choice".into(),
            },
            CustomFieldOption {
                label: "second".into(),
                value: "second".into(),
            },
            CustomFieldOption {
                label: "spaced  out".into(),
                value: "spaced-out".into(),
            },
            CustomFieldOption {
                label: "From Object".into(),
                value: "from-object".into(),
            },
        ]
    );

    // Over a newline-separated string.
    assert_eq!(
        parse_custom_field_options(Some(&json!("Alpha\nBeta Gamma\n\n"))),
        vec![
            CustomFieldOption {
                label: "Alpha".into(),
                value: "alpha".into(),
            },
            CustomFieldOption {
                label: "Beta Gamma".into(),
                value: "beta-gamma".into(),
            },
        ]
    );
    assert!(parse_custom_field_options(Some(&json!(42))).is_empty());
    assert!(parse_custom_field_options(None).is_empty());

    // Slug falls back to the label when nothing alphanumeric remains.
    assert_eq!(
        parse_custom_field_options(Some(&json!(["!!!", "!!!"]))),
        vec![CustomFieldOption {
            label: "!!!".into(),
            value: "!!!".into(),
        }]
    );

    // Capped at 20 options; label sliced to 60 while the slug keeps all 61.
    let many: Vec<String> = (1..=25).map(|i| format!("Opt {i}")).collect();
    assert_eq!(parse_custom_field_options(Some(&json!(many))).len(), 20);
    let truncated = parse_custom_field_options(Some(&json!(["L".repeat(61)])));
    assert_eq!(truncated[0].label.encode_utf16().count(), 60);
    assert_eq!(truncated[0].value.encode_utf16().count(), 61);

    // parseStoredCustomFieldOptions: the stored value is recomputed from labels.
    assert!(parse_stored_custom_field_options(None).is_empty());
    assert!(parse_stored_custom_field_options(Some("")).is_empty());
    assert!(parse_stored_custom_field_options(Some("not json")).is_empty());
    assert_eq!(
        parse_stored_custom_field_options(Some(r#"[{"label":"A B","value":"wrong"}]"#)),
        vec![CustomFieldOption {
            label: "A B".into(),
            value: "a-b".into(),
        }]
    );
    assert_eq!(
        parse_stored_custom_field_options(Some(r#""X Y""#)),
        vec![CustomFieldOption {
            label: "X Y".into(),
            value: "x-y".into(),
        }]
    );

    // serializeCustomFieldOptions
    assert_eq!(serialize_custom_field_options(&[]), None);
    assert_eq!(
        serialize_custom_field_options(&[CustomFieldOption {
            label: "First Choice".into(),
            value: "first-choice".into(),
        }])
        .as_deref(),
        Some(r#"[{"label":"First Choice","value":"first-choice"}]"#)
    );
}

#[tokio::test]
#[ignore = "requires SOLARA_TEST_DATABASE_URL for a disposable PostgreSQL database"]
async fn custom_fields_lifecycle_is_owner_scoped() -> Result<(), Box<dyn std::error::Error>> {
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&std::env::var("SOLARA_TEST_DATABASE_URL")?)
        .await?;
    sqlx::raw_sql(
        r#"
        CREATE TEMP TABLE systems (id text PRIMARY KEY);
        CREATE TEMP TABLE custom_fields (id text PRIMARY KEY, system_id text NOT NULL,
            name text NOT NULL, description text, type text NOT NULL DEFAULT 'text',
            options text, sort_order int NOT NULL DEFAULT 0,
            created_at timestamp, updated_at timestamp);
        CREATE TEMP TABLE member_field_values (id text primary key, system_id text,
            member_id text, field_id text, value text, created_at timestamp, updated_at timestamp);
        INSERT INTO systems VALUES ('owner'), ('other');
        "#,
    )
    .execute(&pool)
    .await?;

    // TS POST resolution, mirrored from the handler: invalid type falls back
    // to "text"; options are parsed only for select fields.
    let text_type = parse_custom_field_type(Some("bogus")).unwrap_or("text");
    assert_eq!(text_type, "text");
    let text_field = create(
        &pool,
        "owner",
        &NewCustomField {
            name: normalize_custom_field_name(Some(&json!("  Birthday  "))).unwrap(),
            description: normalize_custom_field_description(Some(&json!("  when  "))),
            field_type: text_type.to_owned(),
            options: Vec::new(),
        },
    )
    .await?;
    assert_eq!(text_field.name, "Birthday");
    assert_eq!(text_field.system_id, "owner");
    assert_eq!(text_field.field_type, "text");
    assert_eq!(text_field.description.as_deref(), Some("when"));
    assert!(text_field.options.is_empty());
    assert_eq!(text_field.sort_order, 0);
    assert!(text_field.created_at.ends_with('Z'));
    assert!(text_field.updated_at.ends_with('Z'));
    let stored_options: Option<String> =
        sqlx::query_scalar("SELECT options FROM custom_fields WHERE id = $1")
            .bind(&text_field.id)
            .fetch_one(&pool)
            .await?;
    assert_eq!(stored_options, None);

    // A select field for the same owner gets the next sort_order, and its
    // options are stored as the serialize-semantics JSON string.
    let select_options = parse_custom_field_options(Some(&json!(["Red", "Blue"])));
    let select_field = create(
        &pool,
        "owner",
        &NewCustomField {
            name: "Color".into(),
            description: None,
            field_type: "select".into(),
            options: select_options.clone(),
        },
    )
    .await?;
    assert_eq!(select_field.sort_order, 1);
    assert_eq!(select_field.options, select_options);
    let stored_options: Option<String> =
        sqlx::query_scalar("SELECT options FROM custom_fields WHERE id = $1")
            .bind(&select_field.id)
            .fetch_one(&pool)
            .await?;
    assert_eq!(
        stored_options.as_deref(),
        Some(r#"[{"label":"Red","value":"red"},{"label":"Blue","value":"blue"}]"#)
    );

    // The other owner's sort sequence starts at 0 and lists stay isolated.
    let foreign = create(
        &pool,
        "other",
        &NewCustomField {
            name: "Foreign".into(),
            description: None,
            field_type: "text".into(),
            options: Vec::new(),
        },
    )
    .await?;
    assert_eq!(foreign.sort_order, 0);

    let owner_fields = list(&pool, "owner").await?;
    assert_eq!(owner_fields.len(), 2);
    assert_eq!(owner_fields[0].id, text_field.id);
    assert_eq!(owner_fields[1].id, select_field.id);
    assert_eq!(
        serde_json::to_value(&owner_fields[1])?,
        json!({
            "id": select_field.id,
            "systemId": "owner",
            "name": "Color",
            "description": null,
            "type": "select",
            "options": [
                {"label": "Red", "value": "red"},
                {"label": "Blue", "value": "blue"},
            ],
            "sortOrder": 1,
            "createdAt": owner_fields[1].created_at,
            "updatedAt": owner_fields[1].updated_at,
        })
    );
    // Response key order mirrors the TS spread of the schema row.
    let serialized = serde_json::to_string(&owner_fields[1])?;
    let keys = [
        "\"id\"",
        "\"systemId\"",
        "\"name\"",
        "\"description\"",
        "\"type\"",
        "\"options\"",
        "\"sortOrder\"",
        "\"createdAt\"",
        "\"updatedAt\"",
    ];
    let positions: Vec<usize> = keys
        .iter()
        .map(|key| serialized.find(key).unwrap())
        .collect();
    assert!(positions.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(list(&pool, "other").await?.len(), 1);
    assert!(list(&pool, "missing").await?.is_empty());
    assert!(get(&pool, "other", &select_field.id).await?.is_none());
    assert!(get(&pool, "owner", &select_field.id).await?.is_some());

    // Update replaces name/description/type/options for the owner only.
    let green = vec![CustomFieldOption {
        label: "Green".into(),
        value: "green".into(),
    }];
    let updated = update(
        &pool,
        "owner",
        &select_field.id,
        &NewCustomField {
            name: "Favourite colour".into(),
            description: Some("picked once".into()),
            field_type: "select".into(),
            options: green.clone(),
        },
    )
    .await?
    .unwrap();
    assert_eq!(updated.name, "Favourite colour");
    assert_eq!(updated.description.as_deref(), Some("picked once"));
    assert_eq!(updated.options, green);
    assert_eq!(updated.sort_order, 1);
    assert!(updated.updated_at.ends_with('Z'));
    let stored_options: Option<String> =
        sqlx::query_scalar("SELECT options FROM custom_fields WHERE id = $1")
            .bind(&select_field.id)
            .fetch_one(&pool)
            .await?;
    assert_eq!(
        stored_options.as_deref(),
        Some(r#"[{"label":"Green","value":"green"}]"#)
    );
    assert!(
        update(
            &pool,
            "other",
            &select_field.id,
            &NewCustomField {
                name: "Hijacked".into(),
                description: None,
                field_type: "text".into(),
                options: Vec::new(),
            },
        )
        .await?
        .is_none()
    );
    assert_eq!(
        get(&pool, "owner", &select_field.id).await?.unwrap().name,
        "Favourite colour"
    );

    // Delete removes the field and only its own member values, scoped by owner.
    sqlx::query(
        "INSERT INTO member_field_values VALUES
            ('v-select', 'owner', 'member-1', $1, 'red', now(), now()),
            ('v-text', 'owner', 'member-1', $2, 'hello', now(), now())",
    )
    .bind(&select_field.id)
    .bind(&text_field.id)
    .execute(&pool)
    .await?;
    assert!(!delete(&pool, "other", &select_field.id).await?);
    assert_eq!(list(&pool, "owner").await?.len(), 2);
    assert!(delete(&pool, "owner", &select_field.id).await?);
    assert!(!delete(&pool, "owner", &select_field.id).await?);
    let remaining: Vec<String> =
        sqlx::query_scalar("SELECT id FROM member_field_values ORDER BY id")
            .fetch_all(&pool)
            .await?;
    assert_eq!(remaining, vec!["v-text".to_string()]);
    let owner_fields = list(&pool, "owner").await?;
    assert_eq!(owner_fields.len(), 1);
    assert_eq!(owner_fields[0].id, text_field.id);

    // The next create reuses max(sort_order) + 1 within the owner.
    let recreated = create(
        &pool,
        "owner",
        &NewCustomField {
            name: "Again".into(),
            description: None,
            field_type: "text".into(),
            options: Vec::new(),
        },
    )
    .await?;
    assert_eq!(recreated.sort_order, 1);
    Ok(())
}
