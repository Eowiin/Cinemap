use backend::cinemas::import_cinemas;
use backend::cli::{Cli, SubCommands};
use backend::db;
use clap::Parser;
use std::io::IsTerminal;
use std::time::Duration;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    // Pas de couleurs ANSI hors terminal (journald sous systemd).
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(std::io::stdout().is_terminal())
        .init();

    let args = Cli::parse();
    let pool = db::establish_connection().await?;

    db::run_migrations(&pool).await?;

    match args.command {
        SubCommands::ImportCinemas => import_cinemas(&pool).await,
        SubCommands::Geocode { all } => {
            let client = backend::client::build_client()?;
            backend::cinemas::geocode::geocode_cinemas(&pool, &client, all).await
        }
        SubCommands::EnrichCnc => {
            let client = backend::client::build_client()?;
            backend::cinemas::cnc::enrich_cinemas(&pool, &client).await
        }
        SubCommands::Scrape {
            cinema,
            date,
            department,
            days,
            nightly,
            interval_ms,
        } => {
            let min_interval = interval_ms
                .map(Duration::from_millis)
                .unwrap_or(backend::showtimes::MIN_INTERVAL);
            backend::showtimes::scrape(
                &pool,
                cinema.as_deref(),
                date.as_deref(),
                &department,
                days,
                nightly,
                min_interval,
            )
            .await
        }
        SubCommands::ImportCards { force } => {
            let client = backend::client::build_client()?;
            backend::cards::import_cards(&pool, &client, force).await
        }
        SubCommands::Tmdb { all } => backend::tmdb::sync(&pool, all).await,
        SubCommands::Backup { dir, keep } => backend::backup::backup(&pool, &dir, keep as usize)
            .await
            .map(|_| ()),
        SubCommands::Stats { days } => backend::stats::report(&pool, days).await,
        SubCommands::Serve { addr, www } => backend::api::serve(pool, &addr, www).await,
    }
}
