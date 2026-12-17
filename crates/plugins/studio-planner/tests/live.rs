use std::error::Error;

use sqlx::PgPool;
use studio_db::TestDb;
use studio_planner::attendance_jobs;
use studio_planner::error::PlannerError;
use studio_planner::live::store as live;
use studio_planner::live::{
    AttendanceEntry, AttendanceMarks, AttendanceStatus, AttendanceUpdate, LiveStatus, RowAction,
    RowSeen, RowsRequest,
};
use studio_planner::seats::store as seats;
use studio_planner::service::{Actor, Ctx};
use studio_server::planner::PlannerDirectory;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

type TestResult = Result<(), Box<dyn Error>>;

fn at(minute: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_798_790_400).unwrap_or(OffsetDateTime::UNIX_EPOCH)
        + Duration::minutes(minute)
}

struct Class {
    database: TestDb,
    lab: Uuid,
    reservation: Uuid,
    mentor: Uuid,
    co_mentor: Uuid,
    outsider: Uuid,
    students: Vec<Uuid>,
}

impl Class {
    fn pool(&self) -> &PgPool {
        self.database.db().pool()
    }

    fn ctx(&self) -> Ctx<'_> {
        Ctx {
            pool: self.pool(),
            directory: &PlannerDirectory,
        }
    }

    fn as_user(id: Uuid) -> Actor {
        Actor { id, manager: false }
    }
}

async fn person(pool: &PgPool, name: &str) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, display_name, email) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(name)
        .bind(format!("{}@example.org", id.simple()))
        .execute(pool)
        .await?;
    Ok(id)
}

async fn teach(pool: &PgPool, user: Uuid, cohort: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO role_assignments (id, user_id, role_id, scope, scope_id, source)
         SELECT gen_random_uuid(), $1, roles.id, 'batch', $2, 'admin' FROM roles WHERE roles.key = 'batch_teacher'",
    )
    .bind(user)
    .bind(cohort)
    .execute(pool)
    .await?;
    Ok(())
}

async fn class(students: usize) -> Result<Class, Box<dyn Error>> {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    sqlx::query("INSERT INTO planner_gpus (id, node, gpu_index, memory_gb, role) VALUES ('lab-a', 'node-1', 0, 96, 'student_lab')")
        .execute(pool)
        .await?;
    sqlx::query("INSERT INTO planner_shares (id, gpu_id, share_index, memory_gb) VALUES ('lab-a-0', 'lab-a', 0, 24)")
        .execute(pool)
        .await?;
    let cohort = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO people_cohorts (id, name, year_of_study) VALUES ($1, 'Generated batch', 1)",
    )
    .bind(cohort)
    .execute(pool)
    .await?;
    let mentor = person(pool, "Generated mentor").await?;
    let co_mentor = person(pool, "Generated co-mentor").await?;
    let outsider = person(pool, "Generated other mentor").await?;
    teach(pool, mentor, cohort).await?;
    teach(pool, co_mentor, cohort).await?;
    let other = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO people_cohorts (id, name, year_of_study) VALUES ($1, 'Other batch', 1)",
    )
    .bind(other)
    .execute(pool)
    .await?;
    teach(pool, outsider, other).await?;
    let mut people = Vec::new();
    for index in 0..students {
        let student = person(pool, "Generated student").await?;
        sqlx::query(
            "INSERT INTO people_enrolments (id, cohort_id, roll_number, display_name, email)
             SELECT $1, $2, $3, $4, email FROM users WHERE id = $5",
        )
        .bind(Uuid::new_v4())
        .bind(cohort)
        .bind(format!("R{index:02}"))
        .bind(format!("Student {index}"))
        .bind(student)
        .execute(pool)
        .await?;
        people.push(student);
    }
    let (lab, reservation) = (Uuid::new_v4(), Uuid::new_v4());
    sqlx::query(
        "INSERT INTO planner_reservations (id, kind, state, cohort_id, title, starts_at, ends_at, requested_by, lab_id, lab_version) \
         VALUES ($1, 'lab', 'confirmed', $2, 'Generated lab', $3, $4, $5, $6, 1)",
    )
    .bind(reservation)
    .bind(cohort)
    .bind(at(0))
    .bind(at(120))
    .bind(mentor)
    .bind(lab)
    .execute(pool)
    .await?;
    let group = Uuid::new_v4();
    sqlx::query("INSERT INTO planner_groups (id, reservation_id, number) VALUES ($1, $2, 1)")
        .bind(group)
        .bind(reservation)
        .execute(pool)
        .await?;
    for student in &people {
        sqlx::query(
            "INSERT INTO planner_group_members (group_id, reservation_id, user_id) VALUES ($1, $2, $3)",
        )
        .bind(group)
        .bind(reservation)
        .bind(student)
        .execute(pool)
        .await?;
    }
    Ok(Class {
        database,
        lab,
        reservation,
        mentor,
        co_mentor,
        outsider,
        students: people,
    })
}

async fn turn(
    class: &Class,
    user: Uuid,
    slot: i16,
    from: i64,
    to: i64,
) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO planner_turns (id, reservation_id, user_id, share_id, slot, starts_at, ends_at) \
         VALUES ($1, $2, $3, 'lab-a-0', $4, $5, $6)",
    )
    .bind(id)
    .bind(class.reservation)
    .bind(user)
    .bind(slot)
    .bind(at(from))
    .bind(at(to))
    .execute(class.pool())
    .await?;
    Ok(id)
}

async fn live_turns(
    pool: &PgPool,
    user: Uuid,
) -> Result<Vec<(i16, OffsetDateTime, OffsetDateTime)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT slot, starts_at, ends_at FROM planner_turns WHERE user_id = $1 AND state IN ('planned', 'notified', 'active') ORDER BY starts_at, slot",
    )
    .bind(user)
    .fetch_all(pool)
    .await
}

async fn actions(pool: &PgPool, reservation: Uuid) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT kind FROM planner_live_actions WHERE reservation_id = $1 ORDER BY at, kind",
    )
    .bind(reservation)
    .fetch_all(pool)
    .await
}

fn status_of(class: &studio_planner::live::LiveClass, user: Uuid) -> Option<LiveStatus> {
    class
        .students
        .iter()
        .find(|student| student.user_id == user)
        .map(|student| student.status)
}

