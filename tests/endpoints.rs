mod common;

use common::{client, KEY};
use serde_json::json;
use tornado_api::*;
use wiremock::matchers::{body_json, header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn create_job_sends_key_user_agent_and_only_set_options() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/jobs"))
        .and(header("x-api-key", KEY))
        .and(header("user-agent", "tornado-sdk-rust/0.1.0"))
        .and(header("content-type", "application/json"))
        .and(body_json(json!({
            "url": "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "format": "mkv",
            "video_codec": "h265",
            "video_quality": 20,
            "max_resolution": "1080",
            "audio_only": false,
            "clips": [{"clip_start": "0", "clip_end": "10"}, {"clip_start": "01:00", "clip_end": "01:30"}],
            "storage_provider": "gcs",
            "webhook_url": "https://example.test/hook"
        })))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({"job_id": "550e8400-e29b-41d4-a716-446655440000"})))
        .expect(1)
        .mount(&server)
        .await;

    let request = CreateJobRequest::new("https://www.youtube.com/watch?v=dQw4w9WgXcQ")
        .format("mkv")
        .video_codec("h265")
        .video_quality(20)
        .max_resolution("1080")
        .audio_only(false)
        .clips([ClipRange::new("0", "10"), ClipRange::new("01:00", "01:30")])
        .storage_provider(StorageProvider::Gcs)
        .webhook_url("https://example.test/hook");
    let created = client(&server).create_job(&request).await.unwrap();

    assert_eq!(
        created.job_id(),
        Some("550e8400-e29b-41d4-a716-446655440000")
    );
    assert_eq!(created.batch_id(), None);
    assert_eq!(
        created.job_ids(),
        vec!["550e8400-e29b-41d4-a716-446655440000"]
    );
}

#[tokio::test]
async fn inline_storage_and_cookies_are_sent_but_never_debug_printed() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/jobs"))
        .and(body_json(json!({
            "url": "https://www.youtube.com/watch?v=VIDEO_ID",
            "cookies": "# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t0\tSID\tcookie-secret",
            "storage": {
                "provider": "s3",
                "endpoint": "https://s3.us-east-1.amazonaws.com",
                "bucket": "my-videos",
                "region": "us-east-1",
                "access_key": "AKIDEXAMPLE",
                "secret_key": "s3-secret-value",
                "folder_prefix": "downloads/"
            }
        })))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({"job_id": "j1"})))
        .expect(1)
        .mount(&server)
        .await;

    let storage = S3Storage::new(
        "https://s3.us-east-1.amazonaws.com",
        "my-videos",
        "us-east-1",
        "AKIDEXAMPLE",
        "s3-secret-value",
    )
    .folder_prefix("downloads/");
    let request = CreateJobRequest::new("https://www.youtube.com/watch?v=VIDEO_ID")
        .storage(storage)
        .cookies("# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t0\tSID\tcookie-secret");

    let printed = format!("{request:?}");
    assert!(!printed.contains("s3-secret-value"), "{printed}");
    assert!(!printed.contains("cookie-secret"), "{printed}");

    let created = client(&server).create_job(&request).await.unwrap();
    assert_eq!(created.job_id(), Some("j1"));
}

#[tokio::test]
async fn create_job_parses_both_batch_shapes() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/jobs"))
        .and(body_json(json!({"url": "https://open.spotify.com/show/7iQXmUT7XGuZSzAMjoNWlX", "paused": true})))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "batch_id": "b-show",
            "total_episodes": 2,
            "paused": true,
            "episodes": [
                {"job_id": "uuid-1", "url": "https://open.spotify.com/episode/abc", "title": "Episode 1 - Introduction"},
                {"job_id": "uuid-2", "url": "https://open.spotify.com/episode/def", "title": "Episode 2 - Deep Dive"}
            ],
            "episode_jobs": ["uuid-1", "uuid-2"]
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/jobs"))
        .and(body_json(
            json!({"url": "https://www.youtube.com/@veritasium"}),
        ))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "batch_id": "b-channel",
            "total_videos": 3,
            "video_jobs": ["v1", "v2", "v3"],
            "channel_id": "UCHnyfMqiRRG1u-2MsSQLbXA",
            "playlist_id": "UUHnyfMqiRRG1u-2MsSQLbXA"
        })))
        .mount(&server)
        .await;

    let client = client(&server);
    let show = client
        .create_job(
            &CreateJobRequest::new("https://open.spotify.com/show/7iQXmUT7XGuZSzAMjoNWlX")
                .paused(true),
        )
        .await
        .unwrap();
    let CreateJobResponse::Batch(batch) = &show else {
        panic!("expected a batch, got {show:?}")
    };
    assert_eq!(batch.batch_id, "b-show");
    assert_eq!(batch.paused, Some(true));
    assert_eq!(
        batch.episodes[1].title.as_deref(),
        Some("Episode 2 - Deep Dive")
    );
    assert_eq!(show.job_ids(), vec!["uuid-1", "uuid-2"]);

    let channel = client
        .create_job(&CreateJobRequest::new(
            "https://www.youtube.com/@veritasium",
        ))
        .await
        .unwrap();
    assert_eq!(channel.batch_id(), Some("b-channel"));
    assert_eq!(channel.job_ids(), vec!["v1", "v2", "v3"]);
}

