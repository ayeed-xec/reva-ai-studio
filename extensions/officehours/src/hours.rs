use serde::{Deserialize, Serialize};
use time::macros::format_description;
use time::{Date, Duration, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

pub const SPOT_MINUTES: i64 = 15;
pub const LONGEST_MINUTES: i64 = 240;
pub const PLACE_LIMIT: usize = 200;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum HoursError {
    #[error("Pick a date for your office hours, then publish again.")]
    BadDate,
    #[error("Enter a start and an end time, for example 14:00 and 15:00, then publish again.")]
    BadTime,
    #[error("The end time must be at least 15 minutes after the start time.")]
    TooShort,
    #[error("Office hours can last at most 4 hours. Publish a second block for more time.")]
    TooLong,
    #[error("That time has already passed. Pick a later time or another day.")]
    InThePast,
    #[error("Say where students should come: a room or a meeting link.")]
    NoPlace,
    #[error("Keep the place under 200 characters.")]
    PlaceTooLong,
    #[error("These office hours were removed. Pick another time from the list.")]
    NoSuchSession,
    #[error("That time is not free any more. Pick another free time.")]
    SpotTaken,
    #[error("You already have a time in these office hours. Cancel it first to pick another.")]
    AlreadyBooked,
    #[error("That time is not one of the free times. Pick a time from the list.")]
    NoSuchSpot,
    #[error("You have no booking in these office hours.")]
    NoBooking,
    #[error(
        "Only the teacher who published these office hours, or an administrator, can remove them."
    )]
    NotYours,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Booking {
    pub spot: u8,
    pub person: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub host: String,
    pub host_name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub starts_at: OffsetDateTime,
    pub spots: u8,
    pub place: String,
    pub bookings: Vec<Booking>,
}

pub struct Plan<'a> {
    pub date: &'a str,
    pub starts: &'a str,
    pub ends: &'a str,
    pub place: &'a str,
}

pub struct Person<'a> {
    pub id: &'a str,
    pub name: &'a str,
}

impl Session {
    pub fn spot_starts_at(&self, spot: u8) -> OffsetDateTime {
        self.starts_at + Duration::minutes(SPOT_MINUTES * i64::from(spot))
    }

    pub fn ends_at(&self) -> OffsetDateTime {
        self.spot_starts_at(self.spots)
    }

    pub fn booking_of(&self, person: &str) -> Option<&Booking> {
        self.bookings
            .iter()
            .find(|booking| booking.person == person)
    }

    pub fn free_spots(&self, now: OffsetDateTime) -> Vec<u8> {
        (0..self.spots)
            .filter(|spot| self.spot_starts_at(*spot) > now)
            .filter(|spot| self.bookings.iter().all(|booking| booking.spot != *spot))
            .collect()
    }
}

fn local(date: &str, time: &str, offset: UtcOffset) -> Result<OffsetDateTime, HoursError> {
    let date = Date::parse(date.trim(), format_description!("[year]-[month]-[day]"))
        .map_err(|_| HoursError::BadDate)?;
    let time = Time::parse(time.trim(), format_description!("[hour]:[minute]"))
        .map_err(|_| HoursError::BadTime)?;
    Ok(PrimitiveDateTime::new(date, time)
        .assume_offset(offset)
        .to_offset(UtcOffset::UTC))
}

pub fn publish(
    plan: &Plan<'_>,
    host: &Person<'_>,
    id: String,
    offset: UtcOffset,
    now: OffsetDateTime,
) -> Result<Session, HoursError> {
    let starts_at = local(plan.date, plan.starts, offset)?;
    let ends_at = local(plan.date, plan.ends, offset)?;
    let minutes = (ends_at - starts_at).whole_minutes();
    if minutes < SPOT_MINUTES {
        return Err(HoursError::TooShort);
    }
    if minutes > LONGEST_MINUTES {
        return Err(HoursError::TooLong);
    }
    if starts_at <= now {
        return Err(HoursError::InThePast);
    }
    let place = plan.place.trim();
    if place.is_empty() {
        return Err(HoursError::NoPlace);
    }
    if place.chars().count() > PLACE_LIMIT {
        return Err(HoursError::PlaceTooLong);
    }
    Ok(Session {
        id,
        host: host.id.to_owned(),
        host_name: host.name.to_owned(),
        starts_at,
        spots: u8::try_from(minutes / SPOT_MINUTES).map_err(|_| HoursError::TooLong)?,
        place: place.to_owned(),
        bookings: Vec::new(),
    })
}

