use serde_json::{Map, Value, json};
use solara_store::member_sync::{
    DedupeMode, ExistingLink, ExistingMember, IntegrationTokenSecrets, MemberSyncError, SyncAction,
    SyncOperation, apply_import_sync, decrypt_integration_token, encrypt_integration_token,
    load_links, load_members, map_pluralkit_member, plan_export_to_pluralkit, plan_member_sync,
    read_persisted_token, sanitize_sync_options, upsert_persisted_token,
};
use sqlx::postgres::PgPoolOptions;
use std::collections::HashMap;

const SECRET: &str = "integration-secret";
// Vectors produced with Node's crypto using exactly the TS operations
// (HKDF-SHA256 derive for v2, plain SHA-256 for v1, AES-256-GCM, fixed IV
// 00..0b, secret above, plaintext `pk-token`): the Rust mirror must
// interoperate byte-for-byte with TS-written rows.
const TS_V2_VECTOR: &str = "v2.AAECAwQFBgcICQoL.G7fW87ixXM6oykzf7ONB9Q.ORIKrT1odvI";
const TS_V1_VECTOR: &str = "v1.AAECAwQFBgcICQoL.dSBGv3rr5iiL5ed7jyPljQ.M9L8kIrd6r4";

fn secrets() -> IntegrationTokenSecrets {
    IntegrationTokenSecrets::from_integration_secret(SECRET)
}

fn existing_member(id: &str, name: &str) -> ExistingMember {
    ExistingMember {
        id: id.to_owned(),
        system_id: "owner-a".to_owned(),
        name: name.to_owned(),
        pronouns: None,
        avatar_url: None,
        description: None,
        color: None,
        role: None,
        tags: None,
        notes: None,
        is_archived: 0,
    }
}

fn member_with(
    id: &str,
    name: &str,
    pronouns: Option<&str>,
    description: Option<&str>,
    color: Option<&str>,
) -> ExistingMember {
    ExistingMember {
        pronouns: pronouns.map(str::to_owned),
        description: description.map(str::to_owned),
        color: color.map(str::to_owned),
        ..existing_member(id, name)
    }
}

// ---------------------------------------------------------------------------
// Token crypto (pure)
// ---------------------------------------------------------------------------

#[test]
fn token_crypto_round_trips_and_hides_plaintext() {
    let stored = secrets().encrypt_integration_token("pk-token").unwrap();
    assert!(stored.starts_with("v2."));
    assert!(!stored.contains("pk-token"));
    assert_eq!(
        secrets().decrypt_integration_token(&stored).unwrap(),
        "pk-token"
    );
    // Fresh IV per message.
    let again = secrets().encrypt_integration_token("pk-token").unwrap();
    assert_ne!(stored, again);
}

#[test]
fn token_crypto_decrypts_ts_v1_and_v2_vectors() {
    assert_eq!(
        secrets().decrypt_integration_token(TS_V2_VECTOR).unwrap(),
        "pk-token"
    );
    assert_eq!(
        secrets().decrypt_integration_token(TS_V1_VECTOR).unwrap(),
        "pk-token"
    );
    // A wrong secret cannot read either vector.
    let wrong = IntegrationTokenSecrets::from_integration_secret("other-secret");
    assert!(wrong.decrypt_integration_token(TS_V2_VECTOR).is_err());
    assert!(wrong.decrypt_integration_token(TS_V1_VECTOR).is_err());
}

#[test]
fn token_crypto_rejects_malformed_and_tampered_payloads() {
    assert!(secrets().decrypt_integration_token("v2.bad").is_err());
    assert!(secrets().decrypt_integration_token("").is_err());
    assert!(
        secrets()
            .decrypt_integration_token("v9.AAECAwQFBgcICQoL.AAAA.AAAA")
            .is_err()
    );
    let stored = secrets().encrypt_integration_token("pk-token").unwrap();
    let mut parts: Vec<&str> = stored.split('.').collect();
    let tampered_tag = if parts[2].starts_with('A') {
        format!("B{}", &parts[2][1..])
    } else {
        format!("A{}", &parts[2][1..])
    };
    parts[2] = &tampered_tag;
    assert!(
        secrets()
            .decrypt_integration_token(&parts.join("."))
            .is_err()
    );
}

