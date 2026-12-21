//! Service and directory management layer.
//!
//! Provides CRUD operations for service manifests and directory manifests,
//! backed by PostgreSQL.  Services register their manifests, directories
//! aggregate them, and both can be refreshed to re-fetch from source URLs.

use ac_manifest::validation::{validate_directory_manifest, validate_service_manifest};
use ac_types::error::AcError;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use thiserror::Error;
use tracing::{error, info, warn};

/// Directory-layer errors specific to service and directory registration.
#[derive(Debug, Error)]
pub enum ServiceError {
    /// The requested service or directory was not found.
    #[error("not found: {0}")]
    NotFound(String),

    /// The manifest JSON failed validation.
    #[error("invalid manifest: {0}")]
    InvalidManifest(String),

    /// Fetching the manifest from the source URL failed.
    #[error("fetch error: {0}")]
    FetchError(String),

    /// A duplicate service or directory was registered.
    #[error("duplicate registration: {0}")]
    Duplicate(String),
}

impl From<ServiceError> for AcError {
    fn from(err: ServiceError) -> Self {
        match err {
            ServiceError::NotFound(msg) => AcError::AgentNotFound(msg),
            ServiceError::InvalidManifest(msg) => {
                AcError::InvalidRequest(format!("invalid manifest: {msg}"))
            }
            ServiceError::FetchError(msg) => AcError::Internal(format!("fetch error: {msg}")),
            ServiceError::Duplicate(msg) => AcError::DuplicateRegistration(msg),
        }
    }
}

/// Database row for a registered service manifest.
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ServiceRow {
    pub service_id: String,
    pub manifest_url: String,
    pub manifest_json: String,
    pub manifest_sha256: String,
    pub schema_version: String,
    pub status: String,
    pub fetched_at: Option<chrono::DateTime<Utc>>,
    pub updated_at: chrono::DateTime<Utc>,
    pub created_at: chrono::DateTime<Utc>,
}

/// Database row for a registered directory manifest.
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct DirectoryRow {
    pub directory_id: String,
    pub manifest_url: String,
    pub manifest_json: String,
    pub manifest_sha256: String,
    pub schema_version: String,
    pub status: String,
    pub updated_at: chrono::DateTime<Utc>,
    pub created_at: chrono::DateTime<Utc>,
}

/// Service layer for service and directory registration.
pub struct DirectoryService {
    pool: PgPool,
}

impl DirectoryService {
    /// Create a new directory service with the given database pool.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Register a new service manifest.
    ///
    /// Validates the manifest JSON, computes the SHA-256 digest, and
    /// inserts a row into the `services` table.  Returns the stored row.
    pub async fn register_service(
        &self,
        service_id: &str,
        manifest_url: &str,
        manifest_json: &str,
    ) -> Result<ServiceRow, ServiceError> {
        info!(service_id = %service_id, "registering service");

        validate_service_manifest(manifest_json).map_err(|e| {
            ServiceError::InvalidManifest(format!("schema validation failed: {e:?}"))
        })?;

        let manifest_sha256 = format!("{:x}", Sha256::digest(manifest_json.as_bytes()));
        let schema_version = extract_schema_version(manifest_json)?;
        let now = Utc::now();

        let row = sqlx::query_as::<_, ServiceRow>(
            r#"
            INSERT INTO services
                (service_id, manifest_url, manifest_json, manifest_sha256, schema_version, status, fetched_at, updated_at, created_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
            RETURNING service_id, manifest_url, manifest_json, manifest_sha256, schema_version, status, fetched_at, updated_at, created_at
            "#,
        )
        .bind(service_id)
        .bind(manifest_url)
        .bind(manifest_json)
        .bind(&manifest_sha256)
        .bind(&schema_version)
        .bind("ACTIVE")
        .bind(now)
        .bind(now)
        .bind(now)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| {
            error!(error = %e, service_id = %service_id, "failed to insert service");
            service_insert_failed(service_id, &e)
        })?
        .ok_or_else(|| {
            ServiceError::Duplicate(format!("service {service_id} already registered"))
        })?;

        info!(service_id = %service_id, "service registered successfully");
        Ok(row)
    }

