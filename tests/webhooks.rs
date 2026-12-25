use std::time::Duration;

use serde_json::json;
use tornado_api::webhook::*;
use tornado_api::{BatchStatus, FailureKind, ProgressStage};

#[test]
fn organization_key_is_checked() {
    assert!(verify_webhook_key("whk_saved_key", Some("whk_saved_key")).is_ok());
    assert!(matches!(
        verify_webhook_key("whk_saved_key", Some("whk_other_key")),
        Err(WebhookError::KeyMismatch)
    ));
    assert!(matches!(
        verify_webhook_key("whk_saved_key", Some("whk_saved_ke")),
        Err(WebhookError::KeyMismatch)
    ));
    assert!(matches!(
        verify_webhook_key("whk_saved_key", Some("")),
        Err(WebhookError::KeyMismatch)
    ));
    assert!(matches!(
        verify_webhook_key("whk_saved_key", None),
        Err(WebhookError::MissingKey)
    ));
    assert!(matches!(
        verify_webhook_key("", Some("")),
        Err(WebhookError::KeyNotConfigured)
    ));

    let error = verify_webhook_key("whk_saved_key", Some("whk_attacker")).unwrap_err();
    let printed = format!("{error} {error:?}");
    assert!(!printed.contains("whk_saved_key") && !printed.contains("whk_attacker"));
}

#[test]
fn organization_event_payload() {
    let body = br#"{"event":"job.completed","delivery_id":"d-1","at":"2026-12-01T10:00:00Z","data":{"job_id":"j-1"}}"#;
    let event = OrganizationEvent::from_slice(body).unwrap();
    assert_eq!(event.event, "job.completed");
    assert_eq!(event.delivery_id, "d-1");
    assert_eq!(event.job_id(), Some("j-1"));
    assert!(OrganizationEvent::from_slice(b"not json").is_err());
}

#[test]
fn signature_header_is_parsed() {
    let header = SignatureHeader::parse(
        "t=1700000000,v1=5257a869e7ecebeda32affa62cdca3fa51cad7e77a0e56ff536d0ce8e108d8bd",
    )
    .unwrap();
    assert_eq!(header.timestamp(), 1_700_000_000);
    assert_eq!(
        header.v1(),
        "5257a869e7ecebeda32affa62cdca3fa51cad7e77a0e56ff536d0ce8e108d8bd"
    );

    let reordered = SignatureHeader::parse(" v1=abcd , t=1700000000 ").unwrap();
    assert_eq!(reordered.timestamp(), 1_700_000_000);
    assert_eq!(reordered.v1(), "abcd");

    for malformed in [
        "",
        "t=1700000000",
        "v1=abcd",
        "t=yesterday,v1=abcd",
        "t=1,v1=xyz",
        "t=1,v1=abc",
        "garbage",
    ] {
        assert!(
            matches!(
                SignatureHeader::parse(malformed),
                Err(WebhookError::MalformedSignature(_))
            ),
            "{malformed:?} should be rejected"
        );
    }
}

#[test]
fn signature_timestamp_window() {
    let header = SignatureHeader::parse("t=1700000000,v1=abcd").unwrap();
    let window = Duration::from_secs(300);
    assert!(header.verify_timestamp_at(1_700_000_000, window).is_ok());
    assert!(header.verify_timestamp_at(1_700_000_300, window).is_ok());
    assert!(header.verify_timestamp_at(1_699_999_700, window).is_ok());
    assert!(matches!(
        header.verify_timestamp_at(1_700_000_301, window),
        Err(WebhookError::TimestampOutsideTolerance)
    ));
    assert!(header.verify_timestamp_at(1_699_999_699, window).is_err());
    // A 2023 timestamp is far outside any reasonable window today.
    assert!(header.verify_timestamp(window).is_err());
}

fn parse(value: serde_json::Value) -> WebhookEvent {
    WebhookEvent::from_slice(value.to_string().as_bytes()).unwrap()
}

