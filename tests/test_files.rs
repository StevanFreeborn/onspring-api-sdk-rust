mod common;

use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

#[tokio::test]
async fn test_get_file_info() {
  let (mock_server, client) = common::setup().await;

  Mock::given(method("GET"))
    .and(path("/Files/recordId/1/fieldId/2/fileId/3"))
    .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
        "type": "Attachment",
        "contentType": "application/pdf",
        "name": "document.pdf",
        "createdDate": "2024-01-15T10:30:00Z",
        "modifiedDate": "2024-01-15T10:30:00Z",
        "owner": "admin",
        "notes": "Important doc",
        "fileHref": "/Files/recordId/1/fieldId/2/fileId/3/file"
    })))
    .mount(&mock_server)
    .await;

  let info = client.get_file_info(1, 2, 3).await.unwrap();
  assert_eq!(info.name.as_deref(), Some("document.pdf"));
  assert_eq!(info.content_type.as_deref(), Some("application/pdf"));
  assert_eq!(info.owner.as_deref(), Some("admin"));
}

#[tokio::test]
async fn test_get_file_content() {
  let (mock_server, client) = common::setup().await;

  let file_bytes = b"hello file content";
  Mock::given(method("GET"))
    .and(path("/Files/recordId/1/fieldId/2/fileId/3/file"))
    .respond_with(
      ResponseTemplate::new(200)
        .set_body_bytes(file_bytes.to_vec())
        .insert_header("content-type", "application/pdf")
        .insert_header("content-disposition", "attachment; filename=\"test.pdf\""),
    )
    .mount(&mock_server)
    .await;

  let response = client.get_file(1, 2, 3).await.unwrap();
  assert_eq!(response.data.as_ref(), file_bytes);
  assert_eq!(response.content_type.as_deref(), Some("application/pdf"));
  assert_eq!(response.file_name.as_deref(), Some("test.pdf"));
}

#[tokio::test]
async fn test_get_file_stream() {
  let (mock_server, client) = common::setup().await;

  let file_bytes = b"streamed file content payload";
  Mock::given(method("GET"))
    .and(path("/Files/recordId/1/fieldId/2/fileId/3/file"))
    .respond_with(
      ResponseTemplate::new(200)
        .set_body_bytes(file_bytes.to_vec())
        .insert_header("content-type", "application/pdf")
        .insert_header(
          "content-disposition",
          "attachment; filename=\"streamed.pdf\"",
        ),
    )
    .mount(&mock_server)
    .await;

  let mut stream_resp = client.get_file_stream(1, 2, 3).await.unwrap();
  assert_eq!(stream_resp.content_type.as_deref(), Some("application/pdf"));
  assert_eq!(stream_resp.file_name.as_deref(), Some("streamed.pdf"));
  assert_eq!(stream_resp.content_length, Some(file_bytes.len() as u64));

  let mut collected = Vec::new();
  while let Some(chunk) = stream_resp.chunk().await.unwrap() {
    collected.extend_from_slice(&chunk);
  }
  assert_eq!(collected.as_slice(), file_bytes);
}

#[tokio::test]
async fn test_get_file_stream_not_found() {
  let (mock_server, client) = common::setup().await;

  Mock::given(method("GET"))
    .and(path("/Files/recordId/1/fieldId/2/fileId/404/file"))
    .respond_with(ResponseTemplate::new(404).set_body_json(serde_json::json!({
      "message": "File not found"
    })))
    .mount(&mock_server)
    .await;

  let err = client.get_file_stream(1, 2, 404).await.unwrap_err();
  assert!(matches!(
    err,
    onspring::OnspringError::Api {
      status_code: 404,
      ..
    }
  ));
}

#[tokio::test]
async fn test_upload_file() {
  let (mock_server, client) = common::setup().await;

  Mock::given(method("POST"))
    .and(path("/Files"))
    .respond_with(ResponseTemplate::new(201).set_body_json(serde_json::json!({
        "id": 42
    })))
    .mount(&mock_server)
    .await;

  let request = onspring::models::file::SaveFileRequest {
    record_id: 1,
    field_id: 2,
    notes: Some("test notes".to_string()),
    modified_date: None,
    file_name: "test.txt".to_string(),
    file_data: b"file content".to_vec(),
    content_type: "text/plain".to_string(),
  };
  let result = client.upload_file(request).await.unwrap();
  assert_eq!(result.id, 42);
}

