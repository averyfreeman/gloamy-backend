//! Embedded SQLite Hybrid RAG skill catalog index (`FTS5` + `BLOB` cosine similarity).
//!
//! Indexes `SKILL.md` catalogs (such as MIT `alirezarezvani/claude-skills` or workspace skills)
//! into a single portable SQLite database with zero external vector daemon dependencies.
//! Supports Matryoshka (MRL) embeddings (e.g. `Qwen/Qwen3-Embedding-0.6B` truncated to 512d)
//! with automatic offline `FTS5` lexical fallback when no embedding provider is available.

use crate::memory::embeddings::EmbeddingProvider;
use crate::memory::vector::{bytes_to_vec, cosine_similarity, hybrid_merge, vec_to_bytes};
use anyhow::{Context, Result};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Indexed skill record stored in SQLite.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexedSkill {
    pub id: String,
    pub name: String,
    pub domain: String,
    pub description: String,
    pub not_this_skill: Option<String>,
    pub ecosystem: String,
    pub license: String,
    pub estimated_tokens: usize,
    pub has_python_cli: bool,
    pub cli_scripts: Vec<String>,
    pub sha256: String,
    pub source_path: String,
}

/// Ranked candidate returned from a Hybrid RAG or FTS5 catalog query.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillSearchHit {
    pub skill: IndexedSkill,
    pub final_score: f32,
    pub bm25_score: Option<f32>,
    pub vector_score: Option<f32>,
    pub retrieval_mode: String,
}

/// Summary returned after indexing or reindexing a skill catalog directory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogIndexStats {
    pub db_path: String,
    pub scanned_files: usize,
    pub indexed_skills: usize,
    pub unchanged_skills: usize,
    pub embedded_skills: usize,
    pub embedding_dims: usize,
}

/// Embedded SQLite Hybrid RAG index for multi-hundred-skill catalogs.
pub struct SkillCatalogIndex {
    conn: Connection,
    db_path: PathBuf,
}

