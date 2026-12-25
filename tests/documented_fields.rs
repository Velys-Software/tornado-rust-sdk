//! Every field that the API documents (`documented_fields.json`, copied from its
//! documentation) can be read through a typed field.

use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};
use tornado_api::*;

const JOB: &str = r#"{
    "id": "j", "url": "u", "status": "Completed", "s3_url": "u", "subtitle_url": "u",
    "content_notice": {
        "code": "beginning_unavailable", "message": "m", "estimated_start_seconds": 33037.998,
        "first_served_segment": 16519, "delivered_seconds": 9862.002, "source_duration_seconds": 42900
    },
    "thumbnail_url": "u", "error": "e", "error_type": "warning", "step": "Finished", "title": "t",
    "description": "d", "release_date": "2009-10-25T00:00:00Z", "folder": "f",
    "requested_quality": "best", "actual_quality": "1080p", "batch_id": "b",
    "download_speed_mbps": 45.2, "upload_speed_mbps": 120.5, "extract_duration_ms": 1,
    "download_duration_ms": 1, "mux_duration_ms": 1, "upload_duration_ms": 1,
    "total_duration_ms": 1, "precheck_duration_ms": 1, "io_wait_ms": 1, "cpu_wait_ms": 1,
    "upload_wait_ms": 1, "subtitle_duration_ms": 1, "file_move_ms": 1, "file_size": 1,
    "native_video_codec": "avc1", "native_audio_codec": "mp4a", "download_strategy": "primary",
    "cascade_total_attempts": 1, "download_retries": 1, "upload_retries": 1, "queue_wait_ms": 1,
    "webhook_status": "delivered", "created_at": 1705507200000, "finished_at": 1705507260000,
    "reencoding_notice": "n", "s3_key": "k"
}"#;

/// Fields of `sample` that survive a round trip through `T`. A field that `T`
/// does not model only survives in `extra`, which is left out.
fn typed_fields<T: DeserializeOwned + Serialize>(
    sample: Value,
    extra: impl Fn(&T) -> usize,
) -> Vec<String> {
    let typed: T = serde_json::from_value(sample.clone()).unwrap();
    assert_eq!(extra(&typed), 0, "untyped fields in {sample}");
    let read = serde_json::to_value(&typed).unwrap();
    let mut fields = Vec::new();
    for (name, value) in sample.as_object().unwrap() {
        assert_eq!(&read[name], value, "{name}");
        fields.push(name.clone());
    }
    fields
}

#[test]
fn every_documented_field_is_typed() {
    let job = || serde_json::from_str::<Value>(JOB).unwrap();
    let mut create = typed_fields::<CreateJobResponse>(
        json!({"job_id": "j", "reencoding_notice": "n"}),
        |created| usize::from(!matches!(created, CreateJobResponse::Job(_))),
    );
    create.extend(typed_fields::<CreateJobResponse>(
        json!({
            "batch_id": "b", "total_episodes": 1, "paused": true,
            "episodes": [{"job_id": "j", "url": "u", "title": "t", "description": "d", "release_date": "r"}],
            "episode_jobs": ["j"], "total_videos": 1, "video_jobs": ["j"], "reencoding_notice": "n"
        }),
        |created| usize::from(!matches!(created, CreateJobResponse::Batch(_))),
    ));
    let mut list = typed_fields::<Job>(job(), |job| job.extra.len());
    list.extend(typed_fields::<JobList>(
        json!({"jobs": [], "total": 1, "limit": 1, "offset": 1}),
        |_| 0,
    ));

    let read = [
        ("job", typed_fields::<Job>(job(), |job| job.extra.len())),
        ("job_list", list),
        ("create", create),
        (
            "bulk",
            typed_fields::<BulkJobsResponse>(
                json!({
                    "batch_id": "b", "total_jobs": 1, "job_ids": ["j"], "rejected_jobs": [1],
                    "reencoding_notice": "n"
                }),
                |_| 0,
            ),
        ),
        (
            "retry",
            typed_fields::<RetryJobResponse>(
                json!({"job_id": "k", "original_job_id": "j", "message": "m", "reencoding_notice": "n"}),
                |_| 0,
            ),
        ),
        (
            "batch",
            typed_fields::<Batch>(
                json!({
                    "id": "b", "show_url": "u", "status": "finished", "folder": "f",
                    "total_episodes": 3, "completed_episodes": 1, "failed_episodes": 1,
                    "skipped_episodes": 1, "episode_jobs": ["j"]
                }),
                |_| 0,
            ),
        ),
        (
            "cancel",
            typed_fields::<CancelJobResponse>(
                json!({"message": "m", "job_id": "j", "status": "cancelled"}),
                |_| 0,
            ),
        ),
    ];

    let documented: Value = serde_json::from_str(include_str!("documented_fields.json")).unwrap();
    let documented = documented.as_object().unwrap();
    assert_eq!(documented.len(), read.len() + 1, "one entry is `source`");
    for (response, fields) in read {
        for field in documented[response].as_array().unwrap() {
            let field = field.as_str().unwrap();
            assert!(
                fields.iter().any(|read| read == field),
                "{response}.{field}"
            );
        }
    }
}

#[test]
fn the_content_notice_is_read_with_or_without_its_optional_fields() {
    let mut value: Value = serde_json::from_str(JOB).unwrap();
    let job: Job = serde_json::from_value(value.clone()).unwrap();
    let notice = job.content_notice.unwrap();
    assert_eq!(notice.code.as_deref(), Some("beginning_unavailable"));
    assert_eq!(notice.estimated_start_seconds, Some(33037.998));
    assert_eq!(notice.first_served_segment, Some(16519));
    assert_eq!(notice.delivered_seconds, Some(9862.002));
    assert_eq!(notice.source_duration_seconds, Some(42900));

    let notice = value["content_notice"].as_object_mut().unwrap();
    notice.remove("delivered_seconds");
    notice.remove("source_duration_seconds");
    let job: Job = serde_json::from_value(value).unwrap();
    let notice = job.content_notice.unwrap();
    assert_eq!(notice.message.as_deref(), Some("m"));
    assert_eq!(notice.delivered_seconds, None);
}