#[tokio::test]
async fn get_job_parses_a_typed_warning_and_keeps_unknown_fields() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/jobs/550e8400-e29b-41d4-a716-446655440000"))
        .and(header("x-api-key", KEY))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "550e8400-e29b-41d4-a716-446655440000",
            "url": "https://youtube.com/watch?v=x",
            "status": "Warning",
            "error": "This video is geo-restricted: available in 2 countries (US, CA) but not from the region our servers operate in. Retrying will not help.",
            "error_type": "warning",
            "failure_kind": "geo_blocked",
            "failure": {
                "kind": "geo_blocked",
                "message": "This video is geo-restricted.",
                "allowed_countries": ["US", "CA"],
                "detected_by": "precheck"
            },
            "step": "Warning",
            "webhook_attempts": 2
        })))
        .mount(&server)
        .await;

    let job = client(&server)
        .get_job("550e8400-e29b-41d4-a716-446655440000")
        .await
        .unwrap();
    assert_eq!(job.status, JobStatus::Warning);
    assert!(job.is_final());
    assert!(!job.is_completed());
    assert_eq!(job.error_type, Some(ErrorType::Warning));
    assert_eq!(job.failure_kind, Some(FailureKind::GeoBlocked));
    let failure = job.failure.unwrap();
    assert_eq!(failure.detected_by, Some(DetectedBy::Precheck));
    assert_eq!(failure.allowed_countries, ["US", "CA"]);
    assert!(failure.blocked_countries.is_empty());
    assert_eq!(job.extra["webhook_attempts"], 2);
}

#[tokio::test]
async fn get_job_parses_a_completed_multi_clip_job() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/jobs/j-clips"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "j-clips",
            "url": "https://youtube.com/watch?v=dQw4w9WgXcQ",
            "status": "Completed",
            "s3_url": "https://cdn.example.com/videos/a.mp4?X-Amz-Algorithm=x",
            "subtitle_url": null,
            "error": null,
            "step": "Finished",
            "title": "Title",
            "release_date": "2009-10-25T00:00:00Z",
            "download_speed_mbps": 45.2,
            "total_duration_ms": 8050,
            "file_size": 300,
            "requested_quality": "best",
            "actual_quality": "1080p",
            "created_at": 1705507200000_i64,
            "finished_at": 1705507260000_i64,
            "format": "mp4",
            "audio_only": false,
            "clip_files": [
                {"clip_start": "0", "clip_end": "10", "s3_key": "videos/a.mp4", "s3_url": "https://cdn.example.com/a", "file_size": 100},
                {"clip_start": "20", "clip_end": "30", "s3_key": "videos/b.mp4", "s3_url": "https://cdn.example.com/b", "file_size": 200}
            ]
        })))
        .mount(&server)
        .await;

    let job = client(&server).get_job("j-clips").await.unwrap();
    assert!(job.is_completed());
    assert_eq!(job.actual_quality.as_deref(), Some("1080p"));
    assert_eq!(job.download_speed_mbps, Some(45.2));
    assert_eq!(job.created_at, Some(1_705_507_200_000));
    assert_eq!(job.format.as_deref(), Some("mp4"));
    let clips = job.clip_files.unwrap();
    assert_eq!(clips.len(), 2);
    assert_eq!(clips[1].file_size, Some(200));
}

#[tokio::test]
async fn unknown_status_is_kept_verbatim() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/jobs/j"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"id": "j", "url": "u", "status": "Archived"})),
        )
        .mount(&server)
        .await;

    let job = client(&server).get_job("j").await.unwrap();
    assert_eq!(job.status, JobStatus::Other("Archived".to_owned()));
    assert_eq!(job.status.to_string(), "Archived");
    assert!(!job.is_final());
}

