use std::{
    collections::HashSet,
    fs::{self, DirBuilder},
    net::IpAddr,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

use axum::body::Bytes;
use dicom_object::OpenFileOptions;
use futures_util::{StreamExt, TryStreamExt, stream};
use reqwest::{Client, Response, StatusCode, Url, header, redirect};
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

const USAGE: &str = "lupa-check-pacs BASE STUDY\n\
                     lupa-check-pacs series BASE STUDY\n\
                     lupa-check-pacs accession BASE ACCESSION\n\
                     lupa-check-pacs find-study BASE accession|uid IDENTIFIER\n\
                     lupa-check-pacs retrieve BASE STUDY SERIES DESTINATION\n\
                     lupa-check-pacs retrieve-case BASE STUDY MRI TUMOR_SEG BRAIN_SEG DESTINATION";
const ACCESSION_NUMBER: &str = "00080050";
const STUDY_DATE: &str = "00080020";
const STUDY_DESCRIPTION: &str = "00081030";
const PATIENT_ID: &str = "00100020";
const STUDY_UID: &str = "0020000D";
const SERIES_UID: &str = "0020000E";
const SOP_UID: &str = "00080018";
const DESCRIPTION: &str = "0008103E";
const SERIES_NUMBER: &str = "00200011";
const MODALITY: &str = "00080060";
const INSTANCE_COUNT: &str = "00201209";
const PAGE_LENGTH: usize = 100;
const PARALLEL_INSTANCE_REQUESTS: usize = 4;
const MAX_SERIES: usize = 256;
const MAX_INSTANCES: usize = 4096;
const MAX_JSON_BYTES: usize = 1024 * 1024;
const MAX_INSTANCE_BYTES: usize = 128 * 1024 * 1024;
const MAX_RETRIEVAL_BYTES: usize = 2 * 1024 * 1024 * 1024;

type Result<T> = std::result::Result<T, &'static str>;

fn valid_uid(uid: &str) -> bool {
    !uid.is_empty()
        && uid.len() <= 64
        && uid.split('.').all(|part| {
            !part.is_empty()
                && part.bytes().all(|byte| byte.is_ascii_digit())
                && (part.len() == 1 || !part.starts_with('0'))
        })
}

fn require_study_uid(study: &str) -> Result<()> {
    if valid_uid(study) {
        Ok(())
    } else {
        Err("Enter the Study Instance UID as dot-separated numbers.")
    }
}

fn base_url(endpoint: &str) -> Result<Url> {
    let url = Url::parse(endpoint).map_err(|_| "Enter a DICOMweb base URL.")?;
    let is_loopback = url
        .host_str()
        .and_then(|host| host.trim_matches(['[', ']']).parse::<IpAddr>().ok())
        .is_some_and(|address| address.is_loopback());
    if url.scheme() != "https" && !(url.scheme() == "http" && is_loopback) {
        return Err("Use HTTPS for PACS connections. HTTP is available for loopback testing.");
    }
    if url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("Use a base URL without credentials, query parameters, or a fragment.");
    }
    Ok(url)
}

fn single_value<'a>(row: &'a Value, tag: &str, vr: &str) -> Option<&'a Value> {
    let field = row.get(tag)?;
    let values = field.get("Value")?.as_array()?;
    if field.get("vr")? == vr && values.len() == 1 {
        values.first()
    } else {
        None
    }
}

fn uid(row: &Value, tag: &str) -> Option<String> {
    let value = single_value(row, tag, "UI")?.as_str()?;
    valid_uid(value).then(|| value.to_owned())
}

fn matches_parent(row: &Value, tag: &str, expected: &str) -> bool {
    row.get(tag).is_none() || uid(row, tag).as_deref() == Some(expected)
}

fn display_text(row: &Value, tag: &str, vr: &str, maximum: usize) -> String {
    single_value(row, tag, vr)
        .and_then(Value::as_str)
        .unwrap_or("")
        .chars()
        .filter(|character| !character.is_control())
        .take(maximum)
        .collect()
}

fn number(row: &Value, tag: &str) -> Option<i64> {
    let value = single_value(row, tag, "IS")?;
    value
        .as_i64()
        .or_else(|| value.as_str()?.trim().parse().ok())
}