#[test]
fn token_crypto_secret_rules_match_ts() {
    // Production without INTEGRATIONS_TOKEN_SECRET fails closed, even with a
    // NEXTAUTH_SECRET present.
    let production = IntegrationTokenSecrets {
        nextauth_secret: Some("fallback".to_owned()),
        production: true,
        ..IntegrationTokenSecrets::default()
    };
    assert!(production.encrypt_integration_token("pk-token").is_err());

    // Outside production NEXTAUTH_SECRET is the primary fallback.
    let dev = IntegrationTokenSecrets {
        nextauth_secret: Some("next-secret".to_owned()),
        ..IntegrationTokenSecrets::default()
    };
    let stored = dev.encrypt_integration_token("dev-token").unwrap();
    assert!(stored.starts_with("v2."));
    assert_eq!(dev.decrypt_integration_token(&stored).unwrap(), "dev-token");

    // INTEGRATIONS_TOKEN_SECRET wins over NEXTAUTH_SECRET.
    let both = IntegrationTokenSecrets {
        integrations_token_secret: Some("primary".to_owned()),
        nextauth_secret: Some("fallback".to_owned()),
        ..IntegrationTokenSecrets::default()
    };
    let stored = both.encrypt_integration_token("test-token").unwrap();
    let primary_only = IntegrationTokenSecrets::from_integration_secret("primary");
    assert_eq!(
        primary_only.decrypt_integration_token(&stored).unwrap(),
        "test-token"
    );
}

#[test]
fn env_wrappers_do_not_panic_without_secrets() {
    // Presence depends on the ambient environment; the wrappers must agree
    // with an explicit from_env() read either way and never panic here.
    if let Ok(stored) = encrypt_integration_token("pk-token") {
        assert_eq!(decrypt_integration_token(&stored).unwrap(), "pk-token");
    }
}

// ---------------------------------------------------------------------------
// Planning (pure), mirroring scripts/member-sync-core.test.cjs
// ---------------------------------------------------------------------------

#[test]
fn plans_update_through_existing_external_link() {
    let mut existing = existing_member("local-a", "Aster");
    existing.system_id = "owner-a".to_owned();
    let links = vec![ExistingLink {
        id: "link-a".to_owned(),
        system_id: "owner-a".to_owned(),
        member_id: "local-a".to_owned(),
        provider: "pluralkit".to_owned(),
        external_id: "pk-uuid-a".to_owned(),
        external_secondary_id: Some("abcde".to_owned()),
        external_name: Some("Aster".to_owned()),
        metadata: None,
    }];
    let external = vec![map_pluralkit_member(&json!({
        "id": "abcde",
        "uuid": "pk-uuid-a",
        "name": "Aster",
        "pronouns": "they/them"
    }))];
    let options = sanitize_sync_options(Some(&json!({
        "overrideFields": {"pronouns": true}
    })));
    let plan = plan_member_sync(&[existing], &links, &external, &options);
    assert_eq!(plan.summary.create, 0);
    assert_eq!(plan.summary.update, 1);
    assert_eq!(plan.summary.fetched, 1);
    let operation = &plan.operations[0];
    assert_eq!(operation.action, SyncAction::Update);
    assert_eq!(operation.member_id.as_deref(), Some("local-a"));
    assert_eq!(operation.reason, "external-link");
    let patch = operation.patch.as_ref().expect("update has a patch");
    assert_eq!(patch.pronouns, Some(Some("they/them".to_owned())));
    assert_eq!(operation.changed_fields, ["pronouns"]);
}

