use std::fmt::Write;

use axum::response::Html;
use studio_extension::page::{Tone, document, escape, message};
use time::OffsetDateTime;
use time::macros::format_description;

use crate::notice::{DEFAULT_SHOW_FOR, Notice, SHOW_FOR, TEXT_LIMIT};

pub struct Viewer<'a> {
    pub id: &'a str,
    pub can_post: bool,
    pub is_admin: bool,
}

fn day(at: OffsetDateTime) -> String {
    at.format(format_description!(
        "[day padding:none] [month repr:short] [year]"
    ))
    .unwrap_or_default()
}

pub fn board(
    viewer: &Viewer<'_>,
    notices: &[&Notice],
    outcome: Option<(Tone, String)>,
) -> Html<String> {
    let lead = if viewer.can_post {
        "Post a short notice for your students. Everyone signed in to the studio sees it here until it expires or you remove it."
    } else {
        "Notices from your teachers. Each notice stays here until it expires."
    };
    let mut body = format!("<h1>Notices</h1><p class=\"lead\">{lead}</p>");
    if let Some((tone, text)) = outcome {
        body.push_str(&message(tone, &text));
    }
    if viewer.can_post {
        body.push_str(&post_form());
    }
    body.push_str("<section aria-labelledby=\"current\"><h2 id=\"current\">Current notices</h2>");
    if notices.is_empty() {
        body.push_str(if viewer.can_post {
            "<p>No notices right now. Write one above and post it.</p>"
        } else {
            "<p>No notices right now. When a teacher posts one, it appears here.</p>"
        });
    } else {
        body.push_str("<ul class=\"plain\">");
        for notice in notices {
            body.push_str(&notice_item(viewer, notice));
        }
        body.push_str("</ul>");
    }
    body.push_str("</section>");
    document("Notices", &body)
}

fn post_form() -> String {
    let mut options = String::new();
    for (value, label) in SHOW_FOR {
        let selected = if value == DEFAULT_SHOW_FOR {
            " selected"
        } else {
            ""
        };
        let _ = write!(
            options,
            "<option value=\"{value}\"{selected}>{label}</option>"
        );
    }
    format!(
        "<section aria-labelledby=\"post\"><h2 id=\"post\">Post a notice</h2><form method=\"post\" action=\"notices\"><label for=\"text\">Notice<span class=\"hint\">Up to {TEXT_LIMIT} characters, for example: Lab 3 moves to Friday 10:00 in room 204.</span></label><textarea id=\"text\" name=\"text\" maxlength=\"{TEXT_LIMIT}\" required></textarea><label for=\"show_for\">Show it for</label><select id=\"show_for\" name=\"show_for\">{options}</select><div><button type=\"submit\">Post notice</button></div></form></section>"
    )
}

fn notice_item(viewer: &Viewer<'_>, notice: &Notice) -> String {
    let until = notice.expires_at.map_or_else(
        || "until it is removed".to_owned(),
        |expires_at| format!("until {}", day(expires_at)),
    );
    let mut item = format!(
        "<li><p class=\"text\">{}</p><p class=\"meta\">Posted by {} on {}, shown {until}</p>",
        escape(&notice.text),
        escape(&notice.posted_by_name),
        day(notice.posted_at)
    );
    if viewer.can_post && crate::notice::may_remove(notice, viewer.id, viewer.is_admin) {
        let _ = write!(
            item,
            "<form class=\"inline\" method=\"post\" action=\"remove\"><input type=\"hidden\" name=\"notice\" value=\"{}\"><button class=\"secondary\" type=\"submit\" aria-label=\"Remove the notice posted on {}\">Remove</button></form>",
            escape(&notice.id),
            day(notice.posted_at)
        );
    }
    item.push_str("</li>");
    item
}