#[tokio::test]
async fn status_comes_from_presence_seats_and_notebook_activity() -> TestResult {
    let class = class(5).await?;
    let pool = class.pool();
    let [absent, cpu, gpu, quiet, done] = [
        class.students[0],
        class.students[1],
        class.students[2],
        class.students[3],
        class.students[4],
    ];
    let gpu_turn = turn(&class, gpu, 0, 0, 30).await?;
    seats::tick(pool, &PlannerDirectory, at(1)).await?;
    seats::seen(pool, &PlannerDirectory, cpu, class.lab, at(2)).await?;
    seats::seen(pool, &PlannerDirectory, gpu, class.lab, at(2)).await?;
    seats::seen(pool, &PlannerDirectory, quiet, class.lab, at(2)).await?;
    seats::seen(pool, &PlannerDirectory, cpu, class.lab, at(14)).await?;
    seats::seen(pool, &PlannerDirectory, gpu, class.lab, at(14)).await?;
    sqlx::query(
        "INSERT INTO notebooks_versions (id, lab_id, student_id, kind, file_name, blob_key, bytes, digest, created_at)
         VALUES ($1, $2, $3, 'submitted', 'lab.ipynb', $4, 10, $5, $6)",
    )
    .bind(Uuid::new_v4())
    .bind(class.lab)
    .bind(done)
    .bind(format!("blob-{}", Uuid::new_v4()))
    .bind("a".repeat(64))
    .bind(at(10))
    .execute(pool)
    .await?;
    let joined: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM planner_seat_presence WHERE turn_id = $1)",
    )
    .bind(gpu_turn)
    .fetch_one(pool)
    .await?;
    assert!(joined);

    let seen = live::live(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        at(15),
    )
    .await?;
    assert!(seen.running);
    assert_eq!(status_of(&seen, absent), Some(LiveStatus::NotJoined));
    assert_eq!(status_of(&seen, cpu), Some(LiveStatus::OnCpu));
    assert_eq!(status_of(&seen, gpu), Some(LiveStatus::OnGpu));
    assert_eq!(status_of(&seen, quiet), Some(LiveStatus::Stuck));
    assert_eq!(status_of(&seen, done), Some(LiveStatus::Finished));
    assert_eq!(seen.counts.on_gpu, 1);
    assert_eq!(seen.students.len(), 5);

    seats::wait(pool, absent, class.lab, at(16)).await?;
    let later = live::live(
        class.ctx(),
        Class::as_user(class.co_mentor),
        class.reservation,
        at(16),
    )
    .await?;
    assert_eq!(status_of(&later, absent), Some(LiveStatus::Waiting));
    Ok(())
}

#[tokio::test]
async fn only_mentors_of_the_batch_run_the_class() -> TestResult {
    let class = class(2).await?;
    let student = class.students[0];
    let co = live::live(
        class.ctx(),
        Class::as_user(class.co_mentor),
        class.reservation,
        at(5),
    )
    .await;
    assert!(co.is_ok());
    for refused in [class.outsider, student] {
        let seen = live::live(
            class.ctx(),
            Class::as_user(refused),
            class.reservation,
            at(5),
        )
        .await;
        assert!(matches!(seen, Err(PlannerError::Forbidden(_))), "{seen:?}");
        let sent = live::send_message(
            class.ctx(),
            Class::as_user(refused),
            class.reservation,
            student,
            "Hi",
            at(5),
        )
        .await;
        assert!(matches!(sent, Err(PlannerError::Forbidden(_))), "{sent:?}");
        let extended = live::extend(
            class.ctx(),
            Class::as_user(refused),
            class.reservation,
            student,
            5,
            at(5),
        )
        .await;
        assert!(
            matches!(extended, Err(PlannerError::Forbidden(_))),
            "{extended:?}"
        );
        let attendance = live::attendance(
            class.ctx(),
            Class::as_user(refused),
            class.reservation,
            at(5),
        )
        .await;
        assert!(
            matches!(attendance, Err(PlannerError::Forbidden(_))),
            "{attendance:?}"
        );
    }
    let classes = live::my_classes(class.ctx(), Class::as_user(class.co_mentor), at(5)).await?;
    assert_eq!(classes.len(), 1);
    let none = live::my_classes(class.ctx(), Class::as_user(class.outsider), at(5)).await?;
    assert_eq!(none.len(), 0);
    Ok(())
}

#[tokio::test]
async fn messages_reach_the_student_and_are_audited() -> TestResult {
    let class = class(2).await?;
    let student = class.students[1];
    let sent = live::send_message(
        class.ctx(),
        Class::as_user(class.co_mentor),
        class.reservation,
        student,
        "  Restart the kernel and run the first cell.  ",
        at(5),
    )
    .await?;
    assert_eq!(sent.body, "Restart the kernel and run the first cell.");
    let mine = live::messages_for(class.ctx(), student, Some(class.lab)).await?;
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].sender_id, class.co_mentor);
    assert_eq!(
        live::messages_for(class.ctx(), student, Some(Uuid::new_v4()))
            .await?
            .len(),
        0
    );
    assert_eq!(
        live::messages_for(class.ctx(), class.students[0], None)
            .await?
            .len(),
        0
    );
    let stranger = live::send_message(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        class.outsider,
        "Hi",
        at(5),
    )
    .await;
    assert!(matches!(stranger, Err(PlannerError::Invalid(_))));
    let empty = live::send_message(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        student,
        "   ",
        at(5),
    )
    .await;
    assert!(matches!(empty, Err(PlannerError::Invalid(_))));
    assert_eq!(actions(class.pool(), class.reservation).await?, ["message"]);
    let audited: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_events WHERE actor_id = $1 AND plugin = 'planner'",
    )
    .bind(class.co_mentor)
    .fetch_one(class.pool())
    .await?;
    assert_eq!(audited, 1);
    Ok(())
}

#[tokio::test]
async fn extending_never_displaces_the_next_confirmed_turn() -> TestResult {
    let class = class(3).await?;
    let pool = class.pool();
    let [first, next, free] = [class.students[0], class.students[1], class.students[2]];
    turn(&class, first, 0, 0, 30).await?;
    turn(&class, next, 0, 30, 60).await?;
    turn(&class, free, 1, 0, 30).await?;
    seats::tick(pool, &PlannerDirectory, at(1)).await?;

    let blocked = live::extend(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        first,
        10,
        at(10),
    )
    .await;
    assert!(
        matches!(blocked, Err(PlannerError::Conflict(_))),
        "{blocked:?}"
    );
    assert_eq!(live_turns(pool, first).await?, [(0, at(0), at(30))]);
    assert_eq!(live_turns(pool, next).await?, [(0, at(30), at(60))]);

    let extended = live::extend(
        class.ctx(),
        Class::as_user(class.co_mentor),
        class.reservation,
        free,
        15,
        at(10),
    )
    .await?;
    assert_eq!(extended, at(45));
    assert_eq!(live_turns(pool, free).await?, [(1, at(0), at(45))]);

    let past_lab = live::extend(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        free,
        90,
        at(10),
    )
    .await;
    assert!(matches!(past_lab, Err(PlannerError::Conflict(_))));

    let raw = sqlx::query("UPDATE planner_turns SET ends_at = $2 WHERE user_id = $1")
        .bind(first)
        .bind(at(40))
        .execute(pool)
        .await;
    assert!(raw.is_err(), "the database refuses an overlapping turn");
    let events: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM planner_seat_events e JOIN planner_turns t ON t.id = e.turn_id WHERE t.user_id = $1 AND e.kind = 'extended'",
    )
    .bind(free)
    .fetch_one(pool)
    .await?;
    assert_eq!(events, 1);
    assert_eq!(actions(pool, class.reservation).await?, ["extend"]);
    Ok(())
}

