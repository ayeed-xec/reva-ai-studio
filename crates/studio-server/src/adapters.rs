use std::sync::Arc;
use std::time::Duration;

use sqlx::PgPool;
use studio_auth::secret::{Credential, SecretFileError, SecretSource, SecretString};
use studio_booking::Booking;
use studio_booking::aidaptiv::{Aidaptiv, ClusterAccounts, Connect};
use studio_booking::desk::Desk;
use studio_booking::domain::cards::Card;
use studio_booking::domain::names::Minutes;
use studio_booking::grants::GrantBalance;
use studio_booking::reconcile::LastCheck;
use studio_booking::sessions::SessionTemplate;
use studio_booking::settings::{BookingConfig, Settings as BookingSettings};
use studio_cluster::jupyterhub::{HubSetupError, JupyterHub};
use studio_cluster::kubernetes::{ClusterClient, KubernetesCards, KubernetesFinetune};
use studio_cluster::prometheus::{InvalidEndpoint, PrometheusSource};
use studio_cluster::rancher::RancherClient;
use studio_cluster::vllm::{RouterConfig, RouterSetupError, RouterTimeouts, TierRoute, VllmRouter};
use studio_clusterops::Clusterops;
use studio_clusterops::config::{ClusteropsConfig, Console, ConsoleError};
use studio_compute::cards::CardOps;
use studio_compute::fakes::InMemoryCompute;
use studio_compute::finetune::FinetuneSpace;
use studio_compute::names::Namespace;
use studio_compute::provider::ComputeProvider;
use studio_datasets::{
    CALLBACK_PATH, Datasets, EntraApp, Intake, Library, OneDriveAccess, OneDriveSetupError,
    Settings as DatasetsSettings, SyncAccess, SyncSetupError,
};
use studio_finetune::Finetune;
use studio_finetune::config::Settings as FinetuneSettings;
use studio_gateway::{NoPrivateModels, PrivateModels};
use studio_grading::{DockerRunner, Grading, RemoteRunner, SubmissionRecords, SubmissionStandings};
use studio_kaggle::{
    DatasetShelf, Kaggle, NoLibrary, NoNotebooks, NotebookFolders, Settings as KaggleSettings,
};
use studio_labs::{DirectoryBlobStore, LabStandings};
use studio_messaging::config::{MessagingConfig, MessagingConfigError};
use studio_messaging::courier::Courier;
use studio_models::{Models, ModelsParts, Settings as ModelsSettings};
use studio_notebooks::{HubConnection, Notebooks};
use studio_observability::IntCounter;
use studio_observability::langfuse::{Langfuse, LangfuseSettings};
use studio_people::{ClassLists, GrantLedger};
use studio_plugin::{Plugin, SystemClock};
use studio_ports::blobs::BlobStore;
use studio_ports::datasets::{DatasetImports, DatasetLibrary};
use studio_ports::fakes::{InMemoryBlobStore, RecordedMetrics, ScriptedInference};
use studio_ports::fakes::{ScriptedGradingRunner, ScriptedRun};
use studio_ports::gpu::{GpuDevice, NodeName};
use studio_ports::grading::{GradingOutcome, GradingRunner};
use studio_ports::inference::{InferenceBackend, ModelId, Tier};
use studio_ports::labs::LabAccess;
use studio_ports::live_class::WorkProgress;
use studio_ports::metrics::MetricsSource;
use studio_ports::notifier::{ChannelName, Notifier};
use studio_ports::roster::Roster;
use studio_ports::submissions::Submissions;
use studio_ports::traces::{ModelTrace, ModelTraces};
use studio_ports::value::{InvalidValue, SecretText};
use studio_queue::Queue;
use studio_queue::config::Settings as QueueSettings;
use url::Url;

use crate::aidaptiv::RancherAccounts;
use crate::bookings::PgBookings;
use crate::config::{
    BlobsConfig, ComputeConfig, Config, GpuConfig, GradingConfig, GrantsConfig, InferenceConfig,
    LangfuseConfig, MetricsConfig, NotebooksConfig,
};
use crate::grants::{AllowanceGrants, ApprovedGrants};
use crate::kaggle::{IntakeShelf, LabFolderBridge};
use crate::live::{Clients, ClusterClients, Live};
use crate::not_set_up::{LibraryNotSetUp, PrometheusNotSetUp, RouterNotSetUp, SecretsNotSetUp};
use crate::notebooks::PgLabShelf;
use crate::private_models::PrivateEngines;
use crate::store;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const FAKE_CHAT_MODEL: &str = "fake-student-chat";

#[derive(Default)]
pub struct OneDriveLink {
    pub app: Option<EntraApp>,
    pub secrets: Option<Arc<dyn SecretSource>>,
}

pub use studio_planner::gpus::cluster::ClusterSource as GpuImportSource;

