# Nexus RP — compagnon RP pour SWTOR

**Version actuelle : `0.1.0-alpha.2`, alpha Windows locale.** Elle permet d’utiliser l’overlay, les personnages locaux, les carnets privés, les notes d’événement et l’OCR à la demande. Elle fonctionne sans serveur et sans compte Discord. Les fonctions communautaires y sont désactivées et marquées **Soon**.

Application native Rust avec `egui`, stockage SQLite et OCR Windows. Le dépôt contient aussi un service communautaire `axum` et des interactions Discord en développement. Aucun Python, aucun navigateur embarqué, aucune analyse vidéo continue.

Le comportement de l’overlay et de l’OCR reste à valider dans SWTOR. Les fonctions communautaires ne sont pas prêtes pour une ouverture générale.

## Démarrer l’alpha locale

Avec l’installateur **Nexus-RP-…-windows-x64-setup.exe**, suivre l’assistant : Nexus est installé pour l’utilisateur courant, avec un raccourci dans le menu Démarrer et une option de raccourci Bureau. Le ZIP reste disponible en version portable : extraire tous les fichiers puis lancer **Nexus.exe**. Rust n’est pas nécessaire. Voir le [guide de démarrage Windows](docs/ALPHA.md) pour le premier réglage OCR, les carnets et la sauvegarde.

L’overlay vérifie les releases publiques GitHub au démarrage et propose les nouvelles versions dans un bandeau. **Options → Vérifier les mises à jour…** permet une recherche manuelle ; la vérification au démarrage peut être désactivée dans les paramètres. Le lien ouvre la release dans le navigateur : quitter Nexus puis lancer le nouvel installateur pour mettre à jour l’installation existante en conservant les données locales.

