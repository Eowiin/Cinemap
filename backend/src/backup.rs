//! Sauvegarde de la base (`cinemap backup`), décidée le 2026-12-21 (`docs/PIVOT.md`, PR 2).
//!
//! La base ne se régénère plus entièrement depuis les sources : les ID internes, la
//! correspondance des anciens ID et les corrections manuelles n'existent qu'ici.
//!
//! `VACUUM INTO` écrit une copie cohérente et compacte pendant que l'API et le scrape
//! tournent (en WAL, les lecteurs ne bloquent pas). La copie est relue avant d'être gardée,
//! et la rotation n'a lieu qu'après : une copie ratée ne fait jamais supprimer une bonne.

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, bail, ensure};
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};
use tracing::info;

/// `cinemap-` : préfixe des fichiers de sauvegarde (suit le nom du site).
fn prefix() -> String {
    format!("{}-", crate::brand::SITE_NAME.to_lowercase())
}

fn backup_name(stamp: &str) -> String {
    format!("{}{stamp}.db", prefix())
}

/// Un fichier de sauvegarde à nous : `cinemap-20261221-033000.db`, rien d'autre.
fn is_backup_name(name: &str) -> bool {
    name.strip_prefix(&prefix())
        .and_then(|rest| rest.strip_suffix(".db"))
        .is_some_and(|stamp| {
            stamp.len() == 15
                && stamp.bytes().enumerate().all(|(i, b)| {
                    if i == 8 {
                        b == b'-'
                    } else {
                        b.is_ascii_digit()
                    }
                })
        })
}

/// Copie la base dans `dir`, la vérifie, puis ne garde que les `keep` plus récentes.
pub async fn backup(pool: &SqlitePool, dir: &Path, keep: usize) -> anyhow::Result<PathBuf> {
    ensure!(keep >= 1, "Il faut garder au moins une sauvegarde");
    fs::create_dir_all(dir)
        .with_context(|| format!("Création du dossier de sauvegarde {}", dir.display()))?;

    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let name = backup_name(&stamp);
    let target = dir.join(&name);
    let partial = dir.join(format!(".{name}.partiel"));
    if partial.exists() {
        fs::remove_file(&partial)?;
    }

    // `VACUUM INTO` refuse d'écrire sur un fichier existant (non vide).
    sqlx::query("VACUUM INTO ?")
        .bind(path_text(&partial)?)
        .execute(pool)
        .await
        .with_context(|| format!("Copie de la base vers {}", partial.display()))?;

    if let Err(error) = verify(&partial).await {
        let _ = fs::remove_file(&partial);
        return Err(error.context("Sauvegarde illisible, gardée nulle part"));
    }
    restrict_permissions(&partial)?;
    fs::rename(&partial, &target)?;

    let removed = prune(dir, keep)?;
    let size = fs::metadata(&target)?.len();
    info!(
        fichier = %target.display(),
        taille_mo = size / 1_000_000,
        supprimees = removed.len(),
        "Sauvegarde terminée"
    );
    Ok(target)
}

fn path_text(path: &Path) -> anyhow::Result<&str> {
    path.to_str()
        .with_context(|| format!("Chemin non UTF-8 : {}", path.display()))
}

/// Ouvre la copie en lecture seule : intégrité SQLite, et des migrations présentes (une
/// base vide passerait `integrity_check`).
async fn verify(path: &Path) -> anyhow::Result<()> {
    // `immutable` : ni verrou ni fichier `-wal`/`-shm` à créer à côté de la copie.
    let options = SqliteConnectOptions::new()
        .filename(path)
        .read_only(true)
        .immutable(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .with_context(|| format!("Ouverture de {}", path.display()))?;
    let integrity: String = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_one(&pool)
        .await?;
    if integrity != "ok" {
        bail!("integrity_check : {integrity}");
    }
    let migrations: i64 = sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await
        .context("Table _sqlx_migrations absente de la copie")?;
    ensure!(migrations > 0, "Copie sans migration appliquée");
    pool.close().await;
    Ok(())
}

/// La base contient la mesure d'audience : pas de lecture pour les autres utilisateurs.
#[cfg(unix)]
fn restrict_permissions(path: &Path) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o640))?;
    Ok(())
}

#[cfg(not(unix))]
fn restrict_permissions(_path: &Path) -> anyhow::Result<()> {
    Ok(())
}