#[tokio::test]
async fn path_identifiers_are_percent_encoded_and_empty_ones_rejected() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/jobs/a%2Fb%3Fc"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"id": "a/b?c", "url": "u", "status": "Pending"})),
        )
        .expect(1)
        .mount(&server)
        .await;

    let client = client(&server);
    assert_eq!(client.get_job("a/b?c").await.unwrap().id, "a/b?c");
    assert!(matches!(
        client.get_job("").await,
        Err(Error::InvalidRequest(_))
    ));
    assert!(matches!(
        client.cancel_job("..").await,
        Err(Error::InvalidRequest(_))
    ));
}

#[tokio::test]
async fn list_jobs_sends_the_documented_query() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/jobs"))
        .and(query_param("limit", "50"))
        .and(query_param("offset", "100"))
        .and(query_param("status", "cancelled_by_admin"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "jobs": [
                {"id": "a", "url": "https://www.youtube.com/watch?v=a", "status": "CancelledByAdmin", "s3_key": null,
                 "error": null, "error_type": null, "step": "Cancelled", "created_at": 1705507200000_i64,
                 "finished_at": null, "file_size": null}
            ],
            "total": 142,
            "limit": 50,
            "offset": 100
        })))
        .expect(1)
        .mount(&server)
        .await;

    let params = ListJobsParams::default()
        .limit(50)
        .offset(100)
        .status(JobStatus::CancelledByAdmin);
    let list = client(&server).list_jobs(&params).await.unwrap();
    assert_eq!(list.total, 142);
    assert_eq!(list.jobs[0].status, JobStatus::CancelledByAdmin);
}

#[tokio::test]
async fn cancel_and_retry() {
    let server = MockServer::start().await;
    Mock::given(method("DELETE"))
        .and(path("/jobs/j1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "message": "Cancellation requested: the worker aborts at its next checkpoint.",
            "job_id": "j1",
            "status": "cancelling"
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/jobs/j1/retry"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "job_id": "j2",
            "original_job_id": "j1",
            "message": "Job re-queued successfully"
        })))
        .expect(1)
        .mount(&server)
        .await;

    let client = client(&server);
    let cancelled = client.cancel_job("j1").await.unwrap();
    assert_eq!(cancelled.status, CancelStatus::Cancelling);
    let retried = client.retry_job("j1").await.unwrap();
    assert_eq!(retried.job_id, "j2");
    assert_eq!(retried.original_job_id.as_deref(), Some("j1"));
}

#[tokio::test]
async fn bulk_jobs() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/jobs/bulk"))
        .and(body_json(json!({
            "jobs": [
                {"url": "https://youtube.com/watch?v=video1", "filename": "my-first-video"},
                {"url": "https://youtube.com/watch?v=video2"},
                {"url": "https://youtube.com/watch?v=video3"}
            ],
            "folder": "my-downloads",
            "format": "mp4",
            "audio_bitrate": "192k",
            "webhook_url": "https://example.test/hook"
        })))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "batch_id": "bulk-1",
            "total_jobs": 2,
            "job_ids": ["j1", "j2"],
            "rejected_jobs": [2]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let request = BulkJobsRequest::new([
        BulkJob::new("https://youtube.com/watch?v=video1").filename("my-first-video"),
        BulkJob::from("https://youtube.com/watch?v=video2"),
        BulkJob::from("https://youtube.com/watch?v=video3"),
    ])
    .folder("my-downloads")
    .format("mp4")
    .audio_bitrate("192k")
    .webhook_url("https://example.test/hook");
    let response = client(&server).create_bulk_jobs(&request).await.unwrap();
    assert_eq!(response.total_jobs, 2);
    assert_eq!(response.job_ids, ["j1", "j2"]);
    assert_eq!(response.rejected_jobs, [2]);
}

#[tokio::test]
async fn batch_status_rename_and_start() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/batch/b1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "b1",
            "show_url": "https://open.spotify.com/show/7iQXmUT7XGuZSzAMjoNWlX",
            "status": "finished",
            "folder": "huberman-lab-2024",
            "total_episodes": 142,
            "completed_episodes": 140,
            "failed_episodes": 1,
            "skipped_episodes": 1,
            "episode_jobs": ["uuid-1", "uuid-2"]
        })))
        .mount(&server)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/batch/b1/jobs"))
        .and(body_json(
            json!({"renames": [{"job_id": "uuid-1", "filename": "01 - Introduction"}]}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "updated": 0,
            "errors": ["Job uuid-1 does not belong to this batch"]
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/batch/b1/start"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "batch_id": "b1",
            "started_jobs": 142,
            "status": "processing"
        })))
        .expect(1)
        .mount(&server)
        .await;

    let client = client(&server);
    let batch = client.get_batch("b1").await.unwrap();
    assert_eq!(batch.status, BatchStatus::Finished);
    assert_eq!(batch.processed_episodes(), 142);
    assert!(batch.is_done());

    let renamed = client
        .rename_batch_jobs("b1", &[BatchRename::new("uuid-1", "01 - Introduction")])
        .await
        .unwrap();
    assert_eq!(renamed.updated, 0);
    assert_eq!(renamed.errors.len(), 1);

    let started = client.start_batch("b1").await.unwrap();
    assert_eq!(started.status, BatchStatus::Processing);
    assert_eq!(started.started_jobs, 142);
}