impl SkillCatalogIndex {
    /// Open or create a persistent SQLite skill catalog index at `db_path`.
    pub fn open(db_path: &Path) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create catalog db dir {}", parent.display()))?;
        }
        let conn = Connection::open(db_path)
            .with_context(|| format!("failed to open skill catalog db {}", db_path.display()))?;
        let index = Self {
            conn,
            db_path: db_path.to_path_buf(),
        };
        index.init_schema()?;
        Ok(index)
    }

    /// Create an in-memory SQLite skill catalog index (useful for tests or ephemeral scans).
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let index = Self {
            conn,
            db_path: PathBuf::from(":memory:"),
        };
        index.init_schema()?;
        Ok(index)
    }

    fn init_schema(&self) -> Result<()> {
        self.conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;

            CREATE TABLE IF NOT EXISTS skill_catalog (
                id               TEXT PRIMARY KEY,
                name             TEXT NOT NULL,
                domain           TEXT NOT NULL,
                description      TEXT NOT NULL,
                not_this_skill   TEXT,
                ecosystem        TEXT NOT NULL,
                license          TEXT NOT NULL,
                estimated_tokens INTEGER NOT NULL,
                has_python_cli   INTEGER NOT NULL DEFAULT 0,
                cli_scripts_json TEXT NOT NULL DEFAULT '[]',
                sha256           TEXT NOT NULL,
                source_path      TEXT NOT NULL,
                embedding        BLOB,
                embedding_dims   INTEGER NOT NULL DEFAULT 0,
                embedding_model  TEXT
            );

            CREATE VIRTUAL TABLE IF NOT EXISTS skill_catalog_fts USING fts5(
                id UNINDEXED,
                name,
                domain,
                description,
                cli_scripts
            );
            ",
        )?;
        Ok(())
    }

    /// Return total number of skills currently stored in the index.
    pub fn skill_count(&self) -> Result<usize> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM skill_catalog", [], |r| r.get(0))?;
        Ok(usize::try_from(count).unwrap_or(0))
    }

    /// Recursively scan `root_dir` for `SKILL.md` files and upsert them into SQLite.
    ///
    /// When `embedder` is provided (and returns non-empty vectors), new or changed skills are
    /// embedded in batches and stored as compact little-endian `f32` BLOBs.
    pub async fn index_directory(
        &mut self,
        root_dir: &Path,
        ecosystem: &str,
        license: &str,
        embedder: Option<&dyn EmbeddingProvider>,
    ) -> Result<CatalogIndexStats> {
        let mut skill_files = Vec::new();
        collect_skill_markdown_files(root_dir, &mut skill_files)?;
        skill_files.sort();

        let existing_hashes = self.load_existing_hashes()?;
        let mut to_upsert: Vec<(IndexedSkill, String)> = Vec::new();
        let mut unchanged_skills = 0usize;

        for path in &skill_files {
            let Ok(raw) = std::fs::read_to_string(path) else {
                continue;
            };
            let parsed = parse_skill_markdown(root_dir, path, &raw, ecosystem, license);
            if let Some((old_hash, old_dims)) = existing_hashes.get(&parsed.id) {
                let needs_embed = embedder.is_some_and(|e| e.dimensions() > 0 && *old_dims == 0);
                if old_hash == &parsed.sha256 && !needs_embed {
                    unchanged_skills += 1;
                    continue;
                }
            }
            let embed_text = format!(
                "{} ({}) — {} {}",
                parsed.name,
                parsed.domain,
                parsed.description,
                parsed.cli_scripts.join(" ")
            );
            to_upsert.push((parsed, embed_text));
        }

        // Batch-embed if an embedding provider is active
        let mut vectors: Vec<Option<Vec<f32>>> = vec![None; to_upsert.len()];
        let mut embedded_skills = 0usize;
        let mut embedding_dims = 0usize;
        let mut embedding_model: Option<String> = None;

        if let Some(provider) = embedder
            && provider.dimensions() > 0
            && !to_upsert.is_empty()
        {
            embedding_model = Some(provider.name().to_string());
            const BATCH: usize = 32;
            for (chunk_idx, chunk) in to_upsert.chunks(BATCH).enumerate() {
                let texts: Vec<&str> = chunk.iter().map(|(_, t)| t.as_str()).collect();
                if let Ok(batch_vecs) = provider.embed(&texts).await
                    && batch_vecs.len() == chunk.len()
                {
                    for (offset, v) in batch_vecs.into_iter().enumerate() {
                        if !v.is_empty() {
                            embedding_dims = v.len();
                            embedded_skills += 1;
                            vectors[chunk_idx * BATCH + offset] = Some(v);
                        }
                    }
                }
            }
        }

        let tx = self.conn.transaction()?;
        for ((skill, _), maybe_vec) in to_upsert.iter().zip(vectors.iter()) {
            let scripts_json = serde_json::to_string(&skill.cli_scripts)?;
            let blob = maybe_vec.as_deref().map(vec_to_bytes);
            let dims = maybe_vec.as_ref().map_or(0, Vec::len);

            tx.execute(
                "INSERT INTO skill_catalog (
                    id, name, domain, description, not_this_skill, ecosystem, license,
                    estimated_tokens, has_python_cli, cli_scripts_json, sha256, source_path,
                    embedding, embedding_dims, embedding_model
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
                ON CONFLICT(id) DO UPDATE SET
                    name = excluded.name,
                    domain = excluded.domain,
                    description = excluded.description,
                    not_this_skill = excluded.not_this_skill,
                    ecosystem = excluded.ecosystem,
                    license = excluded.license,
                    estimated_tokens = excluded.estimated_tokens,
                    has_python_cli = excluded.has_python_cli,
                    cli_scripts_json = excluded.cli_scripts_json,
                    sha256 = excluded.sha256,
                    source_path = excluded.source_path,
                    embedding = COALESCE(excluded.embedding, skill_catalog.embedding),
                    embedding_dims = CASE WHEN excluded.embedding_dims > 0 THEN excluded.embedding_dims ELSE skill_catalog.embedding_dims END,
                    embedding_model = COALESCE(excluded.embedding_model, skill_catalog.embedding_model)",
                params![
                    skill.id,
                    skill.name,
                    skill.domain,
                    skill.description,
                    skill.not_this_skill,
                    skill.ecosystem,
                    skill.license,
                    i64::try_from(skill.estimated_tokens).unwrap_or(0),
                    i64::from(skill.has_python_cli),
                    scripts_json,
                    skill.sha256,
                    skill.source_path,
                    blob,
                    i64::try_from(dims).unwrap_or(0),
                    embedding_model,
                ],
            )?;

            tx.execute(
                "DELETE FROM skill_catalog_fts WHERE id = ?1",
                params![skill.id],
            )?;
            tx.execute(
                "INSERT INTO skill_catalog_fts (id, name, domain, description, cli_scripts)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    skill.id,
                    skill.name,
                    skill.domain,
                    skill.description,
                    skill.cli_scripts.join(" "),
                ],
            )?;
        }
        tx.commit()?;

        Ok(CatalogIndexStats {
            db_path: self.db_path.display().to_string(),
            scanned_files: skill_files.len(),
            indexed_skills: to_upsert.len(),
            unchanged_skills,
            embedded_skills,
            embedding_dims,
        })
    }

    /// Perform Hybrid RAG search (0.70 exact cosine + 0.30 FTS5 BM25) with automatic
    /// fallback to FTS5 lexical search when `query_embedding` is `None` or no vectors are indexed.
    pub fn search(
        &self,
        query: &str,
        query_embedding: Option<&[f32]>,
        limit: usize,
    ) -> Result<Vec<SkillSearchHit>> {
        let limit = limit.clamp(1, 50);
        let keyword_results = self.search_fts5(query, limit * 3)?;
        let vector_results = match query_embedding {
            Some(q_vec) if !q_vec.is_empty() => self.search_vectors(q_vec, limit * 3)?,
            _ => Vec::new(),
        };

        let mode = if !vector_results.is_empty() {
            "hybrid_sqlite_rag"
        } else {
            "fts5_bm25_only"
        };

        let merged = if !vector_results.is_empty() {
            hybrid_merge(&vector_results, &keyword_results, 0.70, 0.30, limit)
        } else {
            hybrid_merge(&[], &keyword_results, 0.0, 1.0, limit)
        };

        let mut hits = Vec::with_capacity(merged.len());
        for scored in merged {
            if let Some(skill) = self.load_skill_by_id(&scored.id)? {
                hits.push(SkillSearchHit {
                    skill,
                    final_score: scored.final_score,
                    bm25_score: scored.keyword_score,
                    vector_score: scored.vector_score,
                    retrieval_mode: mode.to_string(),
                });
            }
        }
        Ok(hits)
    }

    fn load_existing_hashes(&self) -> Result<HashMap<String, (String, usize)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, sha256, embedding_dims FROM skill_catalog")?;
        let mut map = HashMap::new();
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        for row in rows.flatten() {
            map.insert(row.0, (row.1, usize::try_from(row.2).unwrap_or(0)));
        }
        Ok(map)
    }

    fn search_fts5(&self, query: &str, limit: usize) -> Result<Vec<(String, f32)>> {
        let fts_query = build_fts5_or_query(query);
        if fts_query.is_empty() {
            return Ok(Vec::new());
        }

        let mut stmt = self.conn.prepare(
            "SELECT id, bm25(skill_catalog_fts) AS rank
             FROM skill_catalog_fts
             WHERE skill_catalog_fts MATCH ?1
             ORDER BY rank
             LIMIT ?2",
        )?;

        let rows = stmt.query_map(
            params![fts_query, i64::try_from(limit).unwrap_or(20)],
            |row| {
                let id: String = row.get(0)?;
                let raw_rank: f64 = row.get(1)?;
                // SQLite bm25() returns negative values where more negative = better match
                #[allow(clippy::cast_possible_truncation)]
                let positive_score = (-raw_rank).max(0.01) as f32;
                Ok((id, positive_score))
            },
        )?;

        Ok(rows.flatten().collect())
    }

    fn search_vectors(&self, query_vec: &[f32], limit: usize) -> Result<Vec<(String, f32)>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, embedding FROM skill_catalog
             WHERE embedding IS NOT NULL AND embedding_dims = ?1",
        )?;
        let dims = i64::try_from(query_vec.len()).unwrap_or(0);
        let mut scored: Vec<(String, f32)> = Vec::new();
        let rows = stmt.query_map(params![dims], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
        })?;

        for row in rows.flatten() {
            let stored = bytes_to_vec(&row.1);
            let sim = cosine_similarity(query_vec, &stored);
            if sim > 0.0 {
                scored.push((row.0, sim));
            }
        }
        scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        scored.truncate(limit);
        Ok(scored)
    }

    fn load_skill_by_id(&self, id: &str) -> Result<Option<IndexedSkill>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, domain, description, not_this_skill, ecosystem, license,
                    estimated_tokens, has_python_cli, cli_scripts_json, sha256, source_path
             FROM skill_catalog WHERE id = ?1",
        )?;
        let mut rows = stmt.query(params![id])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let scripts_json: String = row.get(9)?;
        let cli_scripts: Vec<String> = serde_json::from_str(&scripts_json).unwrap_or_default();
        Ok(Some(IndexedSkill {
            id: row.get(0)?,
            name: row.get(1)?,
            domain: row.get(2)?,
            description: row.get(3)?,
            not_this_skill: row.get(4)?,
            ecosystem: row.get(5)?,
            license: row.get(6)?,
            estimated_tokens: usize::try_from(row.get::<_, i64>(7)?).unwrap_or(0),
            has_python_cli: row.get::<_, i64>(8)? != 0,
            cli_scripts,
            sha256: row.get(10)?,
            source_path: row.get(11)?,
        }))
    }
}

