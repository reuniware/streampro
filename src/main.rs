use anyhow::{Context, Result};
use clap::Parser;
use futures::stream::{self, StreamExt};
use indicatif::{ProgressBar, ProgressStyle};
use quick_xml::events::Event;
use quick_xml::Reader;
use reqwest::Client;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::AsyncWriteExt;

#[derive(Parser, Debug)]
#[command(name = "streampro", about = "Download DASH streams")]
struct Args {
    /// URL of the DASH MPD manifest
    #[arg(short, long)]
    mpd: String,

    /// Output file path
    #[arg(short, long, default_value = "output.m4a")]
    output: PathBuf,

    /// Number of concurrent downloads
    #[arg(short = 'j', long, default_value = "10")]
    concurrency: usize,
}

#[derive(Debug)]
struct Segment {
    time: u64,
    duration: u64,
}

#[derive(Debug)]
struct DashManifest {
    base_url: String,
    init_template: String,
    media_template: String,
    representation_id: String,
    segments: Vec<Segment>,
}

/// Resolve a relative URL against a base URL.
fn resolve_url(base: &str, relative: &str) -> String {
    if relative.starts_with("http://") || relative.starts_with("https://") {
        return relative.to_string();
    }
    // Remove filename from base, keep the trailing slash
    let base_dir = match base.rsplit_once('/') {
        Some((dir, _last)) if dir.ends_with("://") => format!("{}/", dir),
        Some((dir, _last)) => format!("{}/", dir),
        None => format!("{}/", base),
    };
    format!("{}{}", base_dir, relative)
}

/// Parse an <S d="..." r="..." /> element and push segments.
fn parse_s_element(e: &quick_xml::events::BytesStart, segments: &mut Vec<Segment>, active: bool) {
    if !active {
        return;
    }
    let mut d: u64 = 0;
    let mut r: u64 = 0;
    for attr in e.attributes().flatten() {
        let key = String::from_utf8_lossy(attr.key.as_ref());
        let value = attr.unescape_value().unwrap_or_default();
        match key.as_ref() {
            "d" => d = value.parse().unwrap_or(0),
            "r" => r = value.parse().unwrap_or(0),
            _ => {}
        }
    }
    let count = r + 1;
    for _ in 0..count {
        let time = segments
            .last()
            .map_or(0, |s: &Segment| s.time + s.duration);
        segments.push(Segment { time, duration: d });
    }
}

/// Extract the "id" attribute from a <Representation> element.
fn parse_rep_id(e: &quick_xml::events::BytesStart) -> String {
    for attr in e.attributes().flatten() {
        let key = String::from_utf8_lossy(attr.key.as_ref());
        let value = attr.unescape_value().unwrap_or_default();
        if key == "id" {
            return value.to_string();
        }
    }
    String::new()
}

