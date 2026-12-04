use serde::Serialize;
use studio_ports::datasets::DatasetSlug;
use time::Duration;

use crate::domain::Kind;

pub(crate) const MAX_ATTEMPTS: u32 = 6;
const FIRST_RETRY: Duration = Duration::minutes(1);
const LONGEST_RETRY: Duration = Duration::hours(1);
const AIDAPTIV_FOLDER: &str = "studio";
const MAX_PATH_PARTS: usize = 3;
const MAX_PART_CHARS: usize = 68;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Target {
    Cluster,
    Aidaptiv,
}

impl Target {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Cluster => "cluster",
            Self::Aidaptiv => "aidaptiv",
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        match text {
            "cluster" => Some(Self::Cluster),
            "aidaptiv" => Some(Self::Aidaptiv),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Copy,
    Remove,
}

impl Act {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Remove => "remove",
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        match text {
            "copy" => Some(Self::Copy),
            "remove" => Some(Self::Remove),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Pending,
    Running(Act),
    Done,
    Failed,
}

impl Phase {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running(_) => "running",
            Self::Done => "done",
            Self::Failed => "failed",
        }
    }

    pub(crate) fn running(self) -> Option<Act> {
        match self {
            Self::Running(act) => Some(act),
            _ => None,
        }
    }

