use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, PluginState, Problem};
use studio_ports::class_records::{ClassRecords, LabSession, Mark, StudentWork};
use time::{Date, Duration, OffsetDateTime, Time};
use uuid::Uuid;

use crate::filter::IST;
use crate::report::unavailable;
use crate::weekly::Reach;
use crate::{VIEW, VIEW_PEOPLE};

pub(crate) const ABSENT_AT_RISK: u32 = 2;
pub(crate) const FAILED_CHECKS_AT_RISK: u32 = 5;
const MAX_WEEKS: u32 = 26;
const DEFAULT_WEEKS: u32 = 8;

pub(crate) type Records = Arc<dyn ClassRecords>;

#[derive(Deserialize)]
pub(crate) struct AnalyticsQuery {
    batch: Option<Uuid>,
    weeks: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub(crate) struct Counts {
    pub(crate) sessions: u32,
    pub(crate) marks: u32,
    pub(crate) completed: u32,
    pub(crate) present: u32,
    pub(crate) joined: u32,
    pub(crate) absent: u32,
    pub(crate) corrected: u32,
    pub(crate) attendance_rate: Option<f64>,
    pub(crate) completion_rate: Option<f64>,
}

impl Counts {
    fn add(&mut self, mark: Mark, corrected: bool) {
        self.marks = self.marks.saturating_add(1);
        let slot = match mark {
            Mark::Completed => &mut self.completed,
            Mark::Present => &mut self.present,
            Mark::Joined => &mut self.joined,
            Mark::Absent => &mut self.absent,
        };
        *slot = slot.saturating_add(1);
        if corrected {
            self.corrected = self.corrected.saturating_add(1);
        }
    }

    fn finish(mut self) -> Self {
        self.attendance_rate = rate(self.present.saturating_add(self.completed), self.marks);
        self.completion_rate = rate(self.completed, self.marks);
        self
    }
}

#[allow(clippy::cast_lossless)]
pub(crate) fn rate(part: u32, whole: u32) -> Option<f64> {
    (whole > 0).then(|| (f64::from(part) / f64::from(whole) * 1000.0).round() / 1000.0)
}

#[derive(Clone, Debug, Default)]
struct Work {
    earned_share: f64,
    graded: u32,
    ai_written: u32,
    total_cells: u32,
    failed_checks: u32,
}

impl Work {
    fn add(&mut self, work: &StudentWork) {
        if work.points_possible > 0 {
            self.earned_share += f64::from(work.points_earned) / f64::from(work.points_possible);
            self.graded = self.graded.saturating_add(1);
        }
        self.ai_written = self.ai_written.saturating_add(work.ai_written_cells);
        self.total_cells = self.total_cells.saturating_add(work.total_cells);
        self.failed_checks = self.failed_checks.saturating_add(work.failed_checks);
    }

    fn average_mark_percent(&self) -> Option<f64> {
        (self.graded > 0)
            .then(|| (self.earned_share / f64::from(self.graded) * 1000.0).round() / 10.0)
    }

