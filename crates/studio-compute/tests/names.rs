use studio_compute::labels::Labels;
use studio_compute::names::{ImageRef, LabelKey, LabelValue, ResourceName, WorkloadName};

#[test]
fn gpu_resource_names_carry_their_vendor_prefix() {
    for accepted in [
        "nvidia.com/gpu",
        "nvidia.com/mig-2g.24gb",
        "nvidia.com/mig-4g.48gb",
        "cpu",
    ] {
        assert!(ResourceName::new(accepted).is_ok(), "refused {accepted:?}");
    }
    for refused in [
        "",
        "nvidia.com/",
        "/gpu",
        "Nvidia.com/gpu",
        "nvidia.com/mig 2g",
    ] {
        assert!(ResourceName::new(refused).is_err(), "accepted {refused:?}");
    }
}

#[test]
fn label_keys_and_values_follow_kubernetes_rules() {
    assert!(LabelKey::new("studio.reva.edu.in/booking").is_ok());
    assert!(LabelKey::new("studio.reva.edu.in/").is_err());
    assert!(LabelValue::new("").is_ok());
    assert!(LabelValue::new("b-1042").is_ok());
    assert!(LabelValue::new("-b").is_err());
    assert!(LabelValue::new("a".repeat(64)).is_err());
}

#[test]
fn workload_names_are_dns_labels() {
    assert!(WorkloadName::new("booking-b-1042").is_ok());
    assert!(WorkloadName::new("Booking_1042").is_err());
}

#[test]
fn image_references_have_no_spaces() {
    assert!(ImageRef::new("registry.example.org/reva/notebook:2026.1").is_ok());
    assert!(ImageRef::new("").is_err());
    assert!(ImageRef::new("reva notebook").is_err());
}

#[test]
fn labels_include_every_wanted_pair() -> Result<(), Box<dyn std::error::Error>> {
    let booking = LabelKey::new("studio.reva.edu.in/booking")?;
    let user = LabelKey::new("studio.reva.edu.in/user")?;
    let labels = Labels::new()
        .with(booking.clone(), LabelValue::new("b-1042")?)
        .with(user.clone(), LabelValue::new("r23cs0412")?);
    assert!(labels.includes(&Labels::new()));
    assert!(labels.includes(&Labels::new().with(booking.clone(), LabelValue::new("b-1042")?)));
    assert!(!labels.includes(&Labels::new().with(booking, LabelValue::new("b-9999")?)));
    assert!(!Labels::new().includes(&Labels::new().with(user, LabelValue::new("r23cs0412")?)));
    Ok(())
}