#[tokio::test]
async fn test_delete_file() {
  let (mock_server, client) = common::setup().await;

  Mock::given(method("DELETE"))
    .and(path("/Files/recordId/1/fieldId/2/fileId/3"))
    .respond_with(ResponseTemplate::new(204))
    .mount(&mock_server)
    .await;

  let result = client.delete_file(1, 2, 3).await;
  assert!(result.is_ok());
}

#[tokio::test]
async fn test_get_file_info_not_found() {
  let (mock_server, client) = common::setup().await;

  Mock::given(method("GET"))
    .and(path("/Files/recordId/1/fieldId/2/fileId/999"))
    .respond_with(ResponseTemplate::new(404).set_body_json(serde_json::json!({
        "message": "File not found"
    })))
    .mount(&mock_server)
    .await;

  let result = client.get_file_info(1, 2, 999).await;
  assert!(result.is_err());
  if let Err(onspring::OnspringError::Api {
    status_code,
    message,
    ..
  }) = result
  {
    assert_eq!(status_code, 404);
    assert_eq!(message, "File not found");
  } else {
    panic!("Expected Api error");
  }
}

#[tokio::test]
async fn test_api_error_captures_retry_after_header() {
  let (mock_server, client) = common::setup().await;

  Mock::given(method("GET"))
    .and(path("/Files/recordId/1/fieldId/2/fileId/3"))
    .respond_with(
      ResponseTemplate::new(429)
        .insert_header("retry-after", "12")
        .set_body_json(serde_json::json!({ "message": "Rate limit exceeded" })),
    )
    .mount(&mock_server)
    .await;

  let err = client.get_file_info(1, 2, 3).await.unwrap_err();
  match err {
    onspring::OnspringError::Api {
      status_code,
      message,
      retry_after,
    } => {
      assert_eq!(status_code, 429);
      assert_eq!(message, "Rate limit exceeded");
      assert_eq!(retry_after.as_deref(), Some("12"));
    }
    other => panic!("Expected Api error, got {other:?}"),
  }
}

#[test]
fn test_try_build_validates_api_key_and_client_is_clone() {
  let empty_err = onspring::OnspringClient::builder("   ")
    .try_build()
    .err()
    .expect("empty key should fail");
  assert!(matches!(
    empty_err,
    onspring::OnspringError::InvalidArgument(_)
  ));

  let invalid_err = onspring::OnspringClient::builder("bad\nkey")
    .try_build()
    .err()
    .expect("newline in key should fail");
  assert!(matches!(
    invalid_err,
    onspring::OnspringError::InvalidArgument(_)
  ));

  let client = onspring::OnspringClient::builder(" valid-key ")
    .try_build()
    .expect("trimmed key should succeed");
  let _cloned = client.clone();
}

#[tokio::test]
async fn test_get_file_parses_rfc5987_and_delimited_content_disposition() {
  let (mock_server, client) = common::setup().await;

  Mock::given(method("GET"))
    .and(path("/Files/recordId/1/fieldId/2/fileId/10/file"))
    .respond_with(
      ResponseTemplate::new(200)
        .set_body_bytes(b"ok".to_vec())
        .insert_header(
          "content-disposition",
          "attachment; filename=\"fallback.pdf\"; filename*=UTF-8''Q1%20Report%20%28Final%29.pdf",
        ),
    )
    .mount(&mock_server)
    .await;

  let resp = client.get_file(1, 2, 10).await.unwrap();
  assert_eq!(resp.file_name.as_deref(), Some("Q1 Report (Final).pdf"));

  Mock::given(method("GET"))
    .and(path("/Files/recordId/1/fieldId/2/fileId/11/file"))
    .respond_with(
      ResponseTemplate::new(200)
        .set_body_bytes(b"ok".to_vec())
        .insert_header(
          "content-disposition",
          "attachment; filename=plain.txt; size=2",
        ),
    )
    .mount(&mock_server)
    .await;

  let resp2 = client.get_file_stream(1, 2, 11).await.unwrap();
  assert_eq!(resp2.file_name.as_deref(), Some("plain.txt"));
}
