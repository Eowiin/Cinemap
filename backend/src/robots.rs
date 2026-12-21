//! Respect du `robots.txt` des sources qui s'identifient (`client::build_identified_client`).
//!
//! Règles de la RFC 9309 :
//! - le groupe qui nomme notre robot (`brand::SITE_NAME`, sans tenir compte de la casse)
//!   l'emporte sur le groupe `*` ; plusieurs groupes pour le même robot se cumulent ;
//! - la règle la plus longue qui correspond au chemin décide, `Allow` gagne à égalité ;
//! - `*` remplace n'importe quelle suite de caractères, `$` ancre la fin du chemin ;
//! - fichier absent (4xx) : tout est permis ; serveur en erreur ou injoignable : tout est
//!   interdit. Exception prudente : un 429 compte comme une erreur, pas comme une absence.
//!
//! `Crawl-delay` ne fait pas partie de la RFC, mais beaucoup de sites l'utilisent : il est lu
//! pour que la source règle son débit dessus.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use anyhow::bail;
use reqwest::{Client, StatusCode, Url};
use tokio::sync::Mutex;
use tracing::{info, warn};

/// Un `robots.txt` lu reste valable un jour (la RFC demande de ne pas le garder plus de 24 h).
const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
/// Taille lue au plus : la RFC impose d'en lire au moins 500 Kio.
const MAX_SIZE: usize = 500 * 1024;

#[derive(Debug, Clone, PartialEq)]
struct Rule {
    allow: bool,
    pattern: String,
}

/// Règles qui s'appliquent à notre robot sur un site.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Robots {
    rules: Vec<Rule>,
    crawl_delay: Option<Duration>,
}

#[derive(Debug, Default)]
struct Group {
    agents: Vec<String>,
    rules: Vec<Rule>,
    crawl_delay: Option<Duration>,
}

impl Robots {
    pub fn allow_all() -> Self {
        Self::default()
    }

    pub fn disallow_all() -> Self {
        Self {
            rules: vec![Rule {
                allow: false,
                pattern: "/".to_owned(),
            }],
            crawl_delay: None,
        }
    }

    /// Règles du fichier `text` pour le robot `agent` (son nom, sans version).
    pub fn parse(text: &str, agent: &str) -> Self {
        let agent = agent.to_ascii_lowercase();
        let mut groups: Vec<Group> = Vec::new();
        // Des lignes `User-agent` qui se suivent forment l'en-tête d'un même groupe.
        let mut reading_agents = false;

        for line in text.lines() {
            let line = line.split('#').next().unwrap_or_default().trim();
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let key = key.trim().to_ascii_lowercase();
            let value = value.trim();
            match key.as_str() {
                "user-agent" => {
                    if !reading_agents {
                        groups.push(Group::default());
                        reading_agents = true;
                    }
                    // `Cinemap/1.0` désigne le robot `cinemap`.
                    let name = value.split('/').next().unwrap_or_default();
                    if let Some(group) = groups.last_mut() {
                        group.agents.push(name.trim().to_ascii_lowercase());
                    }
                }
                "allow" | "disallow" => {
                    reading_agents = false;
                    // `Disallow:` vide n'interdit rien ; une règle avant tout groupe est ignorée.
                    if let Some(group) = groups.last_mut()
                        && !value.is_empty()
                    {
                        group.rules.push(Rule {
                            allow: key == "allow",
                            pattern: value.to_owned(),
                        });
                    }
                }
                "crawl-delay" => {
                    reading_agents = false;
                    if let Some(group) = groups.last_mut() {
                        group.crawl_delay = value
                            .parse::<f64>()
                            .ok()
                            .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
                            .map(Duration::from_secs_f64);
                    }
                }
                // `Sitemap` et autres : sans effet sur les groupes.
                _ => {}
            }
        }

        let for_agent = |name: &str| -> Vec<&Group> {
            groups
                .iter()
                .filter(|group| group.agents.iter().any(|a| a == name))
                .collect()
        };
        let mut chosen = for_agent(&agent);
        if chosen.is_empty() {
            chosen = for_agent("*");
        }
        Self {
            rules: chosen
                .iter()
                .flat_map(|group| group.rules.iter().cloned())
                .collect(),
            crawl_delay: chosen.iter().filter_map(|group| group.crawl_delay).max(),
        }
    }

    /// `path` : chemin et query de l'URL (`/seances?date=2026-12-21`).
    pub fn is_allowed(&self, path: &str) -> bool {
        if path == "/robots.txt" {
            return true;
        }
        let mut best: Option<&Rule> = None;
        for rule in &self.rules {
            if !matches(&rule.pattern, path) {
                continue;
            }
            let better = match best {
                None => true,
                Some(current) => {
                    rule.pattern.len() > current.pattern.len()
                        || (rule.pattern.len() == current.pattern.len() && rule.allow)
                }
            };
            if better {
                best = Some(rule);
            }
        }
        best.is_none_or(|rule| rule.allow)
    }

