use std::collections::BTreeMap;

use serde::Serialize;
use studio_ports::inference::{ModelKind, Tier};
use studio_ports::metrics::{PodName, Reading};

const INFERENCE_NAMESPACE: &str = "reva-inference";
const BOOKING_PREFIX: &str = "booking-";
const EXPERIMENT_PREFIX: &str = "experiment-";
const CLASS_FINETUNE_PREFIX: &str = "finetune-class-gpu-";
const FINETUNE_PREFIX: &str = "finetune-";
const NOTEBOOK_PREFIX: &str = "jupyter-";
const AIDAPTIV_JOB_PREFIX: &str = "aidaptiv-job-";
const EMBEDDER_MARK: &str = "embed";
const FREE_BELOW_BYTES: f64 = 1_073_741_824.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Use {
    Free,
    Serving,
    Booking,
    Training,
    Notebook,
    Other,
    Unknown,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Occupant {
    pub(crate) kind: Use,
    pub(crate) label: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ServedModels {
    by_tier: BTreeMap<(TierKey, KindKey), Vec<String>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum TierKey {
    Student,
    Researcher,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum KindKey {
    Chat,
    Embedding,
}

impl ServedModels {
    pub(crate) fn add(&mut self, tier: Tier, kind: ModelKind, model: String) {
        let tier = match tier {
            Tier::Student => TierKey::Student,
            Tier::Researcher => TierKey::Researcher,
        };
        let kind = match kind {
            ModelKind::Chat => KindKey::Chat,
            ModelKind::Embedding => KindKey::Embedding,
        };
        self.by_tier.entry((tier, kind)).or_default().push(model);
    }

    fn named(&self, tier: TierKey, kind: KindKey) -> Option<String> {
        let models = self.by_tier.get(&(tier, kind))?;
        match models.as_slice() {
            [] => None,
            [only] => Some(only.clone()),
            several => Some(several.join(" or ")),
        }
    }
}

pub(crate) fn describe(
    holders: &[PodName],
    used_bytes: Reading,
    served: &ServedModels,
) -> Occupant {
    let mut pods: Vec<&PodName> = Vec::with_capacity(holders.len());
    for holder in holders {
        if !pods
            .iter()
            .any(|seen| seen.namespace == holder.namespace && seen.pod == holder.pod)
        {
            pods.push(holder);
        }
    }
    let Some(first) = pods.first() else {
        return match used_bytes {
            Reading::Value(used) if used >= FREE_BELOW_BYTES => Occupant {
                kind: Use::Unknown,
                label: "In use, but no pod is named for it".to_owned(),
            },
            Reading::Value(_) => Occupant {
                kind: Use::Free,
                label: "Free".to_owned(),
            },
            Reading::NoData => Occupant {
                kind: Use::Unknown,
                label: "Not known: no memory reading".to_owned(),
            },
        };
    };
    let kind = one(first, served).0;
    let label = pods
        .iter()
        .map(|pod| one(pod, served).1)
        .collect::<Vec<_>>()
        .join(" and ");
    Occupant { kind, label }
}

pub(crate) fn started_by_studio(pod: &PodName) -> bool {
    pod.pod.starts_with(AIDAPTIV_JOB_PREFIX)
        || matches!(
            one(pod, &ServedModels::default()).0,
            Use::Serving | Use::Booking | Use::Training
        )
}

fn one(pod: &PodName, served: &ServedModels) -> (Use, String) {
    let name = pod.pod.as_str();
    if pod.namespace == INFERENCE_NAMESPACE {
        return (Use::Serving, serving(name, served));
    }
    if let Some(booking) = name.strip_prefix(BOOKING_PREFIX) {
        return (Use::Booking, format!("Researcher booking {booking}"));
    }
    if name.starts_with(EXPERIMENT_PREFIX) {
        return (Use::Training, format!("Queued research job ({name})"));
    }
    if name.starts_with(CLASS_FINETUNE_PREFIX) {
        return (Use::Training, format!("Class fine-tuning runner ({name})"));
    }
    if name.starts_with(FINETUNE_PREFIX) {
        return (Use::Training, format!("Fine-tuning run ({name})"));
    }
    if name.starts_with(NOTEBOOK_PREFIX) {
        return (Use::Notebook, format!("Notebook server ({name})"));
    }
    (Use::Other, format!("{}/{name}", pod.namespace))
}

fn serving(name: &str, served: &ServedModels) -> String {
    let tier = if name.starts_with("student-") {
        Some((TierKey::Student, "Student"))
    } else if name.starts_with("researcher-") {
        Some((TierKey::Researcher, "Researcher"))
    } else {
        None
    };
    let (kind, what) = if name.contains(EMBEDDER_MARK) {
        (KindKey::Embedding, "embedding model")
    } else {
        (KindKey::Chat, "chat model")
    };
    match tier {
        Some((key, title)) => match served.named(key, kind) {
            Some(models) => format!("{title} {what} ({models})"),
            None => format!("{title} {what}"),
        },
        None => format!("Model server ({name})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pod(namespace: &str, name: &str) -> PodName {
        PodName {
            namespace: namespace.to_owned(),
            pod: name.to_owned(),
            container: None,
        }
    }

    fn served() -> ServedModels {
        let mut served = ServedModels::default();
        served.add(Tier::Student, ModelKind::Chat, "Llama-3.2-1B".to_owned());
        served.add(
            Tier::Student,
            ModelKind::Embedding,
            "bge-small-en-v1.5".to_owned(),
        );
        served.add(Tier::Researcher, ModelKind::Chat, "Qwen2.5-32B".to_owned());
        served.add(
            Tier::Researcher,
            ModelKind::Chat,
            "Llama-3.1-70B".to_owned(),
        );
        served
    }

    #[test]
    fn a_student_engine_is_named_with_the_model_it_serves() {
        let holder = [pod(INFERENCE_NAMESPACE, "student-llm-5d9f7-x2k9q")];

        let occupant = describe(&holder, Reading::Value(4.0e10), &served());

        assert_eq!(
            occupant,
            Occupant {
                kind: Use::Serving,
                label: "Student chat model (Llama-3.2-1B)".to_owned(),
            }
        );
    }

    #[test]
    fn only_pods_the_studio_did_not_start_are_unattributed() {
        let studio = [
            pod(INFERENCE_NAMESPACE, "student-llm-5d9f7-x2k9q"),
            pod("reva-finetune", "finetune-class-gpu-0-abcde"),
            pod("reva-finetune", "finetune-0190c4a2"),
            pod("reva-sessions", "booking-0190c4a2"),
            pod("reva-research", "experiment-0190c4a2"),
            pod("reva-finetune", "aidaptiv-job-0190c4a2"),
        ];
        let others = [
            pod("reva-finetune", "aidaptiv-test-researcher"),
            pod("jupyterhub", "jupyter-asha"),
        ];

        assert!(studio.iter().all(started_by_studio));
        assert!(!others.iter().any(started_by_studio));
    }

    #[test]
    fn a_tier_with_several_models_lists_them_all() {
        let holder = [pod(INFERENCE_NAMESPACE, "researcher-llm-6c4f2-p8w1m")];

        let occupant = describe(&holder, Reading::Value(4.0e10), &served());

        assert_eq!(
            occupant.label,
            "Researcher chat model (Qwen2.5-32B or Llama-3.1-70B)"
        );
    }

    #[test]
    fn two_pods_on_one_gpu_are_both_named() {
        let holders = [
            pod(INFERENCE_NAMESPACE, "student-embed-7b9d-k2j4h"),
            pod(INFERENCE_NAMESPACE, "student-llm-5d9f7-x2k9q"),
        ];

        let occupant = describe(&holders, Reading::Value(4.0e10), &served());

        assert_eq!(
            occupant.label,
            "Student embedding model (bge-small-en-v1.5) and Student chat model (Llama-3.2-1B)"
        );
    }

    #[test]
    fn the_same_pod_seen_through_two_containers_is_named_once() {
        let holders = [
            PodName {
                container: Some("vllm".to_owned()),
                ..pod(INFERENCE_NAMESPACE, "student-llm-5d9f7-x2k9q")
            },
            PodName {
                container: Some("sidecar".to_owned()),
                ..pod(INFERENCE_NAMESPACE, "student-llm-5d9f7-x2k9q")
            },
        ];

        let occupant = describe(&holders, Reading::Value(4.0e10), &ServedModels::default());

        assert_eq!(occupant.label, "Student chat model");
    }

    #[test]
    fn bookings_jobs_and_notebooks_are_named_in_plain_words() {
        let cases = [
            (
                "reva-finetune",
                "booking-b-0193",
                Use::Booking,
                "Researcher booking b-0193",
            ),
            (
                "reva-finetune",
                "experiment-4f1c-1-x8k2p",
                Use::Training,
                "Queued research job (experiment-4f1c-1-x8k2p)",
            ),
            (
                "reva-finetune",
                "finetune-class-gpu-2",
                Use::Training,
                "Class fine-tuning runner (finetune-class-gpu-2)",
            ),
            (
                "jhub",
                "jupyter-s-1234",
                Use::Notebook,
                "Notebook server (jupyter-s-1234)",
            ),
            ("default", "cuda-test", Use::Other, "default/cuda-test"),
        ];
        for (namespace, name, kind, label) in cases {
            let occupant = describe(&[pod(namespace, name)], Reading::Value(1.0), &served());
            assert_eq!(
                occupant,
                Occupant {
                    kind,
                    label: label.to_owned()
                }
            );
        }
    }

    #[test]
    fn a_unit_without_pods_is_free_only_while_its_memory_is_empty() {
        let served = ServedModels::default();

        assert_eq!(describe(&[], Reading::Value(0.0), &served).kind, Use::Free);
        assert_eq!(
            describe(&[], Reading::Value(2.0e9), &served).kind,
            Use::Unknown
        );
        assert_eq!(describe(&[], Reading::NoData, &served).kind, Use::Unknown);
    }
}