#[tokio::test]
async fn metadata_endpoints() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/metadata"))
        .and(body_json(
            json!({"url": "https://www.youtube.com/watch?v=dQw4w9WgXcQ"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "title": "Rick Astley - Never Gonna Give You Up (Official Video)",
            "duration": 213.0,
            "width": 1920,
            "height": 1080,
            "extractor": "YouTube",
            "uploader": "Rick Astley",
            "thumbnail": null,
            "description": null,
            "view_count": 1500000000_u64,
            "like_count": 15000000,
            "upload_date": "20091025",
            "filesize_approx": 52428800
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/is-short"))
        .and(body_json(
            json!({"url": "https://www.youtube.com/shorts/SXHMnicI6Pg"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "is_short": true,
            "video_type": "short",
            "width": 1080,
            "height": 1920,
            "aspect_ratio": 1.778,
            "duration_seconds": 33
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/spotify/show/11VjrLJfoiNvgjjqov4RWh/hasVideo"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "show_id": "11VjrLJfoiNvgjjqov4RWh",
            "has_video": true,
            "episodes_scanned": 100,
            "total_episodes": 100,
            "determinate": true,
            "cached": false
        })))
        .mount(&server)
        .await;

    let client = client(&server);
    let metadata = client
        .get_metadata("https://www.youtube.com/watch?v=dQw4w9WgXcQ")
        .await
        .unwrap();
    assert_eq!(metadata.duration, Some(213.0));
    assert_eq!(metadata.view_count, Some(1_500_000_000));
    assert_eq!(metadata.thumbnail, None);

    let short = client
        .is_short("https://www.youtube.com/shorts/SXHMnicI6Pg")
        .await
        .unwrap();
    assert!(short.is_short);
    assert_eq!(short.video_type, VideoType::Short);

    let show = client
        .spotify_show_has_video("11VjrLJfoiNvgjjqov4RWh")
        .await
        .unwrap();
    assert!(show.has_video && show.determinate && !show.cached);
}

#[tokio::test]
async fn usage_with_limits() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/usage"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "client_name": "Limited Key",
            "usage_count": 100,
            "storage_usage_gb": 5.0,
            "storage_reserved_gb": 0.0,
            "storage_effective_usage_gb": 5.0,
            "billing_period_start": 1704067200,
            "billing_period_end": 1706745600,
            "current_period_usage_gb": 12,
            "max_resolution_limit": "1080",
            "max_duration_limit_seconds": 600,
            "max_filesize_limit_bytes": 524288000,
            "max_filesize_limit_mb": 500.0
        })))
        .mount(&server)
        .await;

    let usage = client(&server).get_usage().await.unwrap();
    assert_eq!(usage.client_name, "Limited Key");
    assert_eq!(usage.current_period_usage_gb, Some(12.0));
    assert_eq!(usage.max_duration_limit_seconds, Some(600));
    assert_eq!(usage.storage_limit_gb, None);
}

#[tokio::test]
async fn error_bodies_are_typed() {
    let server = MockServer::start().await;
    Mock::given(path("/jobs/empty-401"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    Mock::given(path("/jobs/text-422"))
        .respond_with(
            ResponseTemplate::new(422)
                .set_body_string("Json deserialize error: missing field `url`"),
        )
        .mount(&server)
        .await;
    Mock::given(path("/jobs/null-404"))
        .respond_with(ResponseTemplate::new(404).set_body_string("null"))
        .mount(&server)
        .await;
    Mock::given(path("/jobs/budget-403"))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({
            "error": "budget_paused",
            "message": "Monthly budget reached.",
            "billing_url": "https://dash.tornadoapi.io/dashboard/billing"
        })))
        .mount(&server)
        .await;

    let client = client(&server);

    let error = client.get_job("empty-401").await.unwrap_err();
    let api = error.api_error().expect("api error");
    assert!(api.is_unauthorized());
    assert_eq!((api.code(), api.message(), api.text()), (None, None, None));

    let error = client.get_job("text-422").await.unwrap_err();
    assert_eq!(error.status(), Some(422));
    assert_eq!(
        error.api_error().unwrap().text(),
        Some("Json deserialize error: missing field `url`")
    );

    let error = client.get_job("null-404").await.unwrap_err();
    assert!(error.api_error().unwrap().is_not_found());

    let error = client.get_job("budget-403").await.unwrap_err();
    let api = error.api_error().unwrap();
    assert!(api.is_forbidden());
    assert_eq!(api.code(), Some("budget_paused"));
    assert_eq!(api.message(), Some("Monthly budget reached."));
    assert_eq!(
        api.body().unwrap()["billing_url"],
        "https://dash.tornadoapi.io/dashboard/billing"
    );
    assert_eq!(
        error.to_string(),
        "Tornado API returned HTTP 403: budget_paused (Monthly budget reached.)"
    );
}