fn collect_skill_markdown_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return Ok(()),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let file_name = entry.file_name();
        let name = file_name.to_string_lossy();
        if name.starts_with('.') || name == "node_modules" || name == "target" {
            continue;
        }
        if path.is_dir() {
            collect_skill_markdown_files(&path, out)?;
        } else if name.eq_ignore_ascii_case("SKILL.md") {
            out.push(path);
        }
    }
    Ok(())
}

fn parse_skill_markdown(
    root_dir: &Path,
    path: &Path,
    raw: &str,
    ecosystem: &str,
    license: &str,
) -> IndexedSkill {
    let rel = path.strip_prefix(root_dir).unwrap_or(path);
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect();
    let domain = parts
        .first()
        .cloned()
        .filter(|p| !p.eq_ignore_ascii_case("SKILL.md"))
        .unwrap_or_else(|| "general".to_string());
    let fallback_name = path
        .parent()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "unnamed-skill".to_string());

    let (fm_name, fm_desc) = extract_yaml_frontmatter(raw);
    let name = fm_name.unwrap_or(fallback_name);
    let id = format!("{domain}/{name}");
    let description = fm_desc.unwrap_or_else(|| {
        raw.lines()
            .find(|l| !l.trim().is_empty() && !l.trim().starts_with('#') && l.trim() != "---")
            .unwrap_or("")
            .trim()
            .chars()
            .take(280)
            .collect()
    });

    let not_this_skill = raw
        .lines()
        .find(|l| l.to_lowercase().contains("not this skill:"))
        .map(|l| l.trim().to_string());

    let cli_scripts = extract_python_scripts(raw);
    let has_python_cli = !cli_scripts.is_empty();
    let estimated_tokens = (raw.len() / 4).max(64);
    let mut hasher = Sha256::new();
    hasher.update(raw.as_bytes());
    let sha256 = hex::encode(hasher.finalize());

    IndexedSkill {
        id,
        name,
        domain,
        description,
        not_this_skill,
        ecosystem: ecosystem.to_string(),
        license: license.to_string(),
        estimated_tokens,
        has_python_cli,
        cli_scripts,
        sha256,
        source_path: path.display().to_string(),
    }
}