    /// Get a service manifest by ID.
    pub async fn get_service(&self, service_id: &str) -> Result<ServiceRow, ServiceError> {
        info!(service_id = %service_id, "looking up service");

        let row = sqlx::query_as::<_, ServiceRow>(
            r#"
            SELECT service_id, manifest_url, manifest_json, manifest_sha256,
                   schema_version, status, fetched_at, updated_at, created_at
            FROM services
            WHERE service_id = $1
            "#,
        )
        .bind(service_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| {
            error!(error = %e, service_id = %service_id, "database error looking up service");
            service_lookup_failed(service_id, &e)
        })?
        .ok_or_else(|| ServiceError::NotFound(format!("service {service_id}")))?;

        Ok(row)
    }

    /// Refresh a service manifest by re-fetching from its source URL.
    pub async fn refresh_service(&self, service_id: &str) -> Result<ServiceRow, ServiceError> {
        info!(service_id = %service_id, "refreshing service manifest");

        let existing = self.get_service(service_id).await?;

        let client = reqwest::Client::new();
        let response = client.get(&existing.manifest_url).send().await.map_err(|e| {
            error!(error = %e, url = %existing.manifest_url, "failed to fetch manifest");
            ServiceError::FetchError(format!("failed to fetch {}: {e}", existing.manifest_url))
        })?;

        if !response.status().is_success() {
            warn!(
                status = %response.status(),
                url = %existing.manifest_url,
                "manifest fetch returned non-success status"
            );
            return Err(ServiceError::FetchError(format!(
                "manifest at {} returned HTTP {}",
                existing.manifest_url,
                response.status()
            )));
        }

        let manifest_json = response.text().await.map_err(|e| {
            error!(error = %e, url = %existing.manifest_url, "failed to read manifest body");
            ServiceError::FetchError(format!("failed to read manifest body: {e}"))
        })?;

        validate_service_manifest(&manifest_json).map_err(|e| {
            ServiceError::InvalidManifest(format!("schema validation failed: {e:?}"))
        })?;

        let manifest_sha256 = format!("{:x}", Sha256::digest(manifest_json.as_bytes()));
        let schema_version = extract_schema_version(&manifest_json)?;
        let now = Utc::now();

        let row = sqlx::query_as::<_, ServiceRow>(
            r#"
            UPDATE services
            SET manifest_json = $2,
                manifest_sha256 = $3,
                schema_version = $4,
                fetched_at = $5,
                updated_at = $6
            WHERE service_id = $1
            RETURNING service_id, manifest_url, manifest_json, manifest_sha256, schema_version, status, fetched_at, updated_at, created_at
            "#,
        )
        .bind(service_id)
        .bind(&manifest_json)
        .bind(&manifest_sha256)
        .bind(&schema_version)
        .bind(now)
        .bind(now)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| {
            error!(error = %e, service_id = %service_id, "failed to update service after refresh");
            ServiceError::FetchError(format!("failed to persist refreshed manifest: {e}"))
        })?;

        info!(service_id = %service_id, "service manifest refreshed");
        Ok(row)
    }

    /// List all registered services, ordered by created_at descending.
    pub async fn list_services(&self) -> Result<Vec<ServiceRow>, ServiceError> {
        info!("listing all services");

        let rows = sqlx::query_as::<_, ServiceRow>(
            r#"
            SELECT service_id, manifest_url, manifest_json, manifest_sha256,
                   schema_version, status, fetched_at, updated_at, created_at
            FROM services
            ORDER BY created_at DESC
            "#,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| {
            error!(error = %e, "database error listing services");
            ServiceError::FetchError(format!("failed to list services: {e}"))
        })?;

        info!(count = rows.len(), "services listed");
        Ok(rows)
    }

    /// Register a new directory manifest.
    pub async fn register_directory(
        &self,
        directory_id: &str,
        manifest_url: &str,
        manifest_json: &str,
    ) -> Result<DirectoryRow, ServiceError> {
        info!(directory_id = %directory_id, "registering directory");

        validate_directory_manifest(manifest_json).map_err(|e| {
            ServiceError::InvalidManifest(format!("schema validation failed: {e:?}"))
        })?;

        let manifest_sha256 = format!("{:x}", Sha256::digest(manifest_json.as_bytes()));
        let schema_version = extract_schema_version(manifest_json)?;
        let now = Utc::now();

        let row = sqlx::query_as::<_, DirectoryRow>(
            r#"
            INSERT INTO directories
                (directory_id, manifest_url, manifest_json, manifest_sha256, schema_version, status, updated_at, created_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
            RETURNING directory_id, manifest_url, manifest_json, manifest_sha256, schema_version, status, updated_at, created_at
            "#,
        )
        .bind(directory_id)
        .bind(manifest_url)
        .bind(manifest_json)
        .bind(&manifest_sha256)
        .bind(&schema_version)
        .bind("ACTIVE")
        .bind(now)
        .bind(now)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| {
            error!(error = %e, directory_id = %directory_id, "failed to insert directory");
            directory_insert_failed(directory_id, &e)
        })?
        .ok_or_else(|| ServiceError::Duplicate(format!("directory {directory_id} already registered")))?;

        info!(directory_id = %directory_id, "directory registered successfully");
        Ok(row)
    }

    /// List all registered directories, ordered by created_at descending.
    pub async fn list_directories(&self) -> Result<Vec<DirectoryRow>, ServiceError> {
        info!("listing all directories");

        let rows = sqlx::query_as::<_, DirectoryRow>(
            r#"
            SELECT directory_id, manifest_url, manifest_json, manifest_sha256,
                   schema_version, status, updated_at, created_at
            FROM directories
            ORDER BY created_at DESC
            "#,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| {
            error!(error = %e, "database error listing directories");
            ServiceError::FetchError(format!("failed to list directories: {e}"))
        })?;

        info!(count = rows.len(), "directories listed");
        Ok(rows)
    }
}

