#[path = "../client.rs"]
mod client;

use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};
use client::FrameflowClient;
use serde_json::json;

#[derive(Debug, Parser)]
#[command(
    name = "frameflow",
    version,
    about = "Agent-friendly CLI for the local Frameflow video workbench"
)]
struct Cli {
    /// Frameflow HTTP server URL.
    #[arg(
        long,
        env = "FRAMEFLOW_URL",
        default_value = "http://127.0.0.1:8787",
        global = true
    )]
    server: String,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Check that the local workbench is reachable.
    Health,
    /// List all saved video tasks.
    List,
    /// Read one task by ID.
    Get { id: String },
    /// Import a local video file.
    Import(ImportArgs),
    /// Resolve and import a public Douyin video link.
    Resolve {
        link: String,
        /// Confirm that you own this content or have permission to process it.
        #[arg(long)]
        rights_confirmed: bool,
    },
    /// Analyze the imported video and detect shots.
    Analyze {
        id: String,
        #[arg(long)]
        scene_threshold: Option<f64>,
        #[arg(long)]
        min_shot_seconds: Option<f64>,
    },
    /// Attach one or both exact-ratio JPG/PNG covers to a task.
    Covers {
        id: String,
        #[arg(long)]
        portrait: Option<PathBuf>,
        #[arg(long)]
        landscape: Option<PathBuf>,
    },
    /// Render a video in a target aspect ratio.
    Render { id: String, aspect: Aspect },
    /// Build a local publishing package with a manifest.
    Publish(PublishArgs),
}

#[derive(Debug, Args)]
struct ImportArgs {
    file: PathBuf,
    #[arg(long)]
    title: Option<String>,
    #[arg(long, default_value = "")]
    description: String,
    #[arg(long = "tag")]
    tags: Vec<String>,
    /// Confirm that you own this content or have permission to process it.
    #[arg(long)]
    rights_confirmed: bool,
}

#[derive(Debug, Args)]
struct PublishArgs {
    id: String,
    /// One or more platform codes, such as douyin or bilibili.
    #[arg(long = "platform", required = true)]
    platforms: Vec<String>,
    #[arg(long, default_value = "none")]
    creative_statement: String,
    /// Confirm that you have rights to publish this video on the selected platforms.
    #[arg(long)]
    rights_confirmed: bool,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Aspect {
    Vertical,
    Square,
    Landscape,
}

impl Aspect {
    fn as_str(self) -> &'static str {
        match self {
            Self::Vertical => "vertical",
            Self::Square => "square",
            Self::Landscape => "landscape",
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv().ok();
    let cli = Cli::parse();
    let client = FrameflowClient::new(cli.server)?;
    let result = match cli.command {
        Command::Health => client.get("/api/health").await?,
        Command::List => client.get("/api/tasks").await?,
        Command::Get { id } => client.get(&format!("/api/tasks/{id}")).await?,
        Command::Import(args) => {
            require_rights(args.rights_confirmed)?;
            client
                .import_video(
                    &args.file,
                    args.title.as_deref(),
                    &args.description,
                    &args.tags,
                )
                .await?
        }
        Command::Resolve {
            link,
            rights_confirmed,
        } => {
            require_rights(rights_confirmed)?;
            client
                .post(
                    "/api/resolve",
                    json!({ "link": link, "rights_confirmed": true }),
                )
                .await?
        }
        Command::Analyze {
            id,
            scene_threshold,
            min_shot_seconds,
        } => client
            .post(
                &format!("/api/tasks/{id}/analyze"),
                json!({ "scene_threshold": scene_threshold, "min_shot_seconds":min_shot_seconds }),
            )
            .await?,
        Command::Covers {
            id,
            portrait,
            landscape,
        } => {
            client
                .set_covers(&id, portrait.as_deref(), landscape.as_deref())
                .await?
        }
        Command::Render { id, aspect } => {
            client
                .post(
                    &format!("/api/tasks/{id}/render"),
                    json!({ "aspect": aspect.as_str() }),
                )
                .await?
        }
        Command::Publish(args) => {
            require_rights(args.rights_confirmed)?;
            client
                .post(
                    &format!("/api/tasks/{}/publish", args.id),
                    json!({
                        "platforms": args.platforms,
                        "rights_confirmed": true,
                        "creative_statement": args.creative_statement,
                    }),
                )
                .await?
        }
    };
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}

fn require_rights(confirmed: bool) -> Result<()> {
    if !confirmed {
        bail!("pass --rights-confirmed to confirm the content rights");
    }
    Ok(())
}
