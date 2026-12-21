//! UGC Illimité : une page HTML statique, toutes régions sur une seule page.

use scraper::{ElementRef, Html, Selector};
use tracing::warn;

use super::CardCinema;
use crate::text::get_postal_code;

/// Chaque cinéma est un bloc `div.item--cinema-content` : le nom dans `div.color--white`,
/// l'adresse dans `div.color--blue-grey`, terminée par `75012&nbsp;PARIS`.
pub fn parse_ugc(html: &str) -> anyhow::Result<Vec<CardCinema>> {
    let document = Html::parse_document(html);
    let block = Selector::parse("div.item--cinema-content").expect("Sélecteur CSS invalide");
    let name = Selector::parse("div.color--white").expect("Sélecteur CSS invalide");
    let address = Selector::parse("div.color--blue-grey").expect("Sélecteur CSS invalide");

    let mut cinemas = Vec::new();
    for item in document.select(&block) {
        let Some(name) = item.select(&name).next().map(text_of) else {
            warn!("Bloc UGC sans nom, ignoré");
            continue;
        };
        let address = item
            .select(&address)
            .next()
            .map(text_of)
            .unwrap_or_default();
        let Some(start) = get_postal_code(&address) else {
            warn!(name, address, "Cinéma UGC sans code postal, ignoré");
            continue;
        };
        cinemas.push(CardCinema {
            name,
            postal_code: address[start..start + 5].to_owned(),
            city: address[start + 5..].trim().to_owned(),
            position: None,
        });
    }
    anyhow::ensure!(
        !cinemas.is_empty(),
        "Aucun cinéma dans la page UGC (structure changée ?)"
    );
    Ok(cinemas)
}

/// Texte d'un élément, espaces (dont `&nbsp;` et sauts de ligne) réduits à une seule.
fn text_of(element: ElementRef) -> String {
    element
        .text()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    // Fixture inventée, même structure que la page UGC Illimité.
    const UGC_HTML: &str = include_str!("../../tests/fixtures/ugc-illimite.html");

    fn find<'a>(cinemas: &'a [CardCinema], name: &str) -> &'a CardCinema {
        cinemas
            .iter()
            .find(|c| c.name == name)
            .unwrap_or_else(|| panic!("{name} absent"))
    }

    #[test]
    fn parses_every_cinema_of_the_fixture() {
        let cinemas = parse_ugc(UGC_HTML).unwrap();

        // 5 blocs : un sans nom et un sans code postal sont ignorés.
        assert_eq!(cinemas.len(), 3);

        // Adresse sur deux lignes, `&nbsp;` entre code postal et ville.
        let centre = find(&cinemas, "Ciné Exemple Centre");
        assert_eq!(
            (centre.postal_code.as_str(), centre.city.as_str()),
            ("75001", "PARIS")
        );
        // Entités HTML décodées dans le nom.
        let fictif = find(&cinemas, "L'Écran Fictif");
        assert_eq!(
            (fictif.postal_code.as_str(), fictif.city.as_str()),
            ("87100", "LIMOGES")
        );
        let noisy = find(&cinemas, "Ciné Exemple Noisy");
        // Code CEDEX, sans le mot « CEDEX » : le repli par ville le rattrape.
        assert_eq!(
            (noisy.postal_code.as_str(), noisy.city.as_str()),
            ("93193", "NOISY-LE-GRAND")
        );
    }

    #[test]
    fn a_page_without_cinemas_is_an_error() {
        assert!(parse_ugc("<html><body>Maintenance</body></html>").is_err());
    }
}