    pub fn crawl_delay(&self) -> Option<Duration> {
        self.crawl_delay
    }
}

/// Le motif d'une règle (`*` et `$` final compris) correspond-il au début de `path` ?
fn matches(pattern: &str, path: &str) -> bool {
    let (pattern, anchored) = match pattern.strip_suffix('$') {
        Some(pattern) => (pattern, true),
        None => (pattern, false),
    };
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = path.strip_prefix(first) else {
        return false;
    };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else {
        // Pas de `*` : un préfixe, ou le chemin exact avec `$`.
        return !anchored || rest.is_empty();
    };
    for part in middle {
        match rest.find(part) {
            Some(index) => rest = &rest[index + part.len()..],
            None => return false,
        }
    }
    if anchored {
        rest.ends_with(last)
    } else {
        rest.contains(last)
    }
}

/// Chemin et query d'une URL, tels que les compare `Robots::is_allowed`.
fn path_and_query(url: &Url) -> String {
    match url.query() {
        Some(query) => format!("{}?{query}", url.path()),
        None => url.path().to_owned(),
    }
}

/// `robots.txt` lus pendant un run, par origine (`https://www.exemple.fr`).
pub struct RobotsCache {
    client: Client,
    agent: String,
    // Mutex de tokio, tenu pendant la lecture : deux requêtes simultanées vers un même site
    // ne lisent son robots.txt qu'une fois.
    entries: Mutex<HashMap<String, (Instant, Robots)>>,
}

impl RobotsCache {
    /// `client` : celui de la source, pour lire le fichier avec le même User-Agent.
    pub fn new(client: Client) -> Self {
        Self::with_agent(client, crate::brand::SITE_NAME)
    }

    pub fn with_agent(client: Client, agent: &str) -> Self {
        Self {
            client,
            agent: agent.to_owned(),
            entries: Mutex::new(HashMap::new()),
        }
    }

    /// Règles du site de `url`, lues au plus une fois par jour.
    pub async fn robots_for(&self, url: &Url) -> Robots {
        let origin = url.origin().ascii_serialization();
        let mut entries = self.entries.lock().await;
        if let Some((read_at, robots)) = entries.get(&origin)
            && read_at.elapsed() < MAX_AGE
        {
            return robots.clone();
        }
        let robots = self.fetch(&origin).await;
        entries.insert(origin, (Instant::now(), robots.clone()));
        robots
    }

    /// Erreur si le `robots.txt` du site interdit `url` à notre robot.
    pub async fn ensure_allowed(&self, url: &Url) -> anyhow::Result<()> {
        let path = path_and_query(url);
        if !self.robots_for(url).await.is_allowed(&path) {
            bail!("robots.txt interdit {url} à {}", self.agent);
        }
        Ok(())
    }

