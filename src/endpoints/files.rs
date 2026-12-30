use reqwest::Method;

use crate::client::OnspringClient;
use crate::error::Result;
use crate::models::{
  CreatedWithIdResponse, FileInfo, FileResponse, FileStreamResponse, SaveFileRequest,
};

impl OnspringClient {
  /// Gets a file's metadata information.
  pub async fn get_file_info(
    &self,
    record_id: i32,
    field_id: i32,
    file_id: i32,
  ) -> Result<FileInfo> {
    let path = format!(
      "/Files/recordId/{}/fieldId/{}/fileId/{}",
      record_id, field_id, file_id
    );
    self
      .request(Method::GET, &path, &[], Option::<&()>::None)
      .await
  }

  /// Downloads a file's content.
  pub async fn get_file(
    &self,
    record_id: i32,
    field_id: i32,
    file_id: i32,
  ) -> Result<FileResponse> {
    let path = format!(
      "/Files/recordId/{}/fieldId/{}/fileId/{}/file",
      record_id, field_id, file_id
    );
    let (_status, headers, data) = self.request_bytes(Method::GET, &path, &[]).await?;

    let content_type = headers
      .get("content-type")
      .and_then(|v| v.to_str().ok())
      .map(String::from);

    let file_name = headers
      .get("content-disposition")
      .and_then(|v| v.to_str().ok())
      .and_then(parse_content_disposition_filename);

    Ok(FileResponse {
      content_type,
      file_name,
      data,
    })
  }

  /// Downloads a file's content as a stream without buffering the entire payload in memory.
  pub async fn get_file_stream(
    &self,
    record_id: i32,
    field_id: i32,
    file_id: i32,
  ) -> Result<FileStreamResponse> {
    let path = format!(
      "/Files/recordId/{}/fieldId/{}/fileId/{}/file",
      record_id, field_id, file_id
    );
    let response = self.request_stream(Method::GET, &path, &[]).await?;
    let headers = response.headers();

    let content_type = headers
      .get("content-type")
      .and_then(|v| v.to_str().ok())
      .map(String::from);

    let file_name = headers
      .get("content-disposition")
      .and_then(|v| v.to_str().ok())
      .and_then(parse_content_disposition_filename);

    let content_length = response.content_length();

    Ok(FileStreamResponse::new(
      content_type,
      file_name,
      content_length,
      response,
    ))
  }

  /// Uploads a file attachment.
  pub async fn upload_file(&self, request: SaveFileRequest) -> Result<CreatedWithIdResponse> {
    let file_part = reqwest::multipart::Part::bytes(request.file_data)
      .file_name(request.file_name)
      .mime_str(&request.content_type)
      .map_err(|e| crate::error::OnspringError::InvalidArgument(e.to_string()))?;

    let mut form = reqwest::multipart::Form::new()
      .text("RecordId", request.record_id.to_string())
      .text("FieldId", request.field_id.to_string())
      .part("File", file_part);

    if let Some(notes) = request.notes {
      form = form.text("Notes", notes);
    }
    if let Some(date) = request.modified_date {
      form = form.text("ModifiedDate", date.to_rfc3339());
    }

    self.request_multipart("/Files", form).await
  }

  /// Deletes a file attachment.
  pub async fn delete_file(&self, record_id: i32, field_id: i32, file_id: i32) -> Result<()> {
    let path = format!(
      "/Files/recordId/{}/fieldId/{}/fileId/{}",
      record_id, field_id, file_id
    );
    self
      .request_no_content(Method::DELETE, &path, &[], Option::<&()>::None)
      .await
  }
}

/// Parses a filename from an HTTP `Content-Disposition` header, preferring RFC 5987 `filename*`
/// over standard `filename=` when both are present.
fn parse_content_disposition_filename(header: &str) -> Option<String> {
  let mut plain_filename: Option<String> = None;

  for part in header.split(';') {
    let trimmed = part.trim();
    if let Some((key, val)) = trimmed.split_once('=') {
      let key_lower = key.trim().to_ascii_lowercase();
      let val = val.trim();

      if key_lower == "filename*" {
        // Format: charset'language'percent-encoded-value (e.g., UTF-8''Q1%20Report.pdf)
        let encoded = val.splitn(3, '\'').nth(2).unwrap_or(val);
        let decoded = percent_decode(encoded);
        if !decoded.is_empty() {
          return Some(decoded);
        }
      } else if key_lower == "filename" {
        let unquoted = val.trim_matches('"').trim();
        if !unquoted.is_empty() {
          plain_filename = Some(unquoted.to_string());
        }
      }
    }
  }

  plain_filename
}

fn percent_decode(input: &str) -> String {
  let bytes = input.as_bytes();
  let mut out = Vec::with_capacity(bytes.len());
  let mut i = 0;

  while i < bytes.len() {
    if bytes[i] == b'%' && i + 2 < bytes.len() {
      if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
        if let Ok(val) = u8::from_str_radix(hex, 16) {
          out.push(val);
          i += 3;
          continue;
        }
      }
    }
    out.push(bytes[i]);
    i += 1;
  }

  String::from_utf8_lossy(&out).into_owned()
}