fn parse_mpd(xml: &str) -> Result<DashManifest> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut base_url = String::new();
    let mut init_template = String::new();
    let mut media_template = String::new();
    let mut representation_id = String::new();
    let mut segments: Vec<Segment> = Vec::new();

    let mut in_period = false;
    let mut in_base_url = false;
    let mut in_adaptation_set = false;
    let mut in_segment_template = false;
    let mut in_segment_timeline = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                let name_bytes = e.name().as_ref().to_vec();
                let tag_name = String::from_utf8_lossy(&name_bytes);
                match tag_name.as_ref() {
                    "Period" => in_period = true,
                    "BaseURL" => {
                        if in_period {
                            in_base_url = true;
                        }
                    }
                    "AdaptationSet" => in_adaptation_set = true,
                    "SegmentTemplate" => {
                        if in_adaptation_set {
                            in_segment_template = true;
                            for attr in e.attributes().flatten() {
                                let key = String::from_utf8_lossy(attr.key.as_ref());
                                let value = attr.unescape_value().unwrap_or_default();
                                match key.as_ref() {
                                    "initialization" => init_template = value.to_string(),
                                    "media" => media_template = value.to_string(),
                                    _ => {}
                                }
                            }
                        }
                    }
                    "SegmentTimeline" => {
                        if in_segment_template {
                            in_segment_timeline = true;
                        }
                    }
                    // S and Representation can also be self-closing; handled in Empty too
                    "S" => parse_s_element(e, &mut segments, in_segment_timeline),
                    "Representation" => {
                        if in_adaptation_set && representation_id.is_empty() {
                            representation_id = parse_rep_id(e);
                        }
                    }
                    _ => {}
                }
            }
            // Self-closing tags: <S d="..." />, <Representation id="..." />
            Ok(Event::Empty(ref e)) => {
                let name_bytes = e.name().as_ref().to_vec();
                let tag_name = String::from_utf8_lossy(&name_bytes);
                match tag_name.as_ref() {
                    "S" => parse_s_element(e, &mut segments, in_segment_timeline),
                    "Representation" => {
                        if in_adaptation_set && representation_id.is_empty() {
                            representation_id = parse_rep_id(e);
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(ref e)) => {
                if in_base_url {
                    let text = e.unescape().unwrap_or_default();
                    if !text.is_empty() {
                        base_url = text.to_string();
                    }
                }
            }
            Ok(Event::End(ref e)) => {
                let name_bytes = e.name().as_ref().to_vec();
                let tag_name = String::from_utf8_lossy(&name_bytes);
                match tag_name.as_ref() {
                    "Period" => in_period = false,
                    "BaseURL" => in_base_url = false,
                    "AdaptationSet" => in_adaptation_set = false,
                    "SegmentTemplate" => in_segment_template = false,
                    "SegmentTimeline" => in_segment_timeline = false,
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(anyhow::anyhow!("XML parse error: {}", e)),
            _ => {}
        }
    }

    Ok(DashManifest {
        base_url,
        init_template,
        media_template,
        representation_id,
        segments,
    })
}

fn build_segment_url(
    mpd_url: &str,
    base_url: &str,
    template: &str,
    rep_id: &str,
    time: Option<u64>,
) -> String {
    // Resolve base_url against the MPD URL.
    // Unified Streaming often puts the MPD inside the BaseURL directory
    // (e.g. MPD at ...ism/dash/manifest.mpd, BaseURL = "dash/").
    // Detect this and avoid double-resolving the BaseURL.
    let segment_base = if !base_url.is_empty() && !base_url.starts_with("http") {
        let mpd_dir = mpd_url.rsplit_once('/').map(|(d, _)| d).unwrap_or(mpd_url);
        let clean_base = base_url.trim_end_matches('/');
        if mpd_dir.ends_with(&format!("/{}", clean_base)) {
            // MPD is already inside the BaseURL directory;
            // segments live in the same directory as the MPD.
            format!("{}/", mpd_dir)
        } else {
            resolve_url(mpd_url, base_url)
        }
    } else if base_url.is_empty() {
        // No BaseURL: segments are relative to MPD's directory
        let mpd_dir = mpd_url.rsplit_once('/').map(|(d, _)| d).unwrap_or(mpd_url);
        format!("{}/", mpd_dir)
    } else {
        resolve_url(mpd_url, base_url)
    };

    // Apply template substitutions
    let filename = template
        .replace("$RepresentationID$", rep_id)
        .replace(
            "$Time$",
            &time.map_or(String::new(), |t| t.to_string()),
        );

    resolve_url(&segment_base, &filename)
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let client = Client::builder()
        .user_agent("streampro/0.1")
        .timeout(std::time::Duration::from_secs(30))
        .build()?;

    // 1. Download and parse MPD
    println!("📥 Fetching MPD: {}", args.mpd);
    let mpd_xml = client
        .get(&args.mpd)
        .send()
        .await
        .context("Failed to fetch MPD")?
        .text()
        .await
        .context("Failed to read MPD body")?;

    let manifest = parse_mpd(&mpd_xml)?;
    println!(
        "   ✅ {} segments, rep_id=\"{}\"",
        manifest.segments.len(),
        manifest.representation_id
    );

    if !manifest.base_url.is_empty() {
        println!("   📍 BaseURL: \"{}\"", manifest.base_url);
    }

    // 2. Download init segment
    let init_url = build_segment_url(
        &args.mpd,
        &manifest.base_url,
        &manifest.init_template,
        &manifest.representation_id,
        None,
    );
    println!("📥 Init segment: {}", init_url);
    let init_data = client
        .get(&init_url)
        .send()
        .await
        .context("Failed to download init segment")?
        .bytes()
        .await
        .context("Failed to read init segment body")?;
    println!("   ✅ {} bytes", init_data.len());

    // 3. Download all media segments in parallel
    let pb = Arc::new(ProgressBar::new(manifest.segments.len() as u64));
    pb.set_style(
        ProgressStyle::default_bar()
            .template(
                "{spinner:.green} [{elapsed_precise}] [{bar:40.cyan/blue}] \
                 {pos}/{len} ({eta}) {msg}",
            )
            .unwrap()
            .progress_chars("#>-"),
    );

    let client = Arc::new(client);
    let mpd_url = Arc::new(args.mpd.clone());
    let base_url = Arc::new(manifest.base_url.clone());
    let media_template = Arc::new(manifest.media_template.clone());
    let rep_id = Arc::new(manifest.representation_id.clone());

    let total_segments = manifest.segments.len();
    let mut segment_data: Vec<Option<Vec<u8>>> = vec![None; total_segments];

    let downloads = stream::iter(manifest.segments.iter().enumerate().map(|(idx, seg)| {
        let client = client.clone();
        let mpd_url = mpd_url.clone();
        let base_url = base_url.clone();
        let media_template = media_template.clone();
        let rep_id = rep_id.clone();
        let pb = pb.clone();
        async move {
            let url = build_segment_url(
                &mpd_url,
                &base_url,
                &media_template,
                &rep_id,
                Some(seg.time),
            );
            match client.get(&url).send().await {
                Ok(resp) => match resp.bytes().await {
                    Ok(data) => {
                        pb.inc(1);
                        (idx, Ok(data.to_vec()))
                    }
                    Err(e) => {
                        pb.inc(1);
                        pb.println(format!(
                            "⚠️  Segment {} read error: {}",
                            idx, e
                        ));
                        (idx, Err(()))
                    }
                },
                Err(e) => {
                    pb.inc(1);
                    pb.println(format!("⚠️  Segment {} request error: {}", idx, e));
                    (idx, Err(()))
                }
            }
        }
    }))
    .buffer_unordered(args.concurrency);

    let results: Vec<_> = downloads.collect().await;
    for (idx, result) in results {
        if let Ok(data) = result {
            segment_data[idx] = Some(data);
        }
    }

    pb.finish_with_message("Download complete!");

    // 4. Write output file
    println!(
        "💾 Writing output file: {}",
        args.output.display()
    );
    let mut file = tokio::fs::File::create(&args.output)
        .await
        .context("Failed to create output file")?;

    // Write init segment
    file.write_all(&init_data)
        .await
        .context("Failed to write init segment")?;

    // Write media segments in order
    let mut written = 0usize;
    let mut skipped = 0usize;
    for (i, data_opt) in segment_data.iter().enumerate() {
        if let Some(data) = data_opt {
            file.write_all(data)
                .await
                .context(format!("Failed to write segment {}", i))?;
            written += 1;
        } else {
            skipped += 1;
        }
    }

    let total_size = init_data.len()
        + segment_data
            .iter()
            .filter_map(|d| d.as_ref().map(|v| v.len()))
            .sum::<usize>();

    println!(
        "✅ Done! {} / {} segments written ({} skipped), {} MB total",
        written,
        total_segments,
        skipped,
        total_size / 1024 / 1024
    );

    Ok(())
}
