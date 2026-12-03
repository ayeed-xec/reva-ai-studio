use std::fmt::Write;

use axum::response::Html;
use studio_extension::page::{Tone, document, escape, message};
use time::macros::format_description;
use time::{Duration, OffsetDateTime, UtcOffset};

use crate::hours::{PLACE_LIMIT, Session, may_withdraw};

pub struct Viewer<'a> {
    pub id: &'a str,
    pub is_admin: bool,
    pub offset: UtcOffset,
    pub now: OffsetDateTime,
}

impl Viewer<'_> {
    pub fn clock(&self, at: OffsetDateTime) -> String {
        at.to_offset(self.offset)
            .format(format_description!("[hour]:[minute]"))
            .unwrap_or_default()
    }

    pub fn day(&self, at: OffsetDateTime) -> String {
        at.to_offset(self.offset)
            .format(format_description!(
                "[weekday repr:short] [day padding:none] [month repr:short]"
            ))
            .unwrap_or_default()
    }

    pub fn moment(&self, at: OffsetDateTime) -> String {
        format!("{} at {}", self.day(at), self.clock(at))
    }

    fn span(&self, session: &Session) -> String {
        format!(
            "{}, {} to {}",
            self.day(session.starts_at),
            self.clock(session.starts_at),
            self.clock(session.ends_at())
        )
    }
}

fn heading(body: &mut String, title: &str, lead: &str, outcome: Option<(Tone, String)>) {
    let _ = write!(body, "<h1>{title}</h1><p class=\"lead\">{lead}</p>");
    if let Some((tone, text)) = outcome {
        body.push_str(&message(tone, &text));
    }
}

pub fn booking(
    viewer: &Viewer<'_>,
    sessions: &[Session],
    outcome: Option<(Tone, String)>,
) -> Html<String> {
    let mut body = String::new();
    heading(
        &mut body,
        "Office hours",
        "Book a 15-minute time with a teacher. If your plans change, cancel so someone else can have the time.",
        outcome,
    );
    let mine: Vec<&Session> = sessions
        .iter()
        .filter(|session| session.booking_of(viewer.id).is_some())
        .collect();
    if !mine.is_empty() {
        body.push_str("<section aria-labelledby=\"mine\"><h2 id=\"mine\">Your bookings</h2><ul class=\"plain\">");
        for session in mine {
            body.push_str(&my_booking(viewer, session));
        }
        body.push_str("</ul></section>");
    }
    body.push_str("<section aria-labelledby=\"book\"><h2 id=\"book\">Book a time</h2>");
    if sessions.is_empty() {
        body.push_str("<p>No office hours are published yet. When a teacher publishes office hours, you can book a time here.</p>");
    }
    for (index, session) in sessions.iter().enumerate() {
        body.push_str(&bookable(viewer, index, session));
    }
    body.push_str("</section>");
    document("Office hours", &body)
}

fn my_booking(viewer: &Viewer<'_>, session: &Session) -> String {
    let at = session
        .booking_of(viewer.id)
        .map_or(session.starts_at, |booking| {
            session.spot_starts_at(booking.spot)
        });
    let when = viewer.moment(at);
    format!(
        "<li><p><strong>{when}</strong> with {}</p><p class=\"meta\">Where: {}</p><form method=\"post\" action=\"cancel\"><input type=\"hidden\" name=\"session\" value=\"{}\"><button class=\"secondary\" type=\"submit\" aria-label=\"Cancel your booking on {when}\">Cancel booking</button></form></li>",
        escape(&session.host_name),
        escape(&session.place),
        escape(&session.id)
    )
}

fn bookable(viewer: &Viewer<'_>, index: usize, session: &Session) -> String {
    let mut block = format!(
        "<h3 id=\"session-{index}\">{}, {}</h3><p class=\"meta\">Where: {}</p>",
        escape(&session.host_name),
        viewer.span(session),
        escape(&session.place)
    );
    if session.booking_of(viewer.id).is_some() {
        block.push_str("<p>You have a time here. See Your bookings above.</p>");
        return block;
    }
    let free = session.free_spots(viewer.now);
    if free.is_empty() {
        block.push_str("<p>All times are booked. Try another teacher or day.</p>");
        return block;
    }
    let mut options = String::new();
    for spot in free {
        let starts = session.spot_starts_at(spot);
        let ends = starts + Duration::minutes(crate::hours::SPOT_MINUTES);
        let _ = write!(
            options,
            "<option value=\"{spot}\">{} to {}</option>",
            viewer.clock(starts),
            viewer.clock(ends)
        );
    }
    let _ = write!(
        block,
        "<form method=\"post\" action=\"book\"><input type=\"hidden\" name=\"session\" value=\"{}\"><label for=\"spot-{index}\">Time</label><select id=\"spot-{index}\" name=\"spot\">{options}</select><div><button type=\"submit\" aria-describedby=\"session-{index}\">Book this time</button></div></form>",
        escape(&session.id)
    );
    block
}