#[test]
fn skips_ambiguous_local_duplicate_names() {
    let existing = vec![
        existing_member("local-a", "Aster"),
        existing_member("local-b", "aster "),
    ];
    let external = vec![map_pluralkit_member(&json!({
        "id": "abcde",
        "uuid": "pk-uuid-a",
        "name": "Aster"
    }))];
    let plan = plan_member_sync(&existing, &[], &external, &sanitize_sync_options(None));
    assert_eq!(plan.summary.create, 0);
    assert_eq!(plan.summary.skip, 1);
    assert_eq!(plan.operations[0].action, SyncAction::Skip);
    assert_eq!(plan.operations[0].reason, "ambiguous_existing_match");
    assert_eq!(
        plan.summary.skipped_reasons.get("ambiguous_existing_match"),
        Some(&1)
    );
}

#[test]
fn strict_dedupe_is_ambiguous_with_multiple_same_name_candidates() {
    let existing = vec![
        existing_member("local-a", "Aster"),
        existing_member("local-b", "Aster"),
    ];
    let external = vec![map_pluralkit_member(&json!({
        "id": "abcde",
        "uuid": "pk-uuid-a",
        "name": "Aster"
    }))];
    let options = sanitize_sync_options(Some(&json!({"dedupeMode": "strict"})));
    assert_eq!(options.dedupe_mode, DedupeMode::Strict);
    let plan = plan_member_sync(&existing, &[], &external, &options);
    assert_eq!(plan.summary.skip, 1);
    assert_eq!(plan.operations[0].reason, "ambiguous_existing_match");
}

#[test]
fn default_options_fill_empty_fields_but_do_not_overwrite() {
    let existing = vec![member_with(
        "local-a",
        "Aster",
        Some("they/them"),
        Some("Local description"),
        None,
    )];
    let external = vec![map_pluralkit_member(&json!({
        "id": "abcde",
        "uuid": "pk-uuid-a",
        "name": "Aster",
        "pronouns": "it/its",
        "description": "Remote description",
        "color": "A78BFA"
    }))];
    let plan = plan_member_sync(&existing, &[], &external, &sanitize_sync_options(None));
    assert_eq!(plan.summary.update, 1);
    let patch = plan.operations[0]
        .patch
        .as_ref()
        .expect("update has a patch");
    assert_eq!(patch.pronouns, None);
    assert_eq!(patch.description, None);
    assert_eq!(patch.color, Some(Some("#a78bfa".to_owned())));
}

#[test]
fn skips_duplicate_names_in_the_external_source() {
    let external = vec![
        map_pluralkit_member(&json!({"id": "sp-a", "uuid": "pk-a", "name": "Aster"})),
        map_pluralkit_member(&json!({"id": "sp-b", "uuid": "pk-b", "name": " aster "})),
    ];
    let plan = plan_member_sync(&[], &[], &external, &sanitize_sync_options(None));
    assert_eq!(plan.summary.create, 0);
    assert_eq!(plan.summary.skip, 2);
    assert_eq!(
        plan.summary.skipped_reasons.get("ambiguous_source_name"),
        Some(&2)
    );
}

#[test]
fn link_metadata_keeps_only_allowlisted_pluralkit_fields() {
    let mut external = map_pluralkit_member(&json!({
        "id": "pk-short",
        "uuid": "pk-uuid",
        "name": "Aster",
        "display_name": "Aster Prime",
        "birthday": "2000-01-01"
    }));
    let mut metadata = Map::new();
    metadata.insert("shortId".to_owned(), json!("pk-short"));
    metadata.insert("uuid".to_owned(), json!("pk-uuid"));
    metadata.insert("displayName".to_owned(), json!("Aster Prime"));
    metadata.insert("birthday".to_owned(), json!("2000-01-01"));
    metadata.insert("token".to_owned(), json!("should-not-persist"));
    metadata.insert("accessToken".to_owned(), json!("also-should-not-persist"));
    metadata.insert("nested".to_owned(), json!({"anything": true}));
    external.metadata = metadata;

    let plan = plan_member_sync(&[], &[], &[external], &sanitize_sync_options(None));
    assert_eq!(plan.summary.create, 1);
    let link = plan.operations[0].link.as_ref().expect("create has a link");
    let parsed: Value =
        serde_json::from_str(link.metadata.as_deref().expect("metadata string")).unwrap();
    assert_eq!(
        parsed,
        json!({
            "shortId": "pk-short",
            "uuid": "pk-uuid",
            "displayName": "Aster Prime",
            "birthday": "2000-01-01"
        })
    );
}

