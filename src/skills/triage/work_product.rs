use super::AudienceScope;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObservedStepEvent {
    pub step_id: String,
    pub step_number: usize,
    pub title: String,
    pub audience: AudienceScope,
    pub role: String,
    pub status: String, // "done" | "paused" | "skipped" | "error"
    #[serde(default)]
    pub thread_id: Option<String>,
    #[serde(default)]
    pub response_markdown: String,
    #[serde(default)]
    pub files_touched: Vec<WorkProductArtifact>,
    #[serde(default)]
    pub actions_performed: Vec<WorkProductAction>,
    #[serde(default)]
    pub scheduled_items: Vec<WorkProductSchedule>,
    #[serde(default)]
    pub open_items: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkProductArtifact {
    pub id: String,
    pub title: String,
    pub path: Option<String>,
    pub format: String, // "markdown" | "csv" | "pdf" | "deck" | "spreadsheet" | "response"
    pub audience: AudienceScope,
    pub step_number: usize,
    pub preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkProductAction {
    pub step_number: usize,
    pub kind: String, // "file_write" | "script_check" | "mcp_read" | "mcp_write" | "computer_use" | "llm_step"
    pub summary: String,
    pub status: String, // "pass" | "fix" | "blocked" | "info"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkProductSchedule {
    pub id: String,
    pub label: String,
    pub schedule: String,
    pub source_step: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkProductManifest {
    pub schema_version: String,
    pub generated_at: String,
    pub total_steps: usize,
    pub completed_steps: usize,
    pub artifacts: Vec<WorkProductArtifact>,
    pub changelog: Vec<WorkProductAction>,
    pub scheduled_items: Vec<WorkProductSchedule>,
    pub open_items: Vec<String>,
}

/// Deterministically compile a `WorkProductManifest` strictly from observed runtime
/// step events (no LLM summarization or self-reporting).
pub fn build_work_product_manifest(events: &[ObservedStepEvent]) -> WorkProductManifest {
    let mut artifacts = Vec::new();
    let mut changelog = Vec::new();
    let mut scheduled_items = Vec::new();
    let mut open_items = Vec::new();
    let mut completed_steps = 0usize;

    for ev in events {
        if ev.status == "done" {
            completed_steps += 1;
        } else if ev.status == "paused" || ev.status == "skipped" || ev.status == "error" {
            open_items.push(format!(
                "Step {} ({}) ended in status '{}'.",
                ev.step_number, ev.title, ev.status
            ));
        }

        if ev.files_touched.is_empty() && !ev.response_markdown.trim().is_empty() {
            artifacts.push(WorkProductArtifact {
                id: format!("artifact-step-{}", ev.step_number),
                title: ev.title.clone(),
                path: ev.thread_id.as_ref().map(|t| format!("thread://{t}")),
                format: "markdown".to_string(),
                audience: ev.audience,
                step_number: ev.step_number,
                preview: ev.response_markdown.clone(),
            });
        } else {
            artifacts.extend(ev.files_touched.iter().cloned());
        }

        if ev.actions_performed.is_empty() {
            changelog.push(WorkProductAction {
                step_number: ev.step_number,
                kind: "llm_step".to_string(),
                summary: format!(
                    "Completed \"{}\" with {} specialist ({:?} audience)",
                    ev.title, ev.role, ev.audience
                ),
                status: if ev.status == "done" {
                    "pass".to_string()
                } else {
                    "fix".to_string()
                },
            });
        } else {
            changelog.extend(ev.actions_performed.iter().cloned());
        }

        scheduled_items.extend(ev.scheduled_items.iter().cloned());
        open_items.extend(ev.open_items.iter().cloned());
    }

    WorkProductManifest {
        schema_version: "owly.work_product.v1".to_string(),
        generated_at: chrono::Utc::now().to_rfc3339(),
        total_steps: events.len(),
        completed_steps,
        artifacts,
        changelog,
        scheduled_items,
        open_items,
    }
}
