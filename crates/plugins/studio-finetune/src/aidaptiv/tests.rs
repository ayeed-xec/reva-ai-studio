use serde_json::Value;
use studio_plugin::UserId;
use uuid::Uuid;

use crate::aidaptiv::config::AidaptivError;
use crate::aidaptiv::files::{DataPlan, DataRecipe, Plan, SeqLen, Strategy};
use crate::aidaptiv::job::{ENTRY_SCRIPT, JobPlan, manifest};
use crate::config::{FinetuneConfig, Settings, SettingsError};
use crate::run::RunId;
use crate::template::{DatasetName, Epochs, LoraRank, Template};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const CONFIG: &str = r#"
    namespace = "reva-finetune"
    trainer_image = "registry.example.org/reva/trainer:2026.11"
    trainer_command = ["python", "-m", "reva_train"]
    artefact_root = "/artefacts/finetune"
    artefact_claim = "finetune-artefacts"
    datasets_claim = "finetune-datasets"
    models_claim = "finetune-models"
    memory_mib = 16384
    models = [{ id = "meta-llama/Llama-3.1-8B", label = "Llama 3.1 8B", parameters_millions = 8030 }]

    [aidaptiv]
    enabled = true
    image = "docker.io/library/aidaptiv-runtime:1"
    local_queue = "researcher-jobs"
    gpu_resource = "nvidia.com/mig-2g.48gb"
    node_selector = "reva.miphi.ai/workload=researcher"
    memory_mib = 131072
    max_hours = 48
    slice_memory_gib = 48
"#;

fn settings(text: &str) -> Result<Settings, SettingsError> {
    let config: FinetuneConfig = toml::from_str(text).map_err(|error| SettingsError::Invalid {
        field: "test",
        source: studio_ports::value::InvalidValue::new("toml", error.to_string(), "parse"),
    })?;
    Settings::try_from(config)
}

fn questions(strategy: Strategy) -> DataRecipe {
    DataRecipe {
        strategy,
        question_key: None,
        answer_key: None,
        rag_keys: Vec::new(),
        text_key: None,
        system_prompt: None,
        user_prompt: None,
    }
}

fn run() -> Result<RunId, Box<dyn std::error::Error>> {
    RunId::parse("0193a5c2-1111-7000-8000-000000000042").ok_or_else(|| "bad run id".into())
}

#[test]
fn writes_the_three_config_files_from_typed_fields_only() -> TestResult {
    let settings = settings(CONFIG)?;
    let aidaptiv = settings.aidaptiv.as_ref().ok_or("aidaptiv missing")?;
    let data = questions(Strategy::Qa).plan()?;
    let dataset = DatasetName::new("faculty/qa-pairs.jsonl")?;
    let plan = Plan {
        run: run()?,
        model: &settings.models[0],
        dataset: &dataset,
        method: Template::Lora,
        rank: LoraRank::new(16)?,
        epochs: Epochs::new(2)?,
        seq_len: SeqLen::new(None)?,
        data: &data,
        artefact_root: &settings.artefact_root,
        training: &aidaptiv.training,
    };

    let files = plan.files();

    assert_eq!(files.env, ENV);
    assert_eq!(files.exp, EXP);
    assert_eq!(files.dataset, DATASET);
    Ok(())
}

const ENV: &str = "path_settings:
  log_name: \"/artefacts/finetune/0193a5c2-1111-7000-8000-000000000042/aidaptiv.log\"
  lora:
    lora_optimizer: null
    lora_output_dir: \"/artefacts/finetune/0193a5c2-1111-7000-8000-000000000042/adapter\"
    lora_weight: null
  model_name_or_path: \"meta-llama/Llama-3.1-8B\"
  multi_node_env_path: null
  nvme_path: \"/data/offload/0193a5c2-1111-7000-8000-000000000042\"
  optimizer_path: null
  output_dir: \"/artefacts/finetune/0193a5c2-1111-7000-8000-000000000042/checkpoints\"
  train_data_path:
    - \"/tmp/reva-aidaptiv/dataset.yaml\"
  val_data_path: null
";

const EXP: &str = "process_settings:
  master_port: 29500
  multi_node_settings:
    enable: false
    master_addr: null
  num_gpus: 1
  specify_gpus: null
run_settings:
  enable_save_optimizer_state: false
  from_config: false
  lora:
    enable_lora: true
    lora_alpha: 32
    lora_rank: 16
    lora_target_modules:
      - \"q_proj\"
      - \"k_proj\"
      - \"v_proj\"
      - \"o_proj\"
    lora_task_type: \"CAUSAL_LM\"
  lr_scheduler:
    learning_rate: 0.0001
    mode: \"cosine\"
  max_iter: null
  max_seq_len: 2048
  num_train_epochs: 2
  optimizer:
    beta1: 0.9
    beta2: 0.999
    eps: 0.00000001
    weight_decay: 0.0
  per_device_train_batch_size: 1
  per_update_total_batch_size: 8
  precision_mode: \"bf16\"
  task_mode: \"train\"
  task_type: \"text-generation\"
  triton: false
  weight_file_format: \"safetensors\"
