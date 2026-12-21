use std::time::Duration;

use anyhow::Context;
use bytes::Bytes;
use reqwest::{
    Client, Error, RequestBuilder,
    header::{HeaderMap, HeaderValue, USER_AGENT},
};
use tokio::time::sleep;
use tracing::warn;

/// Pauses entre deux essais pour une erreur passagère : 4 essais au total, ~1 min d'attente au pire.
pub const RETRY_DELAYS: [Duration; 3] = [
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(45),
];

fn build_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();

    headers.insert(
        USER_AGENT,
        HeaderValue::from_static(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
            (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        ),
    );
    headers
}

/// Client qui se présente comme un navigateur. Gardé pour AlloCiné et les sources déjà en
/// place pendant la transition (`docs/PIVOT.md`, décision Q3) ; toute nouvelle source
/// passe par `build_identified_client`.
pub fn build_client() -> Result<Client, Error> {
    Client::builder()
        .default_headers(build_headers())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .retry(reqwest::retry::never())
        .build()
}

/// Variable d'environnement facultative : un moyen de nous joindre (adresse e-mail…),
/// ajouté au User-Agent. Jamais écrit dans le code.
pub const CONTACT_ENV: &str = "SCRAPER_CONTACT";

/// User-Agent honnête : nom et version du robot, page qui explique ce qu'il fait, et le
/// contact s'il est donné. Ex. `Cinemap/0.1.0 (+https://…/a-propos; contact@…)`.
pub fn identified_user_agent(contact: Option<&str>) -> String {
    let mut user_agent = format!(
        "{}/{} (+{}/a-propos",
        crate::brand::SITE_NAME,
        env!("CARGO_PKG_VERSION"),
        crate::brand::SITE_URL
    );
    if let Some(contact) = contact.map(str::trim).filter(|c| !c.is_empty()) {
        user_agent.push_str("; ");
        user_agent.push_str(contact);
    }
    user_agent.push(')');
    user_agent
}

/// Client des sources qui s'identifient (exploitants, sites des salles). À utiliser avec
/// `robots::RobotsCache` avant chaque requête.
pub fn build_identified_client() -> Result<Client, Error> {
    let contact = std::env::var(CONTACT_ENV).ok();
    Client::builder()
        .user_agent(identified_user_agent(contact.as_deref()))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .retry(reqwest::retry::never())
        .build()
}

/// Envoie la requête construite par `request`, avec un nouvel essai après chaque pause de
/// `delays` si l'erreur est passagère. `url` ne sert qu'aux messages.
///
/// `request` est une closure : un `RequestBuilder` est consommé par `send()`, il en faut
/// un neuf à chaque essai. L'appelant y ajoute ses en-têtes ou un délai propre à la source.
pub async fn fetch_with_retries(
    url: &str,
    delays: &[Duration],
    request: impl Fn() -> RequestBuilder,
) -> anyhow::Result<Bytes> {
    fetch_with_retries_and_hooks(url, delays, || async { Ok(()) }, |_| {}, request).await
}

/// Comme `fetch_with_retries`, avec deux crochets appelés à **chaque** essai (retries compris) :
/// `before_attempt` avant l'envoi (attendre le limiteur de débit, refuser si le coupe-circuit
/// est déclenché) et `observe_attempt` après la réponse (compter les 403/429).
pub async fn fetch_with_retries_and_hooks<B, Fut, O>(
    url: &str,
    delays: &[Duration],
    before_attempt: B,
    observe_attempt: O,
    request: impl Fn() -> RequestBuilder,
) -> anyhow::Result<Bytes>
where
    B: Fn() -> Fut,
    Fut: Future<Output = anyhow::Result<()>>,
    O: Fn(&Result<Bytes, reqwest::Error>),
{
    let mut attempt = 0;
    loop {
        before_attempt()
            .await
            .with_context(|| format!("Préparation de la requête {url}"))?;
        let result = fetch_once(request()).await;
        observe_attempt(&result);
        match result {
            Ok(body) => return Ok(body),
            Err(error) => {
                if !is_retryable(&error) || attempt == delays.len() {
                    return Err(error).with_context(|| {
                        format!("Échec de {url} après {} tentative(s)", attempt + 1)
                    });
                }
                let delay = delays[attempt];
                warn!(
                    url,
                    error = %error,
                    next_attempt = attempt + 2,
                    delay_secs = delay.as_secs(),
                    "Erreur réseau passagère, nouvel essai prévu"
                );
                sleep(delay).await;
                attempt += 1;
            }
        }
    }
}

pub fn is_retryable(error: &reqwest::Error) -> bool {
    if let Some(status) = error.status() {
        // 429 : « trop de requêtes », passager par nature. 403 et autres 4xx : non.
        return status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS;
    }

    if error.is_timeout() || error.is_connect() {
        return true;
    }

    // Une coupure peut être enveloppée dans une erreur de requête ou de
    // décodage. Seule sa cause d'E/S justifie alors un nouvel essai.
    let mut cause = std::error::Error::source(error);
    while let Some(source) = cause {
        if let Some(io_error) = source.downcast_ref::<std::io::Error>() {
            use std::io::ErrorKind;
            return matches!(
                io_error.kind(),
                ErrorKind::ConnectionReset
                    | ErrorKind::ConnectionAborted
                    | ErrorKind::BrokenPipe
                    | ErrorKind::UnexpectedEof
                    | ErrorKind::TimedOut
            );
        }
        cause = source.source();
    }
    false
}

pub async fn fetch_once(request: RequestBuilder) -> Result<Bytes, reqwest::Error> {
    request.send().await?.error_for_status()?.bytes().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identified_user_agent_names_the_robot_and_its_page() {
        let user_agent = identified_user_agent(None);
        assert_eq!(
            user_agent,
            format!(
                "{}/{} (+{}/a-propos)",
                crate::brand::SITE_NAME,
                env!("CARGO_PKG_VERSION"),
                crate::brand::SITE_URL
            )
        );
        assert!(!user_agent.contains("Mozilla"));
    }

    #[test]
    fn identified_user_agent_adds_the_contact_when_given() {
        assert!(
            identified_user_agent(Some(" robot@example.org ")).ends_with("; robot@example.org)")
        );
        assert_eq!(
            identified_user_agent(Some("  ")),
            identified_user_agent(None)
        );
    }

    #[test]
    fn identified_user_agent_is_a_valid_header() {
        assert!(HeaderValue::from_str(&identified_user_agent(Some("robot@example.org"))).is_ok());
    }
}