pub struct Defaults {
    pub date: String,
    pub starts: String,
    pub ends: String,
}

impl Defaults {
    pub fn next_hour(now: OffsetDateTime, offset: UtcOffset) -> Self {
        let local = now.to_offset(offset);
        let starts = local
            .replace_minute(0)
            .and_then(|at| at.replace_second(0))
            .map_or(local, |at| at + Duration::hours(1));
        let ends = starts + Duration::hours(1);
        let date = starts
            .format(format_description!("[year]-[month]-[day]"))
            .unwrap_or_default();
        let clock = |at: OffsetDateTime| {
            at.format(format_description!("[hour]:[minute]"))
                .unwrap_or_default()
        };
        Self {
            date,
            starts: clock(starts),
            ends: clock(ends),
        }
    }
}

pub fn hosting(
    viewer: &Viewer<'_>,
    sessions: &[Session],
    defaults: &Defaults,
    outcome: Option<(Tone, String)>,
) -> Html<String> {
    let mut body = String::new();
    heading(
        &mut body,
        "My office hours",
        "Publish times when students can come to you. Students book 15-minute times, and you see here who is coming.",
        outcome,
    );
    let _ = write!(
        body,
        "<section aria-labelledby=\"publish\"><h2 id=\"publish\">Publish office hours</h2><form method=\"post\" action=\"publish\"><label for=\"date\">Date</label><input id=\"date\" name=\"date\" type=\"date\" value=\"{}\" required><label for=\"starts\">Starts</label><input id=\"starts\" name=\"starts\" type=\"time\" step=\"900\" value=\"{}\" required><label for=\"ends\">Ends<span class=\"hint\">Up to 4 hours. Students book 15-minute times inside it.</span></label><input id=\"ends\" name=\"ends\" type=\"time\" step=\"900\" value=\"{}\" required><label for=\"place\">Where<span class=\"hint\">A room, for example Room 204, or a meeting link.</span></label><input id=\"place\" name=\"place\" type=\"text\" maxlength=\"{PLACE_LIMIT}\" required><div><button type=\"submit\">Publish office hours</button></div></form></section>",
        defaults.date, defaults.starts, defaults.ends
    );
    body.push_str(
        "<section aria-labelledby=\"published\"><h2 id=\"published\">Published office hours</h2>",
    );
    let hosted: Vec<&Session> = sessions
        .iter()
        .filter(|session| may_withdraw(session, viewer.id, viewer.is_admin))
        .collect();
    if hosted.is_empty() {
        body.push_str("<p>You have not published any upcoming office hours. Use the form above to publish your first times.</p>");
    }
    for session in hosted {
        body.push_str(&attendance(viewer, session));
    }
    body.push_str("</section>");
    document("My office hours", &body)
}

fn attendance(viewer: &Viewer<'_>, session: &Session) -> String {
    let span = viewer.span(session);
    let mut table = format!(
        "<table><caption class=\"meta\">{}, {span}, {}</caption><thead><tr><th scope=\"col\">Time</th><th scope=\"col\">Who is coming</th></tr></thead><tbody>",
        escape(&session.host_name),
        escape(&session.place)
    );
    for spot in 0..session.spots {
        let who = session
            .bookings
            .iter()
            .find(|booking| booking.spot == spot)
            .map_or_else(|| "Free".to_owned(), |booking| escape(&booking.name));
        let _ = write!(
            table,
            "<tr><td class=\"number\">{}</td><td>{who}</td></tr>",
            viewer.clock(session.spot_starts_at(spot))
        );
    }
    let _ = write!(
        table,
        "</tbody></table><form method=\"post\" action=\"withdraw\"><input type=\"hidden\" name=\"session\" value=\"{}\"><button class=\"secondary\" type=\"submit\" aria-label=\"Remove office hours on {span}\">Remove these office hours</button></form>",
        escape(&session.id)
    );
    table
}
