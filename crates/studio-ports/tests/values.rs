use std::time::Duration;

use studio_ports::blobs::BlobKey;
use studio_ports::gpu::NodeName;
use studio_ports::identity::{EmailAddress, Subject};
use studio_ports::inference::ModelId;
use studio_ports::metrics::RangeQuery;
use studio_ports::notebooks::HubUserName;
use studio_ports::notifier::ChannelName;
use studio_ports::value::{InvalidValue, SecretText, require_dns_label};
use time::OffsetDateTime;

#[test]
fn blob_keys_cannot_climb_out_of_the_store() {
    for refused in [
        "../etc/passwd",
        "labs/../../root",
        "/absolute/path",
        "labs//double",
        "labs/./here",
        "trailing/",
        "",
        "labs/with space",
        "labs\\windows",
    ] {
        assert!(BlobKey::new(refused).is_err(), "accepted {refused:?}");
    }
    assert!(BlobKey::new("labs/rag-basics/v1/data_2026.csv").is_ok());
}

#[test]
fn blob_keys_are_limited_to_512_characters() {
    assert!(BlobKey::new("a".repeat(512)).is_ok());
    assert!(BlobKey::new("a".repeat(513)).is_err());
}

#[test]
fn blob_key_containment_compares_whole_segments() -> Result<(), Box<dyn std::error::Error>> {
    let folder = BlobKey::new("labs/a")?;
    assert!(BlobKey::new("labs/a/v1/bundle.zip")?.is_within(&folder));
    assert!(!BlobKey::new("labs/ab/v1/bundle.zip")?.is_within(&folder));
    assert!(!folder.is_within(&folder));
    Ok(())
}

#[test]
fn joining_a_blob_key_validates_the_new_segment() -> Result<(), Box<dyn std::error::Error>> {
    let folder = BlobKey::new("labs/a")?;
    assert_eq!(folder.join("v2")?.as_str(), "labs/a/v2");
    assert!(folder.join("..").is_err());
    assert!(folder.join("v2/../../x").is_err());
    Ok(())
}

#[test]
fn hub_user_names_are_safe_path_segments() {
    for refused in [
        "",
        "../admin",
        "R23CS0412",
        "name/other",
        "-leading",
        "a".repeat(65).as_str(),
    ] {
        assert!(HubUserName::new(refused).is_err(), "accepted {refused:?}");
    }
    for accepted in ["r23cs0412", "asha.rao", "faculty_7", "x"] {
        assert!(HubUserName::new(accepted).is_ok(), "refused {accepted:?}");
    }
}

#[test]
fn dns_labels_follow_kubernetes_rules() {
    assert!(require_dns_label("namespace", "reva-inference").is_ok());
    assert!(require_dns_label("namespace", &"a".repeat(63)).is_ok());
    for refused in [
        "",
        "Reva",
        "reva_inference",
        "-reva",
        "reva-",
        &"a".repeat(64),
    ] {
        assert!(
            require_dns_label("namespace", refused).is_err(),
            "accepted {refused:?}"
        );
    }
}

#[test]
fn node_names_accept_dotted_names() {
    assert!(NodeName::new("worker-1.cluster.local").is_ok());
    assert!(NodeName::new("worker-1.").is_err());
}

#[test]
fn refusal_names_the_kind_and_the_value() {
    let refused = ChannelName::new("GPU Ops").err();
    assert_eq!(
        refused.as_ref().map(InvalidValue::kind),
        Some("channel name")
    );
    assert!(refused.is_some_and(|error| error.to_string().contains("GPU Ops")));
}

#[test]
fn email_addresses_need_a_local_part_and_a_dotted_domain() {
    for refused in [
        "",
        "@example.org",
        "name@",
        "name@localhost",
        "a@b@example.org",
        "a b@example.org",
        "name@.org",
    ] {
        assert!(EmailAddress::new(refused).is_err(), "accepted {refused:?}");
    }
    assert!(EmailAddress::new("lab-notices@example.org").is_ok());
}

#[test]
fn identifiers_refuse_blank_values() {
    assert!(Subject::new("   ").is_err());
    assert!(ModelId::new("").is_err());
    assert!(ModelId::new("two words").is_err());
}

#[test]
fn range_query_must_end_after_it_starts_and_step_forward() {
    let start = OffsetDateTime::UNIX_EPOCH;
    let hour = Duration::from_secs(3600);
    assert!(RangeQuery::new(start, start, Duration::from_secs(60)).is_err());
    assert!(RangeQuery::new(start + hour, start, Duration::from_secs(60)).is_err());
    assert!(RangeQuery::new(start, start + hour, Duration::ZERO).is_err());
    assert!(RangeQuery::new(start, start + hour, Duration::from_secs(60)).is_ok());
}

#[test]
fn secret_text_stays_out_of_debug_output() {
    let token = SecretText::new("hub-token-value");
    assert!(!format!("{token:?}").contains("hub-token-value"));
}