    pub(crate) fn parse(state: &str, running: Option<&str>) -> Option<Self> {
        match (state, running.map(Act::parse)) {
            ("pending", None) => Some(Self::Pending),
            ("running", Some(Some(act))) => Some(Self::Running(act)),
            ("done", None) => Some(Self::Done),
            ("failed", None) => Some(Self::Failed),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Progress {
    pub(crate) want: Act,
    pub(crate) phase: Phase,
    pub(crate) attempts: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Finished {
    Keep(Progress),
    Forget,
}

impl Progress {
    pub(crate) fn wanting(want: Act) -> Self {
        Self {
            want,
            phase: Phase::Pending,
            attempts: 0,
        }
    }

    pub(crate) fn rewant(self, want: Act) -> Self {
        if want == self.want {
            return self;
        }
        Self {
            want,
            phase: match self.phase {
                Phase::Running(act) => Phase::Running(act),
                _ => Phase::Pending,
            },
            attempts: 0,
        }
    }

    pub(crate) fn due(self) -> bool {
        match self.phase {
            Phase::Pending => true,
            Phase::Failed => self.attempts < MAX_ATTEMPTS,
            Phase::Running(_) | Phase::Done => false,
        }
    }

    pub(crate) fn start(self) -> Option<Self> {
        self.due().then_some(Self {
            phase: Phase::Running(self.want),
            ..self
        })
    }

    pub(crate) fn finish(self, succeeded: bool) -> Finished {
        let Phase::Running(ran) = self.phase else {
            return Finished::Keep(self);
        };
        if ran != self.want {
            return Finished::Keep(Self::wanting(self.want));
        }
        match (succeeded, ran) {
            (true, Act::Remove) => Finished::Forget,
            (true, Act::Copy) => Finished::Keep(Self {
                phase: Phase::Done,
                attempts: 0,
                ..self
            }),
            (false, _) => Finished::Keep(Self {
                phase: Phase::Failed,
                attempts: self.attempts.saturating_add(1),
                ..self
            }),
        }
    }

    pub(crate) fn status(self) -> SyncStatus {
        match (self.want, self.phase) {
            (Act::Copy, Phase::Done) => SyncStatus::Ready,
            (Act::Copy, Phase::Failed) if self.attempts >= MAX_ATTEMPTS => SyncStatus::Failed,
            (Act::Copy, Phase::Failed) => SyncStatus::Retrying,
            (Act::Copy, _) => SyncStatus::Copying,
            (Act::Remove, _) => SyncStatus::Removing,
        }
    }
}

pub(crate) fn retry_after(attempts: u32) -> Duration {
    let doublings = attempts.saturating_sub(1).min(6);
    let wait = FIRST_RETRY * 2_i32.pow(doublings);
    if wait > LONGEST_RETRY {
        LONGEST_RETRY
    } else {
        wait
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SyncStatus {
    Copying,
    Ready,
    Retrying,
    Failed,
    Removing,
}

impl SyncStatus {
    pub(crate) fn words(self, target: Target) -> &'static str {
        match (target, self) {
            (Target::Cluster, Self::Ready) => "Ready for GPU jobs",
            (Target::Cluster, Self::Copying) => {
                "Being copied to the GPU cluster. Jobs that name it wait until it is ready."
            }
            (Target::Cluster, Self::Retrying) => {
                "The copy to the GPU cluster did not finish. The studio tries again by itself."
            }
            (Target::Cluster, Self::Failed) => {
                "The copy to the GPU cluster failed several times. Press Try again, or ask an admin to look at the reason."
            }
            (Target::Aidaptiv, Self::Ready) => "Ready in aiDAPTIV",
            (Target::Aidaptiv, Self::Copying) => "Being copied to the aiDAPTIV dataset folder.",
            (Target::Aidaptiv, Self::Retrying) => {
                "The copy to aiDAPTIV did not finish. The studio tries again by itself."
            }
            (Target::Aidaptiv, Self::Failed) => {
                "The copy to aiDAPTIV failed several times. Press Try again, or ask an admin to look at the reason."
            }
            (_, Self::Removing) => "Being removed from the GPU cluster.",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VersionFacts {
    pub(crate) version: u32,
    pub(crate) folder: String,
    pub(crate) bytes: u64,
    pub(crate) files: u32,
}

pub(crate) struct DatasetFacts<'a> {
    pub(crate) kind: Kind,
    pub(crate) hidden: bool,
    pub(crate) slug: &'a str,
    pub(crate) marked: bool,
    pub(crate) versions: &'a [VersionFacts],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Targets {
    pub(crate) cluster: bool,
    pub(crate) aidaptiv: bool,
}

impl Targets {
    pub(crate) fn on(self) -> Vec<Target> {
        [
            (self.cluster, Target::Cluster),
            (self.aidaptiv, Target::Aidaptiv),
        ]
        .into_iter()
        .filter_map(|(on, target)| on.then_some(target))
        .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub(crate) target: Target,
    pub(crate) path: String,
    pub(crate) version: VersionFacts,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum AidaptivRefusal {
    #[error(
        "Everyone who uses aiDAPTIV sees the same dataset folder, so only Mine: shared and Shared (REVA) datasets can go there. Share this dataset first."
    )]
    Private,
    #[error("This dataset is hidden, so it cannot go to aiDAPTIV until it is shown again.")]
    Hidden,
}

pub(crate) fn aidaptiv_allowed(kind: Kind, hidden: bool) -> Result<(), AidaptivRefusal> {
    if kind == Kind::Private {
        return Err(AidaptivRefusal::Private);
    }
    if hidden {
        return Err(AidaptivRefusal::Hidden);
    }
    Ok(())
}

pub(crate) fn in_aidaptiv(kind: Kind, hidden: bool, marked: bool) -> bool {
    aidaptiv_allowed(kind, hidden).is_ok() && (kind == Kind::Reva || marked)
}

pub(crate) fn wanted(facts: &DatasetFacts<'_>, targets: Targets) -> Vec<Wanted> {
    let mut wanted = Vec::new();
    if targets.cluster {
        wanted.extend(facts.versions.iter().filter_map(|version| {
            cluster_path(&version.folder).map(|path| Wanted {
                target: Target::Cluster,
                path,
                version: version.clone(),
            })
        }));
    }
    let newest = facts.versions.iter().max_by_key(|version| version.version);
    if targets.aidaptiv
        && in_aidaptiv(facts.kind, facts.hidden, facts.marked)
        && let Some(newest) = newest
        && let Some(path) = aidaptiv_path(facts.slug, newest.version)
    {
        wanted.push(Wanted {
            target: Target::Aidaptiv,
            path,
            version: newest.clone(),
        });
    }
    wanted
}

pub(crate) fn cluster_path(folder: &str) -> Option<String> {
    let (dataset, version) = folder.split_once('/')?;
    let dataset = uuid::Uuid::parse_str(dataset).ok()?;
    let number: u32 = version.strip_prefix('v')?.parse().ok()?;
    let path = format!("{}/v{number}", dataset.hyphenated());
    (path == folder && is_safe_path(&path)).then_some(path)
}

pub(crate) fn aidaptiv_path(slug: &str, version: u32) -> Option<String> {
    let slug = DatasetSlug::new(slug).ok()?;
    let path = format!("{AIDAPTIV_FOLDER}/{slug}/v{version}");
    is_safe_path(&path).then_some(path)
}

pub(crate) fn is_safe_path(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    parts.len() <= MAX_PATH_PARTS
        && parts.iter().all(|part| {
            let bytes = part.as_bytes();
            !bytes.is_empty()
                && bytes.len() <= MAX_PART_CHARS
                && bytes
                    .first()
                    .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
                && bytes
                    .iter()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
        })
}

#[cfg(test)]
mod tests {
    use time::Duration;

    use super::{
        Act, AidaptivRefusal, DatasetFacts, Finished, MAX_ATTEMPTS, Phase, Progress, SyncStatus,
        Target, Targets, VersionFacts, aidaptiv_allowed, aidaptiv_path, cluster_path, is_safe_path,
        retry_after, wanted,
    };
    use crate::domain::Kind;

    const FIRST: &str = "0193a1c4-5b6e-7c00-8d00-0000000000d1/v1";
    const SECOND: &str = "0193a1c4-5b6e-7c00-8d00-0000000000d1/v2";
    const BOTH: Targets = Targets {
        cluster: true,
        aidaptiv: true,
    };

    fn versions() -> Vec<VersionFacts> {
        vec![
            VersionFacts {
                version: 1,
                folder: FIRST.to_owned(),
                bytes: 10,
                files: 1,
            },
            VersionFacts {
                version: 2,
                folder: SECOND.to_owned(),
                bytes: 20,
                files: 2,
            },
        ]
    }

    fn done() -> Progress {
        Progress {
            want: Act::Copy,
            phase: Phase::Done,
            attempts: 0,
        }
    }

    #[test]
    fn a_copy_goes_from_pending_to_running_to_done() {
        let pending = Progress::wanting(Act::Copy);
        assert!(pending.due());
        assert_eq!(pending.status(), SyncStatus::Copying);

        let running = pending.start();
        assert_eq!(
            running.map(|running| running.phase),
            Some(Phase::Running(Act::Copy))
        );
        assert_eq!(running.and_then(Progress::start), None);
        assert_eq!(
            running.map(|running| running.finish(true)),
            Some(Finished::Keep(done()))
        );
        assert_eq!(done().start(), None);
        assert_eq!(done().status(), SyncStatus::Ready);
    }

    #[test]
    fn a_failed_copy_retries_until_it_gives_up() {
        let mut progress = Progress::wanting(Act::Copy);
        let mut attempts = 0;
        while let Some(running) = progress.start() {
            attempts += 1;
            assert!(attempts <= MAX_ATTEMPTS);
            assert_eq!(running.status(), SyncStatus::Copying);
            let Finished::Keep(next) = running.finish(false) else {
                break;
            };
            progress = next;
            assert_eq!(progress.phase, Phase::Failed);
            assert_eq!(progress.attempts, attempts);
        }

        assert_eq!(attempts, MAX_ATTEMPTS);
        assert!(!progress.due());
        assert_eq!(progress.status(), SyncStatus::Failed);
    }

    #[test]
    fn a_failure_before_the_last_try_reads_as_retrying() {
        let once = Progress::wanting(Act::Copy)
            .start()
            .map(|running| running.finish(false));
        let Some(Finished::Keep(once)) = once else {
            assert_eq!(once, None);
            return;
        };
        assert_eq!(once.status(), SyncStatus::Retrying);
        assert!(once.due());
    }

    #[test]
    fn a_removal_that_succeeds_forgets_the_row() {
        let removed = Progress::wanting(Act::Copy)
            .rewant(Act::Remove)
            .start()
            .map(|running| running.finish(true));
        assert_eq!(removed, Some(Finished::Forget));
        assert_eq!(
            Progress::wanting(Act::Remove).status(),
            SyncStatus::Removing
        );
    }

    #[test]
    fn changing_its_mind_while_running_does_the_other_thing_next() {
        let removed_meanwhile = Progress::wanting(Act::Copy)
            .start()
            .map(|running| running.rewant(Act::Remove));

        assert_eq!(
            removed_meanwhile.map(|progress| progress.phase),
            Some(Phase::Running(Act::Copy))
        );
        assert_eq!(
            removed_meanwhile.map(|progress| progress.finish(true)),
            Some(Finished::Keep(Progress::wanting(Act::Remove)))
        );
        assert_eq!(
            removed_meanwhile.map(|progress| progress.finish(false)),
            Some(Finished::Keep(Progress::wanting(Act::Remove)))
        );
    }

    #[test]
    fn asking_again_for_the_same_thing_keeps_the_progress() {
        assert_eq!(done().rewant(Act::Copy), done());
        assert_eq!(done().rewant(Act::Remove), Progress::wanting(Act::Remove));
    }

    #[test]
    fn retries_back_off_up_to_an_hour() {
        assert_eq!(retry_after(1), Duration::minutes(1));
        assert_eq!(retry_after(2), Duration::minutes(2));
        assert_eq!(retry_after(4), Duration::minutes(8));
        assert_eq!(retry_after(30), Duration::hours(1));
    }

    #[test]
    fn phases_round_trip_through_their_columns() {
        for phase in [
            Phase::Pending,
            Phase::Running(Act::Copy),
            Phase::Running(Act::Remove),
            Phase::Done,
            Phase::Failed,
        ] {
            let running = phase.running().map(Act::as_str);
            assert_eq!(Phase::parse(phase.as_str(), running), Some(phase));
        }
        assert_eq!(Phase::parse("running", None), None);
        assert_eq!(Phase::parse("done", Some("copy")), None);
        assert_eq!(Target::parse("aidaptiv"), Some(Target::Aidaptiv));
        assert_eq!(Target::parse("nfs"), None);
    }

    #[test]
    fn every_version_goes_to_the_cluster_and_only_the_newest_to_aidaptiv() {
        let versions = versions();
        let facts = DatasetFacts {
            kind: Kind::Reva,
            hidden: false,
            slug: "quiz-answers",
            marked: false,
            versions: &versions,
        };

        let wanted = wanted(&facts, BOTH);
        let places: Vec<(Target, &str)> = wanted
            .iter()
            .map(|wanted| (wanted.target, wanted.path.as_str()))
            .collect();

        assert_eq!(
            places,
            vec![
                (Target::Cluster, FIRST),
                (Target::Cluster, SECOND),
                (Target::Aidaptiv, "studio/quiz-answers/v2"),
            ]
        );
    }

    #[test]
    fn aidaptiv_takes_reva_datasets_and_marked_shared_ones_only() {
        let versions = versions();
        let aidaptiv_only = Targets {
            cluster: false,
            aidaptiv: true,
        };
        let count = |kind, hidden, marked| {
            let facts = DatasetFacts {
                kind,
                hidden,
                slug: "quiz-answers",
                marked,
                versions: &versions,
            };
            wanted(&facts, aidaptiv_only).len()
        };

        assert_eq!(count(Kind::Reva, false, false), 1);
        assert_eq!(count(Kind::Shared, false, false), 0);
        assert_eq!(count(Kind::Shared, false, true), 1);
        assert_eq!(count(Kind::Private, false, true), 0);
        assert_eq!(count(Kind::Reva, true, false), 0);
        assert_eq!(count(Kind::Shared, true, true), 0);
        assert_eq!(
            aidaptiv_allowed(Kind::Private, false),
            Err(AidaptivRefusal::Private)
        );
        assert_eq!(
            aidaptiv_allowed(Kind::Shared, true),
            Err(AidaptivRefusal::Hidden)
        );
        assert_eq!(aidaptiv_allowed(Kind::Shared, false), Ok(()));
    }

    #[test]
    fn turned_off_targets_want_nothing() {
        let versions = versions();
        let facts = DatasetFacts {
            kind: Kind::Reva,
            hidden: false,
            slug: "quiz-answers",
            marked: true,
            versions: &versions,
        };
        let none = Targets {
            cluster: false,
            aidaptiv: false,
        };
        assert_eq!(wanted(&facts, none), Vec::new());
        assert_eq!(BOTH.on(), vec![Target::Cluster, Target::Aidaptiv]);
    }

    #[test]
    fn copy_paths_stay_inside_their_claim() {
        assert_eq!(cluster_path(SECOND).as_deref(), Some(SECOND));
        assert_eq!(cluster_path("../etc/v1"), None);
        assert_eq!(cluster_path(&format!("{SECOND}/..")), None);
        assert_eq!(cluster_path(&SECOND.to_uppercase()), None);
        assert_eq!(
            cluster_path("0193a1c4-5b6e-7c00-8d00-0000000000d1/v01"),
            None
        );
        assert_eq!(cluster_path(&format!("/{SECOND}")), None);
        assert_eq!(
            aidaptiv_path("quiz-answers", 3).as_deref(),
            Some("studio/quiz-answers/v3")
        );
        assert_eq!(aidaptiv_path("../quiz", 1), None);
        assert_eq!(aidaptiv_path("Quiz", 1), None);
        assert_eq!(aidaptiv_path("", 1), None);
        assert!(!is_safe_path("studio/../v1"));
        assert!(!is_safe_path("studio//v1"));
        assert!(!is_safe_path("/studio/x/v1"));
        assert!(!is_safe_path("studio/x/v1/extra"));
        assert!(!is_safe_path("studio/x y/v1"));
        assert!(!is_safe_path("studio/.x/v1"));
        assert!(is_safe_path("studio/x/v1"));
    }
}