fn media_type(response: &Response) -> Option<mime::Mime> {
    response
        .headers()
        .get(header::CONTENT_TYPE)?
        .to_str()
        .ok()?
        .parse()
        .ok()
}

async fn read_body(mut response: Response, maximum: usize) -> Result<Bytes> {
    if response
        .content_length()
        .is_some_and(|size| size > maximum as u64)
    {
        return Err("The PACS returned more data than expected.");
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "The PACS response was interrupted.")?
    {
        if chunk.len() > maximum - body.len() {
            return Err("The PACS returned more data than expected.");
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Bytes::from(body))
}

struct Pacs {
    base: Url,
    client: Client,
    token: String,
}

#[derive(Serialize)]
struct Study {
    uid: String,
    accession: String,
    date: String,
    description: String,
    patient_id: String,
}

impl Study {
    fn from_row(row: &Value) -> Result<Self> {
        Ok(Self {
            uid: uid(row, STUDY_UID).ok_or("The PACS result is missing its Study Instance UID.")?,
            accession: display_text(row, ACCESSION_NUMBER, "SH", 16),
            date: display_text(row, STUDY_DATE, "DA", 8),
            description: display_text(row, STUDY_DESCRIPTION, "LO", 64),
            patient_id: display_text(row, PATIENT_ID, "LO", 64),
        })
    }
}

#[derive(Serialize)]
struct Series {
    uid: String,
    modality: String,
    description: String,
    number: Option<i64>,
    instances: Option<i64>,
}

impl Pacs {
    fn new(endpoint: &str) -> Result<Self> {
        Ok(Self {
            base: base_url(endpoint)?,
            client: Client::builder()
                .no_proxy()
                .redirect(redirect::Policy::none())
                .connect_timeout(Duration::from_secs(4))
                .timeout(Duration::from_secs(25))
                .build()
                .map_err(|_| "The PACS connection could not be set up.")?,
            token: std::env::var("LUPAFRAME_DICOMWEB_TOKEN").unwrap_or_default(),
        })
    }

    fn resource(&self, components: &[&str]) -> Url {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .expect("DICOMweb URL is HTTP(S)")
            .pop_if_empty()
            .extend(components);
        url
    }

    async fn get(&self, url: Url, accept: &str) -> Result<Response> {
        let mut request = self.client.get(url).header(header::ACCEPT, accept);
        if !self.token.is_empty() {
            request = request.bearer_auth(&self.token);
        }
        let response = request.send().await.map_err(|error| {
            if error.is_timeout() {
                "The PACS request timed out."
            } else {
                "The PACS could not be reached. Check the address, network, and certificate."
            }
        })?;
        match response.status() {
            StatusCode::OK | StatusCode::NO_CONTENT => Ok(response),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                Err("The PACS rejected the authentication or study permissions.")
            }
            StatusCode::NOT_FOUND => Err("The DICOMweb resource was not found."),
            _ => Err("The PACS did not accept the DICOMweb request."),
        }
    }

    async fn metadata(&self, url: Url) -> Result<Vec<Value>> {
        let response = self.get(url, "application/dicom+json").await?;
        if response.status() == StatusCode::NO_CONTENT {
            return Ok(Vec::new());
        }
        if media_type(&response).is_none_or(|value| value.essence_str() != "application/dicom+json")
        {
            return Err("The server did not return DICOM JSON.");
        }
        let body = read_body(response, MAX_JSON_BYTES).await?;
        serde_json::from_slice(&body).map_err(|_| "The PACS returned invalid DICOM JSON.")
    }

    async fn study_by_uid(&self, study: &str) -> Result<Option<Study>> {
        let mut url = self.resource(&["studies"]);
        url.query_pairs_mut()
            .append_pair("StudyInstanceUID", study)
            .append_pair("includefield", ACCESSION_NUMBER)
            .append_pair("includefield", STUDY_DATE)
            .append_pair("includefield", STUDY_DESCRIPTION)
            .append_pair("includefield", PATIENT_ID)
            .append_pair("limit", "1");
        match self.metadata(url).await?.as_slice() {
            [] => Ok(None),
            [row] if uid(row, STUDY_UID).as_deref() == Some(study) => {
                Study::from_row(row).map(Some)
            }
            _ => Err("The PACS response did not match the requested study."),
        }
    }

    async fn study_for_accession(&self, accession: &str) -> Result<Study> {
        if accession.is_empty()
            || accession.chars().count() > 16
            || accession.contains(['*', '?', '\\'])
            || accession.chars().any(char::is_control)
        {
            return Err(
                "Enter one DICOM accession number of up to 16 characters, without wildcards.",
            );
        }
        let mut url = self.resource(&["studies"]);
        url.query_pairs_mut()
            .append_pair("AccessionNumber", accession)
            .append_pair("includefield", ACCESSION_NUMBER)
            .append_pair("includefield", STUDY_DATE)
            .append_pair("includefield", STUDY_DESCRIPTION)
            .append_pair("includefield", PATIENT_ID)
            .append_pair("limit", "1");
        let ambiguous =
            "More than one study matched. Search by Study Instance UID to open the intended study.";
        let rows = self.metadata(url.clone()).await?;
        let row = match rows.as_slice() {
            [] => return Err("The PACS found no study with that accession number."),
            [row] => row,
            _ => return Err(ambiguous),
        };
        let returned = single_value(row, ACCESSION_NUMBER, "SH")
            .and_then(Value::as_str)
            .map(str::trim);
        if returned != Some(accession) {
            return Err(
                "The PACS did not confirm the exact accession number. Search by Study Instance UID.",
            );
        }
        let study = Study::from_row(row)?;
        url.query_pairs_mut().append_pair("offset", "1");
        if !self.metadata(url).await?.is_empty() {
            return Err(ambiguous);
        }
        Ok(study)
    }

    async fn search_all(
        &self,
        url: Url,
        key: &str,
        include: &[&str],
        maximum: usize,
    ) -> Result<Vec<(String, Value)>> {
        let mut seen = HashSet::new();
        let mut found = Vec::new();
        loop {
            let mut page = url.clone();
            page.query_pairs_mut()
                .append_pair("limit", &PAGE_LENGTH.to_string())
                .append_pair("offset", &found.len().to_string())
                .extend_pairs(include.iter().map(|tag| ("includefield", *tag)));
            let rows = self.metadata(page).await?;
            if rows.is_empty() {
                return Ok(found);
            }
            if rows.len() > PAGE_LENGTH || rows.len() > maximum - found.len() {
                return Err("The PACS returned too many results for this request.");
            }
            for row in rows {
                let id = uid(&row, key).ok_or("A PACS result is missing its DICOM UID.")?;
                if !seen.insert(id.clone()) {
                    return Err(
                        "The PACS returned duplicate results. Check its pagination support.",
                    );
                }
                found.push((id, row));
            }
        }
    }

    async fn series(&self, study: &str) -> Result<Vec<Series>> {
        let mut series = self
            .search_all(
                self.resource(&["studies", study, "series"]),
                SERIES_UID,
                &[
                    STUDY_UID,
                    DESCRIPTION,
                    SERIES_NUMBER,
                    MODALITY,
                    INSTANCE_COUNT,
                ],
                MAX_SERIES,
            )
            .await?
            .into_iter()
            .map(|(uid, row)| {
                if !matches_parent(&row, STUDY_UID, study) {
                    return Err("The PACS returned a series from a different study.");
                }
                Ok(Series {
                    uid,
                    modality: display_text(&row, MODALITY, "CS", 16),
                    description: display_text(&row, DESCRIPTION, "LO", 96),
                    number: number(&row, SERIES_NUMBER),
                    instances: number(&row, INSTANCE_COUNT).filter(|&count| count >= 0),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        series.sort_by_key(|row| row.number.unwrap_or(i64::MAX));
        Ok(series)
    }

    async fn instance(&self, study: &str, series: &str, sop: &str) -> Result<Bytes> {
        let response = self
            .get(
                self.resource(&["studies", study, "series", series, "instances", sop]),
                "multipart/related; type=\"application/dicom\"; transfer-syntax=*, application/dicom; transfer-syntax=*",
            )
            .await?;
        let media = media_type(&response).ok_or("The PACS response has no DICOM media type.")?;
        let body = read_body(response, MAX_INSTANCE_BYTES).await?;
        let bytes = match media.essence_str() {
            "application/dicom" => body,
            "multipart/related"
                if media.get_param("type").is_some_and(|value| {
                    value.as_str().eq_ignore_ascii_case("application/dicom")
                }) =>
            {
                let boundary = media
                    .get_param("boundary")
                    .ok_or("The PACS returned an invalid DICOM multipart response.")?;
                let stream = futures_util::stream::iter([Ok::<_, std::io::Error>(body)]);
                let mut multipart = multer::Multipart::new(stream, boundary.as_str());
                let invalid = "The PACS returned an invalid DICOM multipart response.";
                let part = multipart
                    .next_field()
                    .await
                    .map_err(|_| invalid)?
                    .ok_or(invalid)?;
                if part
                    .content_type()
                    .is_none_or(|value| value.essence_str() != "application/dicom")
                {
                    return Err(invalid);
                }
                let bytes = part.bytes().await.map_err(|_| invalid)?;
                if multipart.next_field().await.map_err(|_| invalid)?.is_some() {
                    return Err("The PACS returned multiple objects for one instance.");
                }
                bytes
            }
            _ => return Err("The PACS response has no DICOM media type."),
        };
        let file = OpenFileOptions::new()
            .from_reader(bytes.as_ref())
            .map_err(|_| "A retrieved object is incomplete or is not a supported DICOM file.")?;
        for (tag, expected) in [
            ("StudyInstanceUID", study),
            ("SeriesInstanceUID", series),
            ("SOPInstanceUID", sop),
        ] {
            let matches = file
                .element_by_name(tag)
                .ok()
                .and_then(|element| element.to_str().ok())
                .is_some_and(|value| value.trim_end_matches(['\0', ' ']) == expected);
            if !matches {
                return Err(
                    "A retrieved DICOM object did not match the selected study, series, and instance.",
                );
            }
        }
        if file
            .meta()
            .media_storage_sop_instance_uid()
            .trim_end_matches(['\0', ' '])
            != sop
        {
            return Err("A retrieved DICOM file has an inconsistent instance identifier.");
        }
        Ok(bytes)
    }

    async fn retrieve(&self, study: &str, series: &str, destination: &Path) -> Result<usize> {
        if !valid_uid(series) {
            return Err("Choose a valid Series Instance UID.");
        }
        if destination.file_name().is_none() || destination.exists() {
            return Err("Choose a new destination folder.");
        }
        let selected = self
            .series(study)
            .await?
            .into_iter()
            .find(|candidate| candidate.uid == series)
            .ok_or("The selected series is no longer available in this study.")?;
        let stage = StagedSeries::create(destination)?;
        let mut bytes = 0;
        let count = self
            .download_series(study, &selected, &stage.0, &mut bytes)
            .await?;
        stage.publish(destination)?;
        Ok(count)
    }

    async fn retrieve_case(
        &self,
        study: &str,
        mri: &str,
        tumor: &str,
        brain: &str,
        destination: &Path,
    ) -> Result<usize> {
        if destination.file_name().is_none() || destination.exists() {
            return Err("Choose a new destination folder.");
        }
        let series = self.series(study).await?;
        let mut selections = Vec::new();
        for (uid, modality, folder) in [
            (mri, "MR", "MRI"),
            (tumor, "SEG", "Tumor"),
            (brain, "SEG", "Brain"),
        ] {
            let selected = series
                .iter()
                .find(|item| item.uid == uid && item.modality == modality)
                .ok_or("A selected MRI or segmentation series no longer matches this study.")?;
            if folder != "Brain" || brain != tumor {
                selections.push((selected, folder));
            }
        }
        let stage = StagedSeries::create(destination)?;
        let mut bytes = 0;
        let mut count = 0;
        for (selected, folder) in selections {
            let directory = stage.0.join(folder);
            private_directory(&directory)
                .map_err(|_| "The temporary download folder could not be created.")?;
            count += self
                .download_series(study, selected, &directory, &mut bytes)
                .await?;
        }
        stage.publish(destination)?;
        Ok(count)
    }

    async fn download_series(
        &self,
        study: &str,
        selected: &Series,
        directory: &Path,
        total: &mut usize,
    ) -> Result<usize> {
        let series = &selected.uid;
        let instances = self
            .search_all(
                self.resource(&["studies", study, "series", series, "instances"]),
                SOP_UID,
                &[STUDY_UID, SERIES_UID],
                MAX_INSTANCES,
            )
            .await?;
        if instances.is_empty() {
            return Err("The selected series has no retrievable instances.");
        }
        if selected
            .instances
            .is_some_and(|expected| expected != instances.len() as i64)
        {
            return Err("The PACS listed an incomplete series. No scan files were saved.");
        }
        if instances.iter().any(|(_, row)| {
            !matches_parent(row, STUDY_UID, study) || !matches_parent(row, SERIES_UID, series)
        }) {
            return Err("The PACS returned instance metadata from a different study or series.");
        }
        let mut downloads = stream::iter(instances.iter())
            .map(|(sop, _)| self.instance(study, series, sop))
            .buffered(PARALLEL_INSTANCE_REQUESTS);
        let mut index = 0;
        while let Some(bytes) = downloads.try_next().await? {
            *total += bytes.len();
            if *total > MAX_RETRIEVAL_BYTES {
                return Err("The selection exceeds the download size limit.");
            }
            index += 1;
            fs::write(directory.join(format!("{index:05}.dcm")), bytes).map_err(
                |_| "The scan files could not be written. Check disk space and permissions.",
            )?;
        }
        Ok(index)
    }
}

struct StagedSeries(PathBuf);

fn private_directory(path: &Path) -> std::io::Result<()> {
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

impl StagedSeries {
    fn create(destination: &Path) -> Result<Self> {
        let parent = destination
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let path = parent.join(format!(".lupaframe-retrieval-{}", Uuid::new_v4()));
        private_directory(&path).map_err(|_| "The destination folder is not writable.")?;
        Ok(Self(path))
    }

    fn publish(self, destination: &Path) -> Result<()> {
        private_directory(destination).map_err(|_| "Choose a new writable destination folder.")?;
        if fs::rename(&self.0, destination.join("DICOM")).is_err() {
            let _ = fs::remove_dir(destination);
            return Err("The retrieved series could not be saved.");
        }
        Ok(())
    }
}

impl Drop for StagedSeries {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

async fn run(args: &[String]) -> Result<String> {
    match args {
        [flag] if flag == "--help" || flag == "-h" => Ok(USAGE.to_owned()),
        [base, study] => {
            require_study_uid(study)?;
            let found = Pacs::new(base)?.study_by_uid(study).await?.is_some();
            Ok(if found {
                "Connected. The PACS returned the requested study."
            } else {
                "Connected. The PACS found no matching study."
            }
            .to_owned())
        }
        [command, base, study] if command == "series" => {
            require_study_uid(study)?;
            let series = Pacs::new(base)?.series(study).await?;
            serde_json::to_string(&series).map_err(|_| "The series list could not be displayed.")
        }
        [command, base, accession] if command == "accession" => {
            let pacs = Pacs::new(base)?;
            let study = pacs.study_for_accession(accession).await?;
            let series = pacs.series(&study.uid).await?;
            Ok(serde_json::json!({"study": study.uid, "series": series}).to_string())
        }
        [command, base, method, identifier] if command == "find-study" => {
            let pacs = Pacs::new(base)?;
            let study = match method.as_str() {
                "accession" => pacs.study_for_accession(identifier).await?,
                "uid" => {
                    require_study_uid(identifier)?;
                    pacs.study_by_uid(identifier)
                        .await?
                        .ok_or("The PACS found no study with that Study Instance UID.")?
                }
                _ => return Err(USAGE),
            };
            let series = pacs.series(&study.uid).await?;
            Ok(serde_json::json!({"study": study, "series": series}).to_string())
        }
        [command, base, study, series, destination] if command == "retrieve" => {
            require_study_uid(study)?;
            let count = Pacs::new(base)?
                .retrieve(study, series, Path::new(destination))
                .await?;
            Ok(format!(
                "Saved {count} verified DICOM instances in the DICOM folder."
            ))
        }
        [command, base, study, mri, tumor, brain, destination] if command == "retrieve-case" => {
            require_study_uid(study)?;
            let count = Pacs::new(base)?
                .retrieve_case(study, mri, tumor, brain, Path::new(destination))
                .await?;
            Ok(format!("Retrieved {count} verified DICOM instances."))
        }
        _ => Err(USAGE),
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match run(&args).await {
        Ok(result) => {
            println!("{result}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