    async fn fetch(&self, origin: &str) -> Robots {
        let url = format!("{origin}/robots.txt");
        let response = match self.client.get(&url).send().await {
            Ok(response) => response,
            Err(error) => {
                warn!(%url, %error, "robots.txt injoignable : site traité comme interdit");
                return Robots::disallow_all();
            }
        };
        let status = response.status();
        if status == StatusCode::TOO_MANY_REQUESTS
            || !(status.is_success() || status.is_client_error())
        {
            warn!(%url, %status, "robots.txt en erreur : site traité comme interdit");
            return Robots::disallow_all();
        }
        if status.is_client_error() {
            info!(%url, %status, "Pas de robots.txt : tout est permis");
            return Robots::allow_all();
        }
        match response.bytes().await {
            Ok(body) => {
                let body = &body[..body.len().min(MAX_SIZE)];
                Robots::parse(&String::from_utf8_lossy(body), &self.agent)
            }
            Err(error) => {
                warn!(%url, %error, "robots.txt illisible : site traité comme interdit");
                Robots::disallow_all()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use axum::{Router, http::StatusCode as AxumStatus, routing::get};

    use super::*;

    fn robots(text: &str) -> Robots {
        Robots::parse(text, "Cinemap")
    }

    #[test]
    fn a_named_group_wins_over_the_star_group() {
        let text = "User-agent: *\nDisallow: /\n\nUser-agent: cinemap\nDisallow: /prive/\n";
        let rules = robots(text);
        assert!(rules.is_allowed("/seances"));
        assert!(!rules.is_allowed("/prive/page"));
        // Un autre robot suit le groupe `*`.
        assert!(!Robots::parse(text, "AutreRobot").is_allowed("/seances"));
    }

    #[test]
    fn agent_names_ignore_case_and_version() {
        let rules = robots("User-agent: CINEMAP/2.0\nDisallow: /a\n");
        assert!(!rules.is_allowed("/a"));
    }

    #[test]
    fn consecutive_agent_lines_share_a_group_and_groups_for_one_agent_merge() {
        let text = "User-agent: google\nUser-agent: cinemap\nDisallow: /a\n\n\
                    User-agent: cinemap\nDisallow: /b\n";
        let rules = robots(text);
        assert!(!rules.is_allowed("/a"));
        assert!(!rules.is_allowed("/b"));
        assert!(rules.is_allowed("/c"));
    }

    #[test]
    fn longest_match_wins_and_allow_wins_ties() {
        let rules = robots(
            "User-agent: *\nDisallow: /films\nAllow: /films/affiche\nDisallow: /x\nAllow: /x\n",
        );
        assert!(!rules.is_allowed("/films/archives"));
        assert!(rules.is_allowed("/films/affiche/42"));
        assert!(rules.is_allowed("/x"));
    }

    #[test]
    fn wildcards_and_end_anchor() {
        let rules = robots("User-agent: *\nDisallow: /*.json$\nDisallow: /api/*/prive\n");
        assert!(!rules.is_allowed("/seances.json"));
        assert!(rules.is_allowed("/seances.json?date=1"));
        assert!(!rules.is_allowed("/api/v1/prive/x"));
        assert!(rules.is_allowed("/api/v1/public"));
    }

    #[test]
    fn query_strings_are_matched() {
        let rules = robots("User-agent: *\nDisallow: /*?session=\n");
        assert!(!rules.is_allowed("/page?session=1"));
        assert!(rules.is_allowed("/page?date=1"));
    }

    #[test]
    fn empty_disallow_comments_and_unknown_lines_are_harmless() {
        let rules = robots(
            "# commentaire\nSitemap: https://x/sitemap.xml\nUser-agent: * # tous\nDisallow:\n",
        );
        assert!(rules.is_allowed("/tout"));
        assert_eq!(robots(""), Robots::allow_all());
    }

    #[test]
    fn crawl_delay_is_read_for_the_chosen_group() {
        let rules = robots("User-agent: *\nCrawl-delay: 2.5\nDisallow: /a\n");
        assert_eq!(rules.crawl_delay(), Some(Duration::from_millis(2500)));
        assert_eq!(
            robots("User-agent: *\nCrawl-delay: -1\n").crawl_delay(),
            None
        );
    }

    #[test]
    fn robots_txt_itself_is_always_allowed() {
        assert!(Robots::disallow_all().is_allowed("/robots.txt"));
        assert!(!Robots::disallow_all().is_allowed("/"));
    }

    /// Petit serveur local : `/robots.txt` répond `status` et `body`, et compte les appels.
    async fn serve(status: u16, body: &'static str) -> (Url, Arc<AtomicUsize>) {
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&hits);
        let app = Router::new().route(
            "/robots.txt",
            get(move || {
                counter.fetch_add(1, Ordering::SeqCst);
                async move { (AxumStatus::from_u16(status).unwrap(), body) }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (Url::parse(&format!("http://{addr}/")).unwrap(), hits)
    }

    fn cache() -> RobotsCache {
        RobotsCache::new(crate::client::build_identified_client().unwrap())
    }

    #[tokio::test]
    async fn a_served_file_is_applied_and_read_once() {
        let (base, hits) = serve(200, "User-agent: *\nDisallow: /prive\n").await;
        let cache = cache();
        assert!(
            cache
                .ensure_allowed(&base.join("/seances").unwrap())
                .await
                .is_ok()
        );
        assert!(
            cache
                .ensure_allowed(&base.join("/prive/1").unwrap())
                .await
                .is_err()
        );
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_missing_file_allows_everything() {
        let (base, _) = serve(404, "").await;
        assert_eq!(cache().robots_for(&base).await, Robots::allow_all());
    }

    #[tokio::test]
    async fn a_server_error_or_429_disallows_everything() {
        for status in [500, 503, 429] {
            let (base, _) = serve(status, "").await;
            assert_eq!(cache().robots_for(&base).await, Robots::disallow_all());
        }
    }

    #[tokio::test]
    async fn an_unreachable_site_disallows_everything() {
        // Port fermé : on réserve un port puis on libère l'écoute.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let url = Url::parse(&format!("http://{addr}/")).unwrap();
        assert_eq!(cache().robots_for(&url).await, Robots::disallow_all());
    }
}