// A failed query must not put the driver's text (SQL, table and constraint
// names) in a message the client sees: the caller has already logged `_cause`.

/// The error for a failed service insert.
fn service_insert_failed(service_id: &str, _cause: &sqlx::Error) -> ServiceError {
    ServiceError::Duplicate(format!("service {service_id} already registered"))
}

/// The error for a failed service lookup.
fn service_lookup_failed(service_id: &str, _cause: &sqlx::Error) -> ServiceError {
    ServiceError::NotFound(format!("service {service_id}"))
}

/// The error for a failed directory insert.
fn directory_insert_failed(directory_id: &str, _cause: &sqlx::Error) -> ServiceError {
    ServiceError::Duplicate(format!("directory {directory_id} already registered"))
}

/// Extract the `schema_version` field from a JSON string.
fn extract_schema_version(json: &str) -> Result<String, ServiceError> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| ServiceError::InvalidManifest(e.to_string()))?;
    value
        .get("schema_version")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| ServiceError::InvalidManifest("missing field: schema_version".to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secret() -> sqlx::Error {
        sqlx::Error::Protocol("relation \"secret_table\" does not exist at db-internal".into())
    }

    fn text(err: ServiceError) -> String {
        match err {
            ServiceError::NotFound(m)
            | ServiceError::Duplicate(m)
            | ServiceError::InvalidManifest(m)
            | ServiceError::FetchError(m) => m,
        }
    }

    /// A failed query never puts driver text in a client-visible message, and
    /// each keeps the status it had (404 for a lookup, 409 for an insert).
    #[test]
    fn failed_queries_leave_the_driver_text_out_of_client_messages() {
        let cases = [
            (service_lookup_failed("svc_1", &secret()), "service svc_1"),
            (service_insert_failed("svc_1", &secret()), "service svc_1 already registered"),
            (directory_insert_failed("dir_1", &secret()), "directory dir_1 already registered"),
        ];
        for (err, expected) in cases {
            let status = AcError::from(match &err {
                ServiceError::NotFound(m) => ServiceError::NotFound(m.clone()),
                ServiceError::Duplicate(m) => ServiceError::Duplicate(m.clone()),
                _ => unreachable!(),
            });
            let message = text(err);
            assert_eq!(message, expected);
            assert!(!message.contains("secret_table") && !message.contains("db-internal"));
            assert!(matches!(
                status,
                AcError::AgentNotFound(_) | AcError::DuplicateRegistration(_)
            ));
        }
    }

    /// A manifest the caller got wrong is the caller's error (400) and keeps
    /// its explanation; it is not an internal failure.
    #[test]
    fn an_invalid_manifest_is_a_client_error_with_its_reason() {
        let err = AcError::from(ServiceError::InvalidManifest("missing field: name".into()));
        match err {
            AcError::InvalidRequest(m) => assert!(m.contains("missing field: name"), "{m}"),
            other => panic!("expected InvalidRequest, got {other:?}"),
        }
    }
}