fn extract_yaml_frontmatter(raw: &str) -> (Option<String>, Option<String>) {
    let trimmed = raw.trim_start();
    let Some(after_start) = trimmed.strip_prefix("---") else {
        return (None, None);
    };
    let Some(end_idx) = after_start.find("\n---") else {
        return (None, None);
    };
    let fm = &after_start[..end_idx];
    let mut name = None;
    let mut desc = None;
    for line in fm.lines() {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("name:") {
            let cleaned = v.trim().trim_matches('"').trim_matches('\'').to_string();
            if !cleaned.is_empty() {
                name = Some(cleaned);
            }
        } else if let Some(v) = line.strip_prefix("description:") {
            let cleaned = v.trim().trim_matches('"').trim_matches('\'').to_string();
            if !cleaned.is_empty() && cleaned != ">" && cleaned != "|" {
                desc = Some(cleaned);
            }
        }
    }
    (name, desc)
}

fn extract_python_scripts(raw: &str) -> Vec<String> {
    let mut scripts = Vec::new();
    for token in
        raw.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.'))
    {
        let cleaned = token.trim_matches('.');
        if cleaned.ends_with(".py") && cleaned.len() > 3 && !scripts.iter().any(|s| s == cleaned) {
            scripts.push(cleaned.to_string());
            if scripts.len() >= 6 {
                break;
            }
        }
    }
    scripts
}

