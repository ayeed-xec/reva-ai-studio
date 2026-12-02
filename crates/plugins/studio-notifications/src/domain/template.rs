use std::collections::BTreeMap;

use super::Invalid;

const SUBJECT_LIMIT: usize = 200;
const BODY_LIMIT: usize = 4000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Topic(String);

impl Topic {
    pub(crate) fn new(text: &str) -> Result<Self, Invalid> {
        let well_formed = text.split_once('.').is_some_and(|(plugin, event)| {
            is_name(plugin, |c| c.is_ascii_digit())
                && is_name(event, |c| c.is_ascii_digit() || c == '_')
        });
        if well_formed {
            Ok(Self(text.to_owned()))
        } else {
            Err(Invalid::Topic(text.to_owned()))
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TemplateText {
    pub subject: String,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Rendered {
    pub subject: String,
    pub body: String,
}

impl TemplateText {
    pub(crate) fn new(subject: String, body: String) -> Result<Self, Invalid> {
        let subject_length = subject.trim().chars().count();
        if subject_length == 0 || subject_length > SUBJECT_LIMIT || subject.contains('\n') {
            return Err(Invalid::Subject);
        }
        let body_length = body.trim().chars().count();
        if body_length == 0 || body_length > BODY_LIMIT {
            return Err(Invalid::Body);
        }
        pieces(&subject)?;
        pieces(&body)?;
        Ok(Self { subject, body })
    }

    pub(crate) fn render(&self, facts: &BTreeMap<String, String>) -> Result<Rendered, Invalid> {
        Ok(Rendered {
            subject: fill(&self.subject, facts)?,
            body: fill(&self.body, facts)?,
        })
    }
}

enum Piece<'a> {
    Text(&'a str),
    Fact(&'a str),
}

fn pieces(text: &str) -> Result<Vec<Piece<'_>>, Invalid> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("{{") {
        let (name, remainder) = after.split_once("}}").ok_or(Invalid::UnclosedPlaceholder)?;
        let name = name.trim();
        if !is_name(name, |c| c.is_ascii_digit() || c == '_') {
            return Err(Invalid::PlaceholderName(name.to_owned()));
        }
        pieces.push(Piece::Text(before));
        pieces.push(Piece::Fact(name));
        rest = remainder;
    }
    pieces.push(Piece::Text(rest));
    Ok(pieces)
}

fn fill(text: &str, facts: &BTreeMap<String, String>) -> Result<String, Invalid> {
    pieces(text)?
        .into_iter()
        .map(|piece| match piece {
            Piece::Text(text) => Ok(text),
            Piece::Fact(name) => facts
                .get(name)
                .map(String::as_str)
                .ok_or_else(|| Invalid::MissingFact(name.to_owned())),
        })
        .collect()
}

fn is_name(text: &str, also: impl Fn(char) -> bool) -> bool {
    text.chars()
        .next()
        .is_some_and(|first| first.is_ascii_lowercase())
        && text.chars().all(|c| c.is_ascii_lowercase() || also(c))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{Invalid, Rendered, TemplateText, Topic};

    fn facts(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    fn released() -> Result<TemplateText, Invalid> {
        TemplateText::new(
            "Grade released for {{lab}}".to_owned(),
            "You scored {{ score }} on {{lab}}.".to_owned(),
        )
    }

    #[test]
    fn fills_each_placeholder_with_its_fact() -> Result<(), Invalid> {
        let rendered =
            released()?.render(&facts(&[("lab", "Intro to NumPy"), ("score", "18 of 20")]))?;

        assert_eq!(
            rendered,
            Rendered {
                subject: "Grade released for Intro to NumPy".to_owned(),
                body: "You scored 18 of 20 on Intro to NumPy.".to_owned(),
            }
        );
        Ok(())
    }

    #[test]
    fn names_the_fact_a_request_left_out() -> Result<(), Invalid> {
        let rendered = released()?.render(&facts(&[("lab", "Intro to NumPy")]));

        assert_eq!(rendered, Err(Invalid::MissingFact("score".to_owned())));
        Ok(())
    }

    #[test]
    fn refuses_a_placeholder_that_is_not_closed() {
        let template = TemplateText::new("Booking confirmed".to_owned(), "Slot {{slot".to_owned());

        assert_eq!(template, Err(Invalid::UnclosedPlaceholder));
    }

    #[test]
    fn refuses_a_placeholder_name_with_spaces_or_capitals() {
        let template = TemplateText::new("Hello {{First Name}}".to_owned(), "Body".to_owned());

        assert_eq!(
            template,
            Err(Invalid::PlaceholderName("First Name".to_owned()))
        );
    }

    #[test]
    fn refuses_an_empty_or_multi_line_subject_and_an_empty_body() {
        assert_eq!(
            TemplateText::new("  ".to_owned(), "Body".to_owned()),
            Err(Invalid::Subject)
        );
        assert_eq!(
            TemplateText::new("Line one\nLine two".to_owned(), "Body".to_owned()),
            Err(Invalid::Subject)
        );
        assert_eq!(
            TemplateText::new("Subject".to_owned(), "\n".to_owned()),
            Err(Invalid::Body)
        );
    }

    #[test]
    fn accepts_a_plugin_id_and_an_event_as_a_topic() {
        assert!(Topic::new("grading.released").is_ok());
        assert!(Topic::new("booking.no_show2").is_ok());
        assert_eq!(
            Topic::new("Grading.released"),
            Err(Invalid::Topic("Grading.released".to_owned()))
        );
        assert!(Topic::new("grading").is_err());
        assert!(Topic::new("grading.released.again").is_err());
        assert!(Topic::new("grading.").is_err());
    }
}
