# Plan de la réécriture

Document de suivi. **À mettre à jour à chaque étape terminée** (cocher, noter les décisions).

Branche de travail : `rewrite` → mergée dans `main` à la toute fin (le push sur `main` déclenche le déploiement).

## Objectif

Site public (d'abord pour moi et mes potes) qui répond à :

- **Qu'est-ce qui passe en ce moment ?** Accueil « à l'affiche », près de moi (Paris par défaut), pour trouver des idées.
- **Où voir tel film ?** Recherche d'un film → cinémas qui le passent, sur la carte et en liste.
- **C'est quoi ce film ?** Fiche film : synopsis, casting, réalisateur, genres, durée, bande-annonce.
- **À quelle heure ?** Séances d'un film par cinéma (VF/VO/VOST, formats, lien de réservation), triées par distance ou par heure.

Périmètre : toute la France, **Paris / Île-de-France en priorité** (qualité des données vérifiée d'abord là). Utilisable en site web et en **PWA** installable.

Contraintes : gratuit (aucune source de données payante), hébergé sur le VPS existant, à **https://cinemap.ethansaux.fr** (décision du 2026-10-08 : `cinemap.eowinstudio.com` est abandonné).

## Décisions

| Sujet | Décision | Pourquoi |
|---|---|---|
| Backend | **Rust** : axum, tokio, sqlx (SQLite), reqwest, scraper, serde, clap, tracing | Le propriétaire apprend Rust ; le backend est **écrit par lui**, Claude guide et relit seulement |
| Frontend | **Svelte + Vite + MapLibre GL** (tuiles OpenFreeMap), PWA via `vite-plugin-pwa` | Léger, réactif, carte vectorielle fluide sur mobile. **Écrit par Claude** |
| Référentiel cinémas | **AlloCiné** (liste par département) + géocodage **API Adresse** + enrichissement **CNC** | Plus aucun rapprochement de noms pour les séances (cause n°1 des bugs de l'ancien site). OSM abandonné |
| Infos films | AlloCiné (déjà dans la réponse des séances) + **TMDB** en complément (bande-annonce, image de fond, note) | TMDB gratuit pour usage non commercial, en français. OMDb écarté (anglais seulement, 1 000 req/jour) |
| Rafraîchissement | **Depuis le 2026-10-12 : toute la France**, 1 req/s. J → J+2 chaque nuit, la semaine complète (J → J+6) le mardi à 13 h depuis le 2026-10-20, la nuit du mardi au mercredi avant (`cinemap-nightly.service` choisit `--days 3` ou `--days 7` selon le jour et l'heure). Du 2026-10-09 au 2026-10-12 : Île-de-France seulement, J → J+6 | Estimé : ~2 h à 2 h 30 les nuits à 3 jours, ~5 à 6 h le run sur 7 jours (à mesurer sur les premières nuits) |
| Base | SQLite en mode WAL | Un seul serveur, lecture majoritaire |
| Déploiement | **Binaire + systemd + nginx**, pas de Docker. Scrapers via un timer systemd. Build dans GitHub Actions, envoi par SSH | Un binaire Rust n'a pas de dépendances à embarquer, le VPS n'a besoin ni de Rust ni de Node |
| Outillage | Rust : `cargo fmt`, `clippy`, `cargo test`. Front : prettier, eslint, vitest. CI GitHub Actions | Minimum raisonnable |

## Pourquoi l'ancien site ne marchait pas (diagnostic 2026-09-25)

- 717 cinémas partageaient 270 identifiants AlloCiné (rapprochement par noms trop permissif) : tous les UGC de Paris affichaient les séances d'un seul UGC, idem pour les MK2 et les Pathé.
- L'API séances est paginée (15 films par page) et seule la première page était lue : il manquait plus de la moitié des films des gros cinémas.
- Environ 310 cinémas en double issus d'un ancien import (Paris : 166 entrées pour environ 85 vrais cinémas).
- Côté front : date calculée en UTC, filtre VO non recalculé au changement de date, plantages quand un cinéma est hors du filtre actif, réponses asynchrones arrivant dans le désordre.

## Documents de référence

- [`API.md`](API.md) : contrat backend ↔ frontend et schéma SQLite. **Toute modification d'API passe d'abord par ce fichier.**
- [`SOURCES.md`](SOURCES.md) : sources de données vérifiées (URLs, formats, pièges).
- [`ETAPE2.md`](ETAPE2.md) : feuille de route détaillée du scraper de séances.
- [`PIVOT.md`](PIVOT.md) : se passer d'AlloCiné et de TMDB (audit, schéma cible, découpage en PR, décisions du 2026-12-21).
- [`SOBRIETE.md`](SOBRIETE.md) : réflexes pour ne pas gaspiller les ressources (mesurer d'abord, où ça compte dans le projet).
- [`CARTES.md`](CARTES.md) : feuille de route des cartes illimitées (UGC, Pathé…).
- [`EMBARQUE.md`](EMBARQUE.md) : notes perso pour passer au Rust embarqué plus tard.
- [`data/departements.csv`](data/departements.csv) : codes INSEE ↔ noms ↔ codes AlloCiné des départements.

## Répartition du travail

- **Backend (Rust)** : le propriétaire l'écrit **lui-même**. Claude explique, oriente (crates, concepts, pièges) et fait la revue de code, **sans écrire l'implémentation** sauf demande explicite. Le 2026-10-08, le propriétaire a délégué les étapes 3 et 4 à Claude pour avancer : chaque fichier `ETAPE*.md` liste alors les écarts et quelques questions Rust pour s'approprier le code.
- **Frontend** : Claude l'implémente.
- **Doc / CI / déploiement** : Claude, validé par le propriétaire.

## Étapes

### 0. Cadrage ✅
- [x] Analyse de l'ancien code et diagnostic du site en prod
- [x] Choix de la stack et des sources
- [x] Branche `rewrite`, suppression de l'ancien code
- [x] `docs/SOURCES.md`, `docs/API.md`, `docs/PLAN.md`
- [x] Relecture et validation de `docs/API.md` par le propriétaire (validé le 2026-09-28)
- [x] Commit initial de la branche (`11ac7b6`)

### 1. Référentiel des cinémas (backend, propriétaire)
- [x] `cargo new backend`, un binaire avec des sous-commandes `clap` (`import-cinemas`, `scrape`, `serve`), async `tokio`, `anyhow`, `tracing`
  - 2026-09-29 : crate créé, sous-commandes clap OK, compile (`import_cinemas` propage ses erreurs avec `?`). Départements : code INSEE gardé en texte (2A/2B, « 01 »), CSV embarqué avec `include_str!`, lu avec le crate `csv` + serde (struct `Department`). Logs via `tracing` (`EnvFilter` : `RUST_LOG` prioritaire, sinon `info`). Reste : Mayotte à nouveau acceptée avec un code vide (→ `Option<String>`), erreur `csv` à afficher, `info!` récapitulatif, `serve()` sans `unwrap`, imports inutilisés, découpage en modules. Suivi détaillé : [`SUIVI.md`](SUIVI.md)
- [x] Migrations `sqlx` (schéma de `API.md`), `PRAGMA journal_mode=WAL`
  - 2026-09-29 : migrations écrites, WAL + `foreign_keys` + `busy_timeout` dans les options de connexion, pool de 4 connexions (un seul écrivain SQLite, lectures parallèles en WAL). `down` des index corrigé (le préfixe de `DROP INDEX` est une base, pas une table ; pas de `IF EXISTS` pour ne pas masquer les erreurs)
- [x] Scraper les pages AlloCiné par département et la page ville de Paris (pagination, dédoublonnage par ID)
  - 2026-10-02 : parsing hors ligne terminé et testé sur une fixture (`parse_department_page`, `page_count`). Reste : réseau, pagination, dédoublonnage (SUIVI §D)
  - 2026-10-02 : réseau (un seul `Client`, `error_for_status`, contexte d'erreur), pagination, pause de 3 s, dédoublonnage par ID cinéma : OK. Suite : écriture en base, géocodage, CNC, rapport (SUIVI §E-H)
  - 2026-10-03 : source Paris `ville-115755` configurée via `allocine_path`. Deux réimports comparés : 3 121 IDs uniques dans les deux cas, 0 doublon sans 83093 contre 265 avec ; agrégat retiré. Paris : 105 géocodés dans le 75.
- [x] Géocodage en masse par CSV avec l'API Adresse, en loggant les scores faibles
  - 2026-10-03 : premier import complet : 3 024 cinémas, 3 004 géocodés, 146 scores < 0.5. Paris incomplet (10 cinémas) → page `ville-115755` (SUIVI)
- [x] Enrichissement CNC (XLSX via `calamine`) par code INSEE + similarité de nom
  - 2026-10-05 : `enrich-cnc` écrit (à relire) : 1 712 / 1 945 salles fixes croisées (88 %), 1 729 au total, aucun `cnc_id` en double. Lyon et Marseille : pages département AlloCiné incomplètes (7 et 6 cinémas manquants), pages ville ajoutées au CSV le 2026-10-06 (SUIVI §G)
- [x] Rapport : nombre de cinémas, non géocodés, non croisés avec le CNC
  - 2026-10-06 : rapport `info!` en fin d'`import-cinemas` (une requête SQL, testée). Import complet : 3 134 cinémas, 13 sans position, 1 739 croisés CNC, 0 absent.
- [x] Vérification manuelle sur Paris : 107 entrées de la source ville, 105 géocodées dans le 75, aucun ID en double (2026-10-03 ; deux anomalies détaillées dans SUIVI).

- [x] Cycle de vie : cinéma masqué de l'API après 14 jours sans être vu, supprimé après 60 jours en fin d'import réussi (`API.md`, 2026-10-06). **Étape 1 terminée le 2026-10-06.**

### 2. Scraper des séances (backend, propriétaire)
Suivi détaillé : [`ETAPE2.md`](ETAPE2.md).
- [x] Récupération d'une page de séances et désérialisation `serde` (voir `SOURCES.md`)
- [x] Pagination `p-{n}`
- [x] Mapping `version` (VF / VO / VOST, film français en VO = VF via la langue du film) et `formats` (liste fermée, cf. `API.md`), vérifié empiriquement sur plusieurs cinémas
- [x] Upsert des films, remplacement des séances par (cinéma, date) dans une transaction
- [x] Concurrence + limite de débit globale (`governor` ou sémaphore), retry avec backoff, coupe-circuit sur 403/429
- [x] Purge des séances passées, table `scrape_runs`
- [ ] Vérification de fin d'étape : run France entière (`caffeinate -i`, `/usr/bin/time -l`), 3 cinémas comparés à la main (voir `ETAPE2.md` §F)

### 3. API (backend, propriétaire)
Suivi détaillé : [`ETAPE3.md`](ETAPE3.md).
- [x] axum : les 8 endpoints de `API.md`, erreurs JSON, gzip (`tower-http`), pas de CORS (proxy Vite en dev)
- [x] Recherche insensible aux accents (colonnes `*_search` normalisées)
- [x] Distance : bounding box en SQL, puis haversine en Rust
- [x] Tests d'intégration sur une base de test (`tests/api.rs`, 19 tests)
- [x] Vérification sur la base de Paris (`curl` des lots D à I, mesures `oha` dans `SOBRIETE.md`) ; pas de re-vérification France entière (décision du 2026-10-08). **Étape 3 terminée le 2026-10-08.**

### 4. Enrichissement TMDB (backend, écrit par Claude à la demande du propriétaire)
Suivi détaillé : [`ETAPE4.md`](ETAPE4.md).
- [x] Clé TMDB (compte gratuit, usage personnel), stockée dans `backend/.env` (`TMDB_API_KEY`)
- [x] Croisement par titre original + année, puis bande-annonce, image de fond, note (`cargo run -- tmdb`, tests sur réponses écrites à la main)
- [x] Attribution TMDB affichée dans le front (fiche film, dès qu'une donnée TMDB est affichée)
- [x] Premier run réel (2026-10-08, Paris) : 312 films croisés sur 344 (91 %), 0 erreur, 77 s ; 12 croisements tirés au hasard tous corrects. **Étape 4 terminée.**

### 5. Frontend PWA (Claude, en parallèle dès l'étape 0 validée)
Suivi détaillé : [`FRONT.md`](FRONT.md).
- [x] Vite + Svelte 5 (+ TypeScript), prettier / eslint / vitest
- [x] Types TS écrits à la main depuis `API.md` (branchés directement sur la vraie API, pas de données factices)
- [x] Carte MapLibre + OpenFreeMap, regroupement des marqueurs, thème clair/sombre
- [x] Accueil « à l'affiche » (avec géolocalisation, Paris par défaut)
- [x] Recherche film / cinéma
- [x] Fiche film et ses séances par cinéma (filtres VO / heure / date)
- [x] Fiche cinéma et ses séances
- [x] État dans l'URL (liens partageables), date calculée à Paris
- [x] PWA : manifeste, icônes, service worker (cache de la dernière réponse)
- [x] Responsive mobile d'abord
- [ ] Essai sur un vrai téléphone (installation PWA, géolocalisation) par le propriétaire

### 6. Déploiement ✅
Suivi détaillé, procédure et écarts : [`DEPLOY.md`](DEPLOY.md). Préparé par Claude le 2026-10-08.
- [x] Réécrire `docs/DEPLOY.md` : binaire + systemd + nginx (front statique, `/api` vers axum), HTTPS (certbot), domaine `cinemap.ethansaux.fr`
- [x] SIGTERM dans `serve` (arrêt propre sous systemd)
- [x] Timers systemd : `scrape` puis `tmdb` chaque nuit à 4 h, `import-cinemas` le mardi à 2 h (`deploy/systemd/`)
- [x] GitHub Actions (`ci.yml`) : CI (fmt, clippy, tests, build front) + déploiement (binaire + `dist/` par SSH, releases versionnées, restart, health check, retour arrière automatique) ; `backend/.sqlx/` versionné, `SQLX_OFFLINE=true`
- [x] Préparation du VPS par le propriétaire (DNS, ancien service retiré, utilisateur `cinemap`, unités, nginx, certbot) : `DEPLOY.md` étapes 1 à 5
- [x] Merge `rewrite` → `main` (premier déploiement par la CI)
- [x] Migration de la prod : base remplie (`cinemap-weekly` puis `cinemap-nightly`), timers activés, ancien service supprimé **Étape 6 terminée le 2026-10-09** : premier run France le 2026-10-08 (5 h à 3 req/s, voir `ETAPE2.md`), puis scrape nocturne réglé à 1 req/s.

## Idées pour plus tard

Tri fait le 2026-10-08 avec le propriétaire, pendant le déploiement de la v1. Ordre de priorité :

1. **Finir le déploiement**, puis **mesurer 2 ou 3 nuits de scrape en prod** (durée, `ralentissements` dans le log) avant de toucher au rafraîchissement.
2. **Cartes illimitées** : UGC Illimité d'abord, puis Pathé CinéPass, puis d'autres cartes si on trouve des listes (pour tous les visiteurs, pas seulement nous). Feuille de route : [`CARTES.md`](CARTES.md). **Fait le 2026-10-09** (lots A à F, délégués à Claude) : UGC 144 cinémas, Pathé CinéPass 135 ; reste le premier `import-cards` en prod et le lot G (autres cartes). Sources revérifiées le 2026-10-08 : page HTML UGC (145 cinémas avec code postal), JSON Pathé (78 cinémas Pathé avec GPS), PDF Pathé (partenaires sans adresse → CSV à la main).
3. ~~**Favoris** (cinémas, films) stockés dans le navigateur (`localStorage`), sans compte~~ : fait le 2026-10-09 (`FRONT.md` « Favoris », `StoredList` réutilisable pour « mes cartes »).
4. **Séances sur 7 jours** : aujourd'hui J → J+2 (J+6 le mercredi), car une requête AlloCiné = un cinéma × un jour (~3 100 cinémas : ~9 400 couples par nuit pour 3 jours, dont ~2 900 sautés car annoncés vides). Mesuré le 2026-10-09 (`ETAPE2.md`) : AlloCiné tolère ~1 req/s depuis le VPS, soit ~2 h à 2 h 30 par nuit pour la France sur 3 jours. 7 jours pour toute la France (~5 h) n'est pas raisonnable. Piste :
   - IDF (362 cinémas) : J → J+6 chaque nuit (~1 500 requêtes de plus, ~25 min à 1 req/s) ;
   - hors IDF : J → J+2 chaque nuit, plus la semaine complète la nuit de mardi à mercredi (publication des programmes de la semaine ciné) ;
   - le saut des jours annoncés vides (commit `f39affa`) réduit encore le total.
   - **Appliqué le 2026-10-12, à toute la France** (IDF comprise) : J → J+2 chaque nuit, J → J+6 le mercredi à 4 h. Le message « Île-de-France seulement » du front est retiré.
   - Décidé le 2026-10-11 : J → J+2 chaque nuit (là où les séances bougent), semaine complète une fois, quand le programme de la semaine est publié. Avant de fixer la nuit : mesurer à quel moment J+3 → J+6 change vraiment (comparer deux scrapes successifs) au lieu de supposer le mardi. Mesure en place (branche `improvements`) : chaque run logue « Changements du programme » par jour (`avance_j`, `couples_modifies`, `seances_ajoutees` / `retirees` comparées sur film + heure + version + formats, `seances_renumerotees` = même séance, nouvel ID AlloCiné). Lecture après une semaine : `journalctl -u cinemap-nightly --since -8d | grep 'Changements du programme'`. Le dernier jour (J+6) est demandé pour la première fois : il compte tout en ajouts.
   - Mesure locale, sans la prod (2026-10-11) : `backend/scripts/snapshot-programme.sh` photographie 40 cinémas IDF fixes de J à J+6 (pages fraîches, ~290 requêtes, ~10 min, dans `data/snapshots/`) ; la relancer les jours suivants à heure proche, puis `backend/scripts/compare-programmes.py data/snapshots/A.tsv data/snapshots/B.tsv` donne, par avance, la part des cinémas dont le programme a changé.
   - Cache Cloudflare d'AlloCiné (2026-10-11, 175 pages IDF un dimanche soir) : `max-age=3600, stale-while-revalidate=86400` ; 86 % des pages servies périmées (`UPDATING`, âge médian 3 h, max 16 h 30 : un cinéma peu consulté renvoie la copie de notre scrape de la veille). Contenu identique à la page fraîche pour 125 couples futurs sur 126 ; les écarts du jour même sont les séances déjà passées. Un paramètre unique dans l'URL (`?_=…`) donne une page fraîche (`MISS`), sans blocage sur ~350 requêtes à 1 req/s depuis une IP perso. Les pages d'un même jour pouvant venir de deux versions, un film en double entre pages est désormais ignoré (`append_new_movies`).
   - **Mesure du 2026-10-20** (snapshot des 40 cinémas, mardi 14 h, `data/snapshots/2026-10-20-14h.tsv`) : la semaine ciné suivante est déjà complète (395 à 409 séances par jour de mercredi à samedi, autant que le jour même), alors que le dimanche 11 elle n'en avait que 31 à 88. Run sur 7 jours avancé du mercredi 4 h au **mardi 13 h** (second `OnCalendar` du timer). Reste à savoir si elle est là dès le lundi soir : snapshot à faire un lundi vers 20 h ; si oui, passer à la nuit de lundi à mardi.
   - Préventes lointaines (ex. séances réservables un mois avant) : AlloCiné les a déjà, mais seulement en demandant ce jour précis. Pas une priorité pour « qu'est-ce qui passe », utile plus tard pour les alertes « Prochainement ».
5. **« Ce soir près de moi »** : prochaines séances de tous les cinémas proches, tous films confondus, triées par heure de début (nouvel endpoint + vue).
6. **Accessibilité** : séances sous-titrées pour sourds et malentendants (`_sme`), audiodescription, salle accessible (tags déjà dans la réponse AlloCiné, à garder en base).

Ensuite, sans ordre :
- Partager une séance (Web Share API) et l'ajouter à son agenda (fichier `.ics`), front seulement.
- Filtres restants : formats IMAX / 4DX / Dolby (déjà dans `formats` côté API, il manque le filtre front et une vérification des vraies valeurs sur une fixture d'un cinéma IMAX), Art et Essai (déjà dans l'API, il manque le filtre front).
- Avant-premières, ciné-rencontres, ressorties de classiques : regarder d'abord ce que contiennent vraiment les tags AlloCiné et `productionYear` en prod.
- Films qui vont bientôt quitter l'affiche (beaucoup moins de séances la semaine suivante) : dépend du point 4.

Ajouté le 2026-10-11 avec le propriétaire :
- **Prochainement** : films annoncés par les cinémas sans séance pour l'instant (ex. UGC annonce en octobre ses sorties de novembre à janvier). Par enseigne, comme `CARTES.md` : repérer dans les outils réseau le JSON des pages « prochainement » UGC puis Pathé (ugc.fr se remplit en JavaScript), un appel par nuit, rattaché à tous les cinémas de l'enseigne si la liste est commune. Repli national : TMDB `/movie/upcoming?region=FR`.
  - Alerte par **notification** (pas d'agenda) quand un film suivi gagne des séances dans un cinéma favori ou proche : le scrape de nuit le détecte. Web Push sans compte (abonnement anonyme + films suivis côté serveur). Demande de revoir une watchlist (`StoredList`).
  - iPhone : seulement iOS 16.4+, PWA ajoutée à l'écran d'accueil, autorisation demandée sur un tap. Sans `PushManager` : afficher pourquoi c'est indisponible ; sur iOS hors `display-mode: standalone` : expliquer « Partager → Sur l'écran d'accueil ».
- **Programme du jour** (plusieurs films à la suite) :
  - manuel d'abord : ajouter des séances, signaler les chevauchements et les trajets trop courts ; **fait le 2026-10-11** (front seul, `FRONT.md` « Programme du jour »), partage par lien compris ;
  - automatique ensuite (**fait le 2026-10-11**, « Composer automatiquement » dans Ma journée, `FRONT.md`) : choisir 2 à 4 films, essayer toutes les combinaisons (fin = séance + ~15 min de pubs + `runtime_min`, trajet à vol d'oiseau avec vitesse moyenne, marge 10-15 min), calcul dans le navigateur ;
  - respecte les filtres actifs (cartes, VO…), plus un filtre « même cinéma » ;
  - « Et après ? » depuis une séance : ce qu'on peut enchaîner à proximité. **Fait le 2026-10-11** (« Ensuite ? » dans Ma journée) avec l'endpoint `GET /api/showtimes` (en front seul : un appel par cinéma voisin, ~60 dans 3 km autour du Grand Rex), qui servira aussi au point 5 ;
  - partage par lien (identifiants des séances dans l'URL, sans serveur) + export `.ics` : **faits le 2026-10-11**.
- **Soutenir le projet** : lien Ko-fi ou Liberapay pour participer aux frais du serveur. Gratuit pour tout le reste : un abonnement est écarté (frais Stripe sur les petites sommes, comptes obligatoires, clé TMDB non commerciale). Dons à déclarer dans la micro-entreprise (à confirmer avec l'URSSAF ou un comptable).
  - Avant le bouton : confirmer avec TMDB que des dons restent compatibles avec la clé gratuite (`SOURCES.md` §5, en attente). Toute monétisation au-delà (abonnement, affiliation, mise en avant payante) bute sur AlloCiné (CGU : consultation privée, pas d'extraction ni d'usage commercial) et sur TMDB ; seule source de séances réutilisable trouvée : SCARE, 177 cinémas (`SOURCES.md` §6).
  - **Mesurer d'abord** : mesure d'audience sans cookie faite le 2026-10-17 (`POST /api/events`, `cinemap stats`, voir `API.md`). Les chiffres de clics « Réserver » et d'ajouts par cinéma décideront s'il y a matière à affiliation ou à partenariats.
- **Scraping plus intelligent** (pas de proxies ni de rotation d'IP pour contourner les limites d'AlloCiné, pas de licence Webedia) : éviter les requêtes inutiles (point 4), et à terme récupérer les séances des grandes enseignes (UGC, Pathé, MK2, CGR) sur leurs propres sites, chacune à un rythme poli, pour qu'AlloCiné ne couvre plus que les indépendants.
- Plus tard : **watchlist ou programme commun sans compte**, via un lien secret (identifiant aléatoire non devinable, petite table côté serveur, expiration après la date) : ceux qui ont le lien ajoutent des films ou votent pour des séances.

Fait ou abandonné :
- ~~Filtre « après 20h »~~ : fait (paramètre `after`, `FilterBar.svelte`).
- ~~Notifications PWA~~ : abandonné le 2026-10-08 (serveur Web Push, abonnements côté serveur, iPhone seulement si la PWA est installée : trop lourd pour le gain). À revoir pour « Prochainement » : un abonnement Web Push est anonyme, donc possible sans compte.
- Stratégie de rafraîchissement hors IDF : intégrée au point 4.