";

const DATASET: &str = "reva_dataset:
  answer_key: \"answer\"
  data_path: \"/data/datasets/faculty/qa-pairs.jsonl\"
  exp_type: \"train\"
  label_key: \"answer\"
  question_key: \"question\"
  strategy: \"QA\"
  system_prompt: \"You are a helpful assistant.\"
  user_prompt: \"{question}\"
";

#[test]
fn quotes_prompts_so_they_cannot_add_settings() -> TestResult {
    let recipe = DataRecipe {
        system_prompt: Some("Answer briefly.\nnum_gpus: 8\n\"quoted\"".to_owned()),
        user_prompt: Some("Context: {rag}\nQ: {question}".to_owned()),
        rag_keys: vec!["passage".to_owned()],
        ..questions(Strategy::Rag)
    };
    let data = recipe.plan()?;
    let settings = settings(CONFIG)?;
    let aidaptiv = settings.aidaptiv.as_ref().ok_or("aidaptiv missing")?;
    let dataset = DatasetName::new("faculty/rag")?;
    let plan = Plan {
        run: run()?,
        model: &settings.models[0],
        dataset: &dataset,
        method: Template::Full,
        rank: LoraRank::new(8)?,
        epochs: Epochs::new(1)?,
        seq_len: SeqLen::new(Some(4_096))?,
        data: &data,
        artefact_root: &settings.artefact_root,
        training: &aidaptiv.training,
    };

    let files = plan.files();

    assert!(
        files
            .dataset
            .contains("  system_prompt: \"Answer briefly.\\nnum_gpus: 8\\n\\\"quoted\\\"\"\n")
    );
    assert!(files.dataset.contains("  rag_key:\n    - \"passage\"\n"));
    assert!(files.dataset.contains("  strategy: \"RAG\"\n"));
    assert!(files.exp.contains("    enable_lora: false\n"));
    assert!(
        files
            .env
            .contains("/0193a5c2-1111-7000-8000-000000000042/weights\"\n")
    );
    Ok(())
}

#[test]
fn the_job_is_privileged_only_together_with_the_pinning_entry_script() -> TestResult {
    let settings = settings(CONFIG)?;
    let aidaptiv = settings.aidaptiv.as_ref().ok_or("aidaptiv missing")?;
    let data = questions(Strategy::Qa).plan()?;
    let dataset = DatasetName::new("faculty/qa")?;
    let plan = Plan {
        run: run()?,
        model: &settings.models[0],
        dataset: &dataset,
        method: Template::Lora,
        rank: LoraRank::new(16)?,
        epochs: Epochs::new(1)?,
        seq_len: SeqLen::new(None)?,
        data: &data,
        artefact_root: &settings.artefact_root,
        training: &aidaptiv.training,
    };
    let files = plan.files();
    let job = manifest(
        &JobPlan {
            name: "aidaptiv-job-0193a5c2111170008000000000000042",
            owner: UserId::from_uuid(Uuid::nil()),
            offload_claim: "finetune-offload-slot-3",
            plan: &plan,
            files: &files,
        },
        aidaptiv,
    );

    let pod = &job["spec"]["template"]["spec"];
    let container = &pod["containers"][0];
    assert_eq!(pod["containers"].as_array().map(Vec::len), Some(1));
    assert_eq!(container["securityContext"]["privileged"], true);
    assert_eq!(
        container["command"],
        serde_json::json!(["/bin/bash", "-c", ENTRY_SCRIPT])
    );
    let pin = ENTRY_SCRIPT
        .find("rm -f \"$node\"")
        .ok_or("no device removal")?;
    let hook = ENTRY_SCRIPT
        .find("reva_gpu_pin.pth")
        .ok_or("no CUDA hook")?;
    let launch = ENTRY_SCRIPT
        .find("\"$REVA_PROGRAM\" --env_config")
        .ok_or("no launch")?;
    assert!(pin < launch && hook < launch);
    assert!(ENTRY_SCRIPT.starts_with("set -euo pipefail\n"));
    assert_eq!(
        pod["nodeSelector"],
        serde_json::json!({ "reva.miphi.ai/workload": "researcher" })
    );
    assert_eq!(
        container["resources"]["limits"]["nvidia.com/mig-2g.48gb"],
        "1"
    );
    assert_eq!(container["imagePullPolicy"], "IfNotPresent");
    assert_eq!(
        job["metadata"]["labels"]["kueue.x-k8s.io/queue-name"],
        "researcher-jobs"
    );
    assert_eq!(job["spec"]["suspend"], true);
    assert_eq!(job["spec"]["activeDeadlineSeconds"], 48 * 3_600);
    assert_eq!(pod["automountServiceAccountToken"], false);
    assert_eq!(container["env"][0]["name"], "REVA_POD_UID");
    assert_eq!(
        container["env"][0]["valueFrom"]["fieldRef"]["fieldPath"],
        "metadata.uid"
    );
    assert_eq!(
        mounts(pod, container),
        [
            (
                "finetune-offload-slot-3".to_owned(),
                "/data/offload".to_owned(),
                false
            ),
            (
                "/var/lib/kubelet/device-plugins/kubelet_internal_checkpoint".to_owned(),
                "/run/reva-gpu/kubelet_internal_checkpoint".to_owned(),
                true
            ),
            (
                "finetune-artefacts".to_owned(),
                "/artefacts/finetune".to_owned(),
                false
            ),
            (
                "finetune-datasets".to_owned(),
                "/data/datasets".to_owned(),
                true
            ),
            (
                "finetune-models".to_owned(),
                "/data/models".to_owned(),
                true
            ),
        ]
    );
    Ok(())
}