#[tokio::test]
async fn swapping_exchanges_turns_without_double_booking() -> TestResult {
    let class = class(3).await?;
    let pool = class.pool();
    let [early, late, busy] = [class.students[0], class.students[1], class.students[2]];
    turn(&class, early, 0, 30, 60).await?;
    turn(&class, late, 1, 60, 90).await?;
    turn(&class, busy, 2, 30, 60).await?;
    turn(&class, busy, 3, 60, 90).await?;

    live::swap(
        class.ctx(),
        Class::as_user(class.co_mentor),
        class.reservation,
        early,
        late,
        at(10),
    )
    .await?;
    assert_eq!(live_turns(pool, early).await?, [(1, at(60), at(90))]);
    assert_eq!(live_turns(pool, late).await?, [(0, at(30), at(60))]);

    let twice = live::swap(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        early,
        busy,
        at(10),
    )
    .await;
    assert!(matches!(twice, Err(PlannerError::Conflict(_))), "{twice:?}");
    assert_eq!(live_turns(pool, early).await?, [(1, at(60), at(90))]);
    assert_eq!(
        live_turns(pool, busy).await?,
        [(2, at(30), at(60)), (3, at(60), at(90))]
    );

    let same = live::swap(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        late,
        late,
        at(10),
    )
    .await;
    assert!(matches!(same, Err(PlannerError::Invalid(_))));
    seats::tick(pool, &PlannerDirectory, at(31)).await?;
    let started = live::swap(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        late,
        early,
        at(31),
    )
    .await;
    assert!(matches!(started, Err(PlannerError::Conflict(_))));
    assert_eq!(actions(pool, class.reservation).await?, ["swap"]);
    Ok(())
}

#[tokio::test]
async fn spare_minutes_take_only_a_free_seat() -> TestResult {
    let class = class(6).await?;
    let pool = class.pool();
    for (slot, student) in class.students[..3].iter().enumerate() {
        turn(&class, *student, i16::try_from(slot)?, 0, 60).await?;
    }
    seats::tick(pool, &PlannerDirectory, at(1)).await?;
    let (waiting, second, third) = (class.students[3], class.students[4], class.students[5]);
    seats::wait(pool, waiting, class.lab, at(5)).await?;

    let holding = live::spare(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        class.students[0],
        10,
        at(10),
    )
    .await;
    assert!(matches!(holding, Err(PlannerError::Conflict(_))));
    let ends = live::spare(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        waiting,
        200,
        at(10),
    )
    .await;
    assert!(matches!(ends, Err(PlannerError::Invalid(_))));
    let given = live::spare(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        waiting,
        20,
        at(10),
    )
    .await?;
    assert_eq!(given, at(30));
    assert_eq!(live_turns(pool, waiting).await?, [(3, at(10), at(30))]);
    let still_waiting: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM planner_seat_waiting WHERE user_id = $1)")
            .bind(waiting)
            .fetch_one(pool)
            .await?;
    assert!(!still_waiting);

    let full = live::spare(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        second,
        10,
        at(12),
    )
    .await;
    assert!(matches!(full, Err(PlannerError::Conflict(_))), "{full:?}");
    let after = live::spare(
        class.ctx(),
        Class::as_user(class.co_mentor),
        class.reservation,
        third,
        10,
        at(31),
    )
    .await?;
    assert_eq!(after, at(41));
    assert_eq!(live_turns(pool, third).await?, [(3, at(31), at(41))]);
    let seen = live::live(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        at(32),
    )
    .await?;
    assert_eq!(
        seen.students
            .iter()
            .filter(|student| student.turn.is_some())
            .count(),
        5
    );
    assert_eq!(
        actions(pool, class.reservation).await?,
        ["spare_minutes", "spare_minutes"]
    );

    let ended = live::spare(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        second,
        10,
        at(121),
    )
    .await;
    assert!(matches!(ended, Err(PlannerError::Conflict(_))));
    Ok(())
}

#[tokio::test]
async fn attendance_fills_from_activity_and_the_mentor_corrects_and_confirms() -> TestResult {
    let class = class(3).await?;
    let pool = class.pool();
    let [here, away, finished] = [class.students[0], class.students[1], class.students[2]];
    for minute in 0..=10 {
        seats::seen(pool, &PlannerDirectory, here, class.lab, at(minute)).await?;
    }
    sqlx::query(
        "INSERT INTO notebooks_versions (id, lab_id, student_id, kind, file_name, blob_key, bytes, digest, created_at)
         VALUES ($1, $2, $3, 'submitted', 'lab.ipynb', $4, 10, $5, $6)",
    )
    .bind(Uuid::new_v4())
    .bind(class.lab)
    .bind(finished)
    .bind(format!("blob-{}", Uuid::new_v4()))
    .bind("b".repeat(64))
    .bind(at(50))
    .execute(pool)
    .await?;

    let auto = live::attendance(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        at(60),
    )
    .await?;
    let row = |user: Uuid| auto.rows.iter().find(|row| row.user_id == user).cloned();
    let here_row = row(here).ok_or("missing row")?;
    assert!(!here_row.present && !here_row.completed);
    assert_eq!(here_row.status, AttendanceStatus::Joined);
    assert_eq!(here_row.cpu_minutes, 10);
    let away_row = row(away).ok_or("missing row")?;
    assert!(!away_row.present);
    let finished_row = row(finished).ok_or("missing row")?;
    assert!(finished_row.present && finished_row.completed && finished_row.submitted);
    assert_eq!(auto.confirmed_at, None);

    let saved = live::save_attendance(
        class.ctx(),
        Class::as_user(class.co_mentor),
        class.reservation,
        &AttendanceUpdate {
            entries: vec![AttendanceEntry {
                user_id: away,
                present: true,
                completed: false,
                note: "Worked on a lab PC without signing in".to_owned(),
                confirmed: false,
                auto_seen: None,
            }],
            confirm: true,
        },
        at(125),
    )
    .await?;
    assert_eq!(saved.confirmed_by, Some(class.co_mentor));
    let corrected = saved
        .rows
        .iter()
        .find(|row| row.user_id == away)
        .ok_or("missing row")?;
    assert!(corrected.present && !corrected.auto.present);
    assert_eq!(corrected.corrected_by, Some(class.co_mentor));

    seats::seen(pool, &PlannerDirectory, away, class.lab, at(100)).await?;
    let again = live::attendance(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        at(130),
    )
    .await?;
    let kept = again
        .rows
        .iter()
        .find(|row| row.user_id == away)
        .ok_or("missing row")?;
    assert!(kept.present);
    assert_eq!(kept.note, "Worked on a lab PC without signing in");
    assert_eq!(
        actions(pool, class.reservation).await?,
        ["attendance_confirmed"]
    );
    let outsider = live::save_attendance(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        &AttendanceUpdate {
            entries: vec![AttendanceEntry {
                user_id: class.outsider,
                present: true,
                completed: true,
                note: String::new(),
                confirmed: false,
                auto_seen: None,
            }],
            confirm: false,
        },
        at(130),
    )
    .await;
    assert!(matches!(outsider, Err(PlannerError::Invalid(_))));
    Ok(())
}

