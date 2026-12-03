use studio_releases::{ReleasePlan, ReleaseState, Releases};

#[test]
fn every_bundled_release_lists_its_features() -> Result<(), toml::de::Error> {
    let releases = Releases::bundled()?;

    for release in &releases.plan().releases {
        assert_ne!(release.features.len(), 0, "{}", release.id);
    }
    Ok(())
}

#[test]
fn a_plan_without_features_still_loads() -> Result<(), toml::de::Error> {
    let plan: ReleasePlan = toml::from_str(
        "[[releases]]\nid = \"R9\"\ntag = \"v9.0.0\"\ntheme = \"t\"\nwork_packages = \"w\"\ndemo = \"d\"\nstate = \"planned\"\n",
    )?;

    assert_eq!(plan.releases[0].features.len(), 0);
    Ok(())
}

const RELEASE_PLAN: &str = include_str!("../../../../docs/RELEASES.md");

fn summary_rows() -> Vec<Vec<String>> {
    RELEASE_PLAN
        .lines()
        .filter(|line| line.starts_with("| R") && line.contains("| v"))
        .map(|line| {
            line.trim_matches('|')
                .split('|')
                .map(|cell| cell.trim().to_owned())
                .collect()
        })
        .collect()
}

#[test]
fn bundled_releases_mirror_the_summary_table_in_the_release_plan() -> Result<(), toml::de::Error> {
    let releases = Releases::bundled()?;

    let bundled: Vec<Vec<String>> = releases
        .plan()
        .releases
        .iter()
        .map(|release| {
            vec![
                release.id.clone(),
                release.tag.clone(),
                release.theme.clone(),
                release.work_packages.clone(),
                release.demo.clone(),
            ]
        })
        .collect();
    assert_eq!(bundled, summary_rows());
    Ok(())
}

#[test]
fn a_later_release_is_never_further_along_than_an_earlier_one() -> Result<(), toml::de::Error> {
    let releases = Releases::bundled()?;

    let order = |state: ReleaseState| match state {
        ReleaseState::Released => 2,
        ReleaseState::InProgress => 1,
        ReleaseState::Planned => 0,
    };
    let states: Vec<i32> = releases
        .plan()
        .releases
        .iter()
        .map(|release| order(release.state))
        .collect();
    assert!(
        states.windows(2).all(|pair| pair[0] >= pair[1]),
        "{states:?}"
    );
    Ok(())
}
