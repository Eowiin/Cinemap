# Sources de données

Tout ce qu'on sait des sources, vérifié le 2026-09-25. À relire avant d'écrire les scrapers.

## 1. AlloCiné — liste des cinémas (référentiel)

Page HTML par département, paginée :

```
GET https://www.allocine.fr/salle/cinema/{allocine_path}/
GET https://www.allocine.fr/salle/cinema/{allocine_path}/?page=2
```

- Les chemins des pages AlloCiné sont dans [`data/departements.csv`](data/departements.csv) (colonnes `code_insee,nom,allocine_path`) : `departement-…` pour les départements, `ville-115755` pour Paris. Mayotte n'a pas de code connu. AlloCiné référence pourtant au moins une salle à Mayotte (`W9762`, Salle de Chirongui, vu le 2026-09-30) : à rattacher plus tard, par exemple en ajoutant son ID à la main.
- ~~Paris n'a pas de page propre : on utilise `83093`~~ **Corrigé le 2026-10-03** : la page `departement-83093` est bien une page agrégée Île-de-France (15 pages × 50), mais elle ne contient qu'**une dizaine de cinémas parisiens** (page 1 seulement, les grands multiplexes) ; le premier import complet n'a trouvé que 10 cinémas dans le 75. Paris a une page **ville** : `https://www.allocine.fr/salle/cinema/ville-115755/` (« Cinéma à Paris (75000) »), **20 cinémas par page**, 6 pages (5 × 20 + 7 = 107 le 2026-10-03), même structure HTML (`data-theater`, `<address>`), pagination `?page=N`. → Pour Paris, utiliser `ville-115755` à la place de 83093.
- **Lyon et Marseille (2026-10-06)** : même problème, en moins grave. La page département n'a pas tous les cinémas de la ville : Lyon `ville-113315` (17 cinémas, 7 absents de `departement-83196`), Marseille `ville-87914` (16, 6 absents de `departement-83188`). Ici, il faut **les deux** pages (le reste du département n'est que sur la page département) → deux lignes avec le même `code_insee` dans le CSV. Les autres pages ville testées (Aix, Arles, La Ciotat, Martigues, Salon, Vitrolles, Vaulx-en-Velin, Villefranche) n'apportent rien : seules les villes à arrondissements semblent concernées. Les liens `ville-…` se trouvent sur la page 1 du département.
- Comparaison réelle le 2026-10-03 après correction : **3 121 IDs uniques** avec ou sans `83093`, **265 doublons avec contre 0 sans**. L’agrégat n’apporte aucun cinéma supplémentaire ; il est retiré du CSV. Paris ville fournit 107 entrées, dont 105 géocodées dans le 75 (deux anomalies détaillées dans `SUIVI.md`).
- Les pages répondent `301` sans `/` final (`departement-83093?page=2` → `departement-83093/?page=2`) ; reqwest suit la redirection, mais autant écrire directement l'URL avec `/`.
- Le nombre de pages se lit dans les liens `?page=N` de la pagination.

Dans le HTML, chaque cinéma a :

- un attribut `data-theater` contenant du JSON : `{"id":"C0159","name":"UGC Ciné Cité Les Halles"}` (entités HTML à décoder, `é` à désérialiser) ;
- une balise `<address class="address …">7 Place de la Rotonde 75001 Paris</address>` dans la même carte (`.theater-card`).

L'ID (`C0159`, `W7520`, `B0045`…) est l'identifiant utilisé partout ensuite → **c'est notre clé primaire cinéma**.

## 2. API Adresse (géocodage) — gratuite, sans clé

- Unitaire : `GET https://api-adresse.data.gouv.fr/search/?q=7+Place+de+la+Rotonde+75001+Paris&limit=1`
- En masse (recommandé, une seule requête pour ~2 000 adresses) : `POST https://api-adresse.data.gouv.fr/search/csv/` en multipart avec un CSV (`data=@fichier.csv`, `columns=adresse`). Réponse = le CSV enrichi de `latitude`, `longitude`, `result_score`, `result_citycode` (code INSEE), `result_postcode`, `result_city`.
- Vérifié le 2026-10-02 : l'ancien domaine répond encore, mais le service officiel est la Géoplateforme IGN : `https://data.geopf.fr/geocodage/search` et `…/geocodage/search/csv` (mêmes paramètres, même CSV : `latitude`, `longitude`, `result_score`, `result_postcode`, `result_city`, `result_citycode`, `result_status`…).
- Garder `result_score` : sous ~0.5, le résultat est douteux → le logger.
- `result_citycode` donne le code INSEE commune → sert à croiser avec le CNC et à déduire le département.

