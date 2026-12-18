use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::Serialize;
use studio_plugin::UserId;
use tokio::sync::oneshot;
use tokio::time::Instant;

use crate::domain::{PerClass, Priority, Settings, estimated_wait, next_mean_service};

const FIRST_MEAN_SERVICE: Duration = Duration::from_secs(5);
const FAIR_TURN: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub capacity: u32,
    pub per_user: u32,
    pub waiting: u32,
    pub per_user_waiting: u32,
    pub budget: Duration,
    pub slots: PerClass<u32>,
}

impl From<Settings> for Limits {
    fn from(settings: Settings) -> Self {
        Self {
            capacity: settings.max_in_flight.get(),
            per_user: settings.per_user_in_flight.get(),
            waiting: settings.max_waiting.get(),
            per_user_waiting: settings.per_user_waiting.get(),
            budget: settings.queue_budget(),
            slots: PerClass {
                live_class: settings.slots.live_class.get(),
                graded_work: settings.slots.graded_work.get(),
                tutor: settings.slots.tutor.get(),
                playground: settings.slots.playground.get(),
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    InFlight {
        limit: u32,
        retry_after: Duration,
    },
    QueueFull {
        position: usize,
        retry_after: Duration,
    },
    WaitedTooLong {
        waited: Duration,
        position: usize,
        retry_after: Duration,
    },
}

pub struct Admission {
    pub permit: Permit,
    pub waited: Duration,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ClassLoad {
    pub in_flight: u32,
    pub waiting: usize,
    pub slots: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct QueueSnapshot {
    pub capacity: u32,
    pub in_flight: u32,
    pub classes: PerClass<ClassLoad>,
}

pub struct Scheduler {
    occupancy: Mutex<Occupancy>,
}

struct Occupancy {
    limits: Limits,
    in_flight: PerClass<u32>,
    total: u32,
    queues: PerClass<ClassQueue>,
    running: HashMap<UserId, u32>,
    waiting: HashMap<UserId, u32>,
    next_ticket: u64,
    mean_service: Duration,
    passed_over: u32,
}

#[derive(Default)]
struct ClassQueue {
    turns: VecDeque<UserId>,
    waiting: HashMap<UserId, VecDeque<Waiter>>,
    len: usize,
}

struct Waiter {
    ticket: u64,
    user: UserId,
    admit: oneshot::Sender<Permit>,
}

enum Entry {
    Admitted(Permit),
    Queued {
        ticket: u64,
        admitted: oneshot::Receiver<Permit>,
        budget: Duration,
    },
}

impl Scheduler {
    pub fn new(limits: Limits) -> Arc<Self> {
        Arc::new(Self {
            occupancy: Mutex::new(Occupancy {
                limits,
                in_flight: PerClass::default(),
                total: 0,
                queues: PerClass::default(),
                running: HashMap::new(),
                waiting: HashMap::new(),
                next_ticket: 0,
                mean_service: FIRST_MEAN_SERVICE,
                passed_over: 0,
            }),
        })
    }

    pub async fn admit(
        self: &Arc<Self>,
        user: UserId,
        priority: Priority,
    ) -> Result<Admission, Refusal> {
        let arrived = Instant::now();
        let (ticket, mut admitted, budget) = match self.enter(user, priority)? {
            Entry::Admitted(permit) => {
                return Ok(Admission {
                    permit,
                    waited: Duration::ZERO,
                });
            }
            Entry::Queued {
                ticket,
                admitted,
                budget,
            } => (ticket, admitted, budget),
        };
        let mut place = Place {
            scheduler: self,
            user,
            priority,
            ticket,
            settled: false,
        };
        let outcome = match tokio::time::timeout(budget, &mut admitted).await {
            Ok(Ok(permit)) => Ok(permit),
            Ok(Err(_)) => Err(self.refusal_after_budget(arrived.elapsed())),
            Err(_) => match self.give_up(user, priority, ticket, arrived.elapsed()) {
                Some(refusal) => Err(refusal),
                None => admitted
                    .try_recv()
                    .map_err(|_| self.refusal_after_budget(arrived.elapsed())),
            },
        };
        place.settled = true;
        outcome.map(|permit| Admission {
            permit,
            waited: arrived.elapsed(),
        })
    }

    pub fn reconfigure(self: &Arc<Self>, limits: Limits) {
        let undelivered = {
            let mut occupancy = self.lock();
            occupancy.limits = limits;
            self.dispatch(&mut occupancy)
        };
        drop(undelivered);
    }

    pub fn snapshot(&self) -> QueueSnapshot {
        let occupancy = self.lock();
        let load = |priority| ClassLoad {
            in_flight: *occupancy.in_flight.get(priority),
            waiting: occupancy.queues.get(priority).len(),
            slots: *occupancy.limits.slots.get(priority),
        };
        QueueSnapshot {
            capacity: occupancy.limits.capacity,
            in_flight: occupancy.total,
            classes: PerClass {
                live_class: load(Priority::LiveClass),
                graded_work: load(Priority::GradedWork),
                tutor: load(Priority::Tutor),
                playground: load(Priority::Playground),
            },
        }
    }

    pub fn place_for(&self, priority: Priority) -> Option<usize> {
        let occupancy = self.lock();
        if occupancy.has_room(priority) && !occupancy.has_turn(priority) {
            return None;
        }
        let in_class = occupancy.queues.get(priority).ahead(None, 0);
        Some(
            occupancy
                .waiting_ahead(priority, in_class)
                .saturating_add(1),
        )
    }

    fn enter(self: &Arc<Self>, user: UserId, priority: Priority) -> Result<Entry, Refusal> {
        let mut occupancy = self.lock();
        if occupancy.may_run(user) && occupancy.has_room(priority) && !occupancy.has_turn(priority)
        {
            occupancy.take_slot(user, priority);
            return Ok(Entry::Admitted(Permit::new(self, user, priority)));
        }
        let limits = occupancy.limits;
        if held(&occupancy.waiting, user) >= limits.per_user_waiting {
            return Err(Refusal::InFlight {
                limit: limits.per_user.saturating_add(limits.per_user_waiting),
                retry_after: occupancy.mean_service,
            });
        }
        let queue = occupancy.queues.get(priority);
        let in_class = queue.ahead(Some(user), queue.waiting_of(user));
        let position = occupancy
            .waiting_ahead(priority, in_class)
            .saturating_add(1);
        if occupancy.waiting_total() >= usize::try_from(limits.waiting).unwrap_or(usize::MAX) {
            return Err(Refusal::QueueFull {
                position,
                retry_after: occupancy.estimated_wait(priority, position),
            });
        }
        let (admit, admitted) = oneshot::channel();
        let ticket = occupancy.next_ticket;
        occupancy.next_ticket = ticket.wrapping_add(1);
        occupancy.queues.get_mut(priority).push(Waiter {
            ticket,
            user,
            admit,
        });
        count_up(&mut occupancy.waiting, user);
        Ok(Entry::Queued {
            ticket,
            admitted,
            budget: limits.budget,
        })
    }

    fn give_up(
        &self,
        user: UserId,
        priority: Priority,
        ticket: u64,
        waited: Duration,
    ) -> Option<Refusal> {
        let mut occupancy = self.lock();
        let in_class = occupancy.queues.get(priority).place(user, ticket)?;
        let position = occupancy
            .waiting_ahead(priority, in_class)
            .saturating_add(1);
        occupancy.queues.get_mut(priority).remove(user, ticket)?;
        count_down(&mut occupancy.waiting, user);
        Some(Refusal::WaitedTooLong {
            waited,
            position,
            retry_after: occupancy.estimated_wait(priority, position),
        })
    }

    fn refusal_after_budget(&self, waited: Duration) -> Refusal {
        Refusal::WaitedTooLong {
            waited,
            position: 1,
            retry_after: self.lock().mean_service,
        }
    }

    fn leave_queue(&self, user: UserId, priority: Priority, ticket: u64) {
        let mut occupancy = self.lock();
        if occupancy
            .queues
            .get_mut(priority)
            .remove(user, ticket)
            .is_some()
        {
            count_down(&mut occupancy.waiting, user);
        }
    }

    fn release(self: &Arc<Self>, user: UserId, priority: Priority, served_for: Duration) {
        let undelivered = {
            let mut occupancy = self.lock();
            let in_flight = occupancy.in_flight.get_mut(priority);
            *in_flight = in_flight.saturating_sub(1);
            occupancy.total = occupancy.total.saturating_sub(1);
            count_down(&mut occupancy.running, user);
            occupancy.mean_service = next_mean_service(occupancy.mean_service, served_for);
            self.dispatch(&mut occupancy)
        };
        drop(undelivered);
    }

    fn dispatch(self: &Arc<Self>, occupancy: &mut Occupancy) -> Vec<Permit> {
        let mut undelivered = Vec::new();
        while let Some(priority) = occupancy.next_class() {
            let Some(waiter) = occupancy.next_waiter(priority) else {
                break;
            };
            count_down(&mut occupancy.waiting, waiter.user);
            if waiter.admit.is_closed() {
                continue;
            }
            occupancy.note_turn(priority);
            occupancy.take_slot(waiter.user, priority);
            if let Err(permit) = waiter.admit.send(Permit::new(self, waiter.user, priority)) {
                undelivered.push(permit);
            }
        }
        undelivered
    }

    fn lock(&self) -> MutexGuard<'_, Occupancy> {
        self.occupancy
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl Occupancy {
    fn may_run(&self, user: UserId) -> bool {
        held(&self.running, user) < self.limits.per_user
    }

    fn has_turn(&self, priority: Priority) -> bool {
        self.queues
            .get(priority)
            .has_turn(|user| self.may_run(user))
    }

    fn ready(&self, priority: Priority) -> bool {
        self.has_room(priority) && self.has_turn(priority)
    }

    fn next_class(&self) -> Option<Priority> {
        if self.passed_over >= FAIR_TURN && self.ready(Priority::Playground) {
            return Some(Priority::Playground);
        }
        Priority::HIGHEST_FIRST
            .into_iter()
            .find(|&class| self.ready(class))
    }

    fn next_waiter(&mut self, priority: Priority) -> Option<Waiter> {
        let (running, per_user) = (&self.running, self.limits.per_user);
        self.queues
            .get_mut(priority)
            .next(|user| held(running, user) < per_user)
    }

    fn note_turn(&mut self, served: Priority) {
        let left_waiting = served != Priority::Playground && self.has_turn(Priority::Playground);
        self.passed_over = if left_waiting {
            self.passed_over.saturating_add(1).min(FAIR_TURN)
        } else {
            0
        };
    }

    fn has_room(&self, priority: Priority) -> bool {
        self.total < self.limits.capacity
            && self.in_flight.get(priority) < self.limits.slots.get(priority)
    }

    fn take_slot(&mut self, user: UserId, priority: Priority) {
        let in_flight = self.in_flight.get_mut(priority);
        *in_flight = in_flight.saturating_add(1);
        self.total = self.total.saturating_add(1);
        count_up(&mut self.running, user);
    }

    fn waiting_total(&self) -> usize {
        Priority::HIGHEST_FIRST
            .into_iter()
            .map(|class| self.queues.get(class).len())
            .fold(0, usize::saturating_add)
    }

    fn waiting_ahead(&self, priority: Priority, in_class: usize) -> usize {
        let fair_turn = usize::try_from(FAIR_TURN).unwrap_or(usize::MAX);
        let higher = Priority::HIGHEST_FIRST
            .into_iter()
            .filter(|&class| class < priority && class != Priority::Playground)
            .map(|class| self.queues.get(class).len())
            .fold(0, usize::saturating_add);
        if priority == Priority::Playground {
            return in_class
                .saturating_add(higher.min(in_class.saturating_add(1).saturating_mul(fair_turn)));
        }
        let ahead = higher.saturating_add(in_class);
        let keys = self.queues.get(Priority::Playground).len();
        ahead.saturating_add(keys.min(ahead / fair_turn))
    }

    fn estimated_wait(&self, priority: Priority, position: usize) -> Duration {
        let usable = self.limits.capacity.min(*self.limits.slots.get(priority));
        estimated_wait(position, usable, self.mean_service)
    }
}

impl ClassQueue {
    fn len(&self) -> usize {
        self.len
    }

    fn waiting_of(&self, user: UserId) -> usize {
        self.waiting.get(&user).map_or(0, VecDeque::len)
    }

    fn push(&mut self, waiter: Waiter) {
        let theirs = self.waiting.entry(waiter.user).or_default();
        if theirs.is_empty() {
            self.turns.push_back(waiter.user);
        }
        theirs.push_back(waiter);
        self.len = self.len.saturating_add(1);
    }

    fn has_turn(&self, may_run: impl Fn(UserId) -> bool) -> bool {
        self.turns.iter().any(|&user| may_run(user))
    }

    fn next(&mut self, may_run: impl Fn(UserId) -> bool) -> Option<Waiter> {
        let turn = self.turns.iter().position(|&user| may_run(user))?;
        let user = self.turns.remove(turn)?;
        let theirs = self.waiting.get_mut(&user)?;
        let waiter = theirs.pop_front();
        if theirs.is_empty() {
            self.waiting.remove(&user);
        } else {
            self.turns.push_back(user);
        }
        if waiter.is_some() {
            self.len = self.len.saturating_sub(1);
        }
        waiter
    }

    fn remove(&mut self, user: UserId, ticket: u64) -> Option<Waiter> {
        let theirs = self.waiting.get_mut(&user)?;
        let index = theirs.iter().position(|waiter| waiter.ticket == ticket)?;
        let waiter = theirs.remove(index)?;
        if theirs.is_empty() {
            self.waiting.remove(&user);
            self.turns.retain(|&waiting| waiting != user);
        }
        self.len = self.len.saturating_sub(1);
        Some(waiter)
    }

    fn place(&self, user: UserId, ticket: u64) -> Option<usize> {
        let index = self
            .waiting
            .get(&user)?
            .iter()
            .position(|waiter| waiter.ticket == ticket)?;
        Some(self.ahead(Some(user), index))
    }

    fn ahead(&self, user: Option<UserId>, own_ahead: usize) -> usize {
        self.waiting
            .iter()
            .filter(|(waiting, _)| Some(**waiting) != user)
            .map(|(_, theirs)| theirs.len().min(own_ahead.saturating_add(1)))
            .fold(own_ahead, usize::saturating_add)
    }
}

fn held(counts: &HashMap<UserId, u32>, user: UserId) -> u32 {
    counts.get(&user).copied().unwrap_or(0)
}

fn count_up(counts: &mut HashMap<UserId, u32>, user: UserId) {
    let held = counts.entry(user).or_insert(0);
    *held = held.saturating_add(1);
}

fn count_down(counts: &mut HashMap<UserId, u32>, user: UserId) {
    if let Some(held) = counts.get_mut(&user) {
        *held = held.saturating_sub(1);
        if *held == 0 {
            counts.remove(&user);
        }
    }
}

struct Place<'a> {
    scheduler: &'a Arc<Scheduler>,
    user: UserId,
    priority: Priority,
    ticket: u64,
    settled: bool,
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        if !self.settled {
            self.scheduler
                .leave_queue(self.user, self.priority, self.ticket);
        }
    }
}

pub struct Permit {
    scheduler: Arc<Scheduler>,
    user: UserId,
    priority: Priority,
    admitted_at: Instant,
}

impl Permit {
    fn new(scheduler: &Arc<Scheduler>, user: UserId, priority: Priority) -> Self {
        Self {
            scheduler: Arc::clone(scheduler),
            user,
            priority,
            admitted_at: Instant::now(),
        }
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        self.scheduler
            .release(self.user, self.priority, self.admitted_at.elapsed());
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::Duration;

    use studio_plugin::UserId;
    use tokio::sync::oneshot;
    use tokio::task::JoinHandle;
    use uuid::Uuid;

    use super::{Limits, QueueSnapshot, Refusal, Scheduler};
    use crate::domain::{PerClass, Priority};

    type Arrival = (String, UserId, Priority);
    type Served = Arc<Mutex<Vec<String>>>;

    fn person() -> UserId {
        UserId::from_uuid(Uuid::now_v7())
    }

    fn limits(capacity: u32, per_user: u32) -> Limits {
        Limits {
            capacity,
            per_user,
            waiting: 64,
            per_user_waiting: 32,
            budget: Duration::from_secs(60),
            slots: PerClass {
                live_class: capacity,
                graded_work: capacity,
                tutor: capacity,
                playground: capacity,
            },
        }
    }

    fn one_at_a_time() -> Arc<Scheduler> {
        Scheduler::new(limits(1, 4))
    }

    fn waiting(snapshot: QueueSnapshot) -> usize {
        snapshot.classes.live_class.waiting
            + snapshot.classes.graded_work.waiting
            + snapshot.classes.tutor.waiting
            + snapshot.classes.playground.waiting
    }

    async fn until(scheduler: &Arc<Scheduler>, check: impl Fn(QueueSnapshot) -> bool) -> bool {
        for _ in 0..500 {
            if check(scheduler.snapshot()) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        false
    }

    fn hold(
        scheduler: &Arc<Scheduler>,
        user: UserId,
        priority: Priority,
    ) -> (oneshot::Sender<()>, JoinHandle<Result<Duration, Refusal>>) {
        let (release, released) = oneshot::channel::<()>();
        let scheduler = Arc::clone(scheduler);
        let task = tokio::spawn(async move {
            let admission = scheduler.admit(user, priority).await?;
            released.await.ok();
            Ok(admission.waited)
        });
        (release, task)
    }

    async fn queue_up(
        scheduler: &Arc<Scheduler>,
        served: &Served,
        (label, user, priority): Arrival,
    ) -> JoinHandle<()> {
        let before = waiting(scheduler.snapshot());
        let task = {
            let scheduler = Arc::clone(scheduler);
            let served = Arc::clone(served);
            tokio::spawn(async move {
                if let Ok(admission) = scheduler.admit(user, priority).await {
                    served
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(label);
                    drop(admission);
                }
            })
        };
        until(scheduler, |snapshot| waiting(snapshot) > before).await;
        task
    }

    async fn served_in(arrivals: Vec<Arrival>) -> Vec<String> {
        let scheduler = one_at_a_time();
        let served = Arc::new(Mutex::new(Vec::new()));
        let first = scheduler.admit(person(), Priority::LiveClass).await;
        assert!(first.is_ok());
        let mut tasks = Vec::new();
        for arrival in arrivals {
            tasks.push(queue_up(&scheduler, &served, arrival).await);
        }
        drop(first);
        for task in tasks {
            assert!(task.await.is_ok());
        }
        served
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn from(user: UserId, label: &str, count: usize, priority: Priority) -> Vec<Arrival> {
        (1..=count)
            .map(|number| (format!("{label} {number}"), user, priority))
            .collect()
    }

    fn labelled(label: &str, count: usize, priority: Priority) -> Vec<Arrival> {
        (1..=count)
            .map(|number| (format!("{label} {number}"), person(), priority))
            .collect()
    }

    async fn served_in_turn(lab_requests: usize) -> Vec<String> {
        let mut arrivals = labelled("key", 1, Priority::Playground);
        arrivals.extend(labelled("lab", lab_requests, Priority::LiveClass));
        served_in(arrivals)
            .await
            .into_iter()
            .map(|label| label.replace("key 1", "key"))
            .collect()
    }

    #[tokio::test]
    async fn a_busy_tutor_class_reports_the_next_place_in_the_queue() {
        let scheduler = one_at_a_time();
        assert_eq!(scheduler.place_for(Priority::Tutor), None);
        let first = scheduler.admit(person(), Priority::Tutor).await;
        assert!(first.is_ok());
        assert_eq!(scheduler.place_for(Priority::Tutor), Some(1));
        let (release, waiting) = hold(&scheduler, person(), Priority::Tutor);
        assert!(
            until(&scheduler, |_| scheduler.place_for(Priority::Tutor)
                == Some(2))
            .await
        );
        drop((first, release));
        assert!(waiting.await.is_ok_and(|admitted| admitted.is_ok()));
    }

    #[tokio::test]
    async fn a_running_class_is_served_before_an_access_key_that_waited_first() {
        assert_eq!(served_in_turn(3).await, ["lab 1", "lab 2", "lab 3", "key"]);
    }

    #[tokio::test]
    async fn an_access_key_is_served_after_four_class_requests_pass_it_however_busy_the_class() {
        assert_eq!(
            served_in_turn(7).await,
            [
                "lab 1", "lab 2", "lab 3", "lab 4", "key", "lab 5", "lab 6", "lab 7"
            ]
        );
    }

    #[tokio::test]
    async fn waiting_graded_work_never_jumps_ahead_of_a_live_class() {
        let mut arrivals = labelled("graded", 2, Priority::GradedWork);
        arrivals.extend(labelled("live", 6, Priority::LiveClass));
        assert_eq!(
            served_in(arrivals).await,
            [
                "live 1", "live 2", "live 3", "live 4", "live 5", "live 6", "graded 1", "graded 2"
            ]
        );
    }

    #[tokio::test]
    async fn only_playground_and_key_requests_get_a_turn_while_classes_wait() {
        let mut arrivals = labelled("tutor", 1, Priority::Tutor);
        arrivals.extend(labelled("key", 1, Priority::Playground));
        arrivals.extend(labelled("graded", 6, Priority::GradedWork));
        assert_eq!(
            served_in(arrivals).await,
            [
                "graded 1", "graded 2", "graded 3", "graded 4", "key 1", "graded 5", "graded 6",
                "tutor 1"
            ]
        );
    }

    #[tokio::test]
    async fn the_place_of_a_key_request_counts_only_the_class_requests_served_before_it() {
        let scheduler = one_at_a_time();
        let served = Arc::new(Mutex::new(Vec::new()));
        let first = scheduler.admit(person(), Priority::LiveClass).await;
        assert!(first.is_ok());
        let mut tasks = Vec::new();
        for arrival in labelled("live", 10, Priority::LiveClass) {
            tasks.push(queue_up(&scheduler, &served, arrival).await);
        }
        assert_eq!(scheduler.place_for(Priority::Playground), Some(5));
        assert_eq!(scheduler.place_for(Priority::LiveClass), Some(11));
        for arrival in labelled("key", 1, Priority::Playground) {
            tasks.push(queue_up(&scheduler, &served, arrival).await);
        }
        assert_eq!(scheduler.place_for(Priority::Playground), Some(10));
        assert_eq!(scheduler.place_for(Priority::LiveClass), Some(12));
        drop(first);
        for task in tasks {
            assert!(task.await.is_ok());
        }
        let order = served
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        assert_eq!(order.iter().position(|label| label == "key 1"), Some(4));
    }

    #[tokio::test]
    async fn one_person_with_many_waiting_requests_takes_turns_with_everyone_else() {
        let (heavy, light) = (person(), person());
        let mut arrivals = from(heavy, "heavy", 20, Priority::Playground);
        arrivals.extend(from(light, "light", 2, Priority::Playground));
        arrivals.extend(labelled("once", 2, Priority::Playground));
        let mut expected = vec![
            "heavy 1", "light 1", "once 1", "once 2", "heavy 2", "light 2",
        ];
        let rest: Vec<String> = (3..=20).map(|number| format!("heavy {number}")).collect();
        expected.extend(rest.iter().map(String::as_str));
        assert_eq!(served_in(arrivals).await, expected);
    }

    #[tokio::test]
    async fn turns_between_people_never_put_a_lower_class_ahead_of_a_higher_one() {
        let heavy = person();
        let mut arrivals = from(heavy, "heavy tutor", 3, Priority::Tutor);
        arrivals.extend(labelled("light tutor", 1, Priority::Tutor));
        arrivals.extend(from(heavy, "heavy live", 2, Priority::LiveClass));
        arrivals.extend(labelled("light live", 1, Priority::LiveClass));
        assert_eq!(
            served_in(arrivals).await,
            [
                "heavy live 1",
                "light live 1",
                "heavy live 2",
                "heavy tutor 1",
                "light tutor 1",
                "heavy tutor 2",
                "heavy tutor 3"
            ]
        );
    }

    #[tokio::test]
    async fn a_persons_extra_requests_wait_behind_their_own_while_others_go_ahead() {
        let scheduler = Scheduler::new(limits(4, 1));
        let ananya = person();
        let (first, first_done) = hold(&scheduler, ananya, Priority::Playground);
        assert!(until(&scheduler, |snapshot| snapshot.in_flight == 1).await);
        let (second, second_done) = hold(&scheduler, ananya, Priority::Playground);
        assert!(until(&scheduler, |snapshot| waiting(snapshot) == 1).await);
        let (third, third_done) = hold(&scheduler, ananya, Priority::Playground);
        assert!(until(&scheduler, |snapshot| waiting(snapshot) == 2).await);
        let (other, other_done) = hold(&scheduler, person(), Priority::Playground);
        assert!(
            until(&scheduler, |snapshot| snapshot.in_flight == 2
                && waiting(snapshot) == 2)
            .await
        );

        drop(first);
        assert!(
            until(&scheduler, |snapshot| snapshot.in_flight == 2
                && waiting(snapshot) == 1)
            .await
        );
        drop(second);
        assert!(
            until(&scheduler, |snapshot| snapshot.in_flight == 2
                && waiting(snapshot) == 0)
            .await
        );
        drop((third, other));

        assert_eq!(first_done.await.ok(), Some(Ok(Duration::ZERO)));
        assert_eq!(other_done.await.ok(), Some(Ok(Duration::ZERO)));
        for waited in [second_done.await, third_done.await] {
            assert!(waited.is_ok_and(|waited| waited.is_ok_and(|waited| waited > Duration::ZERO)));
        }
        assert!(until(&scheduler, |snapshot| snapshot.in_flight == 0).await);
    }

    #[tokio::test]
    async fn a_person_past_their_waiting_limit_is_refused_with_a_retry_time() {
        let scheduler = Scheduler::new(Limits {
            per_user_waiting: 2,
            ..limits(1, 1)
        });
        let ananya = person();
        let first = scheduler.admit(ananya, Priority::Tutor).await;
        assert!(first.is_ok());
        let _waiting = [
            hold(&scheduler, ananya, Priority::Tutor),
            hold(&scheduler, ananya, Priority::Tutor),
        ];
        assert!(until(&scheduler, |snapshot| waiting(snapshot) == 2).await);

        let refused = scheduler.admit(ananya, Priority::Tutor).await.err();
        let (_other, _other_done) = hold(&scheduler, person(), Priority::Tutor);

        assert!(matches!(
            refused,
            Some(Refusal::InFlight { limit: 3, retry_after }) if retry_after > Duration::ZERO
        ));
        assert!(until(&scheduler, |snapshot| waiting(snapshot) == 3).await);
    }

    #[tokio::test]
    async fn a_request_cancelled_while_waiting_gives_its_place_back() {
        let scheduler = Scheduler::new(Limits {
            per_user_waiting: 1,
            ..limits(1, 1)
        });
        let holder = scheduler.admit(person(), Priority::Tutor).await;
        assert!(holder.is_ok());
        let ananya = person();
        let (_never, gone) = hold(&scheduler, ananya, Priority::Tutor);
        assert!(until(&scheduler, |snapshot| waiting(snapshot) == 1).await);

        gone.abort();
        assert!(gone.await.is_err());
        assert_eq!(waiting(scheduler.snapshot()), 0);
        let (next, next_done) = hold(&scheduler, ananya, Priority::Tutor);
        assert!(until(&scheduler, |snapshot| waiting(snapshot) == 1).await);
        drop(holder);
        assert!(
            until(&scheduler, |snapshot| snapshot.in_flight == 1
                && waiting(snapshot) == 0)
            .await
        );
        drop(next);

        assert!(next_done.await.is_ok_and(|admitted| admitted.is_ok()));
        assert!(until(&scheduler, |snapshot| snapshot.in_flight == 0).await);
    }

    #[tokio::test]
    async fn a_full_queue_refuses_at_once_with_the_place_the_request_would_take() {
        let scheduler = Scheduler::new(Limits {
            waiting: 2,
            ..limits(1, 1)
        });
        let holder = scheduler.admit(person(), Priority::Tutor).await;
        assert!(holder.is_ok());
        let _waiting = [
            hold(&scheduler, person(), Priority::Tutor),
            hold(&scheduler, person(), Priority::Tutor),
        ];
        assert!(until(&scheduler, |snapshot| waiting(snapshot) == 2).await);

        let refused = scheduler.admit(person(), Priority::Tutor).await.err();

        assert!(matches!(
            refused,
            Some(Refusal::QueueFull { position: 3, retry_after }) if retry_after > Duration::ZERO
        ));
        assert_eq!(waiting(scheduler.snapshot()), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn a_request_waits_for_minutes_and_is_refused_only_past_the_budget() {
        let scheduler = Scheduler::new(Limits {
            budget: Duration::from_secs(600),
            ..limits(1, 1)
        });
        let holder = scheduler.admit(person(), Priority::Playground).await;
        assert!(holder.is_ok());
        let finishing = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(300)).await;
            drop(holder);
        });

        let patient = scheduler.admit(person(), Priority::Playground).await;
        assert!(
            patient
                .as_ref()
                .is_ok_and(|admitted| admitted.waited >= Duration::from_secs(300))
        );
        assert!(finishing.await.is_ok());
        let late = scheduler.admit(person(), Priority::Playground).await.err();
        drop(patient);

        assert!(matches!(
            late,
            Some(Refusal::WaitedTooLong { waited, position: 1, retry_after })
                if waited >= Duration::from_secs(600) && retry_after > Duration::ZERO
        ));
        assert_eq!(waiting(scheduler.snapshot()), 0);
        assert_eq!(scheduler.snapshot().in_flight, 0);
    }

    #[tokio::test]
    async fn new_limits_apply_to_requests_already_waiting() {
        let scheduler = Scheduler::new(limits(4, 1));
        let ananya = person();
        let first = scheduler.admit(ananya, Priority::Tutor).await;
        assert!(first.is_ok());
        let held = [
            hold(&scheduler, ananya, Priority::Tutor),
            hold(&scheduler, ananya, Priority::Tutor),
        ];
        assert!(until(&scheduler, |snapshot| waiting(snapshot) == 2).await);

        scheduler.reconfigure(Limits {
            waiting: 1,
            ..limits(4, 1)
        });
        assert_eq!(waiting(scheduler.snapshot()), 2);
        let refused = scheduler.admit(person(), Priority::Tutor).await;
        assert!(refused.is_ok());
        drop(refused);
        scheduler.reconfigure(Limits {
            waiting: 1,
            ..limits(4, 3)
        });
        assert_eq!(scheduler.snapshot().in_flight, 3);
        assert_eq!(waiting(scheduler.snapshot()), 0);

        drop(first);
        for (release, done) in held {
            drop(release);
            assert!(done.await.is_ok_and(|admitted| admitted.is_ok()));
        }
        assert!(until(&scheduler, |snapshot| snapshot.in_flight == 0).await);
    }
}
