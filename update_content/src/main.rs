use shared::{aws_config, aws_sdk_s3};
use aws_config::{meta::region::RegionProviderChain, BehaviorVersion, Region};
use aws_sdk_s3::{
    operation::put_object::PutObjectError, primitives::ByteStream, Client as S3Client,
};
use shared::lambda_http;
use lambda_http::{run, service_fn, Body, Error, Request, Response};
use serde::Deserialize;
use serde_json::Value;
use shared::{content_bucket, impl_error, response, return_if_user_not_in_group};

const REQUIRED_GROUP: &str = "hyperformance-admin";
const PRETTY_PRINT_JSON: bool = true;

/// The request body. If a member is present, it needs to be updated.
#[derive(Deserialize)]
struct RequestBody {
    products: Option<serde_json::Value>,
    projects: Option<serde_json::Value>,
    services: Option<serde_json::Value>,
}

impl_error!(
    ProcessingError,
    (S3, aws_sdk_s3::Error),
    (Serde, serde_json::Error),
    (SdkErr, aws_sdk_s3::error::SdkError<PutObjectError>)
);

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

/// This is the main body for the function.
/// Write your code inside it.
/// There are some code example in the following URLs:
/// - https://github.com/awslabs/aws-lambda-rust-runtime/tree/main/examples
async fn function_handler(req: Request) -> Result<Response<Body>, Error> {
    // CORS preflight
    if req.method() == lambda_http::http::Method::OPTIONS {
        return response(204, "");
    }

    return_if_user_not_in_group!(req, REQUIRED_GROUP);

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

#[tokio::main]
async fn main() -> Result<(), Error> {
    run(service_fn(function_handler)).await
}