pub struct Ports {
    pub inference: Arc<dyn InferenceBackend>,
    pub metrics: Arc<dyn MetricsSource>,
    pub blobs: Arc<dyn BlobStore>,
    pub notifier: Arc<dyn Notifier>,
    pub teams_channels: Vec<ChannelName>,
    pub mail_ready: bool,
    pub roster: Arc<dyn Roster>,
    pub labs: Arc<dyn LabAccess>,
    pub submissions: Arc<dyn Submissions>,
    pub work: Arc<dyn WorkProgress>,
    pub pool: PgPool,
    pub placement: Option<Placement>,
    pub shares: Vec<(GpuDevice, String)>,
    pub gpu_import: studio_planner::gpus::cluster::ClusterSource,
    pub live: Clients,
    pub studio_url: Option<Url>,
}

pub struct Placement {
    pub compute: Arc<dyn ComputeProvider>,
    pub namespaces: Vec<Namespace>,
}

pub fn placement(config: Option<&ComputeConfig>) -> Result<Option<Placement>, AdapterError> {
    config
        .map(|config| {
            let namespaces = match config {
                ComputeConfig::Kubernetes(settings) => &settings.namespaces,
                ComputeConfig::Fake { namespaces } => namespaces,
            };
            Ok(Placement {
                compute: compute_provider(config)?,
                namespaces: namespaces
                    .iter()
                    .map(Namespace::new)
                    .collect::<Result<_, _>>()
                    .map_err(AdapterError::ComputeNamespace)?,
            })
        })
        .transpose()
}

