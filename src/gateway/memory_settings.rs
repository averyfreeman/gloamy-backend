use super::{AppState, api::require_auth};
use crate::{Config, memory::selectable_memory_backends};
use axum::{
    Json,
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{io::Write, net::SocketAddr, path::Path};
use toml_edit::{DocumentMut, Item, Table};

const NOT_INSTALLED_REASON: &str = "Not installed on PATH";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Patch {
    revision: String,
    backend: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct BackendAvailability {
    key: &'static str,
    available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'static str>,
}

#[derive(Serialize)]
struct Settings {
    configured_backend: String,
    running_backend: String,
    backend_options: Vec<&'static str>,
    backend_availability: Vec<BackendAvailability>,
    revision: String,
    restart_required: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum UpdateError {
    Conflict,
    Unsupported,
    Unavailable(&'static str),
}

fn revision(backend: &str) -> String {
    hex::encode(Sha256::digest(backend.as_bytes()))
}

fn is_executable_on_path(binary: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(binary);
        if !candidate.is_file() {
            continue;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(meta) = candidate.metadata()
                && (meta.permissions().mode() & 0o111) != 0
            {
                return true;
            }
        }
        #[cfg(not(unix))]
        {
            return true;
        }
    }
    false
}

fn backend_availability_for(key: &'static str) -> BackendAvailability {
    match key {
        "lucid" => {
            if is_executable_on_path("lucid") {
                BackendAvailability {
                    key,
                    available: true,
                    reason: None,
                }
            } else {
                BackendAvailability {
                    key,
                    available: false,
                    reason: Some(NOT_INSTALLED_REASON),
                }
            }
        }
        _ => BackendAvailability {
            key,
            available: true,
            reason: None,
        },
    }
}

fn view_with_availability(
    backend: String,
    running: String,
    availability: Vec<BackendAvailability>,
) -> Settings {
    Settings {
        revision: revision(&backend),
        restart_required: backend != running,
        configured_backend: backend,
        running_backend: running,
        backend_options: selectable_memory_backends()
            .iter()
            .map(|entry| entry.key)
            .collect(),
        backend_availability: availability,
    }
}

fn view(backend: String, running: String) -> Settings {
    let availability = selectable_memory_backends()
        .iter()
        .map(|entry| backend_availability_for(entry.key))
        .collect();
    view_with_availability(backend, running, availability)
}

fn backend_in(doc: &DocumentMut) -> &str {
    doc.get("memory")
        .and_then(Item::as_table_like)
        .and_then(|memory| memory.get("backend"))
        .and_then(Item::as_str)
        .unwrap_or_else(|| crate::memory::default_memory_backend_key())
}

fn update_with_availability(
    doc: &mut DocumentMut,
    request: &Patch,
    is_available: impl Fn(&'static str) -> bool,
) -> Result<bool, UpdateError> {
    let old = backend_in(doc);
    if revision(old) != request.revision {
        return Err(UpdateError::Conflict);
    }
    if old == request.backend {
        return Ok(false);
    }
    let Some(profile) = selectable_memory_backends()
        .iter()
        .find(|p| p.key == request.backend)
    else {
        return Err(UpdateError::Unsupported);
    };
    if !is_available(profile.key) {
        return Err(UpdateError::Unavailable(profile.key));
    }
    if !doc.contains_key("memory") {
        let mut table = Table::new();
        table.insert(
            "auto_save",
            toml_edit::value(Config::default().memory.auto_save),
        );
        doc.insert("memory", Item::Table(table));
    }
    let memory = doc["memory"]
        .as_table_like_mut()
        .ok_or(UpdateError::Unsupported)?;
    if let Some(existing) = memory.get_mut("backend").and_then(Item::as_value_mut) {
        let decor = existing.decor().clone();
        *existing = toml_edit::Value::from(profile.key);
        *existing.decor_mut() = decor;
    } else {
        memory.insert("backend", toml_edit::value(profile.key));
    }
    Ok(true)
}

fn update(doc: &mut DocumentMut, request: &Patch) -> Result<bool, UpdateError> {
    update_with_availability(doc, request, |key| backend_availability_for(key).available)
}

fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(serde_json::json!({ "error": message }))).into_response()
}

fn read(path: &Path) -> anyhow::Result<(String, DocumentMut)> {
    let text = std::fs::read_to_string(path)?;
    let doc = text.parse()?;
    Ok((text, doc))
}

fn persist(path: &Path, previous: &str, doc: &DocumentMut) -> anyhow::Result<bool> {
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Config directory missing"))?;
    let mut next = tempfile::NamedTempFile::new_in(parent)?;
    next.write_all(doc.to_string().as_bytes())?;
    next.as_file().sync_all()?;
    if std::fs::read_to_string(path)? != previous {
        return Ok(false);
    }
    next.persist(path)?;
    Ok(true)
}

pub(super) async fn get(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = require_auth(&state, &headers, peer) {
        return response.into_response();
    }
    let _write = state.config_update_lock.lock().await;
    let path = state.config.lock().config_path.clone();
    match tokio::task::spawn_blocking(move || {
        read(&path).map(|(_, doc)| backend_in(&doc).to_owned())
    })
    .await
    {
        Ok(Ok(backend)) => Json(view(backend, state.mem.name().to_owned())).into_response(),
        _ => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not read Memory settings.",
        ),
    }
}

pub(super) async fn patch(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    payload: Result<Json<Patch>, axum::extract::rejection::JsonRejection>,
) -> Response {
    if let Err(response) = require_auth(&state, &headers, peer) {
        return response.into_response();
    }
    let request = match payload {
        Ok(Json(request)) => request,
        Err(rejection) => return error(rejection.status(), "Invalid Memory settings request."),
    };
    let write = state.config_update_lock.clone().lock_owned().await;
    let config = state.config.clone();
    let result = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
        let _write = write;
        let path = config.lock().config_path.canonicalize()?;
        let (previous, mut doc) = read(&path)?;
        match update(&mut doc, &request) {
            Ok(false) => Ok(Ok(request.backend)),
            Ok(true) => {
                if !persist(&path, &previous, &doc)? {
                    return Ok(Err(UpdateError::Conflict));
                }
                config.lock().memory.backend.clone_from(&request.backend);
                Ok(Ok(request.backend))
            }
            Err(err) => Ok(Err(err)),
        }
    })
    .await;
    match result {
        Ok(Ok(Ok(backend))) => Json(view(backend, state.mem.name().to_owned())).into_response(),
        Ok(Ok(Err(UpdateError::Conflict))) => error(
            StatusCode::CONFLICT,
            "Configuration changed. Reload Memory settings and try again.",
        ),
        Ok(Ok(Err(UpdateError::Unavailable(key)))) => error(
            StatusCode::BAD_REQUEST,
            &format!("Memory backend '{key}' is not installed on PATH."),
        ),
        Ok(Ok(Err(UpdateError::Unsupported))) => error(
            StatusCode::BAD_REQUEST,
            "Unsupported memory backend choice.",
        ),
        _ => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not save Memory settings.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_change_preserves_comments_unknown_fields_and_other_sections() {
        let original =
            "[memory]\nbackend = 'sqlite' # store\nunknown = 7\n[other]\nkey = 'opaque'\n";
        let mut doc = original.parse::<DocumentMut>().unwrap();
        let request = Patch {
            revision: revision("sqlite"),
            backend: "markdown".into(),
        };
        assert_eq!(update(&mut doc, &request), Ok(true));
        assert_eq!(
            doc.to_string(),
            original.replace("'sqlite'", "\"markdown\"")
        );
        assert_eq!(update(&mut doc, &request), Err(UpdateError::Conflict));
    }

    #[test]
    fn refuses_unsupported_and_uninstalled_backends_and_preserves_existing_selection() {
        let mut doc = "[memory]\nbackend = 'qdrant'\n"
            .parse::<DocumentMut>()
            .unwrap();
        let old = revision("qdrant");
        assert_eq!(
            update(
                &mut doc,
                &Patch {
                    revision: old.clone(),
                    backend: "qdrant".into()
                }
            ),
            Ok(false)
        );
        assert_eq!(
            update(
                &mut doc,
                &Patch {
                    revision: old.clone(),
                    backend: "postgres".into()
                }
            ),
            Err(UpdateError::Unsupported)
        );
        assert_eq!(
            update_with_availability(
                &mut doc,
                &Patch {
                    revision: old,
                    backend: "lucid".into()
                },
                |key| key != "lucid"
            ),
            Err(UpdateError::Unavailable("lucid"))
        );
        assert_eq!(backend_in(&doc), "qdrant");
    }

    #[test]
    fn view_reports_backend_availability_entries() {
        let settings = view_with_availability(
            "sqlite".into(),
            "sqlite".into(),
            vec![
                BackendAvailability {
                    key: "sqlite",
                    available: true,
                    reason: None,
                },
                BackendAvailability {
                    key: "lucid",
                    available: false,
                    reason: Some(NOT_INSTALLED_REASON),
                },
            ],
        );
        assert_eq!(settings.backend_availability.len(), 2);
        assert!(!settings.backend_availability[1].available);
        assert_eq!(
            settings.backend_availability[1].reason,
            Some(NOT_INSTALLED_REASON)
        );
    }
}
