use std::time::Duration;

use bytes::Bytes;
use reqwest::header::{HeaderMap, HeaderValue, RETRY_AFTER};
use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::error::{OnspringError, Result};

/// Client for interacting with the Onspring API v2.
#[derive(Clone)]
pub struct OnspringClient {
  http_client: reqwest::Client,
  base_url: String,
  api_key: HeaderValue,
}

/// Builder for constructing an [`OnspringClient`].
pub struct OnspringClientBuilder {
  base_url: String,
  api_key: String,
  http_client: Option<reqwest::Client>,
  timeout: Option<Duration>,
}

impl OnspringClientBuilder {
  /// Creates a new builder with the given API key.
  pub fn new(api_key: impl Into<String>) -> Self {
    Self {
      base_url: "https://api.onspring.com".to_string(),
      api_key: api_key.into(),
      http_client: None,
      timeout: None,
    }
  }

  /// Sets the base URL for the API.
  pub fn base_url(mut self, url: impl Into<String>) -> Self {
    self.base_url = url.into();
    self
  }

  /// Sets a custom `reqwest::Client` to use for HTTP requests.
  pub fn http_client(mut self, client: reqwest::Client) -> Self {
    self.http_client = Some(client);
    self
  }

  /// Sets the request timeout.
  pub fn timeout(mut self, timeout: Duration) -> Self {
    self.timeout = Some(timeout);
    self
  }

  /// Builds the [`OnspringClient`], returning an error if the API key or HTTP client configuration is invalid.
  pub fn try_build(self) -> Result<OnspringClient> {
    let trimmed_key = self.api_key.trim();
    if trimmed_key.is_empty() {
      return Err(OnspringError::InvalidArgument(
        "API key cannot be empty".to_string(),
      ));
    }

    let api_key = HeaderValue::from_str(trimmed_key)
      .map_err(|e| OnspringError::InvalidArgument(format!("invalid API key header value: {e}")))?;

    let http_client = match self.http_client {
      Some(client) => client,
      None => reqwest::Client::builder()
        .timeout(self.timeout.unwrap_or(Duration::from_secs(120)))
        .build()?,
    };

    Ok(OnspringClient {
      http_client,
      base_url: self.base_url.trim_end_matches('/').to_string(),
      api_key,
    })
  }

  /// Builds the [`OnspringClient`].
  ///
  /// # Panics
  /// Panics if the API key is empty/invalid or the default HTTP client fails to initialize.
  /// Prefer [`OnspringClientBuilder::try_build`] when handling user-supplied API keys.
  pub fn build(self) -> OnspringClient {
    self.try_build().expect("failed to build OnspringClient")
  }
}

impl OnspringClient {
  /// Creates a new [`OnspringClientBuilder`].
  pub fn builder(api_key: impl Into<String>) -> OnspringClientBuilder {
    OnspringClientBuilder::new(api_key)
  }

  fn default_headers(&self) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert("x-apikey", self.api_key.clone());
    headers.insert("x-api-version", HeaderValue::from_static("2"));
    headers
  }

  async fn api_error_from_response(response: reqwest::Response) -> OnspringError {
    let status_code = response.status().as_u16();
    let retry_after = response
      .headers()
      .get(RETRY_AFTER)
      .and_then(|v| v.to_str().ok())
      .map(String::from);
    let message = response
      .json::<serde_json::Value>()
      .await
      .ok()
      .and_then(|v| v.get("message")?.as_str().map(String::from))
      .unwrap_or_default();

    OnspringError::Api {
      status_code,
      message,
      retry_after,
    }
  }

  pub(crate) async fn request<T: DeserializeOwned>(
    &self,
    method: Method,
    path: &str,
    query: &[(&str, String)],
    body: Option<&impl Serialize>,
  ) -> Result<T> {
    let url = format!("{}{}", self.base_url, path);
    let mut req = self
      .http_client
      .request(method, &url)
      .headers(self.default_headers())
      .query(query);

    if let Some(body) = body {
      req = req.json(body);
    }

    let response = req.send().await?;
    if !response.status().is_success() {
      return Err(Self::api_error_from_response(response).await);
    }

    let body = response.text().await?;
    serde_json::from_str(&body).map_err(OnspringError::Serialization)
  }

  pub(crate) async fn request_no_content(
    &self,
    method: Method,
    path: &str,
    query: &[(&str, String)],
    body: Option<&impl Serialize>,
  ) -> Result<()> {
    let url = format!("{}{}", self.base_url, path);
    let mut req = self
      .http_client
      .request(method, &url)
      .headers(self.default_headers())
      .query(query);

    if let Some(body) = body {
      req = req.json(body);
    }

    let response = req.send().await?;
    if !response.status().is_success() {
      return Err(Self::api_error_from_response(response).await);
    }

    Ok(())
  }

  pub(crate) async fn request_bytes(
    &self,
    method: Method,
    path: &str,
    query: &[(&str, String)],
  ) -> Result<(StatusCode, HeaderMap, Bytes)> {
    let url = format!("{}{}", self.base_url, path);
    let response = self
      .http_client
      .request(method, &url)
      .headers(self.default_headers())
      .query(query)
      .send()
      .await?;

    let status = response.status();
    if !status.is_success() {
      return Err(Self::api_error_from_response(response).await);
    }

    let headers = response.headers().clone();
    let bytes = response.bytes().await?;
    Ok((status, headers, bytes))
  }

  pub(crate) async fn request_stream(
    &self,
    method: Method,
    path: &str,
    query: &[(&str, String)],
  ) -> Result<reqwest::Response> {
    let url = format!("{}{}", self.base_url, path);
    let response = self
      .http_client
      .request(method, &url)
      .headers(self.default_headers())
      .query(query)
      .send()
      .await?;

    if !response.status().is_success() {
      return Err(Self::api_error_from_response(response).await);
    }

    Ok(response)
  }

  pub(crate) async fn request_multipart<T: DeserializeOwned>(
    &self,
    path: &str,
    form: reqwest::multipart::Form,
  ) -> Result<T> {
    let url = format!("{}{}", self.base_url, path);
    let response = self
      .http_client
      .post(&url)
      .headers(self.default_headers())
      .multipart(form)
      .send()
      .await?;

    if !response.status().is_success() {
      return Err(Self::api_error_from_response(response).await);
    }

    let body = response.text().await?;
    serde_json::from_str(&body).map_err(OnspringError::Serialization)
  }
}