async fn second_share(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO planner_shares (id, gpu_id, share_index, memory_gb) VALUES ('lab-a-1', 'lab-a', 1, 24)")
        .execute(pool)
        .await?;
    Ok(())
}

async fn turn_on(
    pool: &PgPool,
    reservation: Uuid,
    user: Uuid,
    share: &str,
    slot: i16,
    from: i64,
    to: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO planner_turns (id, reservation_id, user_id, share_id, slot, starts_at, ends_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(Uuid::new_v4())
    .bind(reservation)
    .bind(user)
    .bind(share)
    .bind(slot)
    .bind(at(from))
    .bind(at(to))
    .execute(pool)
    .await?;
    Ok(())
}

#[tokio::test]
async fn spare_minutes_never_give_a_student_a_second_seat() -> TestResult {
    let class = class(3).await?;
    let pool = class.pool();
    second_share(pool).await?;
    let [planned, elsewhere, free] = [class.students[0], class.students[1], class.students[2]];
    turn(&class, planned, 0, 20, 50).await?;
    let other = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO planner_reservations (id, kind, state, cohort_id, title, starts_at, ends_at, requested_by, lab_id, lab_version) \
         SELECT $1, 'lab', 'confirmed', cohort_id, 'Other lab', starts_at, ends_at, requested_by, $2, 1 FROM planner_reservations WHERE id = $3",
    )
    .bind(other)
    .bind(Uuid::new_v4())
    .bind(class.reservation)
    .execute(pool)
    .await?;
    turn_on(pool, other, elsewhere, "lab-a-1", 0, 0, 60).await?;
    seats::tick(pool, &PlannerDirectory, at(1)).await?;

    let own_turn = live::spare(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        planned,
        30,
        at(10),
    )
    .await;
    assert!(
        matches!(own_turn, Err(PlannerError::Conflict(_))),
        "{own_turn:?}"
    );
    let other_lab = live::spare(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        elsewhere,
        10,
        at(10),
    )
    .await;
    assert!(
        matches!(other_lab, Err(PlannerError::Conflict(_))),
        "{other_lab:?}"
    );
    assert_eq!(live_turns(pool, planned).await?, [(0, at(20), at(50))]);
    assert_eq!(live_turns(pool, elsewhere).await?.len(), 1);
    let before = live::spare(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        planned,
        5,
        at(10),
    )
    .await?;
    assert_eq!(before, at(15));
    assert_eq!(live_turns(pool, free).await?.len(), 0);
    Ok(())
}

#[tokio::test]
async fn extending_never_runs_into_the_students_own_next_turn() -> TestResult {
    let class = class(1).await?;
    let pool = class.pool();
    second_share(pool).await?;
    let student = class.students[0];
    turn(&class, student, 1, 0, 30).await?;
    turn_on(pool, class.reservation, student, "lab-a-1", 0, 30, 60).await?;
    seats::tick(pool, &PlannerDirectory, at(1)).await?;
    let extended = live::extend(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        student,
        10,
        at(10),
    )
    .await;
    assert!(
        matches!(extended, Err(PlannerError::Conflict(_))),
        "{extended:?}"
    );
    assert_eq!(
        live_turns(pool, student).await?,
        [(1, at(0), at(30)), (0, at(30), at(60))]
    );
    Ok(())
}

#[tokio::test]
async fn attendance_counts_only_activity_inside_the_lab_and_keeps_confirmed_rows() -> TestResult {
    let class = class(2).await?;
    let pool = class.pool();
    let [gpu, late] = [class.students[0], class.students[1]];
    sqlx::query("INSERT INTO notebooks_gpu_sessions (id, user_id, lab_id, started_at) VALUES ($1, $2, $3, $4)")
        .bind(Uuid::new_v4())
        .bind(gpu)
        .bind(class.lab)
        .bind(at(0))
        .execute(pool)
        .await?;
    let mid = live::attendance(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        at(10),
    )
    .await?;
    let row = mid
        .rows
        .iter()
        .find(|row| row.user_id == gpu)
        .ok_or("missing row")?;
    assert_eq!(row.gpu_minutes, 10);

    live::save_attendance(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        &AttendanceUpdate {
            entries: Vec::new(),
            confirm: true,
        },
        at(10),
    )
    .await?;
    sqlx::query(
        "INSERT INTO notebooks_versions (id, lab_id, student_id, kind, file_name, blob_key, bytes, digest, created_at)
         VALUES ($1, $2, $3, 'submitted', 'lab.ipynb', $4, 10, $5, $6)",
    )
    .bind(Uuid::new_v4())
    .bind(class.lab)
    .bind(late)
    .bind(format!("blob-{}", Uuid::new_v4()))
    .bind("c".repeat(64))
    .bind(at(130))
    .execute(pool)
    .await?;
    let after = live::attendance(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        at(140),
    )
    .await?;
    let kept = after
        .rows
        .iter()
        .find(|row| row.user_id == gpu)
        .ok_or("missing row")?;
    assert_eq!(kept.gpu_minutes, 10);
    let late_row = after
        .rows
        .iter()
        .find(|row| row.user_id == late)
        .ok_or("missing row")?;
    assert!(!late_row.submitted && !late_row.present && !late_row.completed);
    let seen = live::live(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        at(140),
    )
    .await?;
    assert_ne!(status_of(&seen, late), Some(LiveStatus::Finished));
    Ok(())
}

async fn save_version(
    pool: &PgPool,
    lab: Uuid,
    student: Uuid,
    kind: &str,
    minute: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO notebooks_versions (id, lab_id, student_id, kind, file_name, blob_key, bytes, digest, created_at)
         VALUES ($1, $2, $3, $4::notebooks_version_kind, 'lab.ipynb', $5, 10, $6, $7)",
    )
    .bind(Uuid::new_v4())
    .bind(lab)
    .bind(student)
    .bind(kind)
    .bind(format!("blob-{}", Uuid::new_v4()))
    .bind("d".repeat(64))
    .bind(at(minute))
    .execute(pool)
    .await?;
    Ok(())
}

type Stored = (bool, bool, bool, bool, Option<Uuid>, Option<OffsetDateTime>);

async fn stored_marks(pool: &PgPool, reservation: Uuid, user: Uuid) -> Result<Stored, sqlx::Error> {
    sqlx::query_as(
        "SELECT auto_joined, auto_present, present, completed, corrected_by, finalised_at
         FROM planner_attendance WHERE reservation_id = $1 AND user_id = $2",
    )
    .bind(reservation)
    .bind(user)
    .fetch_one(pool)
    .await
}

fn status(marks: &Stored) -> AttendanceStatus {
    AttendanceStatus::of(marks.0, marks.2, marks.3)
}

