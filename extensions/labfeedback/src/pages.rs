use std::collections::BTreeMap;
use std::fmt::Write;

use axum::response::Html;
use studio_extension::page::{Tone, document, escape, message};
use time::OffsetDateTime;
use time::macros::format_description;

use crate::feedback::{COMMENT_LIMIT, Feedback, Lab, comments_newest_first, summary};

pub struct Rated {
    pub lab: Lab,
    pub mine: Option<Feedback>,
}

pub struct Results {
    pub lab: Lab,
    pub responses: Vec<Feedback>,
}

pub fn day(at: OffsetDateTime) -> String {
    at.format(format_description!(
        "[day padding:none] [month repr:short] [year]"
    ))
    .unwrap_or_default()
}

pub fn feedback(labs: &[Rated], outcome: Option<(Tone, String)>) -> Html<String> {
    let mut body = String::from(
        "<h1>Lab feedback</h1><p class=\"lead\">Tell your teacher how each lab went: pick a rating and, if you like, add a comment. Your teacher sees the ratings and comments; names stay hidden unless your teacher chooses to show them.</p>",
    );
    if let Some((tone, text)) = outcome {
        body.push_str(&message(tone, &text));
    }
    if labs.is_empty() {
        body.push_str("<section><h2>No labs to rate yet</h2><p>When your teacher publishes a lab, it appears here and you can rate it.</p></section>");
    }
    for (index, rated) in labs.iter().enumerate() {
        body.push_str(&rating_form(index, rated));
    }
    document("Lab feedback", &body)
}

fn rating_form(index: usize, rated: &Rated) -> String {
    let lab = &rated.lab;
    let mut form = format!(
        "<section aria-labelledby=\"lab-{index}\"><h2 id=\"lab-{index}\">{}</h2><p class=\"meta\">Published {}</p>",
        escape(&lab.title),
        day(lab.published_at)
    );
    if let Some(mine) = &rated.mine {
        let _ = write!(
            form,
            "<p class=\"meta\">You rated this {} out of 5. Send it again to change your rating.</p>",
            u8::from(mine.rating)
        );
    }
    let _ = write!(
        form,
        "<form method=\"post\" action=\"feedback\"><input type=\"hidden\" name=\"lab\" value=\"{}\"><fieldset><legend>How useful was this lab?</legend><div class=\"choices\">",
        escape(&lab.id)
    );
    let chosen = rated.mine.as_ref().map(|mine| u8::from(mine.rating));
    for (stars, label) in [
        (1, "1 (not useful)"),
        (2, "2"),
        (3, "3"),
        (4, "4"),
        (5, "5 (very useful)"),
    ] {
        let checked = if chosen == Some(stars) {
            " checked"
        } else {
            ""
        };
        let _ = write!(
            form,
            "<label><input type=\"radio\" name=\"rating\" value=\"{stars}\" required{checked}> {label}</label>"
        );
    }
    let comment = rated
        .mine
        .as_ref()
        .map_or(String::new(), |mine| escape(&mine.comment));
    let _ = write!(
        form,
        "</div></fieldset><label for=\"comment-{index}\">Comment (optional)<span class=\"hint\">Up to {COMMENT_LIMIT} characters. What helped, or what was confusing?</span></label><textarea id=\"comment-{index}\" name=\"comment\" maxlength=\"{COMMENT_LIMIT}\">{comment}</textarea><button type=\"submit\">Send feedback</button></form></section>"
    );
    form
}

pub fn results(labs: &[Results], names: Option<&BTreeMap<String, String>>) -> Html<String> {
    let toggle = if names.is_some() {
        "Names are shown. <a href=\"results\">Hide names</a>"
    } else {
        "Names are hidden. <a href=\"results?names=shown\">Show names</a>"
    };
    let mut body = format!(
        "<h1>Lab feedback results</h1><p class=\"lead\">The average rating and the comments students left for each lab, newest lab first. {toggle}</p>"
    );
    if labs.is_empty() {
        body.push_str("<section><h2>No labs published yet</h2><p>Publish a lab to your class. Students can then rate it on their Lab feedback page, and the results appear here.</p></section>");
    }
    for (index, result) in labs.iter().enumerate() {
        body.push_str(&lab_results(index, result, names));
    }
    document("Lab feedback results", &body)
}

fn lab_results(index: usize, result: &Results, names: Option<&BTreeMap<String, String>>) -> String {
    let mut section = format!(
        "<section aria-labelledby=\"lab-{index}\"><h2 id=\"lab-{index}\">{}</h2><p class=\"meta\">Published {}</p>",
        escape(&result.lab.title),
        day(result.lab.published_at)
    );
    let Some(summary) = summary(&result.responses) else {
        section.push_str(
            "<p>No feedback yet. Students see this lab on their Lab feedback page.</p></section>",
        );
        return section;
    };
    let students = if summary.responses == 1 {
        "student"
    } else {
        "students"
    };
    let _ = write!(
        section,
        "<p><strong>{} out of 5</strong> from {} {students}</p>",
        summary.average(),
        summary.responses
    );
    let comments = comments_newest_first(&result.responses);
    if comments.is_empty() {
        section.push_str("<p class=\"meta\">No comments yet.</p>");
    } else {
        section.push_str("<ul class=\"plain\">");
        for feedback in comments {
            let name = names
                .map(|names| {
                    let name = names
                        .get(&feedback.person)
                        .map_or("Name not available", String::as_str);
                    format!(", {}", escape(name))
                })
                .unwrap_or_default();
            let _ = write!(
                section,
                "<li><p>{}</p><p class=\"meta\">Rated {} out of 5, {}{name}</p></li>",
                escape(&feedback.comment),
                u8::from(feedback.rating),
                day(feedback.given_at)
            );
        }
        section.push_str("</ul>");
    }
    section.push_str("</section>");
    section
}
