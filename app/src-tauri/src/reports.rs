//! Turns a finished meeting's transcript into a structured summary (port of electron/services/reports.ts).

use crate::llm::{Chat, Message, Task};
use crate::meetings::{now_ms, Meeting, MeetingStore};
use crate::settings::SettingsStore;
use regex::Regex;
use serde_json::{json, Value};
use std::sync::{Arc, LazyLock};

/// Relay refusals that mean "no report on this plan today", not a failure: saved without a report.
const REPORT_LIMIT_CODES: [&str; 3] = ["reports_limit", "daily_limit", "account_required"];

const SECTIONS: [(&str, &str); 8] = [
    ("title", "TITLE"),
    ("overview", "OVERVIEW"),
    ("keyPoints", "KEY POINTS"),
    ("decisions", "DECISIONS"),
    ("actionItems", "ACTION ITEMS"),
    ("nextSteps", "NEXT STEPS"),
    ("followUpQuestions", "FOLLOW-UP QUESTIONS"),
    ("topics", "TOPICS"),
];

pub struct ReportGenerator {
    llm: Arc<dyn Chat>,
    meetings: Arc<MeetingStore>,
    settings: Arc<SettingsStore>,
}

fn format_local_time(ms: f64) -> String {
    chrono::DateTime::from_timestamp_millis(ms as i64)
        .map(|d| d.with_timezone(&chrono::Local).format("%-m/%-d/%Y, %-I:%M:%S %p").to_string())
        .unwrap_or_default()
}

pub fn build_report_prompt(meeting: &Meeting) -> String {
    let minutes = ((meeting.duration / 60_000.0).round() as i64).max(1);
    let headers: Vec<String> = SECTIONS[2..].iter().map(|(_, h)| format!("**{h}:**")).collect();
    format!(
        "Analyze this meeting transcript ({minutes} min, {}).\n\nTRANSCRIPT:\n\"\"\"\n{}\n\"\"\"\n\nReply using exactly these section headers, each on its own line, in this order. Use \"- \" bullets inside list sections. Leave a section empty if nothing applies.\n\n**TITLE:**\n(one line, a descriptive title)\n\n**OVERVIEW:**\n(2-3 sentences)\n\n{}",
        format_local_time(meeting.start_time),
        meeting.full_transcript_text,
        headers.join("\n")
    )
}

/// The text after a section header up to the next header-looking line (case-insensitive, like the TypeScript
/// regex with its lookahead), or the end.
fn section(text: &str, name: &str) -> String {
    let header = Regex::new(&format!(r"(?i)\*{{0,2}}{}:?\*{{0,2}}:?[ \t]*\n?", regex::escape(name))).unwrap();
    static NEXT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\n\s*\*{0,2}[A-Z][A-Z \-]{2,}:?\*{0,2}:?\s*\n").unwrap());
    let Some(m) = header.find(text) else { return String::new() };
    let rest = &text[m.end()..];
    let end = NEXT.find(rest).map(|n| n.start()).unwrap_or(rest.len());
    rest[..end].trim().to_string()
}

fn bullets(body: &str) -> Vec<String> {
    static LEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\s•\-*\d.)]+").unwrap());
    static PAREN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\(.*\)$").unwrap());
    body.split('\n')
        .map(|l| LEAD.replace(l, "").trim().to_string())
        .filter(|l| !l.is_empty() && !PAREN.is_match(l))
        .take(12)
        .collect()
}