#[tokio::test]
async fn unexpected_success_body_is_a_decode_error() {
    let server = MockServer::start().await;
    Mock::given(path("/usage"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<html>maintenance</html>"))
        .mount(&server)
        .await;

    let error = client(&server).get_usage().await.unwrap_err();
    match error {
        Error::Decode {
            endpoint, status, ..
        } => {
            assert_eq!(endpoint, "GET /usage");
            assert_eq!(status, 200);
        }
        other => panic!("expected a decode error, got {other:?}"),
    }
}

#[tokio::test]
async fn base_url_with_trailing_slash() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/usage"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "client_name": "c", "usage_count": 0, "storage_usage_gb": 0.0
        })))
        .expect(1)
        .mount(&server)
        .await;

    let client = Client::builder(KEY)
        .base_url(format!("{}/", server.uri()))
        .build()
        .unwrap();
    client.get_usage().await.unwrap();
}

#[tokio::test]
async fn a_job_picked_up_before_its_creation_time_is_still_readable() {
    let server = MockServer::start().await;
    Mock::given(path("/jobs/j"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "j", "url": "u", "status": "Completed", "queue_wait_ms": -3
        })))
        .mount(&server)
        .await;

    let job = client(&server).get_job("j").await.unwrap();
    assert!(job.is_completed());
    assert_eq!(job.queue_wait_ms, Some(0));

    for (body, expected) in [
        (
            json!({"id": "j", "status": "Completed", "queue_wait_ms": 450}),
            Some(450),
        ),
        (
            json!({"id": "j", "status": "Completed", "queue_wait_ms": null}),
            None,
        ),
        (json!({"id": "j", "status": "Completed"}), None),
    ] {
        let job: Job = serde_json::from_value(body).unwrap();
        assert_eq!(job.queue_wait_ms, expected);
    }
}

#[tokio::test]
async fn the_reencoding_notice_of_creation_responses_is_kept() {
    let server = MockServer::start().await;
    let notice = "Re-encoding requires a paid plan.";
    for (route, body) in [
        ("/jobs", json!({"job_id": "j"})),
        (
            "/jobs/bulk",
            json!({"batch_id": "b", "total_jobs": 1, "job_ids": ["j"]}),
        ),
        ("/jobs/j/retry", json!({"job_id": "k"})),
    ] {
        let mut body = body;
        body["reencoding_notice"] = json!(notice);
        Mock::given(method("POST"))
            .and(path(route))
            .respond_with(ResponseTemplate::new(201).set_body_json(body))
            .mount(&server)
            .await;
    }

    let client = client(&server);
    let created = client
        .create_job(&CreateJobRequest::new("u").format("mp3"))
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(&created).unwrap()["reencoding_notice"],
        notice
    );
    let bulk = client
        .create_bulk_jobs(&BulkJobsRequest::new(["u"]).format("mp3"))
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(&bulk).unwrap()["reencoding_notice"],
        notice
    );
    let retried = client.retry_job("j").await.unwrap();
    assert_eq!(
        serde_json::to_value(&retried).unwrap()["reencoding_notice"],
        notice
    );

    let batch: CreateJobResponse =
        serde_json::from_value(json!({"batch_id": "b", "reencoding_notice": notice})).unwrap();
    assert_eq!(
        serde_json::to_value(&batch).unwrap()["reencoding_notice"],
        notice
    );
}

#[tokio::test]
async fn identifiers_that_become_dots_once_in_the_url_are_rejected() {
    let server = MockServer::start().await;
    let client = client(&server);
    for id in [".\n.", "..\r\n", ".\t", "\n."] {
        assert!(matches!(
            client.cancel_job(id).await,
            Err(Error::InvalidRequest(_))
        ));
        assert!(matches!(
            client.retry_job(id).await,
            Err(Error::InvalidRequest(_))
        ));
    }
    assert!(server.received_requests().await.unwrap().is_empty());
}