#[test]
fn per_job_events_from_the_documentation() {
    let processing = parse(json!({
        "type": "job_processing",
        "job_id": "550e8400-e29b-41d4-a716-446655440000",
        "status": "processing",
        "url": "https://youtube.com/watch?v=x",
        "message": "Job Started by Worker"
    }));
    assert_eq!(processing.event_type(), "job_processing");
    assert_eq!(
        processing.job_id(),
        Some("550e8400-e29b-41d4-a716-446655440000")
    );

    let completed = parse(json!({
        "type": "job_completed",
        "job_id": "j",
        "status": "completed",
        "url": "https://youtube.com/watch?v=x",
        "key": "videos/my-video.mp4",
        "s3_url": null,
        "folder": "my-folder",
        "title": "My Video Title",
        "description": null,
        "release_date": "2026-01-19T06:00:00Z",
        "channel": "My Channel",
        "content_notice": {
            "code": "beginning_unavailable",
            "message": "The file starts at about 1764 s into the video instead of 0 s.",
            "estimated_start_seconds": 1764.0,
            "first_served_segment": 1764
        },
        "subtitle_key": "videos/my-video.en.vtt",
        "subtitle_url": null,
        "clip_files": [{"clip_start": "0", "clip_end": "5", "s3_key": "k", "s3_url": "u", "file_size": 10}]
    }));
    let WebhookEvent::JobCompleted(event) = completed else {
        panic!("expected job_completed")
    };
    assert_eq!(event.key.as_deref(), Some("videos/my-video.mp4"));
    assert_eq!(event.s3_url, None);
    assert_eq!(event.clip_files.unwrap()[0].file_size, Some(10));
    assert_eq!(event.channel.as_deref(), Some("My Channel"));
    let notice = event.content_notice.unwrap();
    assert_eq!(notice.estimated_start_seconds, Some(1764.0));
    assert!(event.extra.is_empty(), "{:?}", event.extra);

    let warning = parse(json!({
        "type": "job_warning",
        "job_id": "j",
        "status": "warning",
        "url": "https://youtube.com/watch?v=x",
        "error": "This is a scheduled live event that has not started yet.",
        "failure_kind": "live_upcoming",
        "failure": {"kind": "live_upcoming", "message": "…", "detected_by": "native", "scheduled_start_unix": 1789028400}
    }));
    let WebhookEvent::JobWarning(event) = warning else {
        panic!("expected job_warning")
    };
    assert_eq!(event.failure_kind, Some(FailureKind::LiveUpcoming));
    assert_eq!(
        event.failure.unwrap().scheduled_start_unix,
        Some(1_789_028_400)
    );

    let failed = parse(json!({
        "type": "job_failed", "job_id": "j", "status": "failed", "url": "u",
        "error": "Video unavailable", "failure_kind": null, "failure": null
    }));
    assert!(matches!(failed, WebhookEvent::JobFailed(ref e) if e.failure_kind.is_none()));

    let skipped = parse(json!({
        "type": "job_skipped", "job_id": "j", "status": "skipped",
        "url": "https://open.spotify.com/episode/329nSfeZ5vRoJooKsZh9kH",
        "reason": "Audio-only Spotify episode (DRM protected) - skipped."
    }));
    assert!(matches!(skipped, WebhookEvent::JobSkipped(ref e) if e.reason.is_some()));

    let batch = parse(json!({
        "type": "batch_completed",
        "batch_id": "b",
        "status": "finished",
        "show_url": "https://open.spotify.com/show/x",
        "folder": "my-podcast-2024",
        "total_episodes": 142,
        "completed_episodes": 140,
        "failed_episodes": 2,
        "skipped_episodes": 0
    }));
    let WebhookEvent::BatchCompleted(event) = &batch else {
        panic!("expected batch_completed")
    };
    assert_eq!(event.status, Some(BatchStatus::Finished));
    assert_eq!(event.failed_episodes, 2);
    assert_eq!(batch.job_id(), None);

    let progress = parse(json!({
        "type": "progress", "job_id": "j", "url": "u", "stage": "mux_complete", "progress_percent": 66
    }));
    let WebhookEvent::Progress(event) = progress else {
        panic!("expected progress")
    };
    assert_eq!(event.stage, Some(ProgressStage::MuxComplete));
    assert_eq!(event.progress_percent, Some(66.0));
}

#[test]
fn unknown_and_invalid_payloads() {
    let unknown = parse(json!({"type": "job_archived", "job_id": "j"}));
    match &unknown {
        WebhookEvent::Unknown {
            event_type,
            payload,
        } => {
            assert_eq!(event_type, "job_archived");
            assert_eq!(payload["job_id"], "j");
        }
        other => panic!("expected Unknown, got {other:?}"),
    }
    assert_eq!(unknown.job_id(), Some("j"));

    assert!(matches!(
        WebhookEvent::from_slice(br#"{"job_id":"j"}"#),
        Err(WebhookError::MissingEventType)
    ));
    assert!(matches!(
        WebhookEvent::from_slice(b"{"),
        Err(WebhookError::InvalidPayload(_))
    ));
    assert!(matches!(
        WebhookEvent::from_slice(br#"{"type":"job_completed"}"#),
        Err(WebhookError::InvalidPayload(_))
    ));
}