#[test]
fn export_plan_covers_linked_name_matched_new_and_archived() {
    let mut linked = member_with(
        "m-linked",
        "Aster",
        Some("they/them"),
        None,
        Some("#A78BFA"),
    );
    linked.avatar_url = Some("https://example.test/a.png".to_owned());
    let matched = existing_member("m-matched", "Briar");
    let fresh = existing_member("m-fresh", "Cedar");
    let mut archived = existing_member("m-archived", "Dogwood");
    archived.is_archived = 1;

    let links = vec![ExistingLink {
        id: "link-linked".to_owned(),
        system_id: "owner-a".to_owned(),
        member_id: "m-linked".to_owned(),
        provider: "pluralkit".to_owned(),
        external_id: "pk-uuid-linked".to_owned(),
        external_secondary_id: Some("abcde".to_owned()),
        external_name: Some("Aster".to_owned()),
        metadata: None,
    }];
    let mut pk_map = HashMap::new();
    pk_map.insert("briar".to_owned(), "pk-uuid-matched".to_owned());

    let plan = plan_export_to_pluralkit(&[linked, matched, fresh, archived], &links, &pk_map);
    assert_eq!(plan.summary.update, 2);
    assert_eq!(plan.summary.create, 1);
    assert_eq!(plan.summary.skip, 1);

    let linked_op = &plan.operations[0];
    assert_eq!(linked_op.action.as_str(), "update");
    assert_eq!(linked_op.reason, "linked");
    assert_eq!(linked_op.external_id, "pk-uuid-linked");
    let patch = linked_op.patch.as_ref().expect("linked has a patch");
    assert_eq!(patch.get("name"), Some(&json!("Aster")));
    assert_eq!(patch.get("display_name"), Some(&json!("Aster")));
    // Export colors drop the leading '#'.
    assert_eq!(patch.get("color"), Some(&json!("A78BFA")));
    assert_eq!(
        patch.get("avatar_url"),
        Some(&json!("https://example.test/a.png"))
    );
    assert_eq!(
        linked_op.changed_fields,
        ["name", "display_name", "color", "pronouns", "avatar_url"]
    );

    let matched_op = &plan.operations[1];
    assert_eq!(matched_op.reason, "linked_by_name");
    assert_eq!(matched_op.external_id, "pk-uuid-matched");
    assert_eq!(matched_op.member_id.as_deref(), Some("m-matched"));

    let fresh_op = &plan.operations[2];
    assert_eq!(fresh_op.action.as_str(), "create");
    assert_eq!(fresh_op.reason, "new_local_member");
    let payload = fresh_op.payload.as_ref().expect("create has a payload");
    assert_eq!(payload.get("name"), Some(&json!("Cedar")));
    assert_eq!(fresh_op.changed_fields, ["name"]);

    assert_eq!(plan.operations[3].action.as_str(), "skip");
    assert_eq!(plan.operations[3].reason, "archived");
}

// ---------------------------------------------------------------------------
// Database application (ignored PG test)
// ---------------------------------------------------------------------------

type MemberRow = (String, Option<String>, Option<String>, Option<String>);
type LinkRow = (String, String, Option<String>, Option<String>);
type FrontRow = (String, String, Option<String>, String);

async fn member_row(
    pool: &sqlx::PgPool,
    id: &str,
) -> Result<MemberRow, Box<dyn std::error::Error>> {
    Ok(
        sqlx::query_as("SELECT name, pronouns, description, color FROM members WHERE id = $1")
            .bind(id)
            .fetch_one(pool)
            .await?,
    )
}

async fn count(pool: &sqlx::PgPool, sql: &str) -> Result<i64, Box<dyn std::error::Error>> {
    Ok(sqlx::query_scalar(sql).fetch_one(pool).await?)
}