async fn correct_and_see_it_audited(class: &Class, nobody: Uuid) -> TestResult {
    let pool = class.pool();
    live::save_attendance(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        &AttendanceUpdate {
            entries: vec![AttendanceEntry {
                user_id: nobody,
                present: true,
                completed: false,
                note: "Worked on paper".to_owned(),
                confirmed: false,
                auto_seen: None,
            }],
            confirm: false,
        },
        at(70),
    )
    .await?;
    let audited: Vec<(Option<Uuid>, String)> = sqlx::query_as(
        "SELECT d.target_user, d.detail FROM audit_events e JOIN audit_details d ON d.audit_id = e.id
         WHERE e.actor_id = $1 AND e.method = 'ATTENDANCE'",
    )
    .bind(class.mentor)
    .fetch_all(pool)
    .await?;
    assert_eq!(audited.len(), 1);
    assert_eq!(audited[0].0, Some(nobody));
    assert!(
        audited[0].1.contains("Absent → Present"),
        "{}",
        audited[0].1
    );
    Ok(())
}

#[tokio::test]
async fn the_job_marks_attendance_without_the_mentor_and_finalises_after_the_lab() -> TestResult {
    let class = class(4).await?;
    let pool = class.pool();
    let [worker, idle, nobody, finisher] = [
        class.students[0],
        class.students[1],
        class.students[2],
        class.students[3],
    ];
    for minute in [1, 2, 3] {
        seats::seen(pool, &PlannerDirectory, worker, class.lab, at(minute)).await?;
        seats::seen(pool, &PlannerDirectory, idle, class.lab, at(minute)).await?;
    }
    save_version(pool, class.lab, worker, "manual", 20).await?;
    save_version(pool, class.lab, finisher, "submitted", 50).await?;

    assert_eq!(
        attendance_jobs::run(pool, &PlannerDirectory, at(60)).await?,
        0
    );
    let first = [
        stored_marks(pool, class.reservation, worker).await?,
        stored_marks(pool, class.reservation, idle).await?,
        stored_marks(pool, class.reservation, nobody).await?,
        stored_marks(pool, class.reservation, finisher).await?,
    ];
    assert_eq!(
        first.iter().map(status).collect::<Vec<_>>(),
        [
            AttendanceStatus::Present,
            AttendanceStatus::Joined,
            AttendanceStatus::Absent,
            AttendanceStatus::Completed
        ]
    );
    attendance_jobs::run(pool, &PlannerDirectory, at(60)).await?;
    assert_eq!(
        stored_marks(pool, class.reservation, worker).await?,
        first[0]
    );

    correct_and_see_it_audited(&class, nobody).await?;

    save_version(pool, class.lab, idle, "manual", 130).await?;
    assert_eq!(
        attendance_jobs::run(pool, &PlannerDirectory, at(140)).await?,
        0
    );
    let corrected = stored_marks(pool, class.reservation, nobody).await?;
    assert!(corrected.2 && !corrected.1);
    assert_eq!(corrected.4, Some(class.mentor));
    assert_eq!(
        status(&stored_marks(pool, class.reservation, idle).await?),
        AttendanceStatus::Joined
    );

    assert_eq!(
        attendance_jobs::run(pool, &PlannerDirectory, at(150)).await?,
        1
    );
    let finalised = stored_marks(pool, class.reservation, worker).await?;
    assert_eq!(finalised.5, Some(at(150)));
    assert_eq!(
        attendance_jobs::run(pool, &PlannerDirectory, at(160)).await?,
        0
    );
    assert_eq!(
        stored_marks(pool, class.reservation, worker).await?,
        finalised
    );
    let shown = live::attendance(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        at(170),
    )
    .await?;
    assert_eq!(shown.finalised_at, Some(at(150)));
    let row = shown
        .rows
        .iter()
        .find(|row| row.user_id == nobody)
        .ok_or("missing row")?;
    assert_eq!(row.corrected_by, Some(class.mentor));
    assert_eq!(row.auto_status, AttendanceStatus::Absent);
    assert_eq!(row.status, AttendanceStatus::Present);
    Ok(())
}

#[tokio::test]
async fn a_mentor_edit_racing_the_job_keeps_explicit_confirmations_and_leaves_the_rest_automatic()
-> TestResult {
    let class = class(6).await?;
    let pool = class.pool();
    attendance_jobs::run(pool, &PlannerDirectory, at(30)).await?;
    let mut students = class.students.clone();
    students.reverse();
    let confirmed: Vec<Uuid> = students.iter().copied().step_by(2).collect();
    for round in 0..4 {
        let update = AttendanceUpdate {
            entries: students
                .iter()
                .map(|student| AttendanceEntry {
                    user_id: *student,
                    present: false,
                    completed: false,
                    note: format!("Checked in person, round {round}"),
                    confirmed: confirmed.contains(student),
                    auto_seen: Some(AttendanceMarks {
                        present: false,
                        completed: false,
                    }),
                })
                .collect(),
            confirm: false,
        };
        let (job, saved) = tokio::join!(
            attendance_jobs::run(pool, &PlannerDirectory, at(40 + round)),
            live::save_attendance(
                class.ctx(),
                Class::as_user(class.mentor),
                class.reservation,
                &update,
                at(40 + round),
            )
        );
        job?;
        saved?;
    }
    for student in &students {
        save_version(pool, class.lab, *student, "manual", 60).await?;
    }
    attendance_jobs::run(pool, &PlannerDirectory, at(70)).await?;
    for student in &students {
        let marks = stored_marks(pool, class.reservation, *student).await?;
        if confirmed.contains(student) {
            assert_eq!(marks.4, Some(class.mentor));
            assert!(!marks.2);
        } else {
            assert_eq!(marks.4, None);
            assert_eq!(marks.2, marks.1);
            assert!(marks.2, "{marks:?}");
        }
    }
    let shown = live::attendance(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        at(75),
    )
    .await?;
    let corrected = shown
        .rows
        .iter()
        .filter(|row| row.corrected_by.is_some())
        .count();
    assert_eq!(corrected, confirmed.len());
    Ok(())
}

#[tokio::test]
async fn a_failing_lab_backs_off_so_later_labs_are_still_marked() -> TestResult {
    let class = class(1).await?;
    let pool = class.pool();
    let other = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO planner_reservations (id, kind, state, cohort_id, title, starts_at, ends_at, requested_by, lab_id, lab_version)
         SELECT $2, kind, state, cohort_id, 'Generated second lab', starts_at, ends_at, requested_by, lab_id, lab_version
         FROM planner_reservations WHERE id = $1",
    )
    .bind(class.reservation)
    .bind(other)
    .execute(pool)
    .await?;
    let after = Duration::minutes(30);
    let first = live::labs_to_mark(pool, at(30), 1, after).await?;
    assert_eq!(first.len(), 1);
    let failing = first[0];
    let healthy = if failing == other {
        class.reservation
    } else {
        other
    };
    live::record_attempt(pool, failing, at(30), true).await?;
    assert_eq!(
        live::labs_to_mark(pool, at(31), 1, after).await?,
        vec![healthy]
    );
    live::record_attempt(pool, healthy, at(31), false).await?;
    assert_eq!(
        live::labs_to_mark(pool, at(32), 50, after).await?,
        vec![healthy]
    );
    live::record_attempt(pool, failing, at(36), true).await?;
    assert_eq!(
        live::labs_to_mark(pool, at(40), 50, after).await?,
        vec![healthy]
    );
    assert_eq!(
        live::labs_to_mark(pool, at(47), 50, after).await?,
        vec![healthy, failing]
    );
    live::record_attempt(pool, failing, at(47), false).await?;
    assert_eq!(
        live::labs_to_mark(pool, at(48), 1, after).await?,
        vec![healthy]
    );
    Ok(())
}

