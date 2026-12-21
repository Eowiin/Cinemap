# Pivot : se passer d'AlloCiné et de TMDB

Étape 1 : audit et plan. Inventaire fait le 2026-12-21 sur `main` (`09776f5`). Aucun code de migration n'est écrit tant que ce plan n'est pas validé.

## Décisions (2026-12-21)

- **Pivot complet validé** (Q1) : ID internes au format 2.1, AlloCiné débranché à terme. Condition : la qualité des données ne baisse pas. On ne coupe une source que lorsque la couverture le permet.
- **User-Agent** (Q3) : AlloCiné garde son faux User-Agent de navigateur pendant la transition. Les nouvelles sources s'identifient dès le départ (PR 1).
- **Contact dans le User-Agent** (Q4) : en attente. Par défaut, le User-Agent ne donne que l'URL de la page « à propos » ; une adresse e-mail s'ajoute par la variable `SCRAPER_CONTACT`, sans être écrite dans le code.
- **Fixtures** (Q7) : remplacées par des fixtures inventées (PR 3), puis historique purgé. Le dépôt est **public** (vérifié le 2026-12-21). La purge réécrit `main` : les commandes exactes seront montrées avant le push forcé. Limite : les clones, les forks et les références `refs/pull/*` de GitHub gardent les anciens fichiers ; seul le support GitHub peut purger ces dernières.
- **SEO reporté** : le projet va changer de nom, et sans doute de domaine. La bascule de l'URL canonique (PR 9) se fera de préférence en même temps que le changement de domaine : une seule vague de redirections au lieu de deux. Les PR 7 et 8 restent nécessaires avant : une nouvelle source crée des films et des cinémas sans ID AlloCiné, qui ont besoin d'un ID interne. Si une source doit passer en ligne avant le renommage, la PR 9 passe avant lui.

- **Rien sur `main` pour l'instant** (2026-12-21) : chaque push sur `main` déploie la prod. Les PR du pivot se fusionnent dans la branche `dev`. On ne fusionne `dev` dans `main` que quand le résultat est au moins aussi bon que la prod, vérifié en local, au moins sur les cinémas de Paris. L'installation de la sauvegarde sur le VPS et le Mac (PR 2) attend donc ce moment : le binaire de prod n'a pas encore la commande `backup`.

Objectif : garder les mêmes données (cinémas, séances, fiches film) en les tirant de sources défendables, sans casser la prod, puis débrancher AlloCiné et TMDB. Ce document n'est pas un avis juridique.

## 1. Ce qui dépend d'AlloCiné ou de TMDB

### 1.1 Schéma SQL