pub fn add(sessions: &mut Vec<Session>, session: Session, now: OffsetDateTime) {
    sessions.push(session);
    prune(sessions, now);
}

pub fn prune(sessions: &mut Vec<Session>, now: OffsetDateTime) {
    sessions.retain(|session| session.ends_at() > now);
    sessions.sort_by_key(|session| session.starts_at);
}

fn session_mut<'a>(sessions: &'a mut [Session], id: &str) -> Result<&'a mut Session, HoursError> {
    sessions
        .iter_mut()
        .find(|session| session.id == id)
        .ok_or(HoursError::NoSuchSession)
}

pub fn book(
    sessions: &mut [Session],
    session_id: &str,
    spot: Option<u8>,
    student: &Person<'_>,
    now: OffsetDateTime,
) -> Result<OffsetDateTime, HoursError> {
    let session = session_mut(sessions, session_id)?;
    if session.booking_of(student.id).is_some() {
        return Err(HoursError::AlreadyBooked);
    }
    let spot = spot
        .filter(|spot| *spot < session.spots && session.spot_starts_at(*spot) > now)
        .ok_or(HoursError::NoSuchSpot)?;
    if session.bookings.iter().any(|booking| booking.spot == spot) {
        return Err(HoursError::SpotTaken);
    }
    session.bookings.push(Booking {
        spot,
        person: student.id.to_owned(),
        name: student.name.to_owned(),
    });
    session.bookings.sort_by_key(|booking| booking.spot);
    Ok(session.spot_starts_at(spot))
}

pub fn cancel(sessions: &mut [Session], session_id: &str, person: &str) -> Result<(), HoursError> {
    let session = session_mut(sessions, session_id)?;
    let before = session.bookings.len();
    session.bookings.retain(|booking| booking.person != person);
    if session.bookings.len() == before {
        return Err(HoursError::NoBooking);
    }
    Ok(())
}

pub fn may_withdraw(session: &Session, person: &str, is_admin: bool) -> bool {
    is_admin || session.host == person
}

pub fn withdraw(
    sessions: &mut Vec<Session>,
    session_id: &str,
    person: &str,
    is_admin: bool,
) -> Result<Session, HoursError> {
    let index = sessions
        .iter()
        .position(|session| session.id == session_id)
        .ok_or(HoursError::NoSuchSession)?;
    if !sessions
        .get(index)
        .is_some_and(|session| may_withdraw(session, person, is_admin))
    {
        return Err(HoursError::NotYours);
    }
    Ok(sessions.remove(index))
}

#[cfg(test)]
mod tests {
    use time::macros::{datetime, offset};

    use super::*;

