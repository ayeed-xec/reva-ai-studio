use serde_json::json;
use studio_kaggle::{GPU, GPU_RUNS, IMPORT, USE};
use studio_plugin::{Features, Persona, Plugin};

use crate::support::{TestResult, studio};

#[tokio::test]
async fn gpu_runs_are_withheld_from_the_groups_the_administrator_leaves_out() -> TestResult {
    let studio = studio().await?;
    let plugin = &studio.plugin;
    let features = Features::new();

    for persona in [
        Persona::Student,
        Persona::Researcher,
        Persona::Faculty,
        Persona::Admin,
    ] {
        assert!(plugin.withheld(&features.policy(), persona).is_empty());
    }

    features.set(&GPU_RUNS, &json!("researchers"))?;
    assert_eq!(plugin.withheld(&features.policy(), Persona::Student), [GPU]);
    assert!(
        plugin
            .withheld(&features.policy(), Persona::Faculty)
            .is_empty()
    );
    assert!(
        plugin
            .withheld(&features.policy(), Persona::Researcher)
            .is_empty()
    );

    features.set(&GPU_RUNS, &json!("students"))?;
    assert!(
        plugin
            .withheld(&features.policy(), Persona::Student)
            .is_empty()
    );
    assert_eq!(
        plugin.withheld(&features.policy(), Persona::Researcher),
        [GPU]
    );

    features.set(&GPU_RUNS, &json!("nobody"))?;
    assert_eq!(plugin.withheld(&features.policy(), Persona::Admin), [GPU]);
    features.set(&IMPORT, &json!(false))?;
    assert_eq!(
        plugin.withheld(&features.policy(), Persona::Admin),
        [GPU, USE]
    );
    Ok(())
}