#[derive(Debug, thiserror::Error)]
pub enum AdapterError {
    #[error("the cluster HTTP client could not be built: {0}")]
    HttpClient(#[from] reqwest::Error),
    #[error("telemetry.langfuse.secret_key_file: {0}")]
    LangfuseSecret(SecretFileError),
    #[error(
        "telemetry.langfuse.sample_rate must be from 0 to 1, such as 0.25 for one call in four"
    )]
    LangfuseSampleRate,
    #[error("metrics.token_file: {0}")]
    ClusterToken(#[from] SecretFileError),
    #[error("metrics.endpoint: {0}")]
    PrometheusEndpoint(#[from] InvalidEndpoint),
    #[error("{section}.token_file: {source}")]
    RouterToken {
        section: &'static str,
        source: SecretFileError,
    },
    #[error("{section}.embedding_models: {source}")]
    RouterEmbedding {
        section: &'static str,
        source: InvalidValue,
    },
    #[error("inference: {0}")]
    RouterEndpoint(#[from] RouterSetupError),
    #[error("inference.default_model: {0}")]
    RouterModel(InvalidValue),
    #[error("monitoring.gpus: {0}")]
    Gpu(InvalidValue),
    #[error("the fake inference model name is not valid: {0}")]
    FakeModel(InvalidValue),
    #[error(transparent)]
    Notifications(#[from] MessagingConfigError),
    #[error("studio.toml enables plugin {plugin}, which needs a [{section}] section")]
    NotConfigured {
        plugin: &'static str,
        section: &'static str,
    },
    #[error("compute: {0}")]
    Compute(#[from] studio_cluster::kubernetes::SettingsError),
    #[error("finetune.namespace: {0}")]
    FinetuneNamespace(String),
    #[error("compute.namespaces: {0}")]
    ComputeNamespace(InvalidValue),
    #[error("grading.image: {0}")]
    GradingImage(InvalidValue),
    #[error(transparent)]
    Booking(#[from] studio_booking::settings::SettingsError),
    #[error(transparent)]
    Finetune(#[from] studio_finetune::config::SettingsError),
    #[error(transparent)]
    Queue(#[from] studio_queue::config::SettingsError),
    #[error(transparent)]
    Clusterops(#[from] ConsoleError),
    #[error(
        "[booking.aidaptiv] enabled = true needs the clusterops plugin and its [clusterops] section, which hold the cluster address and the SSH connect details"
    )]
    AidaptivNeedsClusterops,
    #[error(
        "[[booking.cards]] lists a card that can be lent, which needs the clusterops plugin and its [clusterops] section to reach the cluster"
    )]
    CardsNeedClusterops,
    #[error(
        "[finetune.aidaptiv] needs [booking.aidaptiv] enabled = true and the clusterops plugin, which reach the aiDAPTIV SSD slots"
    )]
    AidaptivJobsNeedSessions,
    #[error("notebooks.hub.token_file: {0}")]
    NotebookHubToken(SecretFileError),
    #[error("notebooks.hub.url: {0}")]
    NotebookHub(#[from] HubSetupError),
    #[error(transparent)]
    Datasets(#[from] studio_datasets::SettingsError),
    #[error(transparent)]
    Models(#[from] studio_models::SettingsError),
    #[error("the Hugging Face client could not be set up: {0}")]
    ModelsHub(#[from] studio_models::HubError),
    #[error("plugin models needs the studio's sealed secret store")]
    ModelsSecrets,
    #[error(transparent)]
    DatasetsOneDrive(#[from] OneDriveSetupError),
    #[error("server.public_url cannot carry the OneDrive return address: {0}")]
    OneDriveRedirect(#[from] url::ParseError),
    #[error(transparent)]
    DatasetsSync(#[from] SyncSetupError),
    #[error(transparent)]
    Kaggle(#[from] studio_kaggle::SettingsError),
}

pub struct Optional {
    pub plugins: Vec<Box<dyn Plugin>>,
    pub private: Arc<dyn PrivateModels>,
    pub grader: Option<Arc<dyn GradingRunner>>,
    pub dataset_imports: Arc<dyn DatasetImports>,
}

pub fn optional_plugins(
    config: &mut Config,
    ports: &Ports,
    pool: &PgPool,
    onedrive: OneDriveLink,
) -> Result<Vec<Box<dyn Plugin>>, AdapterError> {
    optional_plugins_and_models(config, ports, pool, onedrive).map(|optional| optional.plugins)
}

pub fn optional_plugins_and_models(
    config: &mut Config,
    ports: &Ports,
    pool: &PgPool,
    onedrive: OneDriveLink,
) -> Result<Optional, AdapterError> {
    let mut plugins: Vec<Box<dyn Plugin>> = Vec::new();
    let mut private: Arc<dyn PrivateModels> = Arc::new(NoPrivateModels);
    let secrets = onedrive.secrets.clone();
    let (library, intake) = dataset_library(config, ports, pool, onedrive, &mut plugins)?;
    let dataset_imports = imports_of(intake.as_ref());
    let wants = |id: &str| config.plugins.enabled.iter().any(|enabled| enabled == id);
    let kaggle = wants("kaggle");
    let mut folders: Arc<dyn NotebookFolders> = Arc::new(NoNotebooks);
    let (grading, booking, finetune) = (wants("grading"), wants("booking"), wants("finetune"));
    let (queue, models) = (wants("queue"), wants("models"));
    let cluster_parts = cluster_console(
        wants("clusterops").then_some(&mut config.clusterops),
        config.booking.as_ref().filter(|_| booking),
        pool,
        secrets.clone(),
        &mut plugins,
        &ports.live.cluster,
    )?;
    if wants("notebooks") {
        let section = required(&mut config.notebooks, "notebooks", "notebooks")?;
        let notebooks = notebooks(section, ports, pool, Arc::clone(&library))?;
        folders = Arc::new(LabFolderBridge(notebooks.folders(Arc::new(SystemClock))));
        plugins.push(Box::new(notebooks));
    }
    if kaggle {
        plugins.push(Box::new(kaggle_plugin(
            config,
            ports,
            secrets.clone(),
            intake,
            folders,
        )?));
    }
    let grader = grading
        .then(|| grading_plugin(config, ports, &mut plugins))
        .transpose()?;
    if booking || finetune || queue || models {
        let first = [
            (booking, "booking"),
            (finetune, "finetune"),
            (queue, "queue"),
        ]
        .into_iter()
        .find_map(|(wanted, id)| wanted.then_some(id))
        .unwrap_or("models");
        let compute = match &ports.placement {
            Some(placement) => Arc::clone(&placement.compute),
            None => {
                compute_provider(config.compute.as_ref().ok_or(AdapterError::NotConfigured {
                    plugin: first,
                    section: "compute",
                })?)?
            }
        };
        let finetune_space = space_of(&cluster_parts);
        let mut sessions = None;
        let grants = config.grants.take().map(|g| grant_balance(&g, pool));
        if booking {
            let cluster = (cluster_parts, grants.clone());
            let (plugin, template) = booking_plugin(config, ports, &compute, cluster, finetune)?;
            sessions = Some(template);
            plugins.push(Box::new(plugin));
        }
        if finetune {
            plugins.push(Box::new(finetune_plugin(
                config,
                ports,
                bookings_for(pool, &compute, sessions.as_ref()),
                Arc::clone(&compute),
                Arc::clone(&library),
                finetune_space,
            )?));
        }
        if models {
            let plugin = models_plugin(
                config,
                ports,
                bookings_for(pool, &compute, sessions.as_ref()),
                Arc::clone(&compute),
                secrets,
            )?;
            private = Arc::new(PrivateEngines::new(plugin.engines(pool.clone()))?);
            plugins.push(Box::new(plugin));
        }
        if queue {
            plugins.push(Box::new(queue_plugin(
                config, pool, compute, grants, library,
            )?));
        }
    }
    Ok(Optional {
        plugins,
        private,
        grader,
        dataset_imports,
    })
}

fn grading_plugin(
    config: &mut Config,
    ports: &Ports,
    plugins: &mut Vec<Box<dyn Plugin>>,
) -> Result<Arc<dyn GradingRunner>, AdapterError> {
    let section = required(&mut config.grading, "grading", "grading")?;
    let runner = grading_runner(&section)?;
    plugins.push(Box::new(Grading::new(
        Arc::clone(&ports.blobs),
        Arc::clone(&runner),
        Arc::clone(&ports.roster),
    )));
    Ok(runner)
}

fn queue_plugin(
    config: &mut Config,
    pool: &PgPool,
    compute: Arc<dyn ComputeProvider>,
    grants: Option<Arc<dyn GrantBalance>>,
    library: Arc<dyn DatasetLibrary>,
) -> Result<Queue, AdapterError> {
    let settings = required(&mut config.queue, "queue", "queue")?;
    let grants = grants.ok_or(AdapterError::NotConfigured {
        plugin: "queue",
        section: "grants",
    })?;
    Ok(Queue::new(
        QueueSettings::try_from(settings)?,
        compute,
        Arc::new(PgBookings::new(pool.clone()).spending(grants)),
        library,
    ))
}

fn booking_plugin(
    config: &mut Config,
    ports: &Ports,
    compute: &Arc<dyn ComputeProvider>,
    ((aidaptiv, cards), grants): (ClusterParts, Option<Arc<dyn GrantBalance>>),
    finetune: bool,
) -> Result<(Booking, (SessionTemplate, Vec<Card>)), AdapterError> {
    let settings = required(&mut config.booking, "booking", "booking")?;
    let grants = grants.ok_or(AdapterError::NotConfigured {
        plugin: "booking",
        section: "grants",
    })?;
    let settings = BookingSettings::try_from(settings)?;
    let template = (settings.sessions.clone(), settings.cards.clone());
    let finetune = config
        .finetune
        .as_ref()
        .filter(|_| finetune)
        .map(|section| Namespace::new(section.namespace.clone()))
        .transpose()
        .map_err(|error| AdapterError::FinetuneNamespace(error.to_string()))?;
    Ok((
        Booking::new(Desk {
            settings,
            compute: Arc::clone(compute),
            metrics: Arc::clone(&ports.metrics),
            grants,
            last_check: Arc::new(LastCheck::default()),
            aidaptiv,
            cards,
            finetune,
        }),
        template,
    ))
}

fn finetune_plugin(
    config: &mut Config,
    ports: &Ports,
    bookings: PgBookings,
    compute: Arc<dyn ComputeProvider>,
    library: Arc<dyn DatasetLibrary>,
    space: Option<Arc<dyn FinetuneSpace>>,
) -> Result<Finetune, AdapterError> {
    let settings = required(&mut config.finetune, "finetune", "finetune")?;
    if settings
        .aidaptiv
        .as_ref()
        .is_some_and(|aidaptiv| aidaptiv.enabled)
        && space.is_none()
    {
        return Err(AdapterError::AidaptivJobsNeedSessions);
    }
    Ok(Finetune::new(
        FinetuneSettings::try_from(settings)?,
        compute,
        Arc::new(bookings),
        Arc::clone(&ports.metrics),
        Arc::clone(&ports.roster),
        library,
        space,
    ))
}

fn bookings_for(
    pool: &PgPool,
    compute: &Arc<dyn ComputeProvider>,
    sessions: Option<&(SessionTemplate, Vec<Card>)>,
) -> PgBookings {
    match sessions {
        Some((template, cards)) => PgBookings::new(pool.clone())
            .closing_sessions(Arc::clone(compute), template.clone())
            .lending(cards.clone()),
        None => PgBookings::new(pool.clone()),
    }
}

fn models_plugin(
    config: &mut Config,
    ports: &Ports,
    bookings: PgBookings,
    compute: Arc<dyn ComputeProvider>,
    secrets: Option<Arc<dyn SecretSource>>,
) -> Result<Models, AdapterError> {
    let settings = required(&mut config.models, "models", "models")?;
    Ok(Models::new(
        ModelsSettings::try_from(settings)?,
        ModelsParts {
            compute,
            bookings: Arc::new(bookings),
            secrets: secrets.ok_or(AdapterError::ModelsSecrets)?,
            inference: Arc::clone(&ports.inference),
        },
    )?)
}

fn cluster_console(
    section: Option<&mut Option<ClusteropsConfig>>,
    booking: Option<&BookingConfig>,
    pool: &PgPool,
    secrets: Option<Arc<dyn SecretSource>>,
    plugins: &mut Vec<Box<dyn Plugin>>,
    cluster: &ClusterClients,
) -> Result<ClusterParts, AdapterError> {
    let wants_aidaptiv = booking.is_some_and(|section| section.aidaptiv.enabled);
    let wants_cards = booking.is_some_and(|section| section.cards.iter().any(|card| card.lendable));
    let Some(section) = section else {
        return if wants_aidaptiv {
            Err(AdapterError::AidaptivNeedsClusterops)
        } else if wants_cards {
            Err(AdapterError::CardsNeedClusterops)
        } else {
            Ok((None, None))
        };
    };
    let section = required(section, "clusterops", "clusterops")?;
    let fine_tuning = wants_aidaptiv
        .then(|| aidaptiv(&section, pool, cluster))
        .transpose()?;
    let card_ops = wants_cards.then(|| card_ops(&section)).transpose()?;
    let console = Live::new(Arc::new(console(section, secrets)?));
    plugins.push(Box::new(Clusterops::sharing(console.shared())));
    let _ = cluster.console.set(console);
    Ok((fine_tuning, card_ops))
}

fn space_of((aidaptiv, _): &ClusterParts) -> Option<Arc<dyn FinetuneSpace>> {
    aidaptiv
        .as_ref()
        .map(|aidaptiv| Arc::clone(&aidaptiv.space))
}

fn card_ops(section: &ClusteropsConfig) -> Result<Arc<dyn CardOps>, AdapterError> {
    let token = section.token_file.read().map_err(ConsoleError::from)?;
    let cluster = ClusterClient::new(&section.api_url, token)?;
    Ok(Arc::new(KubernetesCards::new(
        cluster,
        section.serving.helper_image.clone(),
    )))
}

fn console(
    section: ClusteropsConfig,
    secrets: Option<Arc<dyn SecretSource>>,
) -> Result<Console, AdapterError> {
    let console = Console::connect(section)?;
    Ok(match secrets {
        Some(secrets) => console.with_secrets(secrets),
        None => console,
    })
}

type ClusterParts = (Option<Aidaptiv>, Option<Arc<dyn CardOps>>);

type AidaptivClients = (Arc<dyn FinetuneSpace>, Arc<dyn ClusterAccounts>);

fn aidaptiv_clients(
    section: &ClusteropsConfig,
    pool: &PgPool,
) -> Result<AidaptivClients, AdapterError> {
    let token = || section.token_file.read().map_err(ConsoleError::from);
    let cluster = ClusterClient::new(&section.api_url, token()?)?;
    let rancher = RancherClient::new(&section.rancher_url, token()?)?;
    Ok((
        Arc::new(KubernetesFinetune::new(cluster)),
        Arc::new(RancherAccounts::new(pool.clone(), rancher)),
    ))
}

fn aidaptiv(
    section: &ClusteropsConfig,
    pool: &PgPool,
    cluster: &ClusterClients,
) -> Result<Aidaptiv, AdapterError> {
    let (space, accounts) = aidaptiv_clients(section, pool)?;
    let (space, accounts) = (Live::new(space), Live::new(accounts));
    let _ = cluster.space.set(space.clone());
    let _ = cluster.accounts.set(accounts.clone());
    Ok(Aidaptiv {
        space: Arc::new(space),
        accounts: Arc::new(accounts),
        connect: Connect {
            host: section.session_host.clone(),
            port: section.session_port,
        },
    })
}

fn kaggle_plugin(
    config: &mut Config,
    ports: &Ports,
    secrets: Option<Arc<dyn SecretSource>>,
    intake: Option<Intake>,
    folders: Arc<dyn NotebookFolders>,
) -> Result<Kaggle, AdapterError> {
    let settings = KaggleSettings::try_from(config.kaggle.take().unwrap_or_default())?;
    let shelf: Arc<dyn DatasetShelf> = match intake {
        Some(intake) => Arc::new(IntakeShelf(intake)),
        None => Arc::new(NoLibrary),
    };
    Ok(Kaggle::new(
        settings,
        secrets.unwrap_or_else(|| Arc::new(SecretsNotSetUp)),
        shelf,
        folders,
        Arc::clone(&ports.blobs),
    )?)
}

fn required<T>(
    slot: &mut Option<T>,
    plugin: &'static str,
    section: &'static str,
) -> Result<T, AdapterError> {
    slot.take()
        .ok_or(AdapterError::NotConfigured { plugin, section })
}

fn imports_of(intake: Option<&Intake>) -> Arc<dyn DatasetImports> {
    match intake {
        Some(intake) => Arc::new(intake.clone()),
        None => Arc::new(LibraryNotSetUp),
    }
}

fn dataset_library(
    config: &mut Config,
    ports: &Ports,
    pool: &PgPool,
    onedrive: OneDriveLink,
    plugins: &mut Vec<Box<dyn Plugin>>,
) -> Result<(Arc<dyn DatasetLibrary>, Option<Intake>), AdapterError> {
    if !config
        .plugins
        .enabled
        .iter()
        .any(|enabled| enabled == "datasets")
    {
        return Ok((Arc::new(LibraryNotSetUp), None));
    }
    let section = required(&mut config.datasets, "datasets", "datasets")?;
    let settings = DatasetsSettings::try_from(section)?;
    let library = Arc::new(Library::new(
        pool.clone(),
        &settings,
        Arc::clone(&ports.roster),
    ));
    let intake = Intake::new(pool.clone(), &settings, Arc::new(SystemClock));
    let access = match (onedrive.app, onedrive.secrets) {
        (Some(app), Some(secrets)) => Some(OneDriveAccess {
            app,
            redirect: config.server.public_url.join(CALLBACK_PATH)?,
            secrets,
        }),
        _ => None,
    };
    let mirrored = settings.claim().is_some() || settings.aidaptiv_claim().is_some();
    let mut datasets = Datasets::new(settings, Arc::clone(&ports.roster), access)?;
    match (&config.compute, mirrored) {
        (Some(compute), true) => {
            datasets = datasets.with_sync(SyncAccess {
                compute: match &ports.placement {
                    Some(placement) => Arc::clone(&placement.compute),
                    None => compute_provider(compute)?,
                },
                public_url: config.server.public_url.clone(),
            })?;
        }
        (None, true) => tracing::warn!(
            "datasets are not copied to the GPU cluster: [datasets] names a claim but studio.toml has no [compute] section, so jobs that name a dataset wait"
        ),
        (_, false) => {}
    }
    plugins.push(Box::new(datasets));
    Ok((library, Some(intake)))
}

fn notebooks(
    config: NotebooksConfig,
    ports: &Ports,
    pool: &PgPool,
    library: Arc<dyn DatasetLibrary>,
) -> Result<Notebooks, AdapterError> {
    let hub = match (config.hub, config.server_origin) {
        (Some(hub), Some(origin)) => Some((hub, origin)),
        (Some(_), None) => {
            tracing::warn!(
                "notebooks that need a server are off: [notebooks] has a hub but no server_origin. Give notebook servers a host name of their own, under the Studio address, such as server_origin = \"https://notebooks.aistudio.reva.edu.in\"; until then every lab runs in the browser"
            );
            None
        }
        (None, _) => None,
    };
    let hub = hub
        .map(|(hub, origin)| -> Result<HubConnection, AdapterError> {
            let http = reqwest::Client::builder()
                .connect_timeout(CONNECT_TIMEOUT)
                .build()?;
            let token =
                SecretString::from_file(&hub.token_file).map_err(AdapterError::NotebookHubToken)?;
            Ok(HubConnection {
                runtime: Arc::new(JupyterHub::new(http, &hub.url, &token)?),
                url: hub.url,
                origin,
            })
        })
        .transpose()?;
    Ok(Notebooks::new(
        Arc::new(PgLabShelf::new(pool.clone())),
        Arc::clone(&ports.blobs),
        Arc::clone(&ports.roster),
        config.browser_assets,
        hub,
        library,
    )?
    .seating_with(Arc::new(crate::seats::PlannerSeats::new(
        pool.clone(),
        Arc::new(crate::planner::PlannerDirectory),
    ))))
}

fn compute_provider(config: &ComputeConfig) -> Result<Arc<dyn ComputeProvider>, AdapterError> {
    match config {
        ComputeConfig::Kubernetes(settings) => Ok(Arc::new(settings.connect()?)),
        ComputeConfig::Fake { namespaces } => Ok(Arc::new(InMemoryCompute::new(
            namespaces
                .iter()
                .map(Namespace::new)
                .collect::<Result<Vec<_>, _>>()
                .map_err(AdapterError::ComputeNamespace)?,
        ))),
    }
}

fn grading_runner(config: &GradingConfig) -> Result<Arc<dyn GradingRunner>, AdapterError> {
    match config {
        GradingConfig::Docker { image } => Ok(Arc::new(
            DockerRunner::new(image).map_err(AdapterError::GradingImage)?,
        )),
        GradingConfig::Service { address, at_once } => {
            let runner = RemoteRunner::new(address);
            Ok(Arc::new(match at_once {
                Some(at_once) => runner.at_most(*at_once),
                None => runner,
            }))
        }
        GradingConfig::Fake => Ok(Arc::new(ScriptedGradingRunner::new(|run| ScriptedRun {
            takes: Duration::ZERO,
            outcome: GradingOutcome::Checked {
                executed: run.notebook.clone(),
                checks: Vec::new(),
            },
        }))),
    }
}

fn grant_balance(config: &GrantsConfig, pool: &PgPool) -> Arc<dyn GrantBalance> {
    match config {
        GrantsConfig::Fake {
            student_minutes,
            researcher_minutes,
        } => Arc::new(AllowanceGrants::new(
            Minutes::new(*student_minutes),
            Minutes::new(*researcher_minutes),
        )),
        GrantsConfig::Approved => Arc::new(ApprovedGrants::new(
            GrantLedger::new(pool.clone()),
            Arc::new(SystemClock),
        )),
    }
}

impl Ports {
    pub fn from_config(
        inference: Option<&InferenceConfig>,
        metrics: Option<&MetricsConfig>,
        blobs: &BlobsConfig,
        notifications: &MessagingConfig,
        pool: &PgPool,
    ) -> Result<Self, AdapterError> {
        let http = http()?;
        let courier = Courier::from_config(notifications, http.clone())?;
        let roster: Arc<dyn Roster> = Arc::new(ClassLists::new(pool.clone()));
        let live = Clients::of(
            inference_backend(inference, http.clone())?,
            metrics_source(metrics, http)?,
        );
        Ok(Self {
            inference: Arc::new(live.inference.clone()),
            metrics: Arc::new(live.metrics.clone()),
            live,
            blobs: blob_store(blobs),
            teams_channels: courier.teams_channels(),
            mail_ready: courier.sends_mail(),
            notifier: Arc::new(courier),
            labs: Arc::new(LabStandings::new(pool.clone(), Arc::clone(&roster))),
            submissions: Arc::new(SubmissionRecords::new(pool.clone())),
            work: Arc::new(SubmissionStandings::new(pool.clone())),
            pool: pool.clone(),
            roster,
            placement: None,
            shares: Vec::new(),
            gpu_import: studio_planner::gpus::cluster::ClusterSource::in_cluster(),
            studio_url: None,
        })
    }
}

struct WithPeople {
    pool: PgPool,
    inner: Arc<dyn ModelTraces>,
}

impl ModelTraces for WithPeople {
    fn enabled(&self) -> bool {
        self.inner.enabled()
    }

    fn captures_content(&self) -> bool {
        self.inner.captures_content()
    }

    fn record(&self, mut trace: ModelTrace) {
        if !self.inner.enabled() {
            return;
        }
        let pool = self.pool.clone();
        let inner = Arc::clone(&self.inner);
        tokio::spawn(async move {
            match store::trace_people(&pool, trace.user).await {
                Ok((role, cohort)) => {
                    trace.role = role;
                    trace.cohort = cohort;
                }
                Err(error) => {
                    tracing::warn!(%error, request = %trace.id, "the role and batch of a traced call could not be read");
                }
            }
            inner.record(trace);
        });
    }
}

pub fn with_people(pool: PgPool, traces: Arc<dyn ModelTraces>) -> Arc<dyn ModelTraces> {
    Arc::new(WithPeople {
        pool,
        inner: traces,
    })
}

pub fn langfuse(
    settings: Option<LangfuseSettings>,
    dropped: IntCounter,
) -> Result<Arc<Langfuse>, AdapterError> {
    let http = reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .build()?;
    Ok(Langfuse::start(http, settings, dropped))
}

pub fn langfuse_settings(
    config: Option<&LangfuseConfig>,
) -> Result<Option<LangfuseSettings>, AdapterError> {
    config
        .map(|config| {
            if !(0.0..=1.0).contains(&config.sample_rate) {
                return Err(AdapterError::LangfuseSampleRate);
            }
            let secret = SecretString::from_file(&config.secret_key_file)
                .map_err(AdapterError::LangfuseSecret)?;
            Ok(LangfuseSettings {
                enabled: config.enabled,
                host: config.host.clone(),
                public_key: config.public_key.trim().to_owned(),
                secret_key: SecretText::new(secret.expose()),
                sample_rate: config.sample_rate,
                capture_content: config.capture_content,
            })
        })
        .transpose()
}

fn http() -> Result<reqwest::Client, reqwest::Error> {
    reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .build()
}

pub struct Fresh {
    inference: Arc<dyn InferenceBackend>,
    metrics: Arc<dyn MetricsSource>,
    compute: Option<Arc<dyn ComputeProvider>>,
    console: Option<Console>,
    aidaptiv: Option<AidaptivClients>,
}

pub fn fresh(
    config: &mut Config,
    clients: &Clients,
    pool: &PgPool,
    secrets: Arc<dyn SecretSource>,
) -> Result<Fresh, AdapterError> {
    let http = http()?;
    let section = config.clusterops.take();
    Ok(Fresh {
        inference: inference_backend(config.inference.as_ref(), http.clone())?,
        metrics: metrics_source(config.metrics.as_ref(), http)?,
        compute: match (&clients.compute, &config.compute) {
            (Some(_), Some(compute)) => Some(compute_provider(compute)?),
            _ => None,
        },
        aidaptiv: match (clients.cluster.space.get(), &section) {
            (Some(_), Some(section)) => Some(aidaptiv_clients(section, pool)?),
            _ => None,
        },
        console: match (clients.cluster.console.get(), section) {
            (Some(_), Some(section)) => Some(console(section, Some(secrets))?),
            _ => None,
        },
    })
}

impl Fresh {
    pub fn swap_into(self, clients: &Clients) {
        clients.inference.swap(self.inference);
        clients.metrics.swap(self.metrics);
        if let (Some(live), Some(compute)) = (&clients.compute, self.compute) {
            live.swap(compute);
        }
        if let (Some(live), Some(console)) = (clients.cluster.console.get(), self.console) {
            live.swap(Arc::new(console));
        }
        if let Some((space, accounts)) = self.aidaptiv {
            if let Some(live) = clients.cluster.space.get() {
                live.swap(space);
            }
            if let Some(live) = clients.cluster.accounts.get() {
                live.swap(accounts);
            }
        }
    }
}

fn blob_store(config: &BlobsConfig) -> Arc<dyn BlobStore> {
    match config {
        BlobsConfig::Directory { root } => Arc::new(DirectoryBlobStore::new(root)),
        BlobsConfig::Fake => Arc::new(InMemoryBlobStore::new()),
    }
}

pub fn share_names(booking: Option<&BookingConfig>) -> Vec<(GpuDevice, String)> {
    booking
        .map(|booking| booking.slices.as_slice())
        .unwrap_or_default()
        .iter()
        .filter_map(|slice| {
            let node = NodeName::new(slice.node.clone()).ok()?;
            let index = u32::from(slice.gpu);
            let device = match slice.mig_instance {
                Some(instance) => GpuDevice::mig(node, index, u32::from(instance)),
                None => GpuDevice::whole(node, index),
            };
            Some((device, slice.id.clone()))
        })
        .collect()
}

pub fn gpu_devices(gpus: &[GpuConfig]) -> Result<Vec<GpuDevice>, AdapterError> {
    gpus.iter()
        .map(|gpu| {
            let node = NodeName::new(gpu.node.clone()).map_err(AdapterError::Gpu)?;
            Ok(match gpu.mig_instance {
                Some(instance) => GpuDevice::mig(node, gpu.index, instance),
                None => GpuDevice::whole(node, gpu.index),
            })
        })
        .collect()
}

fn inference_backend(
    config: Option<&InferenceConfig>,
    http: reqwest::Client,
) -> Result<Arc<dyn InferenceBackend>, AdapterError> {
    match config {
        None => Ok(Arc::new(RouterNotSetUp)),
        Some(InferenceConfig::VllmRouter {
            endpoint,
            token_file,
            default_model,
            embedding_models,
            vision_models,
            researcher,
        }) => {
            let embedders: Vec<String> = embedding_models
                .iter()
                .chain(
                    researcher
                        .iter()
                        .flat_map(|section| &section.embedding_models),
                )
                .cloned()
                .collect();
            let readers = vision_models
                .iter()
                .map(|name| ModelId::new(name.clone()).map_err(AdapterError::RouterModel))
                .collect::<Result<Vec<_>, _>>()?;
            let student = tier_route("inference", endpoint, token_file, &embedders, &readers)?;
            let researcher = match researcher {
                Some(section) => tier_route(
                    "inference.researcher",
                    &section.endpoint,
                    &section.token_file,
                    &embedders,
                    &readers,
                )?,
                None => student.clone(),
            };
            let config = RouterConfig {
                student,
                researcher,
                timeouts: RouterTimeouts::default(),
            };
            let router = VllmRouter::new(http, config)?;
            Ok(Arc::new(match default_model {
                Some(name) => router.with_default_model(
                    ModelId::new(name.clone()).map_err(AdapterError::RouterModel)?,
                ),
                None => router,
            }))
        }
        Some(InferenceConfig::Fake) => {
            let model = ModelId::new(FAKE_CHAT_MODEL).map_err(AdapterError::FakeModel)?;
            Ok(Arc::new(
                ScriptedInference::new().with_chat_model(Tier::Student, model),
            ))
        }
    }
}

fn tier_route(
    section: &'static str,
    endpoint: &Url,
    token_file: &Credential,
    embedding_models: &[String],
    vision_models: &[ModelId],
) -> Result<TierRoute, AdapterError> {
    let token = token_file
        .read()
        .map_err(|source| AdapterError::RouterToken { section, source })?;
    Ok(TierRoute {
        base_url: endpoint.clone(),
        key: SecretText::new(token.expose()),
        embedding_models: embedding_models
            .iter()
            .map(|name| {
                ModelId::new(name.clone())
                    .map_err(|source| AdapterError::RouterEmbedding { section, source })
            })
            .collect::<Result<_, _>>()?,
        vision_models: vision_models.to_vec(),
    })
}

fn metrics_source(
    config: Option<&MetricsConfig>,
    http: reqwest::Client,
) -> Result<Arc<dyn MetricsSource>, AdapterError> {
    match config {
        None => Ok(Arc::new(PrometheusNotSetUp)),
        Some(MetricsConfig::Prometheus {
            endpoint,
            token_file,
        }) => Ok(Arc::new(PrometheusSource::new(
            http,
            endpoint,
            token_file.read()?,
        )?)),
        Some(MetricsConfig::Fake) => Ok(Arc::new(RecordedMetrics::new())),
    }
}
