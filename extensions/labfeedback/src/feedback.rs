use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

pub const COMMENT_LIMIT: usize = 280;
pub const LABS_KEPT: usize = 30;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum FeedbackError {
    #[error("Pick a rating from 1 to 5, then send your feedback again.")]
    NoRating,
    #[error("Your comment is longer than 280 characters. Shorten it and send it again.")]
    CommentTooLong,
    #[error("That lab is no longer in the list. Reload the page and pick it again.")]
    UnknownLab,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lab {
    pub id: String,
    pub title: String,
    #[serde(with = "time::serde::rfc3339")]
    pub published_at: OffsetDateTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct Rating(u8);

impl TryFrom<u8> for Rating {
    type Error = FeedbackError;

    fn try_from(stars: u8) -> Result<Self, FeedbackError> {
        (1..=5)
            .contains(&stars)
            .then_some(Self(stars))
            .ok_or(FeedbackError::NoRating)
    }
}

impl From<Rating> for u8 {
    fn from(rating: Rating) -> Self {
        rating.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feedback {
    pub person: String,
    pub rating: Rating,
    pub comment: String,
    #[serde(with = "time::serde::rfc3339")]
    pub given_at: OffsetDateTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    pub responses: usize,
    pub average_tenths: u64,
}

impl Summary {
    pub fn average(&self) -> String {
        format!("{}.{}", self.average_tenths / 10, self.average_tenths % 10)
    }
}

fn rating(field: Option<&str>) -> Result<Rating, FeedbackError> {
    field
        .and_then(|text| text.trim().parse::<u8>().ok())
        .ok_or(FeedbackError::NoRating)
        .and_then(Rating::try_from)
}

fn comment(text: &str) -> Result<String, FeedbackError> {
    let trimmed = text.trim();
    if trimmed.chars().count() > COMMENT_LIMIT {
        return Err(FeedbackError::CommentTooLong);
    }
    Ok(trimmed.to_owned())
}

fn find_lab<'a>(labs: &'a [Lab], lab_id: &str) -> Result<&'a Lab, FeedbackError> {
    labs.iter()
        .find(|lab| lab.id == lab_id)
        .ok_or(FeedbackError::UnknownLab)
}

pub fn check(
    labs: &[Lab],
    person: &str,
    lab_id: &str,
    stars: Option<&str>,
    text: &str,
    now: OffsetDateTime,
) -> Result<(Lab, Feedback), FeedbackError> {
    let lab = find_lab(labs, lab_id)?.clone();
    let feedback = Feedback {
        person: person.to_owned(),
        rating: rating(stars)?,
        comment: comment(text)?,
        given_at: now,
    };
    Ok((lab, feedback))
}

pub fn record_lab(labs: &mut Vec<Lab>, lab: Lab) {
    labs.retain(|known| known.id != lab.id);
    labs.insert(0, lab);
    labs.truncate(LABS_KEPT);
}

pub fn give(responses: &mut Vec<Feedback>, feedback: Feedback) {
    responses.retain(|earlier| earlier.person != feedback.person);
    responses.push(feedback);
}

pub fn summary(responses: &[Feedback]) -> Option<Summary> {
    let count = u64::try_from(responses.len())
        .ok()
        .filter(|count| *count > 0)?;
    let stars: u64 = responses
        .iter()
        .map(|feedback| u64::from(u8::from(feedback.rating)))
        .sum();
    Some(Summary {
        responses: responses.len(),
        average_tenths: (stars * 20 + count) / (count * 2),
    })
}

pub fn comments_newest_first(responses: &[Feedback]) -> Vec<&Feedback> {
    let mut comments: Vec<&Feedback> = responses
        .iter()
        .filter(|feedback| !feedback.comment.is_empty())
        .collect();
    comments.sort_by_key(|feedback| std::cmp::Reverse(feedback.given_at));
    comments
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    fn feedback(person: &str, stars: u8, comment: &str, given_at: OffsetDateTime) -> Feedback {
        Feedback {
            person: person.to_owned(),
            rating: Rating(stars),
            comment: comment.to_owned(),
            given_at,
        }
    }

    fn lab(id: &str) -> Lab {
        Lab {
            id: id.to_owned(),
            title: format!("Lab {id}"),
            published_at: datetime!(2026-12-01 09:00 UTC),
        }
    }

    #[test]
    fn accepts_ratings_from_one_to_five_only() {
        assert_eq!(rating(Some("4")), Ok(Rating(4)));
        assert_eq!(rating(Some("0")), Err(FeedbackError::NoRating));
        assert_eq!(rating(Some("6")), Err(FeedbackError::NoRating));
        assert_eq!(rating(Some("great")), Err(FeedbackError::NoRating));
        assert_eq!(rating(None), Err(FeedbackError::NoRating));
    }

    #[test]
    fn trims_comments_and_refuses_long_ones() {
        assert_eq!(comment("  clear steps \n"), Ok("clear steps".to_owned()));
        assert_eq!(
            comment(&"a".repeat(COMMENT_LIMIT)).map(|text| text.len()),
            Ok(280)
        );
        assert_eq!(
            comment(&"a".repeat(COMMENT_LIMIT + 1)),
            Err(FeedbackError::CommentTooLong)
        );
    }

    #[test]
    fn a_second_rating_replaces_the_first_from_the_same_person() {
        let mut responses = vec![feedback("asha", 2, "", datetime!(2026-12-01 10:00 UTC))];
        give(
            &mut responses,
            feedback("asha", 5, "better now", datetime!(2026-12-02 10:00 UTC)),
        );
        give(
            &mut responses,
            feedback("ravi", 3, "", datetime!(2026-12-02 11:00 UTC)),
        );
        assert_eq!(responses.len(), 2);
        assert_eq!(responses[0].rating, Rating(5));
    }

    #[test]
    fn averages_to_one_decimal_rounding_half_up() {
        let at = datetime!(2026-12-01 10:00 UTC);
        let responses = [
            feedback("a", 5, "", at),
            feedback("b", 4, "", at),
            feedback("c", 4, "", at),
        ];
        let summary = summary(&responses);
        assert_eq!(
            summary.map(|summary| summary.average()),
            Some("4.3".to_owned())
        );
        assert_eq!(summary.map(|summary| summary.responses), Some(3));
        let halves = [feedback("a", 4, "", at), feedback("b", 5, "", at)];
        assert_eq!(
            super::summary(&halves).map(|summary| summary.average()),
            Some("4.5".to_owned())
        );
        assert_eq!(super::summary(&[]), None);
    }

    #[test]
    fn lists_only_comments_newest_first() {
        let responses = [
            feedback("a", 5, "first", datetime!(2026-12-01 10:00 UTC)),
            feedback("b", 4, "", datetime!(2026-12-03 10:00 UTC)),
            feedback("c", 3, "latest", datetime!(2026-12-02 10:00 UTC)),
        ];
        let comments: Vec<&str> = comments_newest_first(&responses)
            .into_iter()
            .map(|feedback| feedback.comment.as_str())
            .collect();
        assert_eq!(comments, ["latest", "first"]);
    }

    #[test]
    fn a_republished_lab_moves_to_the_top_once() {
        let mut labs = vec![lab("one"), lab("two")];
        record_lab(&mut labs, lab("two"));
        let ids: Vec<&str> = labs.iter().map(|lab| lab.id.as_str()).collect();
        assert_eq!(ids, ["two", "one"]);
    }

    #[test]
    fn keeps_only_the_most_recent_labs() {
        let mut labs = Vec::new();
        for number in 0..=LABS_KEPT {
            record_lab(&mut labs, lab(&number.to_string()));
        }
        assert_eq!(labs.len(), LABS_KEPT);
        assert_eq!(labs[0].id, LABS_KEPT.to_string());
        assert_eq!(find_lab(&labs, "0"), Err(FeedbackError::UnknownLab));
    }
}