#[tokio::test]
async fn a_lab_finalised_too_early_by_the_release_backfill_is_marked_until_its_time() -> TestResult
{
    let class = class(2).await?;
    let pool = class.pool();
    sqlx::query(
        "INSERT INTO planner_attendance_runs (reservation_id, marked_at, finalised_at) VALUES ($1, $2, $2)",
    )
    .bind(class.reservation)
    .bind(at(125))
    .execute(pool)
    .await?;
    assert_eq!(
        live::labs_to_mark(pool, at(130), 50, Duration::minutes(30)).await?,
        vec![class.reservation]
    );
    assert_eq!(
        attendance_jobs::run(pool, &PlannerDirectory, at(130)).await?,
        0
    );
    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM planner_attendance WHERE reservation_id = $1 AND finalised_at IS NULL",
    )
    .bind(class.reservation)
    .fetch_one(pool)
    .await?;
    assert_eq!(rows, 2);
    assert_eq!(
        attendance_jobs::run(pool, &PlannerDirectory, at(150)).await?,
        1
    );
    let finalised: Option<OffsetDateTime> = sqlx::query_scalar(
        "SELECT finalised_at FROM planner_attendance_runs WHERE reservation_id = $1",
    )
    .bind(class.reservation)
    .fetch_one(pool)
    .await?;
    assert_eq!(finalised, Some(at(150)));
    assert_eq!(
        live::labs_to_mark(pool, at(160), 50, Duration::minutes(30)).await?,
        Vec::<Uuid>::new()
    );
    Ok(())
}

#[tokio::test]
async fn an_untouched_save_never_reverts_a_correction_made_meanwhile() -> TestResult {
    let class = class(2).await?;
    let pool = class.pool();
    attendance_jobs::run(pool, &PlannerDirectory, at(30)).await?;
    let student = class.students[0];
    let loaded = live::attendance(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        at(31),
    )
    .await?;
    let seen = loaded
        .rows
        .iter()
        .find(|row| row.user_id == student)
        .ok_or("missing row")?
        .clone();
    let entry = |present: bool, note: &str| AttendanceEntry {
        user_id: student,
        present,
        completed: false,
        note: note.to_owned(),
        confirmed: false,
        auto_seen: Some(seen.auto),
    };
    live::save_attendance(
        class.ctx(),
        Class::as_user(class.co_mentor),
        class.reservation,
        &AttendanceUpdate {
            entries: vec![entry(!seen.auto.present, "Seen in the room")],
            confirm: false,
        },
        at(32),
    )
    .await?;
    live::save_attendance(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        &AttendanceUpdate {
            entries: vec![entry(seen.auto.present, "Only a note")],
            confirm: false,
        },
        at(33),
    )
    .await?;
    let marks = stored_marks(pool, class.reservation, student).await?;
    assert_eq!(marks.2, !seen.auto.present);
    assert_eq!(marks.4, Some(class.co_mentor));
    Ok(())
}

#[tokio::test]
async fn a_lab_whose_attempt_cannot_be_recorded_does_not_stop_the_others() -> TestResult {
    let class = class(1).await?;
    let pool = class.pool();
    let other = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO planner_reservations (id, kind, state, cohort_id, title, starts_at, ends_at, requested_by, lab_id, lab_version)
         SELECT $2, kind, state, cohort_id, 'Generated second lab', starts_at, ends_at, requested_by, lab_id, lab_version
         FROM planner_reservations WHERE id = $1",
    )
    .bind(class.reservation)
    .bind(other)
    .execute(pool)
    .await?;
    let first = live::labs_to_mark(pool, at(150), 1, Duration::minutes(30)).await?;
    let broken = first.first().copied().ok_or("no lab")?;
    let healthy = if broken == other {
        class.reservation
    } else {
        other
    };
    sqlx::query(&format!(
        "CREATE FUNCTION refuse_attempt() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN IF NEW.reservation_id = '{broken}' THEN RAISE EXCEPTION 'refused'; END IF; RETURN NEW; END $$"
    ))
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TRIGGER refuse_attempt BEFORE INSERT ON planner_attendance_attempts
         FOR EACH ROW EXECUTE FUNCTION refuse_attempt()",
    )
    .execute(pool)
    .await?;

    assert_eq!(
        attendance_jobs::run(pool, &PlannerDirectory, at(150)).await?,
        2
    );
    let recorded: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM planner_attendance_attempts WHERE reservation_id = $1",
    )
    .bind(healthy)
    .fetch_one(pool)
    .await?;
    assert_eq!(recorded, 1);
    Ok(())
}

fn seen_of(
    attendance: &studio_planner::live::Attendance,
    user: Uuid,
) -> Result<RowSeen, Box<dyn Error>> {
    let row = attendance
        .rows
        .iter()
        .find(|row| row.user_id == user)
        .ok_or("missing row")?;
    Ok(RowSeen {
        user_id: user,
        present: row.present,
        completed: row.completed,
        corrected_by: row.corrected_by,
        confirmed_by: row.confirmed_by,
    })
}

async fn loaded(
    class: &Class,
    minute: i64,
) -> Result<studio_planner::live::Attendance, Box<dyn Error>> {
    Ok(live::attendance(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        at(minute),
    )
    .await?)
}

async fn row_audits(
    pool: &PgPool,
    actor: Uuid,
) -> Result<Vec<(Option<Uuid>, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT d.target_user, d.detail FROM audit_events e JOIN audit_details d ON d.audit_id = e.id
         WHERE e.actor_id = $1 AND e.method = 'ATTENDANCE' ORDER BY e.created_at, d.detail",
    )
    .bind(actor)
    .fetch_all(pool)
    .await
}

async fn mentor_marks(
    class: &Class,
    action: RowAction,
    rows: Vec<RowSeen>,
    minute: i64,
) -> Result<studio_planner::live::RowsOutcome, PlannerError> {
    live::mark_rows(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        &RowsRequest { action, rows },
        at(minute),
    )
    .await
}