    fn ai_written_percent(&self) -> Option<f64> {
        rate(self.ai_written, self.total_cells).map(|share| (share * 1000.0).round() / 10.0)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct GroupFigures {
    pub(crate) id: Uuid,
    pub(crate) name: String,
    pub(crate) batch_name: String,
    #[serde(flatten)]
    pub(crate) counts: Counts,
    pub(crate) average_mark_percent: Option<f64>,
    pub(crate) ai_written_percent: Option<f64>,
    pub(crate) gpu_minutes_used: u32,
    pub(crate) gpu_minutes_planned: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct WeekPoint {
    pub(crate) week: String,
    pub(crate) batch_id: Uuid,
    pub(crate) batch_name: String,
    pub(crate) sessions: u32,
    pub(crate) attendance_rate: Option<f64>,
    pub(crate) completion_rate: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct StudentFigures {
    pub(crate) user_id: Uuid,
    pub(crate) name: String,
    pub(crate) roll_number: Option<String>,
    pub(crate) batch_id: Uuid,
    pub(crate) batch_name: String,
    #[serde(flatten)]
    pub(crate) counts: Counts,
    pub(crate) average_mark_percent: Option<f64>,
    pub(crate) ai_written_percent: Option<f64>,
    pub(crate) failed_checks: u32,
    pub(crate) gpu_minutes: u32,
    pub(crate) at_risk: bool,
    pub(crate) reasons: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct Figures {
    pub(crate) totals: GroupFigures,
    pub(crate) at_risk: u32,
    pub(crate) trend: Vec<WeekPoint>,
    pub(crate) batches: Vec<GroupFigures>,
    pub(crate) labs: Vec<GroupFigures>,
    pub(crate) students: Vec<StudentFigures>,
}

#[derive(Serialize)]
pub(crate) struct Choice {
    id: Uuid,
    name: String,
}

#[derive(Serialize)]
pub(crate) struct ClassAnalytics {
    pub(crate) whole_studio: bool,
    pub(crate) choices: Vec<Choice>,
    pub(crate) batch: Option<Uuid>,
    pub(crate) weeks: Vec<String>,
    pub(crate) from: String,
    #[serde(flatten)]
    pub(crate) figures: Figures,
}

pub(crate) fn week_start(at: OffsetDateTime) -> Date {
    let day = at.to_offset(IST).date();
    day.saturating_sub(Duration::days(i64::from(
        day.weekday().number_days_from_monday(),
    )))
}

pub(crate) fn instant(day: Date) -> OffsetDateTime {
    day.with_time(Time::MIDNIGHT).assume_offset(IST)
}

fn group(id: Uuid, name: &str, batch_name: &str) -> GroupFigures {
    GroupFigures {
        id,
        name: name.to_owned(),
        batch_name: batch_name.to_owned(),
        counts: Counts::default(),
        average_mark_percent: None,
        ai_written_percent: None,
        gpu_minutes_used: 0,
        gpu_minutes_planned: 0,
    }
}

fn take_session(figures: &mut GroupFigures, session: &LabSession) {
    figures.counts.sessions = figures.counts.sessions.saturating_add(1);
    figures.gpu_minutes_planned = figures
        .gpu_minutes_planned
        .saturating_add(session.planned_gpu_minutes);
    for student in &session.students {
        figures.counts.add(student.mark, student.corrected);
        figures.gpu_minutes_used = figures.gpu_minutes_used.saturating_add(student.gpu_minutes);
    }
}

fn finish_group(mut figures: GroupFigures, work: &Work) -> GroupFigures {
    figures.counts = figures.counts.finish();
    figures.average_mark_percent = work.average_mark_percent();
    figures.ai_written_percent = work.ai_written_percent();
    figures
}

type StudentKey = (Uuid, Uuid);

#[derive(Default)]
struct Tally {
    students: BTreeMap<StudentKey, StudentFigures>,
    student_labs: BTreeMap<StudentKey, Vec<Uuid>>,
}

impl Tally {
    fn take(&mut self, session: &LabSession, week: &mut Counts) {
        for student in &session.students {
            week.add(student.mark, student.corrected);
            let key = (session.batch_id, student.user_id);
            let figures = self.students.entry(key).or_insert_with(|| StudentFigures {
                user_id: student.user_id,
                name: student.name.clone(),
                roll_number: student.roll_number.clone(),
                batch_id: session.batch_id,
                batch_name: session.batch_name.clone(),
                counts: Counts::default(),
                average_mark_percent: None,
                ai_written_percent: None,
                failed_checks: 0,
                gpu_minutes: 0,
                at_risk: false,
                reasons: Vec::new(),
            });
            figures.counts.sessions = figures.counts.sessions.saturating_add(1);
            figures.counts.add(student.mark, student.corrected);
            figures.gpu_minutes = figures.gpu_minutes.saturating_add(student.gpu_minutes);
            if let Some(lab) = session.lab_id {
                let known = self.student_labs.entry(key).or_default();
                if !known.contains(&lab) {
                    known.push(lab);
                }
            }
        }
    }
}

#[derive(Default)]
struct WorkTotals {
    total: Work,
    labs: BTreeMap<Uuid, Work>,
    batches: BTreeMap<Uuid, Work>,
    students: BTreeMap<StudentKey, Work>,
}

fn work_totals(student_labs: &BTreeMap<StudentKey, Vec<Uuid>>, work: &[StudentWork]) -> WorkTotals {
    let mut by_pair: HashMap<(Uuid, Uuid), Vec<&StudentWork>> = HashMap::new();
    for done in work {
        by_pair
            .entry((done.user_id, done.lab_id))
            .or_default()
            .push(done);
    }
    let mut totals = WorkTotals::default();
    for (key, taken) in student_labs {
        for lab in taken {
            for done in by_pair.get(&(key.1, *lab)).into_iter().flatten() {
                totals.total.add(done);
                totals.labs.entry(done.lab_id).or_default().add(done);
                totals.batches.entry(key.0).or_default().add(done);
                totals.students.entry(*key).or_default().add(done);
            }
        }
    }
    totals
}

fn judged(mut figures: StudentFigures, done: &Work) -> StudentFigures {
    figures.counts = figures.counts.finish();
    figures.average_mark_percent = done.average_mark_percent();
    figures.ai_written_percent = done.ai_written_percent();
    figures.failed_checks = done.failed_checks;
    if figures.counts.absent >= ABSENT_AT_RISK {
        figures
            .reasons
            .push(format!("Absent from {} labs", figures.counts.absent));
    }
    if figures.counts.marks >= 2
        && figures
            .counts
            .completion_rate
            .is_some_and(|share| share < 0.5)
    {
        figures
            .reasons
            .push("Completed fewer than half of the labs".to_owned());
    }
    if figures.failed_checks >= FAILED_CHECKS_AT_RISK {
        figures.reasons.push(format!(
            "Stuck often: {} failed check runs",
            figures.failed_checks
        ));
    }
    figures.at_risk = !figures.reasons.is_empty();
    figures
}

pub(crate) fn analyse(sessions: &[LabSession], work: &[StudentWork]) -> Figures {
    let mut totals = group(Uuid::nil(), "All batches", "");
    let mut batches: BTreeMap<Uuid, GroupFigures> = BTreeMap::new();
    let mut labs: BTreeMap<Uuid, GroupFigures> = BTreeMap::new();
    let mut weeks: BTreeMap<(Date, Uuid), (String, Counts)> = BTreeMap::new();
    let mut tally = Tally::default();
    for session in sessions {
        take_session(&mut totals, session);
        take_session(
            batches.entry(session.batch_id).or_insert_with(|| {
                group(session.batch_id, &session.batch_name, &session.batch_name)
            }),
            session,
        );
        let lab_key = session.lab_id.unwrap_or(session.reservation_id);
        take_session(
            labs.entry(lab_key)
                .or_insert_with(|| group(lab_key, &session.title, &session.batch_name)),
            session,
        );
        let week = weeks
            .entry((week_start(session.starts_at), session.batch_id))
            .or_insert_with(|| (session.batch_name.clone(), Counts::default()));
        week.1.sessions = week.1.sessions.saturating_add(1);
        tally.take(session, &mut week.1);
    }
    let done = work_totals(&tally.student_labs, work);
    let empty = Work::default();
    let mut students: Vec<StudentFigures> = tally
        .students
        .into_iter()
        .map(|(key, figures)| judged(figures, done.students.get(&key).unwrap_or(&empty)))
        .collect();
    students.sort_by(|a, b| {
        b.at_risk
            .cmp(&a.at_risk)
            .then_with(|| a.batch_name.cmp(&b.batch_name))
            .then_with(|| a.roll_number.cmp(&b.roll_number))
            .then_with(|| a.name.cmp(&b.name))
    });
    let at_risk = u32::try_from(students.iter().filter(|student| student.at_risk).count())
        .unwrap_or(u32::MAX);
    let finished = |figures: GroupFigures, from: &BTreeMap<Uuid, Work>| {
        let id = figures.id;
        finish_group(figures, from.get(&id).unwrap_or(&empty))
    };
    Figures {
        totals: finish_group(totals, &done.total),
        at_risk,
        trend: weeks
            .into_iter()
            .map(|((week, batch_id), (batch_name, counts))| {
                let counts = counts.finish();
                WeekPoint {
                    week: week.to_string(),
                    batch_id,
                    batch_name,
                    sessions: counts.sessions,
                    attendance_rate: counts.attendance_rate,
                    completion_rate: counts.completion_rate,
                }
            })
            .collect(),
        batches: batches
            .into_values()
            .map(|figures| finished(figures, &done.batches))
            .collect(),
        labs: labs
            .into_values()
            .map(|figures| finished(figures, &done.labs))
            .collect(),
        students,
    }
}

pub(crate) async fn gather(
    records: &dyn ClassRecords,
    reach: &Reach,
    from: OffsetDateTime,
    to: OffsetDateTime,
) -> Result<(Vec<LabSession>, Vec<StudentWork>), studio_ports::class_records::ClassRecordsError> {
    let sessions = match reach {
        Reach::Studio => records.sessions(None, from, to).await?,
        Reach::Batches(batches) if batches.is_empty() => Vec::new(),
        Reach::Batches(batches) => records.sessions(Some(batches), from, to).await?,
    };
    let mut pairs: Vec<(Uuid, Uuid)> = Vec::new();
    let mut seen: HashSet<(Uuid, Uuid)> = HashSet::new();
    for session in &sessions {
        let Some(lab) = session.lab_id else {
            continue;
        };
        for student in &session.students {
            if seen.insert((student.user_id, lab)) {
                pairs.push((student.user_id, lab));
            }
        }
    }
    let work = if pairs.is_empty() {
        Vec::new()
    } else {
        records.work(&pairs).await?
    };
    Ok((sessions, work))
}

pub(crate) async fn page(
    State(state): State<PluginState>,
    Extension(records): Extension<Records>,
    caller: Caller,
    Query(query): Query<AnalyticsQuery>,
) -> Result<Json<ClassAnalytics>, Problem> {
    let whole_studio = caller.holds(VIEW);
    let user = caller.user().as_uuid();
    let choices: Vec<Choice> = records
        .batches((!whole_studio).then_some(user))
        .await
        .map_err(|error| unavailable(&error))?
        .into_iter()
        .map(|batch| Choice {
            id: batch.id,
            name: batch.name,
        })
        .collect();
    let reach = match query.batch {
        Some(batch) if whole_studio || choices.iter().any(|choice| choice.id == batch) => {
            Reach::Batches(vec![batch])
        }
        Some(_) => {
            return Err(Problem::new(
                StatusCode::FORBIDDEN,
                "report_out_of_reach",
                "You can see class analytics only for the batches you mentor.",
            ));
        }
        None if whole_studio => Reach::Studio,
        None => Reach::Batches(choices.iter().map(|choice| choice.id).collect()),
    };
    let count = query.weeks.unwrap_or(DEFAULT_WEEKS).clamp(1, MAX_WEEKS);
    let now = state.clock.now();
    let this_week = week_start(now);
    let first = this_week.saturating_sub(Duration::weeks(i64::from(count) - 1));
    let weeks: Vec<String> = (0..count)
        .map(|index| {
            first
                .saturating_add(Duration::weeks(i64::from(index)))
                .to_string()
        })
        .collect();
    let (sessions, work) = gather(records.as_ref(), &reach, instant(first), now)
        .await
        .map_err(|error| unavailable(&error))?;
    let mut figures = analyse(&sessions, &work);
    if !caller.holds(VIEW_PEOPLE) {
        let taught: Vec<Uuid> = if whole_studio {
            records
                .batches(Some(user))
                .await
                .map_err(|error| unavailable(&error))?
                .into_iter()
                .map(|batch| batch.id)
                .collect()
        } else {
            choices.iter().map(|choice| choice.id).collect()
        };
        figures
            .students
            .retain(|student| taught.contains(&student.batch_id));
    }
    Ok(Json(ClassAnalytics {
        whole_studio,
        choices,
        batch: query.batch,
        weeks,
        from: first.to_string(),
        figures,
    }))
}

#[cfg(test)]
mod tests {
    use studio_ports::class_records::{LabSession, Mark, StudentMark, StudentWork};
    use time::{Duration, OffsetDateTime};
    use uuid::Uuid;

    use super::analyse;

    fn mark(user: Uuid, mark: Mark) -> StudentMark {
        StudentMark {
            user_id: user,
            name: format!("Generated {}", user.simple()),
            roll_number: None,
            mark,
            corrected: false,
            gpu_minutes: 10,
        }
    }

    fn session(batch: Uuid, lab: Uuid, day: i64, students: Vec<StudentMark>) -> LabSession {
        let starts_at = OffsetDateTime::UNIX_EPOCH + Duration::days(day);
        LabSession {
            reservation_id: Uuid::new_v4(),
            batch_id: batch,
            batch_name: "Generated batch".to_owned(),
            lab_id: Some(lab),
            title: "Generated lab".to_owned(),
            starts_at,
            ends_at: starts_at + Duration::hours(2),
            planned_gpu_minutes: 30,
            finalised: true,
            students,
        }
    }

    #[test]
    fn rates_marks_and_risk_add_up_on_seeded_sessions() {
        let (batch, lab) = (Uuid::new_v4(), Uuid::new_v4());
        let (good, absent) = (Uuid::new_v4(), Uuid::new_v4());
        let sessions = [
            session(
                batch,
                lab,
                0,
                vec![mark(good, Mark::Completed), mark(absent, Mark::Absent)],
            ),
            session(
                batch,
                lab,
                7,
                vec![mark(good, Mark::Present), mark(absent, Mark::Absent)],
            ),
        ];
        let work = [StudentWork {
            user_id: good,
            lab_id: lab,
            points_earned: 3,
            points_possible: 4,
            failed_checks: 1,
            ai_written_cells: 1,
            total_cells: 4,
        }];
        let figures = analyse(&sessions, &work);
        assert_eq!(figures.totals.counts.sessions, 2);
        assert_eq!(figures.totals.counts.marks, 4);
        assert_eq!(figures.totals.counts.attendance_rate, Some(0.5));
        assert_eq!(figures.totals.counts.completion_rate, Some(0.25));
        assert_eq!(figures.totals.average_mark_percent, Some(75.0));
        assert_eq!(figures.totals.ai_written_percent, Some(25.0));
        assert_eq!(figures.totals.gpu_minutes_planned, 60);
        assert_eq!(figures.totals.gpu_minutes_used, 40);
        assert_eq!(figures.trend.len(), 2);
        assert_eq!(figures.at_risk, 1);
        let first = &figures.students[0];
        assert_eq!(first.user_id, absent);
        assert!(first.at_risk);
        assert_eq!(first.counts.absent, 2);
        let second = &figures.students[1];
        assert!(!second.at_risk);
        assert_eq!(second.counts.attendance_rate, Some(1.0));
        assert_eq!(second.average_mark_percent, Some(75.0));
    }
}
