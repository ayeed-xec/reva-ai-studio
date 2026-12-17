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
    pub budget: Duration,
    pub slots: PerClass<u32>,
}

impl From<Settings> for Limits {
    fn from(settings: Settings) -> Self {
        Self {
            capacity: settings.max_in_flight.get(),
            per_user: settings.per_user_in_flight.get(),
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
    },
    QueueFull {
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
    queues: PerClass<VecDeque<Waiter>>,
    outstanding: HashMap<UserId, u32>,
    next_ticket: u64,
    mean_service: Duration,
    passed_over: u32,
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
                outstanding: HashMap::new(),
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
            priority,
            ticket,
            settled: false,
        };
        let outcome = match tokio::time::timeout(budget, &mut admitted).await {
            Ok(Ok(permit)) => Ok(permit),
            Ok(Err(_)) => Err(self.refusal_after_budget()),
            Err(_) => match self.give_up(priority, ticket) {
                Some(refusal) => Err(refusal),
                None => admitted.try_recv().map_err(|_| self.refusal_after_budget()),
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
        if occupancy.queues.get(priority).is_empty() && occupancy.has_room(priority) {
            return None;
        }
        Some(occupancy.waiting_ahead(priority).saturating_add(1))
    }

    fn enter(self: &Arc<Self>, user: UserId, priority: Priority) -> Result<Entry, Refusal> {
        let mut occupancy = self.lock();
        let held = occupancy.outstanding.get(&user).copied().unwrap_or(0);
        if held >= occupancy.limits.per_user {
            return Err(Refusal::InFlight {
                limit: occupancy.limits.per_user,
            });
        }
        if occupancy.queues.get(priority).is_empty() && occupancy.has_room(priority) {
            occupancy.take_slot(priority);
            occupancy.hold(user);
            return Ok(Entry::Admitted(Permit::new(self, user, priority)));
        }
        let position = occupancy.waiting_ahead(priority).saturating_add(1);
        let wait = occupancy.estimated_wait(priority, position);
        if wait > occupancy.limits.budget {
            return Err(Refusal::QueueFull {
                position,
                retry_after: wait,
            });
        }
        let (admit, admitted) = oneshot::channel();
        let ticket = occupancy.next_ticket;
        occupancy.next_ticket = ticket.wrapping_add(1);
        occupancy.queues.get_mut(priority).push_back(Waiter {
            ticket,
            user,
            admit,
        });
        occupancy.hold(user);
        Ok(Entry::Queued {
            ticket,
            admitted,
            budget: occupancy.limits.budget,
        })
    }

    fn give_up(&self, priority: Priority, ticket: u64) -> Option<Refusal> {
        let mut occupancy = self.lock();
        let index = occupancy
            .queues
            .get(priority)
            .iter()
            .position(|waiter| waiter.ticket == ticket)?;
        let in_higher_classes = occupancy
            .waiting_ahead(priority)
            .saturating_sub(occupancy.queues.get(priority).len());
        let position = in_higher_classes.saturating_add(index).saturating_add(1);
        let waiter = occupancy.queues.get_mut(priority).remove(index)?;
        occupancy.release_hold(waiter.user);
        Some(Refusal::QueueFull {
            position,
            retry_after: occupancy.estimated_wait(priority, position),
        })
    }

    fn refusal_after_budget(&self) -> Refusal {
        Refusal::QueueFull {
            position: 1,
            retry_after: self.lock().mean_service,
        }
    }

    fn leave_queue(&self, priority: Priority, ticket: u64) {
        let mut occupancy = self.lock();
        let queue = occupancy.queues.get_mut(priority);
        if let Some(index) = queue.iter().position(|waiter| waiter.ticket == ticket)
            && let Some(waiter) = queue.remove(index)
        {
            occupancy.release_hold(waiter.user);
        }
    }

    fn release(self: &Arc<Self>, user: UserId, priority: Priority, served_for: Duration) {
        let undelivered = {
            let mut occupancy = self.lock();
            let in_flight = occupancy.in_flight.get_mut(priority);
            *in_flight = in_flight.saturating_sub(1);
            occupancy.total = occupancy.total.saturating_sub(1);
            occupancy.release_hold(user);
            occupancy.mean_service = next_mean_service(occupancy.mean_service, served_for);
            self.dispatch(&mut occupancy)
        };
        drop(undelivered);
    }

    fn dispatch(self: &Arc<Self>, occupancy: &mut Occupancy) -> Vec<Permit> {
        let mut undelivered = Vec::new();
        while let Some(priority) = occupancy.next_class() {
            let Some(waiter) = occupancy.queues.get_mut(priority).pop_front() else {
                break;
            };
            if waiter.admit.is_closed() {
                occupancy.release_hold(waiter.user);
                continue;
            }
            occupancy.note_turn(priority);
            occupancy.take_slot(priority);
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
    fn ready(&self, priority: Priority) -> bool {
        !self.queues.get(priority).is_empty() && self.has_room(priority)
    }

    fn next_class(&self) -> Option<Priority> {
        if self.passed_over >= FAIR_TURN && self.ready(Priority::Playground) {
            return Some(Priority::Playground);
        }
        Priority::HIGHEST_FIRST
            .into_iter()
            .find(|&class| self.ready(class))
    }

    fn note_turn(&mut self, served: Priority) {
        let left_waiting =
            served != Priority::Playground && !self.queues.get(Priority::Playground).is_empty();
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

    fn take_slot(&mut self, priority: Priority) {
        let in_flight = self.in_flight.get_mut(priority);
        *in_flight = in_flight.saturating_add(1);
        self.total = self.total.saturating_add(1);
    }

    fn hold(&mut self, user: UserId) {
        let held = self.outstanding.entry(user).or_insert(0);
        *held = held.saturating_add(1);
    }

    fn release_hold(&mut self, user: UserId) {
        if let Some(held) = self.outstanding.get_mut(&user) {
            *held = held.saturating_sub(1);
            if *held == 0 {
                self.outstanding.remove(&user);
            }
        }
    }

    fn waiting_ahead(&self, priority: Priority) -> usize {
        let fair_turn = usize::try_from(FAIR_TURN).unwrap_or(usize::MAX);
        let ahead: usize = Priority::HIGHEST_FIRST
            .into_iter()
            .filter(|&class| class <= priority && class != Priority::Playground)
            .map(|class| self.queues.get(class).len())
            .sum();
        let keys = self.queues.get(Priority::Playground).len();
        if priority == Priority::Playground {
            keys.saturating_add(ahead.min(keys.saturating_add(1).saturating_mul(fair_turn)))
        } else {
            ahead.saturating_add(keys.min(ahead / fair_turn))
        }
    }

    fn estimated_wait(&self, priority: Priority, position: usize) -> Duration {
        let usable = self.limits.capacity.min(*self.limits.slots.get(priority));
        estimated_wait(position, usable, self.mean_service)
    }
}

struct Place<'a> {
    scheduler: &'a Arc<Scheduler>,
    priority: Priority,
    ticket: u64,
    settled: bool,
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        if !self.settled {
            self.scheduler.leave_queue(self.priority, self.ticket);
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
    use std::time::Duration;

    use studio_plugin::UserId;
    use uuid::Uuid;

    use super::{Limits, Scheduler};
    use crate::domain::{PerClass, Priority};

    #[tokio::test]
    async fn a_busy_tutor_class_reports_the_next_place_in_the_queue() {
        let scheduler = Scheduler::new(Limits {
            capacity: 1,
            per_user: 4,
            budget: Duration::from_secs(60),
            slots: PerClass {
                live_class: 1,
                graded_work: 1,
                tutor: 1,
                playground: 1,
            },
        });
        assert_eq!(scheduler.place_for(Priority::Tutor), None);
        let first = scheduler
            .admit(UserId::from_uuid(Uuid::now_v7()), Priority::Tutor)
            .await;
        assert!(first.is_ok());
        assert_eq!(scheduler.place_for(Priority::Tutor), Some(1));
        let waiting = {
            let scheduler = scheduler.clone();
            tokio::spawn(async move {
                scheduler
                    .admit(UserId::from_uuid(Uuid::now_v7()), Priority::Tutor)
                    .await
                    .is_ok()
            })
        };
        for _ in 0..100 {
            if scheduler.place_for(Priority::Tutor) == Some(2) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(scheduler.place_for(Priority::Tutor), Some(2));
        drop(first);
        assert!(waiting.await.unwrap_or(false));
    }
    fn one_at_a_time() -> std::sync::Arc<Scheduler> {
        Scheduler::new(Limits {
            capacity: 1,
            per_user: 4,
            budget: Duration::from_secs(60),
            slots: PerClass {
                live_class: 1,
                graded_work: 1,
                tutor: 1,
                playground: 1,
            },
        })
    }

    async fn queue_up(
        scheduler: &std::sync::Arc<Scheduler>,
        served: &std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        label: String,
        priority: Priority,
    ) -> tokio::task::JoinHandle<()> {
        let before = scheduler.snapshot();
        let task = {
            let scheduler = scheduler.clone();
            let served = served.clone();
            tokio::spawn(async move {
                if let Ok(admission) = scheduler
                    .admit(UserId::from_uuid(Uuid::now_v7()), priority)
                    .await
                {
                    served
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .push(label);
                    drop(admission);
                }
            })
        };
        let waiting = |snapshot: super::QueueSnapshot| {
            snapshot.classes.live_class.waiting
                + snapshot.classes.graded_work.waiting
                + snapshot.classes.tutor.waiting
                + snapshot.classes.playground.waiting
        };
        for _ in 0..200 {
            if waiting(scheduler.snapshot()) > waiting(before) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        task
    }

    async fn served_in(arrivals: Vec<(String, Priority)>) -> Vec<String> {
        let scheduler = one_at_a_time();
        let served = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let first = scheduler
            .admit(UserId::from_uuid(Uuid::now_v7()), Priority::LiveClass)
            .await;
        assert!(first.is_ok());
        let mut tasks = Vec::new();
        for (label, priority) in arrivals {
            tasks.push(queue_up(&scheduler, &served, label, priority).await);
        }
        drop(first);
        for task in tasks {
            assert!(task.await.is_ok());
        }
        served
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn labelled(label: &str, count: usize, priority: Priority) -> Vec<(String, Priority)> {
        (1..=count)
            .map(|number| (format!("{label} {number}"), priority))
            .collect()
    }

    async fn served_in_turn(lab_requests: usize) -> Vec<String> {
        let mut arrivals = vec![("key".to_owned(), Priority::Playground)];
        arrivals.extend(labelled("lab", lab_requests, Priority::LiveClass));
        served_in(arrivals).await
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
        let served = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let first = scheduler
            .admit(UserId::from_uuid(Uuid::now_v7()), Priority::LiveClass)
            .await;
        assert!(first.is_ok());
        let mut tasks = Vec::new();
        for (label, priority) in labelled("live", 10, Priority::LiveClass) {
            tasks.push(queue_up(&scheduler, &served, label, priority).await);
        }
        assert_eq!(scheduler.place_for(Priority::Playground), Some(5));
        assert_eq!(scheduler.place_for(Priority::LiveClass), Some(11));
        tasks.push(
            queue_up(
                &scheduler,
                &served,
                "key 1".to_owned(),
                Priority::Playground,
            )
            .await,
        );
        assert_eq!(scheduler.place_for(Priority::Playground), Some(10));
        assert_eq!(scheduler.place_for(Priority::LiveClass), Some(12));
        drop(first);
        for task in tasks {
            assert!(task.await.is_ok());
        }
        let order = served
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        assert_eq!(order.iter().position(|label| label == "key 1"), Some(4));
    }
}
