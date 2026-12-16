use serde::Deserialize;
use time::OffsetDateTime;

const SEAT_HOLDING: [&str; 3] = ["planned", "notified", "active"];
const LIVE_RESERVATION: [&str; 2] = ["requested", "confirmed"];

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Turn {
    pub id: String,
    pub reservation_id: String,
    pub user_id: Option<String>,
    pub share_id: String,
    #[serde(with = "time::serde::rfc3339")]
    pub starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub ends_at: OffsetDateTime,
    pub state: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reservation {
    pub id: String,
    pub kind: String,
    pub state: String,
    pub user_id: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub ends_at: OffsetDateTime,
}

impl Turn {
    pub fn holds_seat(&self) -> bool {
        SEAT_HOLDING.contains(&self.state.as_str())
    }
}

impl Reservation {
    pub fn live(&self) -> bool {
        LIVE_RESERVATION.contains(&self.state.as_str())
    }
}

fn overlaps(a: (OffsetDateTime, OffsetDateTime), b: (OffsetDateTime, OffsetDateTime)) -> bool {
    a.0 < b.1 && b.0 < a.1
}

pub fn double_booked_shares(turns: &[Turn]) -> Vec<(String, String)> {
    let held: Vec<&Turn> = turns.iter().filter(|turn| turn.holds_seat()).collect();
    let mut clashes = Vec::new();
    for (index, first) in held.iter().enumerate() {
        for second in &held[index + 1..] {
            let same_share = first.share_id == second.share_id;
            let same_person = first.user_id.is_some() && first.user_id == second.user_id;
            if (same_share || same_person)
                && overlaps(
                    (first.starts_at, first.ends_at),
                    (second.starts_at, second.ends_at),
                )
            {
                clashes.push((first.id.clone(), second.id.clone()));
            }
        }
    }
    clashes
}

pub fn double_booked_people(reservations: &[Reservation], kind: &str) -> Vec<(String, String)> {
    let live: Vec<&Reservation> = reservations
        .iter()
        .filter(|reservation| reservation.kind == kind && reservation.live())
        .collect();
    let mut clashes = Vec::new();
    for (index, first) in live.iter().enumerate() {
        for second in &live[index + 1..] {
            if first.user_id.is_some()
                && first.user_id == second.user_id
                && overlaps(
                    (first.starts_at, first.ends_at),
                    (second.starts_at, second.ends_at),
                )
            {
                clashes.push((first.id.clone(), second.id.clone()));
            }
        }
    }
    clashes
}

pub fn most_at_once(reservations: &[Reservation], kind: &str) -> usize {
    let live: Vec<&Reservation> = reservations
        .iter()
        .filter(|reservation| reservation.kind == kind && reservation.state == "confirmed")
        .collect();
    live.iter()
        .map(|probe| {
            live.iter()
                .filter(|other| {
                    other.starts_at <= probe.starts_at && probe.starts_at < other.ends_at
                })
                .count()
        })
        .max()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use serde_json::json;

    use super::{Reservation, Turn, double_booked_people, double_booked_shares, most_at_once};

    type Made<T> = Result<T, Box<dyn Error>>;

    fn turn(
        id: &str,
        reservation: &str,
        user: &str,
        share: &str,
        span: (&str, &str),
        state: &str,
    ) -> Made<Turn> {
        let (from, to) = span;
        Ok(serde_json::from_value(json!({
            "id": id, "reservationId": reservation, "group": null, "experimentId": null,
            "userId": user, "shareId": share, "slot": 0,
            "startsAt": from, "endsAt": to, "state": state
        }))?)
    }

    fn practice(id: &str, user: &str, from: &str, to: &str, state: &str) -> Made<Reservation> {
        Ok(serde_json::from_value(json!({
            "id": id, "kind": "practice", "state": state, "userId": user,
            "startsAt": from, "endsAt": to
        }))?)
    }

    const NINE: &str = "2027-01-11T09:00:00Z";
    const NINE_THIRTY: &str = "2027-01-11T09:30:00.5Z";
    const TEN: &str = "2027-01-11T10:00:00Z";

    #[test]
    fn rotating_turns_on_one_share_are_not_double_booked() -> Made<()> {
        let turns = [
            turn("t1", "r1", "u1", "gpu-0/0", (NINE, NINE_THIRTY), "finished")?,
            turn("t2", "r1", "u2", "gpu-0/0", (NINE, NINE_THIRTY), "active")?,
            turn("t3", "r1", "u3", "gpu-0/0", (NINE_THIRTY, TEN), "planned")?,
            turn("t4", "r1", "u4", "gpu-0/1", (NINE, TEN), "planned")?,
        ];
        assert_eq!(double_booked_shares(&turns).len(), 0);
        Ok(())
    }

    #[test]
    fn finds_two_seat_holders_on_one_share_at_once() -> Made<()> {
        let turns = [
            turn("t1", "r1", "u1", "gpu-0/0", (NINE, TEN), "planned")?,
            turn("t2", "r2", "u2", "gpu-0/0", (NINE_THIRTY, TEN), "notified")?,
        ];
        assert_eq!(
            double_booked_shares(&turns),
            [("t1".to_owned(), "t2".to_owned())]
        );
        Ok(())
    }

    #[test]
    fn finds_one_person_on_two_shares_from_two_bookings() -> Made<()> {
        let turns = [
            turn("t1", "r1", "u1", "gpu-0/0", (NINE, TEN), "planned")?,
            turn("t2", "r2", "u1", "gpu-0/1", (NINE, TEN), "planned")?,
        ];
        assert_eq!(double_booked_shares(&turns).len(), 1);
        Ok(())
    }

    #[test]
    fn finds_one_person_on_two_shares_within_one_booking() -> Made<()> {
        let turns = [
            turn("t1", "r1", "u1", "gpu-0/0", (NINE, TEN), "planned")?,
            turn("t2", "r1", "u1", "gpu-0/1", (NINE_THIRTY, TEN), "planned")?,
        ];
        assert_eq!(double_booked_shares(&turns).len(), 1);
        Ok(())
    }

    #[test]
    fn finds_overlapping_live_practice_for_one_person() -> Made<()> {
        let reservations = [
            practice("r1", "u1", NINE, TEN, "confirmed")?,
            practice("r2", "u1", NINE_THIRTY, TEN, "requested")?,
            practice("r3", "u1", NINE, TEN, "declined")?,
            practice("r4", "u2", NINE, TEN, "confirmed")?,
        ];
        assert_eq!(
            double_booked_people(&reservations, "practice"),
            [("r1".to_owned(), "r2".to_owned())]
        );
        assert_eq!(most_at_once(&reservations, "practice"), 2);
        Ok(())
    }
}
