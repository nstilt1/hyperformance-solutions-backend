use shared::{aws_config, aws_sdk_s3};
use aws_config::{meta::region::RegionProviderChain, BehaviorVersion, Region};
use aws_sdk_s3::{
    Client as S3Client, presigning::PresigningConfig,
};
use shared::lambda_http;
use lambda_http::{run, service_fn, Body, Error, Request, Response};
use serde::{Deserialize, Serialize};
use shared::{content_bucket, response, return_if_user_not_in_group};
use std::time::Duration;

const REQUIRED_GROUP: &str = "hyperformance-admin";

#[derive(Deserialize)]
#[allow(non_snake_case)]
#[allow(unused)]
struct PresignRequest {
    folder: String,
    filename: String,
    contentType: String,
    ext: Option<String>,
}

#[derive(Serialize)]
#[allow(non_snake_case)]
struct PresignResponse {
    uploadUrl: String,
    key: String,
    publicUrl: String,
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

    //let groups = claims.get(GROUPS_CLAIM);
    //tracing::debug!(groups_claim= ?groups);

    return_if_user_not_in_group!(req, REQUIRED_GROUP);

    let body_result: Result<PresignRequest, serde_json::Error> =
        serde_json::from_slice(match req.body() {
            Body::Empty => return response(400, "Empty request body"),
            Body::Text(t) => t.as_bytes(),
            Body::Binary(b) => b,
            _ => return response(400, "Unknown body type"),
        });

    let presign_req = match body_result {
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

    let bucket = content_bucket()?;
    let cloudfront_base = std::env::var("CLOUDFRONT_BASE_URL").expect("CLOUDFRONT_BASE_URL not set");

    // Normalize key
    let folder = presign_req.folder.trim_matches('/'); // avoid leading/trailing slashes
    let filename = presign_req.filename.replace('\\', "_").replace('/', "_");
    let key = if folder.is_empty() {
        filename.clone()
    } else {
        format!("{}/{}", folder, filename)
    };

    // Build a PutObject request and presign it
    let put = s3_client
        .put_object()
        .bucket(&bucket)
        .key(&key)
        .content_type(presign_req.contentType);

    let presign_cfg = PresigningConfig::expires_in(Duration::from_secs(60 * 5))?;
    let presigned = put.presigned(presign_cfg).await?;

    let upload_url = presigned.uri().to_string();
    let public_url = format!("{}/{}", cloudfront_base.trim_end_matches('/'), key);

    let out = PresignResponse {
        uploadUrl: upload_url,
        key,
        publicUrl: public_url,
    };

    response(200, &serde_json::to_string(&out)?)
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    run(service_fn(function_handler)).await
}
