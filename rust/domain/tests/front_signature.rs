use solara_domain::front::create_front_snapshot_signature;
use std::collections::BTreeMap;

// Literals computed from the TS algorithm in lib/front.ts (Node v22.19.0,
// `createFrontSnapshotSignature`, lib/__tests__/front-snapshot.test.ts base).
// 1_785_240_000_000 ms == new Date("2026-07-28T12:00:00.000Z").getTime().
const STARTED_MS: i64 = 1_785_240_000_000;

fn tiers(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(member, tier)| ((*member).to_owned(), (*tier).to_owned()))
        .collect()
}

fn sig(
    id: &str,
    member_ids: &[&str],
    member_tiers: Option<&BTreeMap<String, String>>,
    note: Option<&str>,
    started_at_ms: i64,
) -> String {
    let member_ids: Vec<String> = member_ids.iter().map(|id| (*id).to_owned()).collect();
    create_front_snapshot_signature(id, &member_ids, member_tiers, note, started_at_ms)
}

fn base_tiers() -> BTreeMap<String, String> {
    tiers(&[("member-a", "primary"), ("member-b", "cofront")])
}

#[test]
fn base_vector_matches_ts() {
    let signature = sig(
        "front-a",
        &["member-a", "member-b"],
        Some(&base_tiers()),
        Some("handoff"),
        STARTED_MS,
    );
    assert_eq!(signature, "v1-616e29a3d24a529f61f1ccc55d6e0173");
    assert_eq!(signature.len(), 35);
    // TS trims the note before signing and keeps member order as given.
    assert_eq!(
        sig(
            "front-a",
            &["member-a", "member-b"],
            Some(&base_tiers()),
            Some("  handoff  "),
            STARTED_MS,
        ),
        signature
    );
}

#[test]
fn tier_insertion_order_is_irrelevant() {
    let reversed = tiers(&[("member-b", "cofront"), ("member-a", "primary")]);
    assert_eq!(
        sig(
            "front-a",
            &["member-a", "member-b"],
            Some(&reversed),
            Some("handoff"),
            STARTED_MS,
        ),
        "v1-616e29a3d24a529f61f1ccc55d6e0173"
    );
}

#[test]
fn changes_with_role_note_membership_and_id() {
    let changed_role = tiers(&[("member-a", "primary"), ("member-b", "background")]);
    assert_eq!(
        sig(
            "front-a",
            &["member-a", "member-b"],
            Some(&changed_role),
            Some("handoff"),
            STARTED_MS,
        ),
        "v1-91eb2236a29fb89ae0a3cdc8059dd826"
    );
    assert_eq!(
        sig(
            "front-a",
            &["member-a", "member-b"],
            Some(&base_tiers()),
            Some("new handoff"),
            STARTED_MS,
        ),
        "v1-9ea189610b3e4b25e2415dd3cbe7ab11"
    );
    assert_eq!(
        sig(
            "front-a",
            &["member-a"],
            Some(&base_tiers()),
            Some("handoff"),
            STARTED_MS,
        ),
        "v1-4613262286d8f2868f3ada6c2f00edb2"
    );
    assert_eq!(
        sig(
            "front-b",
            &["member-a", "member-b"],
            Some(&base_tiers()),
            Some("handoff"),
            STARTED_MS,
        ),
        "v1-579aa3d8a6c6c6f4b920a8762f61fc28"
    );
}

#[test]
fn member_order_and_started_at_are_significant() {
    assert_eq!(
        sig(
            "front-a",
            &["member-b", "member-a"],
            Some(&base_tiers()),
            Some("handoff"),
            STARTED_MS,
        ),
        "v1-ef10c069c5683c75305cba83d23a7cf9"
    );
    assert_eq!(
        sig(
            "front-a",
            &["member-a", "member-b"],
            Some(&base_tiers()),
            Some("handoff"),
            STARTED_MS + 1_000,
        ),
        "v1-7435cb7684772282a5b40a38798521c6"
    );
}

#[test]
fn empty_tiers_none_and_empty_map_agree() {
    let empty = BTreeMap::new();
    for tiers_arg in [None, Some(&empty)] {
        assert_eq!(
            sig(
                "front-a",
                &["member-a", "member-b"],
                tiers_arg,
                Some("handoff"),
                STARTED_MS,
            ),
            "v1-4e2e368f8a4f7cebdb113671503cc37f"
        );
    }
}

#[test]
fn note_none_missing_and_blank_agree() {
    for note_arg in [None, Some(""), Some("   ")] {
        assert_eq!(
            sig(
                "front-a",
                &["member-a", "member-b"],
                Some(&base_tiers()),
                note_arg,
                STARTED_MS,
            ),
            "v1-2cb9674876925214b6c65fea6bf6a2d8"
        );
    }
}

#[test]
fn json_escaping_and_utf16_units_match_js() {
    assert_eq!(
        sig(
            "front-a",
            &["member-a", "member-b"],
            Some(&base_tiers()),
            Some("a \"quoted\" \n 🌞 handoff"),
            STARTED_MS,
        ),
        "v1-0cc46c94c88845f06dabc8cec3b494c4"
    );
}
