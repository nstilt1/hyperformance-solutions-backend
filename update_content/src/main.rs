use aws_config::{meta::region::RegionProviderChain, BehaviorVersion, Region};
use aws_sdk_s3::{
    operation::put_object::PutObjectError, primitives::ByteStream, Client as S3Client,
};
use lambda_http::{run, service_fn, tracing, Body, Error, Request, RequestExt, Response};
use serde::Deserialize;
use serde_json::Value;
use std::env;

const REQUIRED_GROUP: &str = "hyperformance-admin";
const GROUPS_CLAIM: &str = "cognito:groups";
const PRETTY_PRINT_JSON: bool = true;

/// The request body. If a member is present, it needs to be updated.
#[derive(Deserialize)]
struct RequestBody {
    products: Option<serde_json::Value>,
    projects: Option<serde_json::Value>,
    services: Option<serde_json::Value>,
}

/// Macro that generates a generic error type.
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
                fn from(value: $external_error) -> Self {
                    Self::$enum_ident(value)
                }
            }
        )*

        impl std::fmt::Display for ProcessingError {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                match self {
                    $(
                        Self::$enum_ident(v) => write!(f, "{}", v),
                    )*
                }
            }
        }

        impl std::error::Error for $err {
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

impl_error!(
    ProcessingError,
    (S3, aws_sdk_s3::Error),
    (Serde, serde_json::Error),
    (SdkErr, aws_sdk_s3::error::SdkError<PutObjectError>)
);

/// Gets the content bucket's name from an environment variable called
/// `CONTENT_BUCKET`.
fn content_bucket() -> Result<String, String> {
    env::var("CONTENT_BUCKET").map_err(|_| "CONTENT_BUCKET env var not set".to_string())
}

/// Puts a json object into the S3 bucket.
async fn put_json_object(
    client: &S3Client,
    key: &str,
    body: &Value,
) -> Result<(), ProcessingError> {
    let bucket = content_bucket().expect("CONTENT_BUCKET must be set");
    let body = if PRETTY_PRINT_JSON {
        serde_json::to_string_pretty(body)?
    } else {
        body.to_string()
    };
    client
        .put_object()
        .bucket(bucket)
        .key(format!("content/{}", key))
        .content_type("application/json")
        .body(ByteStream::from(body.into_bytes()))
        .send()
        .await?;

    Ok(())
}

/// Returns a response with a given status code, message, and with CORS headers.
fn response(status_code: u16, message: &str) -> Result<Response<Body>, Error> {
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

/// This is the main body for the function.
/// Write your code inside it.
/// There are some code example in the following URLs:
/// - https://github.com/awslabs/aws-lambda-rust-runtime/tree/main/examples
async fn function_handler(req: Request) -> Result<Response<Body>, Error> {
    // CORS preflight
    if req.method() == lambda_http::http::Method::OPTIONS {
        return response(204, "");
    }

    let claims = req
        .request_context_ref()
        .and_then(|ctx| ctx.authorizer())
        .and_then(|auth| auth.jwt.as_ref())
        .map(|jwt| &jwt.claims);

    let claims = match claims {
        Some(c) => c,
        None => {
            return response(401, "Missing/invalid JWT (no authorizer claims)".into());
        }
    };

    //let groups = claims.get(GROUPS_CLAIM);
    //tracing::debug!(groups_claim= ?groups);

    if !claims_has_group(claims.get(GROUPS_CLAIM), REQUIRED_GROUP) {
        return response(403, "Forbidden: requires hyperformance-admin".into());
    }

    let body_result: Result<RequestBody, serde_json::Error> =
        serde_json::from_slice(match req.body() {
            Body::Empty => return response(400, "Empty request body"),
            Body::Text(t) => t.as_bytes(),
            Body::Binary(b) => b,
            _ => return response(400, "Unknown body type"),
        });

    let body = match body_result {
        Ok(v) => v,
        Err(_) => {
            //tracing::error!("Body contents: {}", body_contents);
            return response(400, "Invalid json body");
        }
    };

    let region_provider = RegionProviderChain::first_try(Some(Region::new("us-east-1")))
        .or_default_provider()
        .or_else(Region::new("us-east-1"));

    let config = aws_config::defaults(BehaviorVersion::latest())
        .region(region_provider)
        .load()
        .await;
    let s3_client = S3Client::new(&config);

    if let Some(products) = body.products {
        put_json_object(&s3_client, "products.json", &products).await?;
    }
    if let Some(projects) = body.projects {
        put_json_object(&s3_client, "projects.json", &projects).await?;
    }
    if let Some(services) = body.services {
        put_json_object(&s3_client, "services.json", &services).await?;
    }

    response(200, r#"{"message":"Okay"}"#)
}

fn claims_has_group(groups_claim: Option<&String>, required: &str) -> bool {
    let Some(raw) = groups_claim else {
        return false;
    };

    // raw example: "[hyperformance-admin]"
    let cleaned = raw.trim().trim_start_matches('[').trim_end_matches(']');

    cleaned
        .split(|c| c == ',' || c == ' ' || c == '\t')
        .map(|s| s.trim().trim_matches('"').trim_matches('\''))
        .any(|g| !g.is_empty() && g == required)
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    tracing::init_default_subscriber();

    run(service_fn(function_handler)).await
}
