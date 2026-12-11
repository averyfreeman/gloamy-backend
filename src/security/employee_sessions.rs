//! Host-approved employee enrollment and device sessions for shared gateways.

use anyhow::{Context, Result};
use chrono::{TimeDelta, Utc};
use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs::{self, DirBuilder};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::Path;
use uuid::Uuid;

const INVITATION_TTL_SECS: i64 = 10 * 60;

pub(crate) struct EmployeeSessions(Mutex<Connection>);

#[derive(Serialize)]
pub(crate) struct Invitation {
    pub employee_id: String,
    pub code: String,
    pub expires_at: String,
}

#[derive(Serialize)]
pub(crate) struct EmployeeSession {
    pub employee_id: String,
    pub expires_at: String,
    pub ttl_secs: i64,
    pub client: String,
}

impl EmployeeSessions {
    pub fn open(config_dir: &Path) -> Result<Self> {
        let directory = config_dir.join("employee-sessions");
        match DirBuilder::new().mode(0o700).create(&directory) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error).context("create employee session directory"),
        }
        let metadata = fs::symlink_metadata(&directory)?;
        // SAFETY: geteuid only reads the calling process's effective user ID.
        let uid = unsafe { libc::geteuid() };
        anyhow::ensure!(
            metadata.is_dir()
                && metadata.uid() == uid
                && metadata.permissions().mode() & 0o777 == 0o700,
            "employee session directory must be private and owned by the daemon account"
        );
        let path = directory.join("sessions.sqlite");
        if let Ok(metadata) = fs::symlink_metadata(&path) {
            anyhow::ensure!(
                metadata.is_file() && metadata.uid() == uid,
                "employee session database must be owned by the daemon account"
            );
        }
        let connection = Connection::open(path)?;
        connection.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS employees (
                 id TEXT PRIMARY KEY,
                 revoked INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS invitations (
                 hash TEXT PRIMARY KEY,
                 employee_id TEXT NOT NULL REFERENCES employees(id),
                 expires_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS sessions (
                 hash TEXT PRIMARY KEY,
                 employee_id TEXT NOT NULL REFERENCES employees(id),
                 expires_at INTEGER NOT NULL,
                 ttl_secs INTEGER NOT NULL,
                 client TEXT NOT NULL
             );",
        )?;
        Ok(Self(Mutex::new(connection)))
    }

    pub fn invite(&self, employee_id: Option<&str>) -> Result<Option<Invitation>> {
        let mut connection = self.0.lock();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let employee_id = if let Some(existing) = employee_id {
            let active = transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM employees WHERE id = ?1 AND revoked = 0)",
                [existing],
                |row| row.get::<_, bool>(0),
            )?;
            if !active {
                return Ok(None);
            }
            existing.to_owned()
        } else {
            let id = Uuid::new_v4().to_string();
            transaction.execute("INSERT INTO employees (id) VALUES (?1)", [&id])?;
            id
        };
        let now = Utc::now();
        let expires_at = now + TimeDelta::seconds(INVITATION_TTL_SECS);
        let code = issue_secret();
        transaction.execute(
            "DELETE FROM invitations WHERE expires_at <= ?1",
            [now.timestamp()],
        )?;
        transaction.execute(
            "INSERT INTO invitations (hash, employee_id, expires_at) VALUES (?1, ?2, ?3)",
            params![digest(&code), employee_id, expires_at.timestamp()],
        )?;
        transaction.commit()?;
        Ok(Some(Invitation {
            employee_id,
            code,
            expires_at: expires_at.to_rfc3339(),
        }))
    }

    pub fn redeem(
        &self,
        code: &str,
        client: &str,
        ttl_secs: u64,
    ) -> Result<Option<(String, EmployeeSession)>> {
        let now = Utc::now();
        let mut connection = self.0.lock();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let employee_id = transaction
            .query_row(
                "DELETE FROM invitations
             WHERE hash = ?1 AND expires_at > ?2
               AND employee_id IN (SELECT id FROM employees WHERE revoked = 0)
             RETURNING employee_id",
                params![digest(code.trim()), now.timestamp()],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        let Some(employee_id) = employee_id else {
            return Ok(None);
        };
        let ttl_secs = ttl_secs.clamp(60, 90 * 24 * 60 * 60) as i64;
        let expires_at = now + TimeDelta::seconds(ttl_secs);
        let client = client.trim().chars().take(128).collect::<String>();
        let token = issue_secret();
        transaction.execute(
            "DELETE FROM sessions WHERE expires_at <= ?1",
            [now.timestamp()],
        )?;
        transaction.execute(
            "INSERT INTO sessions (hash, employee_id, expires_at, ttl_secs, client) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![digest(&token), employee_id, expires_at.timestamp(), ttl_secs, client],
        )?;
        transaction.commit()?;
        Ok(Some((
            token,
            EmployeeSession {
                employee_id,
                expires_at: expires_at.to_rfc3339(),
                ttl_secs,
                client,
            },
        )))
    }

    pub fn inspect(&self, token: &str) -> Result<Option<EmployeeSession>> {
        let row = self
            .0
            .lock()
            .query_row(
                "SELECT sessions.employee_id, expires_at, ttl_secs, client
             FROM sessions JOIN employees ON employees.id = sessions.employee_id
             WHERE hash = ?1 AND expires_at > ?2 AND employees.revoked = 0",
                params![digest(token), Utc::now().timestamp()],
                |row| Ok((row.get(0)?, row.get::<_, i64>(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        row.map(|(employee_id, timestamp, ttl_secs, client)| {
            let expires_at = chrono::DateTime::from_timestamp(timestamp, 0)
                .context("invalid employee session expiry")?
                .to_rfc3339();
            Ok(EmployeeSession {
                employee_id,
                expires_at,
                ttl_secs,
                client,
            })
        })
        .transpose()
    }

    pub fn logout(&self, token: &str) -> Result<bool> {
        Ok(self
            .0
            .lock()
            .execute("DELETE FROM sessions WHERE hash = ?1", [digest(token)])?
            == 1)
    }

    pub fn revoke(&self, employee_id: &str) -> Result<bool> {
        let mut connection = self.0.lock();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = transaction.execute(
            "UPDATE employees SET revoked = 1 WHERE id = ?1 AND revoked = 0",
            [employee_id],
        )?;
        transaction.execute(
            "DELETE FROM invitations WHERE employee_id = ?1",
            [employee_id],
        )?;
        transaction.execute("DELETE FROM sessions WHERE employee_id = ?1", [employee_id])?;
        transaction.commit()?;
        Ok(changed == 1)
    }
}

fn issue_secret() -> String {
    let bytes: [u8; 32] = rand::random();
    format!("owly_{}", hex::encode(bytes))
}

fn digest(secret: &str) -> String {
    hex::encode(Sha256::digest(secret.as_bytes()))
}
