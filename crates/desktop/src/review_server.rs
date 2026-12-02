use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path as RoutePath, State},
    http::{HeaderMap, StatusCode, header::CACHE_CONTROL},
    response::{IntoResponse, Response},
    routing::get,
};
use lupa_desktop_review::{ReviewUpdate, SavedReview};
use lupa_host::Viewer;
use serde_json::json;
use tempfile::NamedTempFile;
use uuid::Uuid;

const MAX_REVIEW_BYTES: usize = 8 * 1024;

struct ApiError(StatusCode, &'static str);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "message": self.1 }))).into_response()
    }
}

type ApiResult<T> = Result<T, ApiError>;

fn bad(message: &'static str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, message)
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
}

pub async fn bind(workbench: PathBuf, reviews: PathBuf) -> io::Result<(Viewer, String)> {
    let viewer = Viewer::bind(workbench, 0).await?;
    let token = Uuid::new_v4().to_string();
    let viewer = viewer.with_local_routes(|address| routes(reviews, address, token.clone()));
    Ok((viewer, token))
}

#[derive(Clone)]
struct Store {
    directory: PathBuf,
    host: String,
    origin: String,
    token: String,
}

fn routes(directory: PathBuf, address: SocketAddr, token: String) -> Router {
    Router::new()
        .route("/api/review/{revision}", get(read).put(write))
        .layer(DefaultBodyLimit::max(MAX_REVIEW_BYTES))
        .with_state(Store {
            directory,
            host: address.to_string(),
            origin: format!("http://{address}"),
            token,
        })
}

impl Store {
    fn file(&self, headers: &HeaderMap, revision: &str) -> ApiResult<PathBuf> {
        let origin = header(headers, "origin");
        if header(headers, "host") != self.host
            || header(headers, "x-lupaframe-review") != self.token
            || (!origin.is_empty() && origin != self.origin)
        {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "Open the standalone LupaFrame app to review this case.",
            ));
        }
        if revision.len() != 64
            || !revision
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(bad("Invalid case revision."));
        }
        Ok(self.directory.join(format!("{revision}.json")))
    }
}

fn load(file: &Path) -> io::Result<Option<SavedReview>> {
    let mut bytes = Vec::new();
    match File::open(file) {
        Ok(file) => file
            .take(MAX_REVIEW_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if bytes.len() > MAX_REVIEW_BYTES {
        return Err(io::Error::other("Invalid review record size."));
    }
    let review: SavedReview = serde_json::from_slice(&bytes)?;
    if !review.record.is_valid()
        || Uuid::parse_str(&review.version).is_err()
        || file.file_stem().and_then(|stem| stem.to_str()) != Some(review.case_revision.as_str())
    {
        return Err(io::Error::other("Invalid review record."));
    }
    Ok(Some(review))
}

fn persist(file: &Path, update: ReviewUpdate) -> io::Result<Option<SavedReview>> {
    let directory = file.parent().expect("review store directory");
    fs::create_dir_all(directory)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(file.with_extension("lock"))?;
    lock.lock()?;
    let current = load(file)?;
    if current.as_ref().map(|review| &review.version) != update.previous_version.as_ref() {
        return Ok(None);
    }
    let review = SavedReview {
        case_revision: file
            .file_stem()
            .and_then(|stem| stem.to_str())
            .expect("validated case revision")
            .into(),
        version: Uuid::new_v4().to_string(),
        reviewed_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_secs(),
        record: update.record,
    };
    let mut temporary = NamedTempFile::new_in(directory)?;
    serde_json::to_writer(&mut temporary, &review)?;
    temporary.flush()?;
    temporary.as_file().sync_all()?;
    temporary.persist(file)?;
    Ok(Some(review))
}

fn storage_error(_: impl std::error::Error) -> ApiError {
    ApiError(
        StatusCode::INTERNAL_SERVER_ERROR,
        "The local review store could not be accessed.",
    )
}

async fn read(
    State(store): State<Store>,
    RoutePath(revision): RoutePath<String>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let file = store.file(&headers, &revision)?;
    let record = tokio::task::spawn_blocking(move || load(&file))
        .await
        .map_err(storage_error)?
        .map_err(storage_error)?;
    Ok(([(CACHE_CONTROL, "no-store")], Json(record)).into_response())
}

async fn write(
    State(store): State<Store>,
    RoutePath(revision): RoutePath<String>,
    headers: HeaderMap,
    Json(update): Json<ReviewUpdate>,
) -> ApiResult<Response> {
    let file = store.file(&headers, &revision)?;
    if !update.record.is_valid() {
        return Err(bad("Enter a valid appointment and reviewer."));
    }
    let record = tokio::task::spawn_blocking(move || persist(&file, update))
        .await
        .map_err(storage_error)?
        .map_err(storage_error)?;
    let record = record.ok_or(ApiError(
        StatusCode::CONFLICT,
        "A newer decision was saved. Recheck the review.",
    ))?;
    Ok(([(CACHE_CONTROL, "no-store")], Json(record)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lupa_desktop_review::{Appointment, Decision, Record, Side};

    #[test]
    fn an_old_writer_cannot_restore_a_withdrawn_approval() {
        let directory = tempfile::tempdir().unwrap();
        let original = directory.path().join(format!("{}.json", "a".repeat(64)));
        let changed = directory.path().join(format!("{}.json", "b".repeat(64)));
        let mut record = Record {
            appointment: Appointment {
                case_id: "TRAINING-VS101".into(),
                date: "1996-12-26".into(),
                series: "1.2.3".into(),
            },
            reviewer: "Practice reviewer".into(),
            decision: Decision::Approved { side: Side::Right },
        };
        let approved = persist(
            &original,
            ReviewUpdate {
                previous_version: None,
                record: record.clone(),
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(load(&original).unwrap(), Some(approved.clone()));
        assert_eq!(load(&changed).unwrap(), None);
        record.decision = Decision::Rejected;
        let rejected = persist(
            &original,
            ReviewUpdate {
                previous_version: Some(approved.version.clone()),
                record,
            },
        )
        .unwrap()
        .unwrap();
        assert!(
            persist(
                &original,
                ReviewUpdate {
                    previous_version: Some(approved.version),
                    record: approved.record
                }
            )
            .unwrap()
            .is_none()
        );
        assert_eq!(load(&original).unwrap(), Some(rejected));
        fs::copy(&original, &changed).unwrap();
        assert!(load(&changed).is_err());
    }
}