fn build_fts5_or_query(raw: &str) -> String {
    let stop: &[&str] = &[
        "the", "and", "for", "with", "that", "this", "from", "into", "will", "need", "have", "our",
        "are", "was", "were", "can", "about", "what", "how", "when", "where", "who",
    ];
    let mut terms: Vec<String> = Vec::new();
    for word in raw.split(|c: char| !c.is_ascii_alphanumeric()) {
        let low = word.to_lowercase();
        if low.len() >= 3 && !stop.contains(&low.as_str()) && !terms.contains(&low) {
            terms.push(low);
            if terms.len() >= 18 {
                break;
            }
        }
    }
    terms.join(" OR ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;

    struct FakeMrlEmbedder;

    #[async_trait]
    impl EmbeddingProvider for FakeMrlEmbedder {
        fn name(&self) -> &str {
            "qwen3-embedding-0.6b-mrl-test"
        }

        fn dimensions(&self) -> usize {
            4
        }

        async fn embed(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
            Ok(texts
                .iter()
                .map(|t| {
                    let low = t.to_lowercase();
                    if low.contains("pricing") || low.contains("npv") || low.contains("finance") {
                        vec![0.95, 0.05, 0.0, 0.0]
                    } else if low.contains("gdpr") || low.contains("dpa") || low.contains("legal") {
                        vec![0.05, 0.95, 0.0, 0.0]
                    } else {
                        vec![0.0, 0.0, 0.95, 0.05]
                    }
                })
                .collect())
        }
    }

    #[tokio::test]
    async fn indexes_skill_directory_and_runs_hybrid_rag_search() {
        let tmp = tempfile::tempdir().unwrap();
        let fin_dir = tmp.path().join("finance").join("cfo-advisor");
        let legal_dir = tmp.path().join("compliance-os").join("gdpr-audit");
        std::fs::create_dir_all(&fin_dir).unwrap();
        std::fs::create_dir_all(&legal_dir).unwrap();

        std::fs::write(
            fin_dir.join("SKILL.md"),
            "---\nname: cfo-advisor\ndescription: Startup financial projections, NPV, break-even and pricing modeler using npv_calc.py.\n---\nNot this skill: Do not use for ad copy.\n",
        )
        .unwrap();
        std::fs::write(
            legal_dir.join("SKILL.md"),
            "---\nname: gdpr-audit\ndescription: Review DPA contracts for GDPR Article 28 and DORA compliance.\n---\n",
        )
        .unwrap();

        let mut idx = SkillCatalogIndex::open_in_memory().unwrap();
        let embedder = FakeMrlEmbedder;
        let stats = idx
            .index_directory(tmp.path(), "alirezarezvani", "MIT", Some(&embedder))
            .await
            .unwrap();

        assert_eq!(stats.scanned_files, 2);
        assert_eq!(stats.indexed_skills, 2);
        assert_eq!(stats.embedded_skills, 2);
        assert_eq!(stats.embedding_dims, 4);

        // Re-indexing unchanged files skips them cleanly
        let stats2 = idx
            .index_directory(tmp.path(), "alirezarezvani", "MIT", Some(&embedder))
            .await
            .unwrap();
        assert_eq!(stats2.unchanged_skills, 2);
        assert_eq!(stats2.indexed_skills, 0);

        // Hybrid query with semantic vector matches CFO advisor first
        let q_vec = embedder
            .embed_one("NPV financial projections")
            .await
            .unwrap();
        let hits = idx
            .search("NPV financial projections", Some(&q_vec), 5)
            .unwrap();
        assert_eq!(hits[0].skill.id, "finance/cfo-advisor");
        assert_eq!(hits[0].retrieval_mode, "hybrid_sqlite_rag");
        assert!(hits[0].skill.has_python_cli);
        assert_eq!(hits[0].skill.cli_scripts, vec!["npv_calc.py"]);
        assert!(hits[0].skill.not_this_skill.is_some());

        // Offline fallback (no vector) still finds GDPR via FTS5 BM25
        let fts_hits = idx.search("GDPR DPA compliance", None, 5).unwrap();
        assert_eq!(fts_hits[0].skill.id, "compliance-os/gdpr-audit");
        assert_eq!(fts_hits[0].retrieval_mode, "fts5_bm25_only");
    }
}