## 3. CNC — établissements actifs (enrichissement)

- XLSX : `https://www.data.gouv.fr/api/1/datasets/r/cdb918e7-7f1a-44fc-bf6f-c59d1614ed6d`
- Une feuille par année (`2025`, `2024`, …) → prendre la plus récente. En-têtes en **ligne 5**, données à partir de la ligne 6, ~2 060 lignes.
- Colonnes : `NAutoC` (n° d'autorisation), `NomEtab` (MAJUSCULES, parfois avec espaces parasites), `Ecrans`, `fauteuils`, `DEPCOM` (code INSEE commune), `COMMUNE`, `genre` (`FIXE` / itinérant…), `AE` (`OUI`/`NON`), `3D`.
- Pas de GPS, pas d'adresse. Sert uniquement à ajouter `screens`, `seats`, `art_et_essai`.
- Croisement : même `DEPCOM` que le `result_citycode` du géocodage **puis** similarité de nom. Un échec de croisement n'est pas grave (le cinéma perd juste ses infos CNC).
- Paris : `DEPCOM` est par arrondissement (`75101`…`75120`), comme l'API Adresse → bon match.
- **Lyon et Marseille** : au contraire, `DEPCOM` est la commune entière (`69123`, `13055`), alors que l'API Adresse renvoie l'arrondissement (`69381`…, `13201`…) → ramener ces arrondissements à la commune avant de comparer (vérifié le 2026-10-05).

## 4. AlloCiné — séances (API interne non officielle)

```
GET https://www.allocine.fr/_/showtimes/theater-{id}/d-{YYYY-MM-DD}/
GET https://www.allocine.fr/_/showtimes/theater-{id}/d-{YYYY-MM-DD}/p-{page}/
```

Headers utilisés : `User-Agent` navigateur, `Accept: application/json`, `Referer: https://www.allocine.fr/`.

### ⚠️ Pagination

La réponse est **paginée par film** : 15 films par page.
```json
"pagination": {"page": 1, "totalPages": 3, "itemsPerPage": 15, "totalItems": 32}
```
L'ancien scraper ne lisait que la page 1 → il manquait plus de la moitié des films des gros cinémas.

### Structure

```text
{
  error: bool, message, pagination, facets, …
  results: [
    {
      movie: {
        internalId: 1000032855,           // ID film AlloCiné → notre clé primaire film
        title, originalTitle,
        runtime: "1h 52min",             // parfois "0h 00min" = inconnu
        genres: [{translate: "Epouvante-horreur", tag: "HORROR"}],
        synopsis (texte), synopsisFull (HTML),
        poster: {url},
        credits: [{person: {firstName, lastName}, position: {name: "DIRECTOR"}}],
        cast: {edges: [{node: {actor: {firstName, lastName}, role}}]},
        releases: [{releaseDate: {date: "2026-09-30"}, certificate: {label: "Interdit - 16 ans"}}],
        countries: [{localizedName}],
        data: {productionYear},
        stats: {userRating, pressReview, …},
        languages
      },
      showtimes: {
        // clés : original, original_st, original_sme, multiple, multiple_st, multiple_sme, local, dubbed, …
        "<clé>": [
          {
            internalId,                  // ID séance
            startsAt: "2026-09-25T20:00:00",  // heure locale Paris, SANS fuseau
            diffusionVersion: "ORIGINAL" | "DUBBED" | "LOCAL" | …,
            experience: null | [...],    // IMAX, 4DX, ScreenX, Dolby…
            projection: ["DIGITAL"] | ["3D"],
            tags: ["Localization.Version.French", …],
            data: {ticketing: [{urls: ["https://…"]}]}   // lien de réservation !
          }
        ]
      }
    }
  ]
}
```

Les clés `*_st` indiquent des sous-titres (VOST). À vérifier empiriquement sur plusieurs cinémas avant de figer le mapping vers `VO` / `VOST` / `VF`.

### Mapping de version vérifié sur les fixtures (2026-10-06)

| Groupe | `diffusionVersion` | Tags `Localization.*` | Langues du film | Version retenue |
|---|---|---|---|---|
| `multiple` | `DUBBED` | `Version.French` | `FRENCH` | `VF` (pour un film français, `DUBBED` seul ne signifie pas doublage) |
| `multiple` | `DUBBED` | `Version.French` + `Subtitle.French` | `FRENCH` | `VF` (sous-titres français liés à l'accessibilité) |
| `original` | `ORIGINAL` | `Version.Original` + `Subtitle.French` | `ENGLISH`, `JAPANESE`… | `VOST` |
| `original` | `ORIGINAL` | `Version.Original` | `ENGLISH`… | `VO` (= sous-titrage non précisé par AlloCiné, pas « sans sous-titres » ; voir `API.md`) |
| `original` | `ORIGINAL` | `Version.Original` | `FRENCH` | `VF` (film français en version originale) |
| `original` | `ORIGINAL` | `Version.Original` | `CANTONESE`, `FRENCH` | `VO` selon la règle actuelle : seule la première langue est prise en compte |
| `multiple_sme` | `LOCAL` | `Language.French` (+ `Accessibility.Subtitled`) | `FRENCH` | `VF` (vu sur P0095 le 2026-10-08 : film français avec sous-titres SME) |
| `original_st` | `ORIGINAL` | `Version.Original` + `Accessibility.Subtitled` (pas de `Subtitle.French`) | `TURKISH` | `VOST` (vu sur P0095 le 2026-10-08) |
| `multiple` | `DUBBED` | aucun tag `Localization.*` | `NORWEGIAN` | `VF` (repli sur `diffusionVersion`, vu sur C0014 le 2026-10-08) |

Pièges de format vus sur `scrape --department 75` (2026-10-08) :

- **Listes à `null`** : `"languages": null` (C0020, C0065, C0119…). `#[serde(default)]` ne couvre que le champ absent ; les listes et sous-objets passent par `null_as_default`, qui accepte aussi `null`.
- **`error: true` sans séance** : deux messages, aucun n'est une vraie erreur.
  - `next.showtime.on` : rien ce jour-là, `nextDate` donne la prochaine séance ;
  - `no.showtime.error` : aucune séance programmée du tout (`nextDate: null`, C0030, C0056, C0059, C0127).
- **`"movie": null`** dans `results` (La Géode, C0189 ; C2954) : séance sans film rattaché (documentaire IMAX absent de la base AlloCiné ?). Sans film, pas de `movie_id` : l'entrée est écartée à la désérialisation (`results_with_movie`). À la Géode, 2 séances sur 8.
- **Séances d'après minuit en double** : une séance à 00h15 le 10 est renvoyée en fin de programme du 9 **et** en début de programme du 10, avec le même `internalId` (G02BG, W7502 → contrainte UNIQUE). Règle : en écrivant le jour J, on saute les séances dont `starts_at` < `J T05:00:00` ; elles restent au jour ciné J-1 (`API.md`, « jour ciné »).
- **Fournisseur de billetterie** : le lien du cinéma n'est pas toujours `provider: "default"` (Pathé : `"en"`, lien `s.pathe.fr`). Règle : premier lien `DESKTOP` dont le fournisseur n'est pas `relay`, sinon `relay`.

Les formats persistés sont limités à `3D`, `IMAX`, `4DX`, `ScreenX`, `Dolby Cinema` et `Dolby Atmos`. Les valeurs `DIGITAL`, `ANALOG` et `DOLBY_71` observées dans les fixtures ne sont pas des formats retenus.

### Accessibilité observée

Tags relevés : `Showtime.Accessibility.Accessible` et `Theater.Service.DisabledAccess`. Certaines URLs relay contiennent également `SME`. Ces informations sont notées pour référence et ne sont pas enregistrées en base pour l'instant.

### Bonnes pratiques

- Débit global limité (~3 req/s), quelques requêtes concurrentes max, retry avec backoff exponentiel.
- Coupe-circuit si trop de 403/429 d'affilée (on s'est peut-être fait bloquer).
- Une séance absente de la nouvelle réponse = annulée → remplacer toutes les séances d'un couple (cinéma, date) dans une transaction.

## 5. TMDB — enrichissement des films (optionnel)

AlloCiné fournit déjà titre, synopsis, casting, genres, durée, affiche et note des spectateurs. TMDB n'apporte que trois champs, tous sur la fiche film (`MoviePage.svelte`) : **l'image de fond** (`backdrop_url`), **le lien de bande-annonce** (`trailer_url`, YouTube) et **la note TMDB sur 10** (`rating`). Sans TMDB, la fiche s'affiche sans image de fond ni bouton bande-annonce ; rien d'autre ne change (carte, séances, programme, pages HTML).

- Gratuit pour usage non commercial, clé via un compte TMDB. Attribution obligatoire (logo + « This product uses the TMDB API but is not endorsed or certified by TMDB »).
- **Licence et argent** ([conditions](https://www.themoviedb.org/api-terms-of-use), relues le 2026-10-17) : la clé gratuite exclut tout usage commercial, dont faire payer l'application ou utiliser TMDB pour « générer des revenus » (pub, affiliation). La FAQ juge un projet commercial si son « objectif principal » est d'en tirer un revenu : des dons qui couvrent le serveur restent défendables, mais TMDB tranche seul. Licence commerciale sur devis (formulaire [API for Business](https://www.themoviedb.org/api-for-business), ou sales@themoviedb.org, objet « Commercial API Use ») ; des sources tierces citent 149 $/mois sous 1 M$ de chiffre d'affaires, non vérifié.
- **En attente, pas urgent** : écrire à TMDB pour confirmer qu'un bouton de dons est compatible avec la clé gratuite, avant de l'ajouter. Si la réponse est non, ou en cas de monétisation, la sortie la plus simple est de retirer TMDB (trois champs, voir plus haut).
- **Gardé (décidé le 2026-10-18)**, faute d'alternative de qualité pour l'image de fond et la bande-annonce. Alternatives étudiées : Letterboxd (API sur demande, projets personnels refusés, scraping interdit) ; Wikidata (CC0, ID AlloCiné connu, mais bande-annonce pour 150 des 803 films de 2026 et presque aucune image) ; API YouTube (environ 100 recherches par jour, risque de fausse bande-annonce) ; affiche AlloCiné floutée en fond (maquettes jugées moins bonnes que l'image TMDB). Piste restée ouverte : la note presse AlloCiné (`stats.pressReview.score`, sur 5, déjà dans la réponse des séances, non enregistrée).
- Cache limité à 6 mois par les conditions : le resync hebdomadaire des films à l'affiche le respecte, mais les films sortis de l'affiche gardent leurs champs TMDB indéfiniment (à purger si la licence l'exige un jour).
- Limite ~50 req/s, pas de quota journalier.
- `GET https://api.themoviedb.org/3/search/movie?query=…&year=…&language=fr-FR`, puis `GET /3/movie/{id}?append_to_response=videos,credits&language=fr-FR`.
- Croisement AlloCiné → TMDB par `originalTitle` + `productionYear` (fallback `title`).

## 6. SCARE — séances des cinémas indépendants (écarté pour l'instant)

[Programmation des cinémas indépendants](https://www.data.gouv.fr/datasets/programmation-des-cinemas-independants/informations), publié par le Syndicat des Cinémas d'Art, de Répertoire et d'Essai à partir des caisses des cinémas.

- **Licence Ouverte 2.0** : réutilisation libre, **commerciale comprise**, en citant la source. C'est la seule source de séances légalement réutilisable trouvée (AlloCiné interdit l'extraction et l'usage commercial, CGU art. 7.5 et 8.1 ; International Showtimes coûte 149 €/mois et plus).
- Mesuré le 2026-10-17 : **177 cinémas**, environ 21 600 séances, mise à jour quotidienne. Peu en Île-de-France : 8 à Paris, 9 en Seine-Saint-Denis, 9 dans le Val-de-Marne, 6 dans les Hauts-de-Seine. Ni UGC, ni Pathé, ni MK2.
- API Data Fair, sans clé : `https://datacinesindes.fr/data-fair/api/v1/datasets/lyxgxtgaz5zfv0zu0fa11xq8/lines?size=…` (pagination par `next`). Champs par séance : `showstart`, `showend`, `filmversion` (`VERSION_ORIGINAL`…), `filmaudio`, `auditoriumnumber`, `showurl` (**lien de réservation direct**), film (`filmtitle`, `filmdirector`, `filmcast`, `filmgenre`, `filmduration` en secondes, `filmstoryline`, `filmposter`, `filmtrailer`) et cinéma (`cineid`, `cinenom`, `cineadresse`, `cinecp`, `cineville`, `_geopoint`).
- **Relu le 2026-12-21** (étude du pivot, section 7) : la fiche data.gouv.fr dit « une centaine de cinémas », mise à jour quotidienne (dernière le 2026-12-21). La seule ressource n'est pas un fichier : son lien (`/api/1/datasets/r/9b092594-…`) redirige (302) vers une page HTML de datacinesindes.fr. Les données ne s'obtiennent donc que par l'API Data Fair de datacinesindes.fr, dont le `robots.txt` est `Disallow: /` pour tous les agents. La licence autorise la réutilisation, le `robots.txt` refuse la collecte automatique : écrire au SCARE avant tout code (section 7.4).
- **Pourquoi écarté** : trop petit pour remplacer AlloCiné (environ 6 % des 3 000 cinémas). À reprendre seulement si Cinemap doit se passer d'AlloCiné ou devenir payant : il couvrirait alors ces salles sans AlloCiné ni TMDB (affiche, synopsis et bande-annonce compris), au prix d'un rapprochement de ses cinémas et films avec ceux de la base.


## 7. Sources de séances sans AlloCiné (étude du pivot, 2026-12-21)

Étape 2 de [`PIVOT.md`](PIVOT.md) : comment chaque circuit publie ses séances, avant tout code. Toutes les requêtes de cette étude ont été faites avec un User-Agent honnête (`compatible; source-study; +URL de la page « à propos »`), depuis une connexion résidentielle, le 2026-12-21. Aucun point d'accès interdit par un `robots.txt` n'a été appelé. Aucun avis juridique ici.

### 7.1 Ce qui pèse à Paris

Base locale rafraîchie le 2026-12-21 (`import-cinemas`, puis `scrape --department 75 --days 7`) : 107 cinémas dans le 75, 8 824 séances du 21 au 27 décembre, regroupés par le nom :

| Enseigne | Cinémas (avec séances) | Séances | Part |
|---|---|---|---|
| UGC | 11 (11) | 3 025 | 34 % |
| mk2 | 13 (11) | 1 404 | 16 % |
| Pathé-Gaumont | 11 (11) | 1 158 | 13 % |
| CGR (Paris Lilas) | 1 (1) | 238 | 3 % |
| Autres (indépendants, Grand Rex, Max Linder…) | 71 (44) | 2 999 | 34 % |

UGC, mk2 et Pathé font donc 63 % des séances parisiennes de la semaine. Aucun cinéma Kinepolis, Mégarama ou Cinéville dans le 75. Sur l'ancienne base (2026-10-23, 8 331 séances), les mêmes trois enseignes faisaient 70 % : la part varie avec les semaines.

### 7.2 Par circuit

**Pathé-Gaumont** (pathe.fr)
- `robots.txt` (daté du 2025-12-10) : n'interdit pas `/api/`. Interdit `*/reserver/*`, `*/film/*` (anciennes URL), `*/l/*`, `*/filters/*`.
- Chargement : API JSON interne, visible dans la page d'accueil (`/api/shows`, `/api/zone/idf`, `/api/versions`, `/api/tags`…). `cards/` utilise déjà `/api/cinemas`.
- Client honnête : **refusé**. `/api/cinemas` et la page d'un cinéma répondent 403 (`Error from IP …`), en IPv4 comme en IPv6. La page d'accueil répond 200. Le pare-feu filtre donc sur le User-Agent ou le comportement, pas sur l'IP seule.
- CGU (PDF « Avril 2023 », `media.pathe.fr/files/conditions/CGU.pdf`) : art. 4.1, le contenu, « y compris les logiciels, bases de données », est la propriété exclusive de Pathé ; reproduction interdite « sauf aux fins exclusives d'information pour un usage personnel et privé » ; « L'inclusion du Contenu du Site dans un site Web tierce […] sans autorisation préalable de Pathé Cinémas est interdite ». Art. 4.3 : toute réutilisation d'un élément du site soumise à autorisation écrite. Art. 4.4 : opposition à la fouille de textes et de données (IA générative, `TDM-RESERVATION: 1`). Art. 5 : interdit d'« Utiliser le Site à des fins commerciales ».
- Champs : à vérifier (l'API refuse le client honnête). Les cinémas Pathé ont des formats premium (IMAX, 4DX, ScreenX, Dolby Cinema).
- Bilan : la source la plus fermée. Seule voie : un accord écrit (« Site pro », pro.pathe.fr, contact à trouver).

**UGC** (ugc.fr)
- `robots.txt` : `Disallow: /dynamique/` et `Disallow: /AjaxAction!`.
- Chargement : la page `cinema.html?id={n}` (200 pour un client honnête) charge les séances en HTML par `showingsCinemaAjaxAction!getShowingsForCinemaPage.action`. Le préfixe interdit est `/AjaxAction!` ; au sens strict de la RFC 9309, `/showingsCinemaAjaxAction!…` ne commence pas par lui. L'intention du site est pourtant claire : à vérifier, et à traiter comme interdit. Non appelé.
- Mentions légales : opposition à la fouille de textes et de données (mêmes termes que Pathé, `TDM-RESERVATION: 1`) ; aucune utilisation des contenus « sans l'autorisation préalable et écrite des sociétés du Groupe UGC ». CGU du compte (mises à jour le 07/10/2026) : art. 3.3, pas d'usage « dans un but commercial ». Pas de CGU générale du site trouvée. Pas de clause sur le droit des bases de données.
- Champs : à vérifier (fragments HTML non appelés).
- Bilan : techniquement ouvert, juridiquement fermé sans accord.

**mk2** (mk2.com)
- `robots.txt` : tout permis sauf compte, panier, `/redirect`, `/debug`, `/_next/static`.
- Chargement : Next.js. La page d'une salle (`/salle/mk2-bibliotheque`, 200 pour un client honnête) contient, dans le flux React du serveur, des objets séance Vista : `sessionId`, `cinemaId` (`0004`), `showTime` (UTC, `2027-01-21T19:00:00.000Z`), `filmId` (`HO00007176`), `screenName`, `seatsAvailable`, `isSoldOut`, `attributes` (`STFR` = sous-titré français, `VF`, `VO`, `2D`). Mais seulement la prochaine séance de chaque événement : le programme du jour est chargé ensuite, par un point d'accès à vérifier (caisse Vista, `srv-web-vista.mk2.com`).
- CGU (mises à jour le 13 septembre 2022) : art. 3.1, respect des « droits sui generis des producteurs de bases de données » ; ne pas utiliser le site « à des fins de commerce ». Art. 5 : interdiction de reproduire tout ou partie du site, sous réserve de l'art. L.342-3 CPI.
- Bilan : données riches (version, salle, places restantes), mais la seule CGU qui vise expressément le droit sui generis. Accord écrit nécessaire.

**CGR** (cgrcinemas.fr, 73 cinémas dans le sitemap)
- `robots.txt` : `Disallow: /theaters/`. Les pages `/horaire-film/{id}/` sont permises.
- Site fait et hébergé par **The Boxoffice Company / Webedia** (nommés dans les CGU), le groupe d'AlloCiné. Les ID de cinéma sont ceux d'AlloCiné (`b0261-cgr-epinay-sur-seine`, `B0261` dans les données de page), les ID de film aussi (`1000054922`), et les images viennent du CDN d'AlloCiné (`acsta.net`).
- Chargement : site Gatsby. Les données de page (`page-data.json`) donnent le cinéma mais pas les séances, chargées dans le navigateur. Point d'accès à vérifier (`app.boxoffice.com` est cité dans le code). Billetterie Cotecine (`achat.cgrcinemas.fr`).
- CGU (sans date) : contenu « propriété de CGR CINEMAS et de ses partenaires », « Toute reproduction totale ou partielle […] est strictement interdite ». Pas de clause sur l'extraction ni sur les bases de données.
- Bilan : **ce n'est pas une sortie d'AlloCiné**. Les données viennent de la même base Webedia. Utile seulement par accord avec CGR, qui reste le producteur de ses programmes.

**Kinepolis** (kinepolis.fr)
- `robots.txt`, page d'accueil et CGU : **403** « Suspicious Activity Detected » pour un client honnête, dès la première requête. Rien d'autre vérifié.
- Bilan : à vérifier depuis un navigateur. Pas de salle à Paris.

**Mégarama** (megarama.fr)
- `robots.txt` : `Allow: /`, avec une liste de robots d'IA interdits (GPTBot, ClaudeBot, CCBot…).
- Site fait par **Monnaie Services** (TicketingCiné, `meta author`). La page d'accueil, rendue côté serveur, donne les films de la semaine avec réalisateur, acteurs, synopsis et des liens vers AlloCiné (`cfilm=269068`), TMDB et IMDb. Ces ID aideraient au rapprochement des films. Les séances sont chargées en JavaScript depuis `ws.ticketingcine.com`, point d'accès à vérifier.
- CGU : page non lue (site en JavaScript, `?hash=legal`). À vérifier.

**Cinéville** (cineville.fr, 22 cinémas actifs, Ouest surtout)
- `robots.txt` : absent (404). Rien n'est interdit.
- Chargement : Next.js, **tout le programme rendu côté serveur** dans `__NEXT_DATA__` de `/programmes/{cinema}` (486 Ko pour Bruz). Par film : `visa` (**visa d'exploitation du CNC**), titre, réalisateurs, année, durée, genre, nationalité, synopsis, affiche, `video_id` YouTube. Par séance : `id_seance`, date, `heure`, `salle`, `version` (`VF`, `VO`), `vfstrfr`, `relief` (`2D`/`3D`), `audio_description`, attributs (`SME`…). Liste des cinémas avec adresse et coordonnées GPS dans la même page. Lien de réservation : à vérifier. Billetterie Cotecine (`titre_cotecine`).
- CGU : non trouvées (la page d'accueil lue ne montre ni pied de page ni mentions). À vérifier.
- Bilan : la source la plus simple techniquement, et le visa est une clé de rapprochement exacte. Aucun impact à Paris.

### 7.3 Modèles de sites en marque blanche

Un même éditeur fait les sites de dizaines de cinémas. Une source par éditeur couvre donc beaucoup d'indépendants.

| Éditeur | Vu chez | Remarque |
|---|---|---|
| The Boxoffice Company (Webedia) | CGR | Même base qu'AlloCiné (ID AlloCiné partout). Pas une sortie. Site `boxofficecompany.com` injoignable le 2026-12-21. |
| Monnaie Services / TicketingCiné | Mégarama | Séances par `ws.ticketingcine.com` (à vérifier). Fiches avec ID AlloCiné, TMDB, IMDb. |
| Cotecine (redirige vers cinegroup.fr) | CGR, Cinéville (billetterie) | Caisse et billetterie. Flux public : à vérifier. |
| Vista / Veezi | mk2 (Vista) | Veezi : logiciel de caisse des petits cinémas, par Vista. API publique : non trouvée sur veezi.com, à vérifier dans `help.veezi.com`. |
| 1000 Mondes (?) | Cinéville | Adresse de l'administrateur dans les données de Cinéville. Éditeur du site : à vérifier. |

Non étudiés : Ticketingcine pour d'autres cinémas, Webedia « sites cinéma » hors Boxoffice, Cinéfil, Diese. Prochaine étape : relever, pour les 71 « autres » cinémas parisiens, l'éditeur de leur site (pied de page, `meta author`, hôtes des scripts).

### 7.4 SCARE

Voir la section 6. Les données descendent bien jusqu'à la séance (une ligne par séance, avec `showstart`, `showend`, version et lien de réservation, mesuré le 2026-10-17). Licence Ouverte 2.0, commerciale comprise. Mais le seul accès automatique, l'API de datacinesindes.fr, est interdit par son `robots.txt`. À demander au SCARE : un export daté (fichier sur data.gouv.fr) ou une autorisation écrite pour l'API. Environ 8 cinémas à Paris.

### 7.5 Conclusions

- **Aucune source ouverte ne couvre Paris.** Les trois enseignes qui font 63 % des séances parisiennes (UGC, mk2, Pathé) interdisent la réutilisation sans accord écrit ; Pathé refuse même un client honnête.
- **Les sites Boxoffice ne sont pas une sortie** : ils servent la base Webedia, celle d'AlloCiné.
- **Sources techniquement ouvertes** : Cinéville (tout côté serveur, avec visa), Mégarama (TicketingCiné), SCARE (API, sous réserve du `robots.txt`). Hors de Paris pour l'essentiel.
- **Proposition** : écrire avant de coder. Ordre : SCARE (licence déjà ouverte), mk2 (groupe indépendant, un seul interlocuteur), UGC et Pathé (services pro), Cinéville, Monnaie Services. La commande `coverage` (PR 13) mesure ensuite ce que chaque accord apporte, en ombre.
- Le trait `ShowtimeSource` (PR 6) reste utile : il sert à toute source obtenue par accord, et à SCARE.
