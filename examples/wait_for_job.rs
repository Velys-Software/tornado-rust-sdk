//! Creates a job and waits for its final status.
//!
//! ```bash
//! TORNADO_API_KEY=sk_... cargo run --example wait_for_job -- "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
//! ```

use std::time::Duration;

use tornado_api::{Client, CreateJobRequest, JobStatus, WaitOptions};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let api_key = std::env::var("TORNADO_API_KEY").map_err(|_| "set TORNADO_API_KEY")?;
    let url = std::env::args().nth(1).ok_or("usage: wait_for_job <url>")?;

    let client = Client::new(api_key)?;
    let created = client.create_job(&CreateJobRequest::new(url)).await?;
    let Some(job_id) = created.job_id() else {
        println!("batch created with {} jobs", created.job_ids().len());
        return Ok(());
    };
    println!("job {job_id} created");

    let options = WaitOptions::default().timeout(Duration::from_secs(30 * 60));
    let job = client.wait_for_job(job_id, options).await?;
    match job.status {
        JobStatus::Completed => println!("delivered: {}", job.s3_url.unwrap_or_default()),
        status => println!("{status}: {}", job.error.unwrap_or_default()),
    }
    Ok(())
}
