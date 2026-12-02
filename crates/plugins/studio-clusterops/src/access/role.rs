use serde::{Deserialize, Serialize};

pub(crate) const INFERENCE_PROJECT: &str = "Inference";
pub(crate) const FINETUNE_PROJECT: &str = "Fine-Tuning";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProjectRole {
    InferenceStudent,
    InferenceResearcher,
    InferenceAllTiers,
    FinetuneResearcher,
}

impl ProjectRole {
    pub(crate) const ALL: [Self; 4] = [
        Self::InferenceStudent,
        Self::InferenceResearcher,
        Self::InferenceAllTiers,
        Self::FinetuneResearcher,
    ];

    pub(crate) fn rancher_name(self) -> &'static str {
        match self {
            Self::InferenceStudent => "Inference Student",
            Self::InferenceResearcher => "Inference Researcher",
            Self::InferenceAllTiers => "Inference - All Tiers",
            Self::FinetuneResearcher => "Finetune Researcher",
        }
    }

    pub(crate) fn project_name(self) -> &'static str {
        match self {
            Self::FinetuneResearcher => FINETUNE_PROJECT,
            _ => INFERENCE_PROJECT,
        }
    }

    pub(crate) fn plain(self) -> &'static str {
        match self {
            Self::InferenceStudent => "Can use the student model",
            Self::InferenceResearcher => "Can use the researcher model",
            Self::InferenceAllTiers => "Can use both the student and the researcher models",
            Self::FinetuneResearcher => "Can fine-tune",
        }
    }

    pub(crate) fn matches(self, template_name: &str) -> bool {
        let lowered = template_name.trim().to_lowercase();
        let name = lowered.strip_prefix("vllm ").unwrap_or(&lowered);
        name == self.rancher_name().to_lowercase()
    }

    pub(crate) fn is_researcher_level(self) -> bool {
        matches!(
            self,
            Self::InferenceResearcher | Self::InferenceAllTiers | Self::FinetuneResearcher
        )
    }
}

pub(crate) fn global_role_words(id: &str) -> String {
    match id {
        "admin" => "Administrator".to_owned(),
        "user" => "Standard User".to_owned(),
        "user-base" => "User-Base (basic sign-in only)".to_owned(),
        other => other.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_the_rancher_names_of_the_four_roles_with_or_without_the_vllm_prefix() {
        assert!(ProjectRole::InferenceAllTiers.matches("vLLM Inference - All Tiers"));
        assert!(ProjectRole::InferenceAllTiers.matches("Inference - All Tiers"));
        assert!(ProjectRole::FinetuneResearcher.matches(" finetune researcher "));
        assert!(!ProjectRole::InferenceStudent.matches("Inference Researcher"));
    }
}
