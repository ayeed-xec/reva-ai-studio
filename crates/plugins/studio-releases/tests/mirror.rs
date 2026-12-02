use studio_releases::{ReleaseState, Releases};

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