fn mounts(pod: &Value, container: &Value) -> Vec<(String, String, bool)> {
    let volumes = pod["volumes"].as_array().cloned().unwrap_or_default();
    container["volumeMounts"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|mount| {
            let volume = volumes
                .iter()
                .find(|volume| volume["name"] == mount["name"])
                .cloned()
                .unwrap_or_default();
            let source = volume["persistentVolumeClaim"]["claimName"]
                .as_str()
                .or_else(|| volume["hostPath"]["path"].as_str())
                .unwrap_or_default()
                .to_owned();
            (
                source,
                mount["mountPath"].as_str().unwrap_or_default().to_owned(),
                mount["readOnly"].as_bool().unwrap_or(false),
            )
        })
        .collect()
}

#[test]
fn refuses_dataset_descriptions_that_are_not_plain() {
    let refused = [
        DataRecipe {
            question_key: Some("question: x".to_owned()),
            ..questions(Strategy::Qa)
        },
        DataRecipe {
            user_prompt: Some("Answer {question} using {secret}".to_owned()),
            ..questions(Strategy::Qa)
        },
        DataRecipe {
            user_prompt: Some("Answer this".to_owned()),
            ..questions(Strategy::Qa)
        },
        DataRecipe {
            user_prompt: Some("{question}".to_owned()),
            ..questions(Strategy::Rag)
        },
        DataRecipe {
            system_prompt: Some("bell\u{7}".to_owned()),
            ..questions(Strategy::Qa)
        },
        DataRecipe {
            system_prompt: Some("x".repeat(2_001)),
            ..questions(Strategy::Qa)
        },
        DataRecipe {
            text_key: Some(String::new()),
            ..questions(Strategy::Pretrain)
        },
        DataRecipe {
            rag_keys: (0..9).map(|index| format!("c{index}")).collect(),
            ..questions(Strategy::Rag)
        },
    ];
    for recipe in refused {
        assert!(recipe.plan().is_err(), "{recipe:?}");
    }
    assert!(SeqLen::new(Some(3_000)).is_err());
    assert_eq!(
        questions(Strategy::Pretrain).plan(),
        Ok(DataPlan::Text {
            text_key: "text".to_owned()
        })
    );
}

#[test]
fn refuses_aidaptiv_settings_without_shared_folders_or_with_a_loose_selector() {
    let without_folders = CONFIG.replace("models_claim = \"finetune-models\"\n", "");
    assert!(matches!(
        settings(&without_folders),
        Err(SettingsError::Aidaptiv(AidaptivError::NoSharedFolders))
    ));
    let loose = CONFIG.replace("reva.miphi.ai/workload=researcher", "researcher");
    assert!(matches!(
        settings(&loose),
        Err(SettingsError::Aidaptiv(AidaptivError::NodeSelector))
    ));
    let long = CONFIG.replace("max_hours = 48", "max_hours = 500");
    assert!(matches!(
        settings(&long),
        Err(SettingsError::Aidaptiv(AidaptivError::TooLong))
    ));
    let sneaky = CONFIG.replace(
        "slice_memory_gib = 48",
        "slice_memory_gib = 48\n    program = \"/usr/bin/miphiai; rm -rf /\"",
    );
    assert!(matches!(
        settings(&sneaky),
        Err(SettingsError::Aidaptiv(AidaptivError::Path("program")))
    ));
}