Depuis les sources, installer [Rust stable](https://rustup.rs/) et les outils de compilation de la plateforme, puis :

```sh
cargo run --locked --no-default-features --features desktop --bin nexus-desktop
```

Sous Windows x64, avec la cible Rust MSVC et les outils C++ de Visual Studio, construire le ZIP :

```powershell
./scripts/build-alpha.ps1
```

Le script produit `target/alpha-release/Nexus-RP-0.1.0-alpha.2-windows-x64.zip` et son fichier `.sha256`. Le ZIP contient l’exécutable, le guide, la GPLv3 et une archive des sources du projet utilisées pour la compilation.

Pour produire aussi l’installateur, installer [Inno Setup 6](https://jrsoftware.org/isdl.php), puis lancer `./scripts/build-installer.ps1`. Le fichier `Nexus-RP-0.1.0-alpha.2-windows-x64-setup.exe` et son `.sha256` sont créés dans le même dossier. Le workflow Windows fournit les deux formats dans l’artefact `nexus-windows-alpha`.

## Choisir un mode de lancement

| Mode | Commande depuis les sources | Usage |
|---|---|---|
| Alpha locale | `cargo run --locked --bin nexus-desktop` | Parcours local actuel, fonctions communautaires désactivées |
| Démo | `cargo run --locked --bin nexus-desktop -- --demo` | Données fictives et règles communautaires exécutées localement |
| Communautaire | `cargo run --locked --bin nexus-desktop -- --community` | Client de développement connecté au service et à Discord |

Ces modes disposent de profils locaux distincts. L’alpha est le mode par défaut ; lancer le service ne l’active pas comme client communautaire.

## Explorer la démo

Pour explorer les fiches publiques, les scènes et les lieux sans configurer de service :

```sh
cargo run --locked --bin nexus-desktop -- --demo
```

Le workflow **Rust checks and Windows build**, dans l’onglet Actions du dépôt, produit aussi l’artefact de développement `nexus-windows-prototype` après une exécution réussie. Extraire tous ses fichiers et lancer `demo.cmd` pour la démo, ou `nexus-desktop.exe` pour l’alpha locale. Cet artefact contient également les exécutables du service et de l’enregistrement Discord ; le ZIP de l’alpha contient uniquement l’application desktop.

Le mode démo fournit deux personnages jouables, une fiche tierce, un lieu fictif avec menu, une scène publique et une scène privée inaccessible. Ses données sont séparées des données communautaires.

![Aperçu de la démo native](docs/preview.png)

L’overlay utilise une fenêtre sans bordure. Dans **Options**, l’opacité se règle de 45 à 100 % (78 % par défaut). Sous Windows, **Transparence Windows** est activée par défaut et applique le réglage à toute la fenêtre, texte compris. Désactive-la pour régler uniquement le fond si ton pilote graphique gère cette transparence. Les réglages sont conservés sur ce PC.

Déplace la fenêtre principale ou la mini-barre en glissant la zone du titre, à gauche des boutons. Nexus mémorise les deux positions séparément, y compris après fermeture. Redimensionne la fenêtre principale par la poignée en bas à droite. Clique sur **—** pour passer en mini-barre. **Lire la cible** rouvre la fenêtre après la capture, **Carnet** l’ouvre sur les fiches privées et **Ouvrir** rétablit l’écran en cours. **Options → Format compact** conserve l’interface complète dans une fenêtre plus petite.

![Format compact et menu d’opacité, capture hors jeu](docs/preview-compact.png)

### Parcours de démo à essayer

1. Choisir **Asha Venn** comme personnage actif, puis **Kael Ordo** dans la liste.
2. Ouvrir **Mon carnet privé**, écrire une description et une note, puis enregistrer.
3. Passer sur **Darth Soryn** : il possède son propre carnet, initialement vide.
4. Créer une fiche privée pour un personnage absent de l’annuaire. Une fiche privée peut également coexister avec une fiche publique.
5. Ouvrir **Carnet…** pour exporter un carnet, puis le réimporter. Les fiches déjà présentes sont conservées.
6. Rejoindre la scène publique, consulter ses participants et le menu du lieu. La présence expire après quatre heures sans renouvellement.
7. Essayer la scène verrouillée : le contenu est protégé par les règles du service, pas seulement caché dans l’interface.

Les modifications du carnet sont aussi enregistrées au changement de cible, au changement de personnage et à la fermeture normale. Une panne du processus avant enregistrement peut perdre le texte en cours : utiliser le bouton Enregistrer.

## Fonctions disponibles

Dans l’alpha locale :

- Personnages locaux, sélection du personnage joué et recherche d’une cible par nom et serveur.
- Carnets privés par personnage observateur ; stockage local et export/import JSON sans écrasement.
- Notes d’événement avec titre et contenu, communes au profil local, indépendantes du personnage actif.
- Overlay compact ou complet, mini-barre, opacité et positions de fenêtre mémorisées.
- Sous Windows : assistant de réglage des deux zones OCR, capture ponctuelle, confirmation du nom et raccourcis globaux.

Dans le prototype communautaire et, pour les données fictives, dans la démo :

- Fiches publiques : sections RP observable et hors RP séparées, publication immédiate, modification par le propriétaire.
- Modération : masquer/rétablir une fiche avec motif journalisé. Une modification par le propriétaire ne contourne pas le masquage.
- Scènes publiques et privées sur invitation ; leur titre reste visible, leur lieu, leur description et leurs participants restent protégés.
- Déclaration de présence par personnage, avec expiration ; un personnage participe à une scène à la fois.
- Lieux et menus : création par la modération, modification par la modération ou les responsables désignés.
- En mode communautaire : connexion Discord OAuth2 par navigateur avec reprise automatique sur Windows ; code privé `/lier` à usage unique (5 minutes, session de secours de 24 heures).

L’application reste externe au jeu, sans injection dans le processus SWTOR.

## OCR et overlay Windows

Windows 10/11 avec une langue OCR installée est requis. Voir [le protocole OCR](docs/OCR.md).

1. Jouer en **fenêtré sans bordure**.
2. Au premier lancement de l’alpha, suivre l’assistant pour régler son propre nom puis celui de la cible. Il peut être repris dans **Options → Assistant OCR…**. Le cadre de cible se règle aussi dans **Options → Paramètres… → Configurer la zone à la souris**.
3. Déplacer le cadre transparent sur le nom de la cible, ajuster ses bords ou ses coins, puis **Valider**. **Annuler** conserve le réglage précédent ; **Recentrer** permet de retrouver le cadre.
4. Utiliser **Ctrl+Alt+F**, confirmer/corriger le nom reconnu, puis consulter la fiche.
5. **Ctrl+Alt+O** ouvre l’interface principale depuis la mini-barre ou si Nexus est masqué. Appuie de nouveau pour masquer la fenêtre principale.

Pour définir le personnage que tu joues, ouvre **Mon personnage…** près du sélecteur **Je joue**. Saisis son nom et son serveur, ou clique sur **Lire mon nom en jeu** et règle le cadre sur ton propre nom. Vérifie le nom et le serveur, puis clique sur **Jouer ce personnage**. Un nouveau personnage local reste sur ce PC et dispose de son propre carnet. En mode communautaire, une fiche qui t’appartient peut également être sélectionnée ; les présences en scène utilisent un personnage communautaire.

L’OCR reste local, sans image envoyée au serveur. Il utilise le moteur de Windows ; aucun modèle supplémentaire n’est téléchargé. La capture est ponctuelle et ne lit ni mémoire du jeu ni paquets réseau. Le nom doit correspondre exactement après normalisation Unicode et de casse, sur le serveur du personnage actif. Les accents ne sont pas supprimés.

**Limites :** les deux zones OCR, cible et personnage joué, sont lues à la demande. Pas de reconnaissance des noms flottants, pas de reconnaissance automatique des lieux, pas de garantie en plein écran exclusif. La fenêtre n’est pas transparente aux clics : utiliser le raccourci pour la masquer. Le cadre de réglage disparaît après validation/annulation. La capture/OCR, les raccourcis et le réglage sur écrans de DPI différents doivent encore être validés sous Windows avec SWTOR. Aucun chiffre d’impact FPS/RAM n’est promis.

## Service communautaire et Discord

Ce parcours concerne le développement et les essais communautaires. Le client se lance explicitement avec `--community` :

```sh
cargo run --locked --bin nexus-desktop -- --community
```

Dans un autre terminal, lancer le service :

```sh
cargo run --locked --no-default-features --features server --bin nexus-server
```

Par défaut : `127.0.0.1:8765`. Chaque guilde a son propre fichier SQLite. Voir [Nexus partagé, serveur autonome et migration](docs/HEBERGEMENT.md) avant le démarrage. Une démo API locale est disponible avec `--demo` ; cette option ne peut pas écouter sur une adresse non locale.

Configurer une application Discord, un serveur de test et une URL HTTPS pour les interactions : [guide Discord](docs/DISCORD.md) et [connexion OAuth2](docs/DISCORD_OAUTH.md). Le bot n’a pas besoin de lire les messages. Les fiches existantes dans les salons sont à reprendre manuellement dans ce prototype.

Les membres sans overlay peuvent créer/modifier/consulter leurs fiches, créer/rejoindre les scènes et consulter les lieux directement dans Discord. Les carnets privés locaux restent réservés à l’application.

## Stockage et frontières

| Donnée | Emplacement |
|---|---|
| Fiches communautaires, lieux, scènes, permissions et présence | SQLite du service |
| Fiches personnelles et notes | `private.sqlite` sur le PC |
| Notes d’événement | `private.sqlite` sur le PC, dans l’onglet **Notes d’événement** |
| Identité active, zones OCR, apparence et positions de fenêtre | `settings.json` dans le profil local |
| Fiches publiques et session communautaire | En mémoire uniquement |
| Export du carnet actif | Fichier JSON choisi par l’utilisateur |

Sous Windows, la racine habituelle est `%LOCALAPPDATA%\NexusRP\NexusRP\data`, avec les sous-dossiers `local` (alpha), `demo` et `community`. **Options → Paramètres… → Données locales** indique le chemin effectivement utilisé. Une ancienne démo passée en profil sans exemples peut être reprise par l’alpha si aucun profil `local` n’existe encore.

L’export JSON contient seulement les fiches du carnet du personnage actif : il n’inclut ni les notes d’événement ni les réglages. Pour une sauvegarde complète, quitter Nexus puis copier le dossier du profil, notamment `private.sqlite` et `settings.json`. Voir les étapes de restauration dans le [guide alpha](docs/ALPHA.md).

Les données privées ne sont ni chiffrées ni synchronisées. Les sauvegardes des anciens réglages peuvent contenir un ancien jeton en clair. Ne pas partager le dossier de données ni les exports.

L’identité en jeu est fixe après création : serveur + nom exact. Les renommages, transferts, arbitrages de propriété et migrations de carnets restent à concevoir. Le serveur ne vérifie pas encore la possession réelle d’un personnage SWTOR ; la modération gère les contestations.

## Vérification et compilation

```sh
cargo fmt --all -- --check
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked --release --bin nexus-desktop --no-default-features --features desktop
```

La compilation du service seul n’embarque pas l’interface graphique. Les tests couvrent notamment l’isolation des carnets, les notes d’événement, l’import atomique, les invitations, les droits de modification, la modération, les codes à usage unique et les signatures Discord. Les contrôles Linux du workflow utilisent `--no-default-features --features server` ; Windows vérifie aussi le desktop.

## Documentation et contributions

- [Guide alpha Windows](docs/ALPHA.md) : démarrage, notes, sauvegarde et dépannage.
- [OCR Windows](docs/OCR.md) : réglage des deux zones et protocole d’essai en jeu.
- [Architecture et limites](docs/ARCHITECTURE.md) : modules, profils et frontières des données.
- [Service Discord de test](docs/DISCORD.md) : configuration et commandes communautaires.
- [Validation manuelle](docs/VALIDATION.md) : parcours alpha, démo et service communautaire.
- [Historique des vérifications](docs/BUILD-REPORT.md) : résultats datés et limites des contrôles passés.
- [Contribuer](CONTRIBUTING.md) : compilation, contrôles et préparation des distributions.

## Licence

Copyright (c) 2026 Andrea Ivaldi (Virlez) et les contributeurs de Nexus RP.

Le code et la documentation propres à Nexus RP sont sous **GNU GPL version 3 uniquement** (`GPL-3.0-only`) ; le texte complet est dans [LICENSE](LICENSE). La redistribution d’une version modifiée doit conserver la GPLv3 et fournir le code source correspondant selon ses conditions. L’usage commercial reste autorisé.

Les dépendances conservent leurs licences respectives. Cette licence ne couvre pas les marques ni les contenus de SWTOR ou Star Wars appartenant à des tiers. Nexus RP est un projet communautaire indépendant.

### Dés personnels Rollz

L’onglet **Dés · Rollz**, également accessible depuis **Dés** dans la mini-barre,
réutilise [Rollz Core v0.1.0](https://github.com/Virlez/rollz-core/releases/tag/v0.1.0) en Rust natif.
Les formules, favoris et les 30 derniers jets sont propres au personnage actif,
enregistrés dans `private.sqlite` sans envoi communautaire. La mini-barre affiche
le total pendant huit secondes sans restaurer la fenêtre ni prendre le focus.

Par défaut, le jet utilise le générateur cryptographique local (fonctionne sans Internet).
Un opérateur peut définir `NEXUS_ROLLZ_CONTACT` à un contact public approprié pour
permettre les modes RANDOM.ORG strict ou avec secours crypto, signalé par résultat.
Aucune adresse personnelle n’est intégrée. Les sauvegardes complètes du profil
incluent les dés ; l’export JSON du carnet privé ne les inclut pas.

### Rooms de dés indépendantes de Discord

Dans l'onglet **Dés · Rollz → Room**, crée une room ou rejoins-la avec un code
de dix caractères et un pseudo RP, sans compte Discord. **Copier l'invitation**
inclut l'origine du service pour les joueurs qui n'ont pas la même configuration.
Choisis **Lancer dans la room** pour un jet calculé côté serveur et visible par
ses participants ; **Lancer en privé** reste local. La mini-barre affiche aussi
les jets reçus des autres joueurs sans ouvrir la fenêtre principale.
Voir [Rooms : usage, confidentialité et recette](docs/ROLLZ_ROOMS.md).
