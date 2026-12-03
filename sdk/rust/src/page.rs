use axum::response::Html;

pub const BRIDGE: &str = include_str!("bridge.js");

const STYLE: &str = "
:root{--ink:#161922;--text:#1F2430;--muted:#5B6472;--line:#E3E5EA;--line-strong:#D0D4DB;--bg:#FFFFFF;--side:#F7F7F8;--action:#C2410C;--action-hover:#9A3412;--ok:#1F7A45;--ok-bg:#E5F4EA;--err:#B42318;--err-bg:#FDECEB;--info:#1E4F9C;--info-bg:#E8EFFB}
*{box-sizing:border-box}
body{margin:0;padding:16px;background:var(--bg);color:var(--text);font:14px/1.5 Poppins,Roboto,system-ui,sans-serif}
h1{margin:0 0 4px;color:var(--ink);font-size:20px;font-weight:600}
h2{margin:0 0 8px;color:var(--ink);font-size:16px;font-weight:600}
p{margin:0 0 12px}
.lead{color:var(--muted)}
section{border:1px solid var(--line);border-radius:8px;padding:16px;margin:16px 0}
label{display:block;margin:12px 0 4px;color:var(--ink);font-weight:500}
.hint{display:block;color:var(--muted);font-size:13px;font-weight:400}
input,select,textarea{font:inherit;color:inherit;border:1px solid var(--line-strong);border-radius:8px;padding:8px;background:var(--bg);max-width:100%}
textarea{width:100%;min-height:72px}
fieldset{border:0;margin:0;padding:0}
legend{color:var(--ink);font-weight:500;margin-bottom:4px}
.choices{display:flex;flex-wrap:wrap;gap:12px}
.choices label{display:inline-flex;gap:4px;align-items:center;margin:0;font-weight:400}
button{font:inherit;font-weight:500;border-radius:8px;padding:8px 16px;margin-top:12px;cursor:pointer;border:1px solid var(--action);background:var(--action);color:#FFFFFF}
button:hover{background:var(--action-hover)}
button.secondary{background:var(--bg);color:var(--action)}
button.secondary:hover{background:var(--side)}
button:focus-visible,a:focus-visible,input:focus-visible,select:focus-visible,textarea:focus-visible{outline:2px solid var(--action);outline-offset:2px}
a{color:var(--action)}
table{border-collapse:collapse;width:100%}
th,td{text-align:left;padding:8px;border-bottom:1px solid var(--line);vertical-align:top}
th{color:var(--muted);font-weight:500;font-size:13px}
td.number{font-variant-numeric:tabular-nums}
ul.plain{list-style:none;margin:0;padding:0}
ul.plain li{border-bottom:1px solid var(--line);padding:8px 0}
.meta{color:var(--muted);font-size:13px}
.notice{border-radius:8px;padding:8px 12px;margin:12px 0}
.notice.ok{background:var(--ok-bg);color:var(--ok)}
.notice.err{background:var(--err-bg);color:var(--err)}
.notice.info{background:var(--info-bg);color:var(--info)}
form.inline{display:inline}
.text{white-space:pre-line;margin:0 0 4px}
";

pub fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            other => escaped.push(other),
        }
    }
    escaped
}

pub fn document(title: &str, body: &str) -> Html<String> {
    Html(format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{}</title><style>{STYLE}</style><script>{BRIDGE}</script></head><body><main>{body}</main></body></html>",
        escape(title)
    ))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Done,
    Problem,
    Info,
}

pub fn message(tone: Tone, text: &str) -> String {
    let (class, role) = match tone {
        Tone::Done => ("ok", "status"),
        Tone::Problem => ("err", "alert"),
        Tone::Info => ("info", "status"),
    };
    format!(
        "<p class=\"notice {class}\" role=\"{role}\">{}</p>",
        escape(text)
    )
}

#[cfg(test)]
mod tests {
    use super::{BRIDGE, Tone, document, escape, message};

    #[test]
    fn escapes_markup_and_quotes() {
        assert_eq!(
            escape("<b>\"Asha\" & 'Ravi'</b>"),
            "&lt;b&gt;&quot;Asha&quot; &amp; &#39;Ravi&#39;&lt;/b&gt;"
        );
    }

    #[test]
    fn wraps_the_body_in_a_titled_english_document() {
        let page = document("Notes & news", "<h1>Hi</h1>").0;
        assert!(page.starts_with("<!doctype html><html lang=\"en\">"));
        assert!(page.contains("<title>Notes &amp; news</title>"));
        assert!(page.contains("<main><h1>Hi</h1></main>"));
    }

    #[test]
    fn carries_the_frame_bridge_so_forms_work_inside_the_shell() {
        let page = document("Notes", "").0;
        assert!(page.contains(&format!("<script>{BRIDGE}</script></head>")));
        assert!(BRIDGE.contains("studio-ext-request"));
        assert!(!BRIDGE.contains("</script"));
    }

    #[test]
    fn announces_problems_as_alerts() {
        assert_eq!(
            message(Tone::Problem, "Pick a rating."),
            "<p class=\"notice err\" role=\"alert\">Pick a rating.</p>"
        );
    }
}