/// Parses the sectioned reply. Tolerates missing sections and stray markdown.
pub fn parse_report(text: &str, language: &str) -> Value {
    static QUOTES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^["']|["']$"#).unwrap());
    static PAREN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\(.*\)$").unwrap());
    let title_raw = section(text, "TITLE");
    let title = QUOTES.replace_all(title_raw.split('\n').next().unwrap_or(""), "").trim().to_string();
    let overview = PAREN.replace(&section(text, "OVERVIEW"), "").trim().to_string();
    let mut out = json!({ "title": title, "overview": overview, "generatedAt": now_ms(), "language": language });
    for (key, name) in &SECTIONS[2..] {
        out[*key] = json!(bullets(&section(text, name)));
    }
    out
}

impl ReportGenerator {
    pub fn new(llm: Arc<dyn Chat>, meetings: Arc<MeetingStore>, settings: Arc<SettingsStore>) -> Arc<ReportGenerator> {
        Arc::new(ReportGenerator { llm, meetings, settings })
    }

    /// Meetings stuck on "processing" from a previous run (crash, quit mid-report): retried once at startup.
    pub async fn resume_unfinished(&self) {
        let stuck: Vec<Meeting> = self.meetings.list().into_iter().filter(|m| m.status == "processing" && !m.is_local_only()).collect();
        if stuck.is_empty() {
            return;
        }
        crate::info!("reports", "resuming {} unfinished report(s)", stuck.len());
        for m in stuck {
            self.generate(&m.id).await;
        }
    }

    pub async fn generate(&self, meeting_id: &str) -> Option<Meeting> {
        let meeting = self.meetings.get(meeting_id)?;
        // Kept on this computer: the transcript never goes to the AI for a report.
        if meeting.is_local_only() {
            return Some(meeting);
        }
        if meeting.full_transcript_text.trim().is_empty() {
            self.meetings.update(meeting_id, false, |m| m.status = "failed".into());
            return self.meetings.get(meeting_id);
        }
        self.meetings.update(meeting_id, false, |m| {
            m.status = "processing".into();
            m.summary = None;
        });
        let language = self.settings.get().output_language;
        let messages = vec![
            Message::new("system", format!("You are an expert meeting analyst. {}", crate::shared::language(&language).instruction)),
            Message::new("user", build_report_prompt(&meeting)),
        ];
        match self.llm.chat(messages, None, Task::Report, None).await {
            Ok(res) => {
                let summary = parse_report(&res.text, &language);
                let title = summary["title"].as_str().unwrap_or("").to_string();
                // Written onto the stored copy, never an old snapshot (sync may have changed it meanwhile).
                self.meetings.update(meeting_id, false, |m| {
                    if !title.is_empty() {
                        m.title = title;
                    }
                    m.status = "completed".into();
                    m.summary = Some(summary);
                });
            }
            Err(err) if REPORT_LIMIT_CODES.contains(&err.code()) => {
                // The plan's reports for today are used up: the meeting and transcript are saved without a report.
                crate::info!("reports", "no report: {}", err.code());
                self.meetings.update(meeting_id, false, |m| {
                    m.status = "completed".into();
                    m.summary = None;
                });
            }
            Err(err) => {
                crate::error!("reports", "generation failed: {}", err.message);
                self.meetings.update(meeting_id, false, |m| m.status = "failed".into());
            }
        }
        self.meetings.get(meeting_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sections_bullets_and_tolerates_markdown() {
        let text = "**TITLE:**\n\"Hiring sync with Acme\"\n\n**OVERVIEW:**\nWe discussed the role.\n\n**KEY POINTS:**\n- Kafka experience\n- 2. Team of five\n\n**DECISIONS:**\n(none)\n\n**ACTION ITEMS:**\n* Send CV\n\n**TOPICS:**\n- hiring";
        let r = parse_report(text, "en");
        assert_eq!(r["title"], "Hiring sync with Acme");
        assert_eq!(r["overview"], "We discussed the role.");
        assert_eq!(r["keyPoints"], json!(["Kafka experience", "Team of five"]));
        assert_eq!(r["decisions"], json!([]));
        assert_eq!(r["actionItems"], json!(["Send CV"]));
        assert_eq!(r["nextSteps"], json!([]));
        assert_eq!(r["topics"], json!(["hiring"]));
    }

    #[test]
    fn the_prompt_carries_the_transcript_and_every_header() {
        let m = Meeting { full_transcript_text: "Them: hello".into(), duration: 125_000.0, ..Default::default() };
        let p = build_report_prompt(&m);
        assert!(p.starts_with("Analyze this meeting transcript (2 min, "));
        assert!(p.contains("\"\"\"\nThem: hello\n\"\"\""));
        assert!(p.ends_with("**TOPICS:**"));
    }
}