#[tokio::test]
async fn a_mentor_confirms_one_student_and_the_row_stops_following_activity() -> TestResult {
    let class = class(2).await?;
    let pool = class.pool();
    let [one, other] = [class.students[0], class.students[1]];
    let before = loaded(&class, 30).await?;
    let outcome = live::mark_rows(
        class.ctx(),
        Class::as_user(class.co_mentor),
        class.reservation,
        &RowsRequest {
            action: RowAction::Confirm,
            rows: vec![seen_of(&before, one)?],
        },
        at(31),
    )
    .await?;
    assert_eq!(outcome.changed, [one]);
    assert_eq!(outcome.kept, Vec::<Uuid>::new());
    let row = outcome
        .attendance
        .rows
        .iter()
        .find(|row| row.user_id == one)
        .ok_or("missing row")?;
    assert_eq!(row.confirmed_by, Some(class.co_mentor));
    assert_eq!(
        row.confirmed_by_name.as_deref(),
        Some("Generated co-mentor")
    );
    assert_eq!(row.corrected_by, None);
    assert_eq!(outcome.attendance.confirmed_at, None);
    let untouched = outcome
        .attendance
        .rows
        .iter()
        .find(|row| row.user_id == other)
        .ok_or("missing row")?;
    assert_eq!(untouched.confirmed_at, None);

    save_version(pool, class.lab, one, "submitted", 40).await?;
    save_version(pool, class.lab, other, "submitted", 40).await?;
    let after = loaded(&class, 50).await?;
    let frozen = after
        .rows
        .iter()
        .find(|row| row.user_id == one)
        .ok_or("missing row")?;
    assert!(!frozen.present);
    let follows = after
        .rows
        .iter()
        .find(|row| row.user_id == other)
        .ok_or("missing row")?;
    assert!(follows.present);
    let audited = row_audits(pool, class.co_mentor).await?;
    assert_eq!(audited.len(), 1);
    assert_eq!(audited[0].0, Some(one));
    assert!(
        audited[0].1.starts_with("Confirmed attendance"),
        "{}",
        audited[0].1
    );
    Ok(())
}

#[tokio::test]
async fn bulk_marks_and_confirms_selected_rows_and_undo_returns_to_automatic() -> TestResult {
    let class = class(3).await?;
    let pool = class.pool();
    save_version(pool, class.lab, class.students[2], "submitted", 10).await?;
    let before = loaded(&class, 30).await?;
    let picked = [class.students[0], class.students[1]];
    let marked = mentor_marks(
        &class,
        RowAction::Present,
        picked
            .iter()
            .map(|user| seen_of(&before, *user))
            .collect::<Result<_, _>>()?,
        31,
    )
    .await?;
    assert_eq!(marked.changed.len(), 2);
    for user in picked {
        let row = marked
            .attendance
            .rows
            .iter()
            .find(|row| row.user_id == user)
            .ok_or("missing row")?;
        assert!(row.present);
        assert_eq!(row.corrected_by, Some(class.mentor));
        assert_eq!(row.corrected_by_name.as_deref(), Some("Generated mentor"));
    }
    let all: Vec<RowSeen> = class
        .students
        .iter()
        .map(|user| seen_of(&marked.attendance, *user))
        .collect::<Result<_, _>>()?;
    let confirmed = mentor_marks(&class, RowAction::Confirm, all, 32).await?;
    assert_eq!(confirmed.changed.len(), 3);
    assert_eq!(confirmed.attendance.confirmed_at, Some(at(32)));
    assert_eq!(confirmed.attendance.confirmed_by, Some(class.mentor));

    let absent = mentor_marks(
        &class,
        RowAction::Absent,
        vec![seen_of(&confirmed.attendance, class.students[2])?],
        33,
    )
    .await?;
    let gone = absent
        .attendance
        .rows
        .iter()
        .find(|row| row.user_id == class.students[2])
        .ok_or("missing row")?;
    assert!(!gone.present && !gone.completed);
    assert!(gone.confirmed_at.is_some());

    let undone = mentor_marks(
        &class,
        RowAction::Automatic,
        vec![seen_of(&absent.attendance, class.students[0])?],
        34,
    )
    .await?;
    let back = undone
        .attendance
        .rows
        .iter()
        .find(|row| row.user_id == class.students[0])
        .ok_or("missing row")?;
    assert_eq!(back.corrected_by, None);
    assert_eq!(back.confirmed_at, None);
    assert_eq!(back.present, back.auto.present);
    assert_eq!(undone.attendance.confirmed_at, None);
    save_version(pool, class.lab, class.students[0], "submitted", 40).await?;
    let follows = loaded(&class, 50).await?;
    assert!(
        follows
            .rows
            .iter()
            .any(|row| row.user_id == class.students[0] && row.present && row.completed)
    );
    let audited = row_audits(pool, class.mentor).await?;
    assert_eq!(audited.len(), 7);
    assert!(
        audited
            .iter()
            .any(|(user, detail)| *user == Some(class.students[0])
                && detail.starts_with("Returned to automatic"))
    );
    Ok(())
}

#[tokio::test]
async fn only_mentors_of_the_batch_or_an_admin_mark_rows_and_only_this_labs_students() -> TestResult
{
    let class = class(1).await?;
    let student = class.students[0];
    let before = loaded(&class, 30).await?;
    let request = RowsRequest {
        action: RowAction::Confirm,
        rows: vec![seen_of(&before, student)?],
    };
    for refused in [class.outsider, student] {
        let answer = live::mark_rows(
            class.ctx(),
            Class::as_user(refused),
            class.reservation,
            &request,
            at(31),
        )
        .await;
        assert!(
            matches!(answer, Err(PlannerError::Forbidden(_))),
            "{answer:?}"
        );
    }
    let stranger = RowsRequest {
        action: RowAction::Present,
        rows: vec![RowSeen {
            user_id: class.outsider,
            present: false,
            completed: false,
            corrected_by: None,
            confirmed_by: None,
        }],
    };
    let answer = live::mark_rows(
        class.ctx(),
        Class::as_user(class.mentor),
        class.reservation,
        &stranger,
        at(31),
    )
    .await;
    assert!(
        matches!(answer, Err(PlannerError::Invalid(_))),
        "{answer:?}"
    );
    let admin = person(class.pool(), "Generated admin").await?;
    let done = live::mark_rows(
        class.ctx(),
        Actor {
            id: admin,
            manager: true,
        },
        class.reservation,
        &request,
        at(31),
    )
    .await?;
    assert_eq!(done.changed, [student]);
    let unchanged: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM planner_attendance WHERE corrected_by IS NOT NULL",
    )
    .fetch_one(class.pool())
    .await?;
    assert_eq!(unchanged, 0);
    Ok(())
}

#[tokio::test]
async fn a_bulk_action_keeps_a_correction_made_meanwhile_by_someone_else() -> TestResult {
    let class = class(2).await?;
    let [raced, free] = [class.students[0], class.students[1]];
    let stale = loaded(&class, 30).await?;
    live::mark_rows(
        class.ctx(),
        Class::as_user(class.co_mentor),
        class.reservation,
        &RowsRequest {
            action: RowAction::Present,
            rows: vec![seen_of(&stale, raced)?],
        },
        at(31),
    )
    .await?;
    let outcome = mentor_marks(
        &class,
        RowAction::Absent,
        vec![seen_of(&stale, raced)?, seen_of(&stale, free)?],
        32,
    )
    .await?;
    assert_eq!(outcome.kept, [raced]);
    assert_eq!(outcome.changed, [free]);
    let marks = stored_marks(class.pool(), class.reservation, raced).await?;
    assert!(marks.2);
    assert_eq!(marks.4, Some(class.co_mentor));
    let undo = mentor_marks(
        &class,
        RowAction::Automatic,
        vec![seen_of(&stale, raced)?],
        33,
    )
    .await?;
    assert_eq!(undo.kept, [raced]);
    Ok(())
}