| Table.colonne | Dépendance | Migration |
|---|---|---|
| `cinemas.id` (TEXT PK) | ID salle AlloCiné (`C0159`, `W7520`, `P0095`, `G02BG`…) | `create_cinemas` |
| `cinemas.updated_at` | « vu par `import-cinemas` », donc par la liste AlloCiné. Règle de visibilité (14 j) et de suppression (60 j) | `create_cinemas`, `visible_cinemas_view` |
| `cinemas.address`, `postal_code`, `name` | Texte copié des pages AlloCiné. Le géocodage et le croisement CNC en partent | `create_cinemas` |
| `cinemas.cnc_id` | ID externe CNC (`NAutoC`) rangé dans une colonne dédiée | `create_cinemas` |
| `movies.id` (INTEGER PK) | `internalId` AlloCiné (`1000032855`) | `create_movies` |
| `movies.title`, `synopsis`, `cast_members`, `directors`, `genres`, `certificate`… | Copiés de la réponse séances AlloCiné. Le synopsis est un texte rédigé : droit d'auteur, en plus du droit sui generis | `create_movies` |
| `movies.poster_url` | URL du CDN d'AlloCiné, affichée telle quelle (hotlink) | `create_movies` |
| `movies.user_rating` | Note des spectateurs AlloCiné | `create_movies` |
| `movies.tmdb_id`, `backdrop_url`, `trailer_url`, `rating`, `tmdb_synced_at` | TMDB | `create_movies` |
| `movies.watch_providers` | TMDB, données JustWatch | `add_watch_providers` |
| `showtimes.id` (TEXT PK) | ID séance AlloCiné | `create_showtimes` |
| `showtimes.date` | « jour ciné » = jour demandé à AlloCiné (`d-{date}`) | `create_showtimes` |
| `showtimes.booking_url` | Souvent un lien relais AlloCiné | `create_showtimes` |
| `showtimes` (toute la table) | Aucune colonne ne dit d'où vient la séance ni quand elle a été lue | — |
| `cinema_cards.cinema_id` | ID AlloCiné, par clé étrangère | `create_cards` |
| `daily_events.target` | ID AlloCiné du film ou du cinéma (historique d'audience) | `create_daily_events` |
| `scrape_runs.kind` | `showtimes` = run AlloCiné ; `last_scrape_at` de `/api/meta` en dépend | `create_scrape_runs` |

**Piège majeur.** La visibilité d'un cinéma dépend d'`import-cinemas`, donc de la liste AlloCiné. Couper cet import masque **tous** les cinémas 14 jours plus tard : le site serait vide. Il faut découpler la visibilité de la source avant de couper quoi que ce soit (PR 5).

### 1.2 Code backend

- `client.rs` : un seul client HTTP pour toutes les sources, avec un **faux User-Agent Chrome**. Il sert à AlloCiné, à l'IGN, au CNC, à UGC, à Pathé et à TMDB.
- `cinemas/allocine.rs` : scraping des pages département et ville (`data-theater`, `<address>`). `cinemas/departments.rs` lit `allocine_path` dans `docs/data/departements.csv`.
- `cinemas/mod.rs` : upsert par ID AlloCiné, purge à 60 jours, rapport « plus listés par AlloCiné ».
- `cinemas/geocode.rs`, `cinemas/cnc.rs` : partent de l'adresse et du nom AlloCiné. Ils restent utiles avec une autre source d'adresses.
- `showtimes/allocine.rs` : client de l'API interne `/_/showtimes/theater-{id}/d-{date}/p-{n}/`, structures serde, `Day::Empty` (jour annoncé vide).
- `showtimes/mapping.rs` : version (VF/VO/VOST) et formats déduits des clés, tags et `diffusionVersion` AlloCiné.
- `showtimes/db.rs` : `save_showtimes` prend des `allocine::MovieResult`, upsert du film par `internalId`, insertion de la séance par son ID AlloCiné, règle des séances d'après minuit (même ID renvoyé deux jours de suite).
- `showtimes/mod.rs` : limiteur AIMD, coupe-circuit, pause de 5 min, dates à demander. Le mécanisme est générique, mais les constantes et les messages parlent d'AlloCiné.
- `tmdb/` : synchro, croisement (`matching.rs`), offres de streaming. `tmdb::sync` échoue sans `TMDB_API_KEY`.
- `cards/matching.rs`, `cards/manual.rs` : croisent les listes UGC et Pathé avec nos cinémas (ID AlloCiné).
- `stats.rs` : `CAST(d.target AS INTEGER)` pour joindre un film : suppose des ID de film numériques.
- `api/cinemas.rs` : construit `allocine_url` (`https://www.allocine.fr/seance/salle_gen_csalle={id}.html`).
- `api/movies.rs`, `api/types.rs` : champs TMDB (`backdrop_url`, `trailer_url`, `rating`, `watch`) et AlloCiné (`user_rating`).
- `api/pages/mod.rs` : `/film/{id}` exige un ID **numérique** (`parse::<i64>`), `/cinema/{id}` un ID alphanumérique. `split_segment` suppose qu'un ID n'a jamais de tiret.
- `api/pages/sitemap.rs` : URL construites avec les ID AlloCiné.
- `api/pages/about.rs` : crédite AlloCiné et TMDB.

### 1.3 Contrat d'API et front

- `API.md` fixe : cinéma = ID AlloCiné (string), film = ID AlloCiné (**entier**), `allocine_url`, `user_rating`, champs TMDB, `Watch` (« TMDB, données JustWatch »).
- `routes.ts` : `/film/(\d+)` et `/cinema/([A-Za-z0-9]+)`. `Route.movie.id: number`.
- `planner.ts` : lien partagé `s=C0159.1000032855.2030` (regex `[A-Za-z0-9]+` et `\d{1,12}`).
- `programme.svelte.ts` : `WantedMovie.id: number`.
- `format.ts` : redimensionne les affiches par le CDN AlloCiné (`c_{l}_{h}/`).
- `CinemaPage.svelte` : bouton « AlloCiné ». `MoviePage.svelte` : note AlloCiné, note TMDB, attribution TMDB. `WatchOptions.svelte` : « fournies par JustWatch ».
- `content/about.html` : sources AlloCiné et TMDB.
- Tests front qui citent ces formats : `routes.test.ts`, `seo.test.ts`, `planner.test.ts`, `format.test.ts`, `ics.test.ts`, `watch.test.ts`.

### 1.4 Données gardées hors de la base

Ces ID AlloCiné vivent chez les visiteurs ou dans le dépôt. Une migration SQL ne les atteint pas.

- **URL indexées** : `/film/{id}-slug`, `/cinema/{id}-slug`, et le sitemap.
- **`localStorage`** : `cinemap:favorites:cinemas` (ID cinéma), `cinemap:programme` (séances, avec ID cinéma et film), `cinemap:compose` (ID film).
- **Liens partagés** `s=…` (programme) déjà envoyés.
- **`docs/data/cartes.csv`** : 64 lignes, `cinema_id` = ID AlloCiné (`P0170`, `P0764`…).
- **`docs/data/departements.csv`** : colonne `allocine_path`.
- **Scripts** : `scripts/snapshot-programme.sh` et `compare-programmes.py` interrogent AlloCiné directement.

### 1.5 Exploitation

- `cinemap-nightly.service` enchaîne `scrape` puis `tmdb`. `cinemap-weekly.service` lance l'import AlloCiné. `cinemap.env.example` attend `TMDB_API_KEY`.
- `DEPLOY.md` : « Pas de sauvegarde de la base : tout se régénère ». **Ce ne sera plus vrai.** La table de correspondance des anciens ID, les ID internes et les corrections manuelles ne se régénèrent pas. Une sauvegarde doit exister avant la première donnée non régénérable (PR 2).
- Les migrations tournent au démarrage du binaire (`db::run_migrations`). Le retour arrière automatique de la CI relance l'ancien binaire. Sur une base déjà migrée, sqlx refuse en principe de démarrer (migration appliquée absente du binaire) : à vérifier avec la version de sqlx du projet (0.9). Chaque migration doit donc être **additive**, et le retour arrière d'une PR de schéma ne doit pas compter sur l'ancien binaire.

### 1.6 Fixtures de tests

| Fichier | Contenu | Tiers ? |
|---|---|---|
| `showtimes-C0015-…-p1.json`, `C0159-…-p1/p2.json`, `P0095-…`, `P1434-…`, `W5076-…` | Réponses brutes de l'API séances AlloCiné (~870 Ko) | **Oui, AlloCiné** |
| `departement-83093-p1.html`, `ville-113315-p1.html`, `ville-115755-p1.html` | Pages HTML AlloCiné (~870 Ko) | **Oui, AlloCiné** |
| `pathe-cinemas-2026-10-09.json` | Réponse de `pathe.fr/api/cinemas` | **Oui, Pathé** |
| `ugc-illimite-2026-10-09.html` | Page UGC des cinémas acceptant la carte | **Oui, UGC** |
| `cnc.xlsx` | Fichier des établissements du CNC (data.gouv.fr) | Données publiques ; licence à vérifier |
| `geocodage.csv`, `geocodage_localities.csv` | Réponses de l'IGN, avec ID et adresses AlloCiné | Mixte |
| `api_seed.sql` | Écrit à la main (`PARIS1`, `1001`…) | Non |

Elles ne sont lues que par les tests (`include_str!`/`include_bytes!` dans des modules `#[cfg(test)]`), pas par le binaire de prod. Le README précise déjà qu'elles restent soumises aux droits de leurs auteurs. Elles restent dans l'historique git même si on les retire (voir la question Q7).

### 1.7 Le nom « Cinemap » en dur

36 occurrences dans 14 fichiers : `api/pages/{about,html,mod,template}.rs`, `index.html`, `vite.config.ts` (manifeste PWA), `seo.ts`, `ics.ts`, `App.svelte`, `Composer.svelte`, `ProgrammePage.svelte`, `AboutPage.svelte`, `about.html`, `seo.test.ts`. Plus les clés `cinemap:*` du `localStorage`, les unités systemd et `/opt/cinemap`. Pas de renommage maintenant ; le nouveau code passe par une constante (PR 1).

## 2. Schéma cible

Principes :

- Un ID interne, opaque et stable, pour chaque cinéma et chaque film. Il ne change jamais, même si on recrée la base depuis les sources : c'est pourquoi la base doit être sauvegardée.
- Les identifiants des sources sont des **données**, dans `external_ids`, jamais des clés.
- Chaque séance dit sa source et quand elle a été lue.
- On procède par expansion puis contraction : on ajoute, on fait écrire les deux, on bascule la lecture, puis on retire l'ancien.

### 2.1 Format des ID internes

Recommandation : texte court en minuscules, commençant par une lettre fixe par type, puis des chiffres hexadécimaux.

- Cinéma : `c` + 7 caractères hexadécimaux (`c4f9a21`). URL : `/cinema/c4f9a21-ugc-cine-cite-les-halles-paris`.
- Film : `f` + 7 caractères hexadécimaux (`f08b3e7`).

Pourquoi :

- **Aucune collision avec les anciens ID** : un ancien ID de cinéma est en majuscules, un ancien ID de film n'a que des chiffres. La forme seule dit si une URL est ancienne. Pas besoin de deviner dans quel espace chercher.
- Générable en SQL (`'c' || substr(lower(hex(randomblob(4))), 1, 7)`) pour remplir les lignes existantes, et en Rust pour les nouvelles. Un index `UNIQUE` rattrape le cas improbable d'un doublon : 268 millions de valeurs pour quelques dizaines de milliers de lignes.
- Pas de tiret : `split_segment` continue de marcher.
- Opaque : ne révèle ni l'ordre de création ni la source.

Coût : `movies.id` passe d'entier à texte, dans l'API comme dans le front (`Route`, `WantedMovie`, regex du lien partagé, `stats.rs`).

### 2.2 Tables

```sql
-- Identifiants des entités dans les sources. Une ligne par (entité, source).
CREATE TABLE external_ids (
    entity_type   TEXT NOT NULL,     -- 'cinema' | 'movie'
    entity_id     TEXT NOT NULL,     -- ID interne
    source        TEXT NOT NULL,     -- 'allocine' | 'tmdb' | 'wikidata' | 'imdb' | 'cnc' | 'pathe' | 'ugc' | 'scare'…
    external_id   TEXT NOT NULL,
    first_seen_at TEXT NOT NULL,
    last_seen_at  TEXT NOT NULL,     -- dernière fois que la source a listé l'entité
    PRIMARY KEY (entity_type, source, external_id)
) WITHOUT ROWID;
CREATE INDEX idx_external_ids_entity ON external_ids(entity_type, entity_id);
```

- Une entité peut avoir plusieurs ID dans une source (un film AlloCiné en double, un cinéma qui change d'ID). L'inverse est interdit par la clé primaire : un ID externe désigne une seule entité.
- `last_seen_at` remplace `cinemas.updated_at` pour la visibilité : un cinéma est visible s'il est géocodé et vu depuis moins de 14 jours par **au moins une** source active.
- `cnc_id` et `tmdb_id` y migrent. Les colonnes restent le temps de la transition, puis disparaissent.

```sql
-- Anciennes URL : ID AlloCiné public d'avant la bascule → ID interne. Jamais vidée.
CREATE TABLE legacy_ids (
    entity_type TEXT NOT NULL,       -- 'cinema' | 'movie'
    legacy_id   TEXT NOT NULL,       -- 'C0159', '1000032855'
    entity_id   TEXT NOT NULL,
    PRIMARY KEY (entity_type, legacy_id)
) WITHOUT ROWID;
```

On pourrait la remplacer par `external_ids` (source `allocine`). Je la garde à part : elle sert aux redirections et doit survivre au débranchement d'AlloCiné et à une éventuelle purge de ses données, alors que `external_ids/allocine` sera vidée à ce moment-là.

```sql
-- Séances : provenance et lecture.
ALTER TABLE showtimes ADD COLUMN source TEXT NOT NULL DEFAULT 'allocine';
ALTER TABLE showtimes ADD COLUMN source_showtime_id TEXT;  -- ID dans la source, si elle en a un
ALTER TABLE showtimes ADD COLUMN fetched_at TEXT;          -- lecture de la source (UTC)
CREATE INDEX idx_showtimes_cinema_date_source ON showtimes(cinema_id, date, source);
```

- `save_showtimes` remplace alors les séances d'un triplet (cinéma, date, **source**) au lieu d'un couple. Deux sources peuvent écrire le même cinéma sans s'effacer.
- `showtimes.id` devient un ID interne (entier auto-incrémenté). L'ID AlloCiné passe dans `source_showtime_id`. Le front ne s'en sert que comme clé d'affichage et dans `localStorage` (programme) : à revérifier en PR 9.

```sql
-- Source de séances affichée pour chaque cinéma.
ALTER TABLE cinemas ADD COLUMN showtime_source TEXT NOT NULL DEFAULT 'allocine';
```

- L'API ne lit que les séances dont `source = cinemas.showtime_source`. Une nouvelle source peut donc tourner **en ombre** (elle écrit, personne ne la voit) jusqu'à ce que sa couverture soit jugée suffisante. On bascule cinéma par cinéma, ou enseigne par enseigne, par une simple mise à jour de cette colonne.
- Les deux jeux de séances côte à côte permettent la commande de couverture (étape 2).

```sql
-- Corrections manuelles des rapprochements.
CREATE TABLE match_overrides (
    entity_type TEXT NOT NULL,       -- 'movie' | 'cinema'
    source      TEXT NOT NULL,
    external_id TEXT NOT NULL,
    entity_id   TEXT,                -- NULL : ne jamais rapprocher automatiquement
    reason      TEXT,
    created_at  TEXT NOT NULL,
    PRIMARY KEY (entity_type, source, external_id)
) WITHOUT ROWID;
```

- Le rapprochement automatique consulte cette table d'abord. Une ligne fixe le résultat ; `entity_id` NULL interdit tout rapprochement.
- Comme `docs/data/cartes.csv`, ces corrections peuvent aussi vivre dans un CSV versionné, réappliqué à chaque import. Je le recommande : elles survivent à une recréation de la base et se relisent en revue de code (question Q5).
- Les cinémas en ont besoin aussi (Pathé, UGC, CNC) : même table, `entity_type = 'cinema'`.

```sql
-- Données brutes d'une source pour un film, pour recalculer la fiche sans relire la source.
CREATE TABLE movie_source_data (
    movie_id    TEXT NOT NULL,
    source      TEXT NOT NULL,
    data        TEXT NOT NULL,       -- JSON normalisé : titre, durée, genres, synopsis, affiche…
    fetched_at  TEXT NOT NULL,
    PRIMARY KEY (movie_id, source)
) WITHOUT ROWID;
```

- La ligne `movies` devient une fusion, par ordre de priorité des sources. Débrancher TMDB revient à supprimer ses lignes et à recalculer : rien d'autre ne casse.
- C'est le cœur de l'étape 3. Je le note ici pour que le schéma de l'étape 1 ne l'empêche pas.

Les autres tables changent seulement de type d'ID : `cinema_cards.cinema_id`, `daily_events.target` (réécrit lors de la bascule, PR 9), `showtimes.cinema_id` / `movie_id`.

## 3. SEO et anciens ID

- **Redirections** : `/film/1000032855-…` et `/cinema/C0159-…` → **301** vers la nouvelle URL canonique, query conservée. Le code fait déjà un 301 quand le slug change (`redirect` dans `api/pages/mod.rs`) : on étend la même fonction.
- **Pour toujours** : `legacy_ids` ne se vide jamais. Quelques dizaines de milliers de lignes, rien à côté des séances.
- **Ancien ID inconnu** (film jamais vu chez nous) : 404, comme aujourd'hui.
- **API** : pendant la transition, `/api/cinemas/{id}` et `/api/movies/{id}` acceptent un ancien ID et répondent avec l'objet canonique (nouvel ID). Le front ne garde que le nouvel ID. Pas de 301 sous `/api` : le service worker et `fetch` suivraient la redirection en silence, ce qui marche, mais une réponse directe évite un aller-retour.
- **`localStorage` et liens partagés** : un nouvel endpoint `GET /api/resolve?cinemas=C0159,…&movies=1000032855,…` renvoie la correspondance. Au démarrage, le front réécrit une fois les favoris, le programme et les films à composer qui portent un ancien ID. `parseShareParam` accepte les deux formats et résout les anciens par le même endpoint.
- **Sitemap** : seulement les nouvelles URL dès la bascule. `<link rel="canonical">` et les URL JSON-LD suivent `movie_path` / `cinema_path`, donc changent d'eux-mêmes.
- **Mesure** : compter les 301 servis aux anciennes URL (log nginx) pendant quelques semaines, pour voir les moteurs basculer. Search Console si un compte existe (question Q9).

## 4. Découpage en PR

Chaque PR passe la CI (fmt, clippy, tests, build), se déploie seule et ne change rien de visible tant que ce n'est pas son but. Les migrations sont additives jusqu'à la PR 11.

### Préparation

**PR 1 : nom et User-Agent.**
- Module `brand` côté Rust : `SITE_NAME` et `SITE_URL` (aujourd'hui dans `api/pages/html.rs`) déplacés au niveau du crate. Côté front, un module `brand.ts` viendra avec la première PR qui touche ces textes ; le reste attend le renommage.
- `client.rs` : `build_identified_client()` pour les nouvelles sources, User-Agent `{SITE_NAME}/{version} (+{SITE_URL}/a-propos)`, plus `SCRAPER_CONTACT` s'il est défini. Le client actuel (faux navigateur) reste pour AlloCiné pendant la transition (Q3).
- Module `robots` : lecture et cache de `robots.txt` par domaine, vérification avant chaque requête des nouvelles sources.
- Tests : en-tête envoyé (serveur local de test), analyse de `robots.txt` (règles `Disallow`, `Allow`, `Crawl-delay`, agent `*` et agent nommé).

**PR 2 : sauvegarde de la base.**
- Unité systemd `cinemap-backup` : `sqlite3 database.db ".backup …"` chaque nuit avant le scrape, 14 copies gardées. Copie hors du VPS : question Q6.
- `DEPLOY.md` mis à jour : la base n'est plus entièrement régénérable.
- Tests : script vérifié par `bash -n` et un essai sur une base temporaire en CI. Activation du timer sur le VPS : par toi (pas de déploiement manuel de ma part).

**PR 3 : fixtures synthétiques.**
- Remplacer les copies d'AlloCiné, Pathé et UGC par des fixtures écrites à la main : même structure, quelques films et cinémas inventés, mêmes pièges couverts (`movie: null`, `languages: null`, séance d'après minuit en double, `error: true`, pagination).
- Garder des copies réelles hors du dépôt (`data/`, ignoré) pour vérifier ponctuellement contre la vraie source.
- Tests : tous les tests actuels passent sur les nouvelles fixtures. Aucun test ne doit perdre un cas couvert : je listerai les assertions qui changent.
- La purge de l'historique git est une autre affaire (question Q7).

### Expansion du schéma

**PR 4 : `external_ids` et provenance des séances.**
- Migration : `external_ids`, `match_overrides`, colonnes `source`, `source_showtime_id`, `fetched_at` de `showtimes`, `cinemas.showtime_source`.
- Remplissage dans la migration : `allocine` depuis `cinemas.id` et `movies.id`, `cnc` depuis `cnc_id`, `tmdb` depuis `tmdb_id`.
- Double écriture : `import-cinemas`, `scrape`, `enrich-cnc` et `tmdb` écrivent aussi dans `external_ids`.
- Tests : migration sur une base remplie par `api_seed.sql` (lignes attendues dans `external_ids`) ; un scrape de fixture écrit `source = 'allocine'` et `fetched_at`.

**PR 5 : visibilité indépendante d'AlloCiné.**
- `visible_cinemas` : géocodé et `max(last_seen_at)` récent parmi les sources actives, au lieu de `cinemas.updated_at`.
- Purge à 60 jours : même règle. Une source qui ne liste pas les cinémas (séances seules) met quand même `last_seen_at` à jour quand elle renvoie un programme.
- Tests : un cinéma vu seulement par une autre source reste visible ; un cinéma vu par aucune source depuis 15 jours disparaît ; aucun changement pour la base actuelle.

**PR 6 : trait `ShowtimeSource`.**
- Un trait qui, pour un cinéma (ID externe de la source) et une date, renvoie un programme normalisé : films (ID externe, titre, titre original, durée, année, réalisateurs…) et séances (début, version, formats, lien, ID externe éventuel). Les jours annoncés vides restent possibles.
- AlloCiné devient `AllocineSource`. `mapping.rs` reste chez lui ; `db.rs` ne voit plus de type AlloCiné.
- Le limiteur et le coupe-circuit deviennent paramétrables par source (débit, pause, message).
- Aucun changement de comportement : mêmes requêtes, mêmes lignes en base.
- Tests : tous les tests existants ; une source factice en mémoire passe par le même chemin d'écriture ; écriture par (cinéma, date, source) sans toucher les autres sources.

### Bascule des ID

**PR 7 : ID internes en parallèle.**
- Colonnes `cinemas.uid` et `movies.uid` (UNIQUE), remplies par la migration pour l'existant et par le code pour les nouvelles lignes. Table `legacy_ids` remplie depuis `(id, uid)`.
- Rien n'est encore exposé.
- Tests : unicité, format (`^c[0-9a-f]{7}$`), une nouvelle ligne reçoit un `uid`, `legacy_ids` complète.

**PR 8 : accepter les deux ID.**
- Pages et API acceptent ancien et nouvel ID, sans redirection pour l'instant. Endpoint `/api/resolve`.
- Front : regex des routes et du lien partagé élargies aux deux formats ; migration du `localStorage` écrite mais inactive tant que l'API renvoie les anciens ID.
- Tests : `/cinema/{uid}` et `/cinema/{ancien}` rendent la même page ; `/api/resolve` ; tests vitest des regex et de la migration du `localStorage`.

**PR 9 : basculer l'ID canonique.**
- API, pages et sitemap renvoient les `uid`. Ancienne URL → 301 vers la nouvelle. `API.md` : `id` devient le nouvel ID, `movies.id` devient une chaîne.
- `daily_events.target` réécrit vers les `uid` dans la migration. `docs/data/cartes.csv` passe à une référence stable (`cnc:{NAutoC}` ou `allocine:{id}` pendant la transition), plus un ID interne inconnu du dépôt.
- Tests : 301 depuis chaque forme d'ancienne URL, query conservée ; sitemap sans ancien ID ; JSON-LD et `canonical` ; stats lisibles après réécriture ; front : favoris et programme migrés au premier chargement.
- C'est la PR la plus risquée pour le SEO : à fusionner un jour calme, avec un relevé des 301 la semaine suivante.

**PR 10 : retirer `allocine_url` et la note AlloCiné.**
- Le bouton « AlloCiné » de la fiche cinéma est remplacé par le site du cinéma quand on l'a (sinon rien). `user_rating` disparaît de l'API.
- Tests : contrat d'API, test de page.

**PR 11 : contraction du schéma.**
- Reconstruction des tables avec `uid` comme clé primaire. Les anciennes colonnes `id`, `cnc_id`, `tmdb_id` et `updated_at` disparaissent.
- Migration non additive : demandera une fenêtre et une sauvegarde fraîche. Retour arrière par restauration de la sauvegarde.
- Tests : migration sur une copie anonymisée de la base de prod (même volume), tous les tests API et pages.

### Étapes 2 à 4 (rappel, détaillé plus tard)

- **PR 12** : `docs/SOURCES.md`, étude des circuits et des modèles de sites indépendants (sans code).
- **PR 13** : commande `cinemap coverage` : par département, part des séances AlloCiné retrouvées par les autres sources (même cinéma, même début, film rapproché, version compatible).
- **PR 14 et suivantes** : une source par PR, en ombre (`showtime_source` inchangé), puis bascule par enseigne quand la couverture suffit.
- **Référentiel des cinémas** : partir de la liste du CNC (`NAutoC`) et des listes des exploitants, au lieu des pages AlloCiné. Point à creuser à l'étape 2 : le CNC ne donne ni adresse ni GPS.
- **Étape 3** : `movie_source_data`, fiche fusionnée, Wikidata, commande de correction manuelle. TMDB derrière `TMDB_ENABLED` : sans clé ou désactivé, `tmdb` s'arrête sans erreur et le nightly reste vert.
- **Étape 4** : `docs/STREAMING.md`, sans code.

## 5. Risques

- **Site vide** si l'import AlloCiné s'arrête avant la PR 5 (voir 1.1).
- **Perte d'indexation** si la PR 9 casse une redirection : chaque forme d'ancienne URL a son test.
- **Doublons de séances** si deux sources écrivent le même cinéma et que l'API ne filtre pas sur `showtime_source` : le filtre arrive avec la PR 4, avant toute nouvelle source.
- **Retour arrière automatique inopérant** après une migration (1.5) : chaque PR de schéma est testée sur une copie de la base avant fusion.
- **Données non régénérables** sans sauvegarde : la PR 2 passe avant la PR 7.
- **Affiches** : `poster_url` pointe sur le CDN d'AlloCiné. Tant qu'aucune source ne fournit d'affiche, couper AlloCiné retire les affiches. À traiter à l'étape 3.

## 6. Questions pour toi

1. **Format des ID** : d'accord pour `c` / `f` + 7 caractères hexadécimaux (2.1) ? Autre option, moins chère : garder les ID AlloCiné actuels comme ID internes figés (simples chaînes opaques, sans redirection) et n'utiliser le nouveau format que pour les entités créées ensuite. Pas de risque SEO, mais AlloCiné resterait visible dans les URL.
2. **Ordre** : la bascule des ID (PR 7 à 11) avant les nouvelles sources, ou les nouvelles sources d'abord ? Je propose la préparation (PR 1 à 6) d'abord, puis l'étude des sources (PR 12) en parallèle de la bascule des ID.
3. **User-Agent d'AlloCiné** : on garde le faux User-Agent Chrome pour AlloCiné pendant la transition, ou on passe tout de suite à un User-Agent honnête, au risque d'être bloqué ?
4. **Adresse de contact** pour le User-Agent et la page « à propos » : laquelle ? Une adresse dédiée au projet de préférence, qui survivra au renommage.
5. **Corrections manuelles** : dans un CSV versionné (comme `cartes.csv`), en base seulement, ou les deux ?
6. **Sauvegarde** : où copier la base hors du VPS (autre serveur, stockage objet, ta machine) ? Quelle durée de conservation ?
7. **Fixtures et historique git** : je remplace les copies tierces par des fixtures synthétiques (PR 3). Veux-tu en plus purger l'historique (`git filter-repo`, réécriture et push forcé sur `main`) ? Je ne le ferai qu'avec ton accord explicite, et le dépôt est-il public ?
8. **Note AlloCiné et bouton AlloCiné** : d'accord pour les retirer (PR 10) ? Faut-il les retirer dès maintenant, avant la fin de la transition ?
9. **Search Console** : as-tu un compte sur le domaine ? Il permettrait de suivre la bascule des URL.
10. **Délai** : y a-t-il une date cible pour débrancher AlloCiné (projet de monétisation, renommage en Pellicarte) ? Elle change la place de la PR 11 et des purges de données.
11. **Données TMDB déjà en base** : à la coupure de TMDB, faut-il purger ses champs (les conditions limitent le cache à 6 mois), ou les garder tant que la clé gratuite reste valable ?
12. **Ancien historique d'audience** : on réécrit `daily_events.target` vers les nouveaux ID (proposé), ou on accepte de perdre la jointure avec les noms pour l'historique ?