#[tokio::test]
#[ignore = "requires SOLARA_TEST_DATABASE_URL for a disposable PostgreSQL database"]
async fn apply_sync_plan_is_owner_scoped_and_idempotent() -> Result<(), Box<dyn std::error::Error>>
{
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&std::env::var("SOLARA_TEST_DATABASE_URL")?)
        .await?;
    sqlx::raw_sql(
        r#"
        CREATE TEMP TABLE members (
            id text PRIMARY KEY, system_id text NOT NULL, name text NOT NULL,
            pronouns text, avatar_url text, description text, color text,
            role text, tags text, notes text, is_archived int NOT NULL DEFAULT 0,
            created_at timestamp NOT NULL, updated_at timestamp NOT NULL
        );
        CREATE TEMP TABLE member_external_links (
            id text PRIMARY KEY, system_id text NOT NULL, member_id text NOT NULL,
            provider text NOT NULL, external_id text NOT NULL,
            external_secondary_id text, external_name text, metadata text,
            last_synced_at timestamp NOT NULL,
            created_at timestamp NOT NULL, updated_at timestamp NOT NULL
        );
        CREATE UNIQUE INDEX ux_member_external_links_provider_external
            ON member_external_links (system_id, provider, external_id);
        CREATE UNIQUE INDEX ux_member_external_links_member_provider
            ON member_external_links (system_id, member_id, provider);
        CREATE TEMP TABLE front_entries (
            id text PRIMARY KEY, system_id text NOT NULL, member_ids text NOT NULL,
            member_tiers text, started_at timestamp NOT NULL, ended_at timestamp,
            note text, created_at timestamp NOT NULL
        );
        CREATE TEMP TABLE system_integrations (
            id text PRIMARY KEY, system_id text NOT NULL, provider text NOT NULL,
            encrypted_token text NOT NULL,
            created_at timestamp NOT NULL, updated_at timestamp NOT NULL
        );
        CREATE UNIQUE INDEX ux_system_integrations_system_provider
            ON system_integrations (system_id, provider);
        INSERT INTO members (id, system_id, name, pronouns, is_archived, created_at, updated_at) VALUES
            ('m-existing', 'owner-a', 'Aster', NULL, 0, now(), now()),
            ('m-other', 'owner-b', 'Beta', NULL, 0, now(), now());
        "#,
    )
    .execute(&pool)
    .await?;

    let external = vec![
        map_pluralkit_member(&json!({
            "id": "abcde",
            "uuid": "pk-uuid-a",
            "name": "Aster",
            "pronouns": "they/them",
            "description": "Remote description",
            "color": "A78BFA"
        })),
        map_pluralkit_member(&json!({
            "id": "fghij",
            "uuid": "pk-uuid-b",
            "name": "Briar",
            "pronouns": "she/her"
        })),
    ];
    let front_started_at =
        chrono::NaiveDateTime::parse_from_str("2026-05-08T12:34:56", "%Y-%m-%dT%H:%M:%S")?;

    // First run: dedupe update for Aster, create for Briar, front starts.
    let members = load_members(&pool, "owner-a").await?;
    let links = load_links(&pool, "owner-a").await?;
    assert_eq!(members.len(), 1);
    let plan = plan_member_sync(&members, &links, &external, &sanitize_sync_options(None));
    assert_eq!(plan.summary.update, 1);
    assert_eq!(plan.summary.create, 1);
    let front = apply_import_sync(
        &pool,
        "owner-a",
        &plan.operations,
        &["pk-uuid-b".to_owned(), "pk-uuid-a".to_owned()],
        Some(front_started_at),
    )
    .await?;
    assert_eq!(front.status, "started");
    assert_eq!(front.remote_front_count, 2);
    assert_eq!(front.applied_member_count, 2);
    assert_eq!(front.reason.as_deref(), Some("applied_remote_front"));

    // Aster updated in place; Briar created under a fresh id.
    let aster = member_row(&pool, "m-existing").await?;
    assert_eq!(aster.0, "Aster");
    assert_eq!(aster.1.as_deref(), Some("they/them"));
    assert_eq!(aster.2.as_deref(), Some("Remote description"));
    assert_eq!(aster.3.as_deref(), Some("#a78bfa"));
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM members WHERE system_id = 'owner-a'"
        )
        .await?,
        2
    );
    let briar: (String, String, Option<String>) = sqlx::query_as(
        "SELECT id, name, pronouns FROM members WHERE system_id = 'owner-a' AND name = 'Briar'",
    )
    .fetch_one(&pool)
    .await?;
    let briar_id = briar.0;
    assert_ne!(briar_id, "m-existing");
    assert_eq!(briar.2.as_deref(), Some("she/her"));

    // Links point at the right members with allowlisted metadata only.
    let link_a: LinkRow = sqlx::query_as(
        "SELECT member_id, external_id, external_secondary_id, metadata
         FROM member_external_links WHERE system_id = 'owner-a' AND external_id = 'pk-uuid-a'",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(link_a.0, "m-existing");
    assert_eq!(link_a.2.as_deref(), Some("abcde"));
    let metadata: Value = serde_json::from_str(link_a.3.as_deref().expect("metadata")).unwrap();
    assert_eq!(metadata["shortId"], json!("abcde"));
    assert_eq!(metadata["uuid"], json!("pk-uuid-a"));
    let link_b: LinkRow = sqlx::query_as(
        "SELECT member_id, external_id, external_secondary_id, metadata
         FROM member_external_links WHERE system_id = 'owner-a' AND external_id = 'pk-uuid-b'",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(link_b.0, briar_id);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM member_external_links WHERE system_id = 'owner-a'"
        )
        .await?,
        2
    );

    // Front entry: remote order (Briar first), remote start time, TS note.
    let front_row: FrontRow = sqlx::query_as(
        "SELECT member_ids, note, member_tiers,
                to_char(started_at, 'YYYY-MM-DD\"T\"HH24:MI:SS.MS')
         FROM front_entries WHERE system_id = 'owner-a' AND ended_at IS NULL",
    )
    .fetch_one(&pool)
    .await?;
    let front_member_ids: Vec<String> = serde_json::from_str(&front_row.0).unwrap();
    assert_eq!(
        front_member_ids,
        [briar_id.clone(), "m-existing".to_owned()]
    );
    assert_eq!(front_row.1, "Synced from PluralKit");
    assert_eq!(front_row.2, None);
    assert_eq!(front_row.3, "2026-05-08T12:34:56.000");

    // Owner isolation: owner-b saw nothing and its member is untouched.
    assert_eq!(load_members(&pool, "owner-b").await?.len(), 1);
    let beta = member_row(&pool, "m-other").await?;
    assert_eq!(beta.0, "Beta");
    assert_eq!(beta.1, None);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM front_entries WHERE system_id = 'owner-b'"
        )
        .await?,
        0
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM member_external_links WHERE system_id = 'owner-b'"
        )
        .await?,
        0
    );

    // Persisted token: encrypted at rest, owner-scoped, replaceable.
    let token_secrets = secrets();
    upsert_persisted_token(
        &pool,
        &token_secrets,
        "owner-a",
        "pluralkit",
        "pk-secret-token",
    )
    .await?;
    let raw: (String,) = sqlx::query_as(
        "SELECT encrypted_token FROM system_integrations WHERE system_id = 'owner-a'",
    )
    .fetch_one(&pool)
    .await?;
    assert!(raw.0.starts_with("v2."));
    assert!(!raw.0.contains("pk-secret-token"));
    assert_eq!(
        read_persisted_token(&pool, &token_secrets, "owner-a", "pluralkit").await?,
        Some("pk-secret-token".to_owned())
    );
    assert_eq!(
        read_persisted_token(&pool, &token_secrets, "owner-b", "pluralkit").await?,
        None
    );
    let wrong = IntegrationTokenSecrets::from_integration_secret("wrong-secret");
    assert_eq!(
        read_persisted_token(&pool, &wrong, "owner-a", "pluralkit").await?,
        None
    );
    upsert_persisted_token(&pool, &token_secrets, "owner-a", "pluralkit", "pk-rotated").await?;
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM system_integrations WHERE system_id = 'owner-a'"
        )
        .await?,
        1
    );
    assert_eq!(
        read_persisted_token(&pool, &token_secrets, "owner-a", "pluralkit").await?,
        Some("pk-rotated".to_owned())
    );

    // Idempotent re-run: everything is `unchanged`, the front is already in
    // sync, and no new rows appear anywhere.
    let members = load_members(&pool, "owner-a").await?;
    let links = load_links(&pool, "owner-a").await?;
    let plan2 = plan_member_sync(&members, &links, &external, &sanitize_sync_options(None));
    assert_eq!(plan2.summary.unchanged, 2);
    assert_eq!(plan2.summary.create, 0);
    assert_eq!(plan2.summary.update, 0);
    let front2 = apply_import_sync(
        &pool,
        "owner-a",
        &plan2.operations,
        &["pk-uuid-b".to_owned(), "pk-uuid-a".to_owned()],
        Some(front_started_at),
    )
    .await?;
    assert_eq!(front2.status, "unchanged");
    assert_eq!(front2.reason.as_deref(), Some("already_in_sync"));
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM members WHERE system_id = 'owner-a'"
        )
        .await?,
        2
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM member_external_links WHERE system_id = 'owner-a'"
        )
        .await?,
        2
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM front_entries WHERE system_id = 'owner-a'"
        )
        .await?,
        1
    );

    // A foreign run cannot see owner-a's links: front sync skips and writes
    // nothing for owner-b.
    let foreign_front = apply_import_sync(
        &pool,
        "owner-b",
        &[],
        &["pk-uuid-a".to_owned()],
        Some(front_started_at),
    )
    .await?;
    assert_eq!(foreign_front.status, "skipped");
    assert_eq!(
        foreign_front.reason.as_deref(),
        Some("no_linked_members_for_front")
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM front_entries WHERE system_id = 'owner-b'"
        )
        .await?,
        0
    );

    // Conflicting links abort the transaction (TS 409) with no writes.
    sqlx::query(
        "INSERT INTO members (id, system_id, name, is_archived, created_at, updated_at)
         VALUES ('m-conflict', 'owner-a', 'Conflict', 0, now(), now())",
    )
    .execute(&pool)
    .await?;
    sqlx::query(
        "INSERT INTO member_external_links (id, system_id, member_id, provider, external_id, last_synced_at, created_at, updated_at)
         VALUES ('link-conflict', 'owner-a', 'm-conflict', 'pluralkit', 'pk-uuid-conflict', now(), now(), now())",
    )
    .execute(&pool)
    .await?;
    let conflicting = vec![SyncOperation {
        action: SyncAction::Update,
        provider: Some("pluralkit".to_owned()),
        external_id: Some("pk-uuid-conflict".to_owned()),
        external_secondary_id: None,
        name: Some("Aster".to_owned()),
        reason: "external-link".to_owned(),
        member_id: Some("m-existing".to_owned()),
        member: None,
        patch: Some(solara_store::member_sync::MemberPatch {
            pronouns: Some(Some("should-not-stick".to_owned())),
            ..solara_store::member_sync::MemberPatch::default()
        }),
        link: Some(solara_store::member_sync::LinkPayload {
            provider: "pluralkit".to_owned(),
            external_id: "pk-uuid-conflict".to_owned(),
            external_secondary_id: None,
            external_name: Some("Aster".to_owned()),
            metadata: None,
        }),
        changed_fields: vec!["pronouns".to_owned()],
    }];
    let outcome = apply_import_sync(&pool, "owner-a", &conflicting, &[], None).await;
    assert!(
        matches!(outcome, Err(MemberSyncError::ConflictingLinks)),
        "expected ConflictingLinks, got {outcome:?}"
    );
    // The whole transaction rolled back: the patch did not stick.
    let aster_after = member_row(&pool, "m-existing").await?;
    assert_eq!(aster_after.1.as_deref(), Some("they/them"));

    Ok(())
}