fn note_for(user: Uuid) -> AttendanceUpdate {
    AttendanceUpdate {
        entries: vec![AttendanceEntry {
            user_id: user,
            present: true,
            completed: false,
            note: "Seen in the room".to_owned(),
            confirmed: true,
            auto_seen: None,
        }],
        confirm: false,
    }
}

#[tokio::test]
async fn an_admin_reads_and_writes_attendance_and_a_non_teaching_mentor_is_refused_everywhere()
-> TestResult {
    let class = class(2).await?;
    let admin = Actor {
        id: person(class.pool(), "Generated admin").await?,
        manager: true,
    };
    let [first, second] = [class.students[0], class.students[1]];
    live::live(class.ctx(), admin, class.reservation, at(30)).await?;
    let read = live::attendance(class.ctx(), admin, class.reservation, at(30)).await?;
    let saved = live::save_attendance(
        class.ctx(),
        admin,
        class.reservation,
        &note_for(first),
        at(31),
    )
    .await?;
    assert!(
        saved
            .rows
            .iter()
            .any(|row| row.user_id == first && row.present)
    );
    let marked = live::mark_rows(
        class.ctx(),
        admin,
        class.reservation,
        &RowsRequest {
            action: RowAction::Confirm,
            rows: vec![seen_of(&read, second)?],
        },
        at(32),
    )
    .await?;
    assert_eq!(marked.changed, [second]);

    let outsider = Class::as_user(class.outsider);
    let read = live::attendance(class.ctx(), outsider, class.reservation, at(33)).await;
    assert!(matches!(read, Err(PlannerError::Forbidden(_))), "{read:?}");
    let saved = live::save_attendance(
        class.ctx(),
        outsider,
        class.reservation,
        &note_for(first),
        at(33),
    )
    .await;
    assert!(
        matches!(saved, Err(PlannerError::Forbidden(_))),
        "{saved:?}"
    );
    let marked = live::mark_rows(
        class.ctx(),
        outsider,
        class.reservation,
        &RowsRequest {
            action: RowAction::Present,
            rows: vec![seen_of(&marked.attendance, first)?],
        },
        at(33),
    )
    .await;
    assert!(
        matches!(marked, Err(PlannerError::Forbidden(_))),
        "{marked:?}"
    );
    Ok(())
}

#[tokio::test]
async fn an_automatic_row_that_changed_since_it_was_loaded_is_kept() -> TestResult {
    let class = class(2).await?;
    let [worked, other] = [class.students[0], class.students[1]];
    let stale = loaded(&class, 30).await?;
    save_version(class.pool(), class.lab, worked, "submitted", 31).await?;
    let refreshed = mentor_marks(
        &class,
        RowAction::Confirm,
        vec![seen_of(&stale, worked)?],
        32,
    )
    .await?;
    assert_eq!(refreshed.kept, [worked]);
    assert_eq!(refreshed.changed, Vec::<Uuid>::new());
    let row = refreshed
        .attendance
        .rows
        .iter()
        .find(|row| row.user_id == worked)
        .ok_or("missing row")?;
    assert_eq!(row.confirmed_at, None);
    assert!(row.present);

    live::mark_rows(
        class.ctx(),
        Class::as_user(class.co_mentor),
        class.reservation,
        &RowsRequest {
            action: RowAction::Confirm,
            rows: vec![seen_of(&stale, other)?],
        },
        at(33),
    )
    .await?;
    let again = mentor_marks(
        &class,
        RowAction::Confirm,
        vec![seen_of(&stale, other)?],
        34,
    )
    .await?;
    assert_eq!(again.kept, [other]);
    let row = again
        .attendance
        .rows
        .iter()
        .find(|row| row.user_id == other)
        .ok_or("missing row")?;
    assert_eq!(row.confirmed_by, Some(class.co_mentor));
    assert_eq!(row.confirmed_at, Some(at(33)));
    Ok(())
}

#[tokio::test]
async fn a_cancelled_lab_refuses_marks_and_a_final_row_cannot_go_back_to_automatic() -> TestResult {
    let class = class(1).await?;
    let student = class.students[0];
    attendance_jobs::run(class.pool(), &PlannerDirectory, at(150)).await?;
    let final_rows = loaded(&class, 151).await?;
    assert!(final_rows.finalised_at.is_some());
    let undo = mentor_marks(
        &class,
        RowAction::Automatic,
        vec![seen_of(&final_rows, student)?],
        152,
    )
    .await;
    assert!(matches!(undo, Err(PlannerError::Conflict(_))), "{undo:?}");
    let confirmed = mentor_marks(
        &class,
        RowAction::Present,
        vec![seen_of(&final_rows, student)?],
        153,
    )
    .await?;
    assert_eq!(confirmed.changed, [student]);

    sqlx::query(
        "UPDATE planner_reservations SET state = 'cancelled', decided_by = $2, decided_at = now(), reason = 'Generated cancellation' WHERE id = $1",
    )
    .bind(class.reservation)
    .bind(class.mentor)
        .execute(class.pool())
        .await?;
    let refused = mentor_marks(
        &class,
        RowAction::Confirm,
        vec![seen_of(&confirmed.attendance, student)?],
        154,
    )
    .await;
    assert!(
        matches!(refused, Err(PlannerError::Conflict(_))),
        "{refused:?}"
    );
    Ok(())
}

#[tokio::test]
async fn row_requests_are_bounded_and_the_lab_is_confirmed_only_when_every_row_is() -> TestResult {
    let class = class(2).await?;
    let [first, second] = [class.students[0], class.students[1]];
    let empty = mentor_marks(&class, RowAction::Confirm, Vec::new(), 30).await;
    assert!(matches!(empty, Err(PlannerError::Invalid(_))), "{empty:?}");
    let base = loaded(&class, 30).await?;
    let too_many = vec![seen_of(&base, first)?; 2001];
    let capped = mentor_marks(&class, RowAction::Confirm, too_many, 30).await;
    assert!(
        matches!(capped, Err(PlannerError::Invalid(_))),
        "{capped:?}"
    );
    let at_cap = vec![seen_of(&base, first)?; 2000];
    let one = mentor_marks(&class, RowAction::Confirm, at_cap, 31).await?;
    assert_eq!(one.changed, [first]);
    assert_eq!(one.attendance.confirmed_at, None);
    assert_eq!(one.attendance.confirmed_by, None);
    let both = mentor_marks(
        &class,
        RowAction::Confirm,
        vec![seen_of(&one.attendance, second)?],
        32,
    )
    .await?;
    assert_eq!(both.attendance.confirmed_at, Some(at(32)));
    assert_eq!(both.attendance.confirmed_by, Some(class.mentor));
    Ok(())
}