/// Supprime les sauvegardes au-delà des `keep` plus récentes (l'horodatage du nom fait
/// l'ordre) et renvoie les fichiers supprimés. Les autres fichiers du dossier ne sont
/// jamais touchés.
fn prune(dir: &Path, keep: usize) -> anyhow::Result<Vec<PathBuf>> {
    let mut backups: Vec<String> = fs::read_dir(dir)?
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| is_backup_name(name))
        .collect();
    backups.sort_unstable_by(|a, b| b.cmp(a));
    let mut removed = Vec::new();
    for name in backups.into_iter().skip(keep) {
        let path = dir.join(name);
        fs::remove_file(&path).with_context(|| format!("Suppression de {}", path.display()))?;
        removed.push(path);
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dossier temporaire propre à chaque test (pas de crate `tempfile` pour si peu).
    fn temp_dir(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "cinemap-backup-{test}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Base sur fichier, en WAL comme en prod (`db::establish_connection`). `VACUUM INTO`
    /// depuis une base `sqlite::memory:` n'écrit aucun fichier.
    async fn pool_with_data(dir: &Path) -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(dir.join("source.db"))
                    .create_if_missing(true)
                    .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal),
            )
            .await
            .unwrap();
        sqlx::migrate!().run(&pool).await.unwrap();
        sqlx::query(
            "INSERT INTO cinemas (id, name, name_search, updated_at) VALUES ('Z1', 'Ciné', 'cine', datetime('now'))",
        )
        .execute(&pool)
        .await
        .unwrap();
        pool
    }

    #[test]
    fn only_our_timestamped_files_are_backups() {
        assert!(is_backup_name(&backup_name("20261221-033000")));
        for other in [
            "cinemap-20261221-033000.db.gz",
            "cinemap-2026122-0330000.db",
            "cinemap-latest.db",
            ".cinemap-20261221-033000.db.partiel",
            "songspot-20261221-033000.db",
            "notes.txt",
        ] {
            assert!(!is_backup_name(other), "{other}");
        }
    }

    #[tokio::test]
    async fn backup_writes_a_readable_copy_with_the_data() {
        let dir = temp_dir("copie");
        let backups = dir.join("sauvegardes");
        let path = backup(&pool_with_data(&dir).await, &backups, 3)
            .await
            .unwrap();

        assert!(is_backup_name(path.file_name().unwrap().to_str().unwrap()));
        let copy = SqlitePoolOptions::new()
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(&path)
                    .read_only(true)
                    .immutable(true),
            )
            .await
            .unwrap();
        let name: String = sqlx::query_scalar("SELECT name FROM cinemas WHERE id = 'Z1'")
            .fetch_one(&copy)
            .await
            .unwrap();
        assert_eq!(name, "Ciné");
        // Aucun fichier partiel ne reste.
        let leftovers = fs::read_dir(&backups)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().ends_with(".partiel"))
            .count();
        assert_eq!(leftovers, 0);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o640
            );
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn prune_keeps_the_newest_and_ignores_other_files() {
        let dir = temp_dir("rotation");
        for stamp in [
            "20261218-033000",
            "20261219-033000",
            "20261220-033000",
            "20261221-033000",
        ] {
            fs::write(dir.join(backup_name(stamp)), b"x").unwrap();
        }
        fs::write(dir.join("notes.txt"), b"x").unwrap();
        fs::write(dir.join("cinemap-20200101-000000.db.gz"), b"x").unwrap();

        let removed = prune(&dir, 2).unwrap();

        let mut left: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(removed.len(), 2);
        assert_eq!(
            left,
            [
                "cinemap-20200101-000000.db.gz",
                "cinemap-20261220-033000.db",
                "cinemap-20261221-033000.db",
                "notes.txt",
            ]
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn keeping_zero_backups_is_refused() {
        let dir = temp_dir("zero");
        assert!(backup(&pool_with_data(&dir).await, &dir, 0).await.is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn an_empty_database_is_not_a_valid_backup() {
        let dir = temp_dir("vide");
        let path = dir.join("vide.db");
        let pool = SqlitePoolOptions::new()
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(&path)
                    .create_if_missing(true),
            )
            .await
            .unwrap();
        sqlx::query("CREATE TABLE t (x)")
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;
        assert!(verify(&path).await.is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
