use aws_config::{BehaviorVersion, Region};
use base64::Engine as _;
use lambda_http::{Body, Response, Error};
use serde_json::Value;

pub use aws_config;
pub use aws_sdk_s3;
pub use lambda_http;

use aws_sdk_s3::{Client as S3Client, config::SharedCredentialsProvider};

/// Initializes the region to us-east-1. Minimizes code size.
fn region() -> Region {
    Region::new("us-east-1")
}

/// Initializes the S3 Client with minimal binary size.
pub async fn init_s3_client() -> S3Client {
    let creds = aws_config::default_provider::credentials::DefaultCredentialsChain::builder()
        .build()
        .await;

    let config = aws_config::SdkConfig::builder()
        .behavior_version(BehaviorVersion::v2026_01_12())
        .region(region())
        .credentials_provider(SharedCredentialsProvider::new(creds))
        .build();
    aws_sdk_s3::Client::new(&config)
}

/// Macro that generates a generic error type.
#[macro_export]
macro_rules! impl_error {
    ($err:ident, $(($enum_ident:ident, $external_error:ty)),*) => {
        /// Generic error wrapper
        #[derive(Debug)]
        enum $err {
            $(
                $enum_ident($external_error),
            )*
        }

        $(
            impl From<$external_error> for $err {
                #[inline]
                fn from(value: $external_error) -> Self {
                    Self::$enum_ident(value)
                }
            }
        )*

        impl std::fmt::Display for ProcessingError {
            #[inline]
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                match self {
                    $(
                        Self::$enum_ident(v) => write!(f, "{}", v),
                    )*
                }
            }
        }

        impl std::error::Error for $err {
            #[inline]
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                match self {
                    $(
                        Self::$enum_ident(e) => Some(e),
                    )*
                }
            }
        }
    };
}

/// Gets the content bucket's name from an environment variable called
/// `CONTENT_BUCKET`.
pub fn content_bucket() -> Result<String, String> {
    std::env::var("CONTENT_BUCKET").map_err(|_| "CONTENT_BUCKET env var not set".to_string())
}

/// Returns a response with a given status code, message, and with CORS headers.
pub fn response(status_code: u16, message: &str) -> Result<Response<Body>, Error> {
    Ok(Response::builder()
        .status(status_code)
        .header(
            "Access-Control-Allow-Origin",
            "https://dashboard.hyperformancesolutions.com",
        )
        .header("Access-Control-Allow-Headers", "Content-Type,Authorization")
        .header("Access-Control-Allow-Methods", "OPTIONS,POST")
        .header("Access-Control-Allow-Credentials", "true")
        .header("Content-Type", "application/json")
        .body(message.into())
        .unwrap())
}

/// Strips `Bearer token` from a header.
pub fn bearer_token_from_auth_header(auth: &str) -> Option<&str> {
    let auth = auth.trim();
    auth.strip_prefix("Bearer ")
        .or_else(|| auth.strip_prefix("bearer "))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Decodes a JWT.
fn jwt_payload_claims(token: &str) -> Option<Value> {
    let mut parts = token.split('.');
    let _header = parts.next()?;
    let payload = parts.next()?;
    let _sig = parts.next()?;

    // JWT uses base64url without padding
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .ok()?;

    serde_json::from_slice::<Value>(&bytes).ok()
}

/// Checks if a token has the required group.
pub fn jwt_has_group(token: &str, required: &str) -> bool {
    let claims = match jwt_payload_claims(token) {
        Some(v) => v,
        None => return false,
    };

    let v = match claims.get("cognito:groups") {
        Some(v) => v,
        None => return false,
    };

    // Normal Cognito format: array of strings
    if let Some(arr) = v.as_array() {
        return arr.iter().filter_map(|x| x.as_str()).any(|g| g == required);
    }

    // Sometimes ends up as stringified list
    if let Some(raw) = v.as_str() {
        let cleaned = raw.trim().trim_start_matches('[').trim_end_matches(']');
        return cleaned
            .split(|c| c == ',' || c == ' ' || c == '\t')
            .map(|s| s.trim().trim_matches('"').trim_matches('\''))
            .any(|g| !g.is_empty() && g == required);
    }

    false
}

/// Checks if a user is in the required group. Returns $crate::response(401) or 
/// 403 if the request is missing a bearer token, or if the user is missing the 
/// required group.
#[macro_export]
macro_rules! return_if_user_not_in_group {
    ($req:expr, $group:expr) => {
        let auth_header = $req
            .headers()
            .get("authorization")
            .and_then(|h| h.to_str().ok());

        let token = match auth_header.and_then($crate::bearer_token_from_auth_header) {
            Some(t) => t,
            None => return $crate::response(401, "Missing Authorization bearer token".into()),
        };

        if !$crate::jwt_has_group(token, $group) {
            return $crate::response(403, "Missing required group".into());
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upper_or_lowercase_bearer() {
        let upper = "Bearer 0123456789abcdef";
        let lower = "bearer fedcba9876543210";
        assert_eq!(Some("0123456789abcdef"), bearer_token_from_auth_header(upper));
        assert_eq!(Some("fedcba9876543210"), bearer_token_from_auth_header(lower));
    }

    #[test]
    fn bearer_none() {
        assert_eq!(None, bearer_token_from_auth_header("Not bearing a token"))
    }
}