    const NOW: OffsetDateTime = datetime!(2026-12-03 04:00 UTC);
    const INDIA: UtcOffset = offset!(+5:30);
    const MEERA: Person<'static> = Person {
        id: "meera",
        name: "Dr Meera Iyer",
    };
    const ASHA: Person<'static> = Person {
        id: "asha",
        name: "Asha Rao",
    };
    const RAVI: Person<'static> = Person {
        id: "ravi",
        name: "Ravi Kumar",
    };

    fn plan<'a>(starts: &'a str, ends: &'a str) -> Plan<'a> {
        Plan {
            date: "2026-12-03",
            starts,
            ends,
            place: "Room 204",
        }
    }

    fn session() -> Result<Session, HoursError> {
        publish(&plan("14:00", "15:00"), &MEERA, "s1".to_owned(), INDIA, NOW)
    }

    #[test]
    fn an_hour_in_local_time_becomes_four_spots_stored_in_utc() -> Result<(), HoursError> {
        let session = session()?;
        assert_eq!(session.starts_at, datetime!(2026-12-03 08:30 UTC));
        assert_eq!(session.spots, 4);
        assert_eq!(session.ends_at(), datetime!(2026-12-03 09:30 UTC));
        assert_eq!(session.free_spots(NOW), [0, 1, 2, 3]);
        Ok(())
    }

    #[test]
    fn refuses_office_hours_that_cannot_be_booked() {
        let publish_plan = |plan: Plan<'_>| publish(&plan, &MEERA, "s".to_owned(), INDIA, NOW);
        assert_eq!(
            publish_plan(plan("14:00", "14:10")),
            Err(HoursError::TooShort)
        );
        assert_eq!(
            publish_plan(plan("15:00", "14:00")),
            Err(HoursError::TooShort)
        );
        assert_eq!(
            publish_plan(plan("09:00", "13:30")),
            Err(HoursError::TooLong)
        );
        assert_eq!(
            publish_plan(plan("09:00", "09:30")),
            Err(HoursError::InThePast)
        );
        assert_eq!(publish_plan(plan("2pm", "3pm")), Err(HoursError::BadTime));
        assert_eq!(
            publish_plan(Plan {
                place: " ",
                ..plan("14:00", "15:00")
            }),
            Err(HoursError::NoPlace)
        );
        assert_eq!(
            publish_plan(Plan {
                date: "",
                ..plan("14:00", "15:00")
            }),
            Err(HoursError::BadDate)
        );
    }

    #[test]
    fn a_spot_is_booked_by_one_student_only() -> Result<(), HoursError> {
        let mut sessions = vec![session()?];
        assert_eq!(
            book(&mut sessions, "s1", Some(1), &ASHA, NOW),
            Ok(datetime!(2026-12-03 08:45 UTC))
        );
        assert_eq!(
            book(&mut sessions, "s1", Some(1), &RAVI, NOW),
            Err(HoursError::SpotTaken)
        );
        assert_eq!(
            book(&mut sessions, "s1", Some(2), &ASHA, NOW),
            Err(HoursError::AlreadyBooked)
        );
        assert_eq!(sessions[0].free_spots(NOW), [0, 2, 3]);
        Ok(())
    }

    #[test]
    fn refuses_spots_outside_the_session_or_already_started() -> Result<(), HoursError> {
        let mut sessions = vec![session()?];
        assert_eq!(
            book(&mut sessions, "s1", Some(4), &ASHA, NOW),
            Err(HoursError::NoSuchSpot)
        );
        assert_eq!(
            book(&mut sessions, "s1", None, &ASHA, NOW),
            Err(HoursError::NoSuchSpot)
        );
        let during = datetime!(2026-12-03 08:50 UTC);
        assert_eq!(
            book(&mut sessions, "s1", Some(1), &ASHA, during),
            Err(HoursError::NoSuchSpot)
        );
        assert_eq!(sessions[0].free_spots(during), [2, 3]);
        assert_eq!(
            book(&mut sessions, "gone", Some(1), &ASHA, NOW),
            Err(HoursError::NoSuchSession)
        );
        Ok(())
    }

    #[test]
    fn a_cancelled_spot_is_free_again() -> Result<(), HoursError> {
        let mut sessions = vec![session()?];
        book(&mut sessions, "s1", Some(0), &ASHA, NOW)?;
        assert_eq!(cancel(&mut sessions, "s1", "asha"), Ok(()));
        assert_eq!(
            cancel(&mut sessions, "s1", "asha"),
            Err(HoursError::NoBooking)
        );
        assert_eq!(
            book(&mut sessions, "s1", Some(0), &RAVI, NOW).map(|_| ()),
            Ok(())
        );
        Ok(())
    }

    #[test]
    fn ended_sessions_are_dropped_and_the_rest_sorted() -> Result<(), HoursError> {
        let late = publish(&plan("16:00", "16:30"), &MEERA, "s2".to_owned(), INDIA, NOW)?;
        let mut sessions = Vec::new();
        add(&mut sessions, late, NOW);
        add(&mut sessions, session()?, NOW);
        let ids: Vec<&str> = sessions.iter().map(|session| session.id.as_str()).collect();
        assert_eq!(ids, ["s1", "s2"]);
        prune(&mut sessions, datetime!(2026-12-03 09:30 UTC));
        assert_eq!(sessions.len(), 1);
        Ok(())
    }

    #[test]
    fn only_the_host_or_an_administrator_withdraws() -> Result<(), HoursError> {
        let mut sessions = vec![session()?];
        assert_eq!(
            withdraw(&mut sessions, "s1", "ravi", false),
            Err(HoursError::NotYours)
        );
        assert_eq!(
            withdraw(&mut sessions, "s1", "meera", false).map(|session| session.id),
            Ok("s1".to_owned())
        );
        assert_eq!(sessions.len(), 0);
        Ok(())
    }
}
