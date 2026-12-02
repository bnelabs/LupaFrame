use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::{Demo, Provenance, append_case_block, mri::Preview, take_case_block};

pub const MAGIC: &[u8; 8] = b"LFCASE\x03\0";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NumberingSource {
    pub case_label: String,
    pub source_id_issuer: String,
    pub mri_date: String,
    pub sequence: String,
    pub study_uid: String,
    pub series_uid: String,
    preview_sha256: String,
}

pub struct NumberingReference {
    pub source: NumberingSource,
    pub image: Preview,
    pub fingerprint: String,
}

fn dicom_uid(value: &str) -> bool {
    value.len() <= 64
        && value.split('.').all(|part| {
            !part.is_empty()
                && part.bytes().all(|byte| byte.is_ascii_digit())
                && (part.len() == 1 || !part.starts_with('0'))
        })
}

fn sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn verified_diagnostic(source: &Provenance) -> bool {
    source.requires_lumbar_numbering
        && [
            source.case_label.as_str(),
            &source.clinic_case_id,
            &source.series_uid,
            &source.finding_label,
        ]
        .iter()
        .all(|value| !value.trim().is_empty())
        && source.case_label.trim() != "Imported scan"
        && sha256(&source.source_mri_sha256)
        && sha256(&source.source_contour_sha256)
}

pub fn decode(mut bytes: &[u8]) -> Result<(Demo, Option<NumberingReference>), String> {
    bytes = bytes
        .strip_prefix(MAGIC)
        .ok_or("This file is not a LupaFrame lumbar case.")?;
    let diagnostic =
        take_case_block(&mut bytes).ok_or("The lumbar case is missing its diagnostic MRI.")?;
    let diagnostic = Demo::decode_bundle(diagnostic)?;
    let diagnostic_source = &diagnostic.metadata.provenance;
    if !verified_diagnostic(diagnostic_source) {
        return Err("Prepare the diagnostic lumbar case with its clinic case ID, source ID, MRI series and selected contour.".into());
    }
    if bytes.is_empty() {
        return Ok((diagnostic, None));
    }
    let metadata =
        take_case_block(&mut bytes).ok_or("The numbering source metadata is incomplete.")?;
    let preview = take_case_block(&mut bytes).ok_or("The numbering source MRI is incomplete.")?;
    if !bytes.is_empty() {
        return Err("Unexpected extra data in the lumbar case.".into());
    }
    let source: NumberingSource =
        serde_json::from_slice(metadata).map_err(|_| "Invalid numbering source metadata.")?;
    if source.case_label.trim().is_empty()
        || source.case_label != diagnostic_source.case_label.trim()
        || source.source_id_issuer != diagnostic_source.source_id_issuer.trim()
    {
        return Err("The numbering MRI source patient ID or issuing authority differs from the diagnostic MRI.".into());
    }
    if !dicom_uid(&source.study_uid)
        || !dicom_uid(&source.series_uid)
        || source.series_uid == diagnostic_source.series_uid.trim()
        || source.sequence.trim().is_empty()
    {
        return Err("Choose a separate, identified DICOM MRI series for numbering.".into());
    }
    let digest = format!("{:x}", Sha256::digest(preview));
    if digest != source.preview_sha256 {
        return Err("The numbering MRI pixels differ from the prepared source metadata.".into());
    }
    let image = Preview::read_numbering(preview).ok_or("Invalid numbering MRI volume.")?;
    let fingerprint = format!("{:x}", Sha256::digest(metadata));
    Ok((
        diagnostic,
        Some(NumberingReference {
            source,
            image,
            fingerprint,
        }),
    ))
}

pub fn pack(diagnostic: &[u8], reference: Option<(&[u8], &[u8])>) -> Result<Vec<u8>, String> {
    let mut bytes = MAGIC.to_vec();
    append_case_block(&mut bytes, diagnostic)?;
    if let Some((metadata, preview)) = reference {
        append_case_block(&mut bytes, metadata)?;
        append_case_block(&mut bytes, preview)?;
    }
    decode(&bytes)?;
    Ok(bytes)
}
