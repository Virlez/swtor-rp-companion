# Nexus RP — prototype Rust

[`v0.1.0-alpha.1` · Guide de démarrage Windows](docs/ALPHA.md). Pour construire le ZIP de cette alpha locale, exécuter `./scripts/build-alpha.ps1`. Le lancement de `nexus-desktop` sans argument ouvre l’alpha locale ; le client communautaire de développement reste accessible avec `--community`.

Compagnon communautaire pour le RP sur SWTOR. Application native `egui`, service `axum`, SQLite embarqué et interactions Discord. Aucun Python, aucun navigateur embarqué, aucune analyse vidéo continue.

**Prototype fonctionnel à valider en jeu, pas une version prête à distribuer à toute la communauté.** L’interface et le service partagent les mêmes règles métier. Le mode démo fonctionne sans serveur, sans Discord et sans connexion Internet.

## Essayer la démo

Installer [Rust stable](https://rustup.rs/), puis :

```sh
cargo run --locked --bin nexus-desktop -- --demo
```

Sous Windows, les exécutables précompilés sont produits par le workflow **Rust checks and Windows build**, onglet Actions du dépôt, après une exécution réussie. Télécharger l’artefact `nexus-windows-prototype`, extraire, puis lancer `demo.cmd`. Rust n’est pas nécessaire pour utiliser ces exécutables.

Le mode démo fournit deux personnages jouables, une fiche tierce, un lieu fictif avec menu, une scène publique et une scène privée inaccessible. Ses données sont séparées des données communautaires.

![Aperçu de la démo native](docs/preview.png)

L’overlay utilise une fenêtre sans bordure. Dans **Options**, l’opacité se règle de 45 à 100 % (78 % par défaut). Sous Windows, **Transparence Windows** est activée par défaut et applique le réglage à toute la fenêtre, texte compris. Désactive-la pour régler uniquement le fond si ton pilote graphique gère cette transparence. Les réglages sont conservés sur ce PC.

Déplace la fenêtre principale ou la mini-barre en glissant la zone du titre, à gauche des boutons. Nexus mémorise les deux positions séparément, y compris après fermeture. Redimensionne la fenêtre principale par la poignée en bas à droite. Clique sur **—** pour passer en mini-barre. **Lire la cible** rouvre la fenêtre après la capture, **Carnet** l’ouvre sur les fiches privées et **Ouvrir** rétablit l’écran en cours. **Options → Format compact** conserve l’interface complète dans une fenêtre plus petite.

![Format compact et menu d’opacité, capture hors jeu](docs/preview-compact.png)

## Parcours à essayer

1. Choisir **Asha Venn** comme personnage actif, puis **Kael Ordo** dans la liste.
2. Ouvrir **Mon carnet privé**, écrire une description et une note, puis enregistrer.
3. Passer sur **Darth Soryn** : il possède son propre carnet, initialement vide.
4. Créer une fiche privée pour un personnage absent de l’annuaire. Une fiche privée peut également coexister avec une fiche publique.
5. Ouvrir **Carnet…** pour exporter un carnet, puis le réimporter. Les fiches déjà présentes sont conservées.
6. Rejoindre la scène publique, consulter ses participants et le menu du lieu. La présence expire après quatre heures sans renouvellement.
7. Essayer la scène verrouillée : le contenu est protégé par les règles du service, pas seulement caché dans l’interface.

Les modifications du carnet sont aussi enregistrées au changement de cible, au changement de personnage et à la fermeture normale. Une panne du processus avant enregistrement peut perdre le texte en cours : utiliser le bouton Enregistrer.

## Ce qui est implémenté

- Fiches publiques : sections RP observable et hors RP séparées, publication immédiate, modification par le propriétaire.
- Modération : masquer/rétablir une fiche avec motif journalisé. Une modification par le propriétaire ne contourne pas le masquage.
- Scènes publiques et privées sur invitation ; leur titre reste visible, leur lieu, leur description et leurs participants restent protégés.
- Déclaration de présence par personnage, avec expiration ; un personnage participe à une scène à la fois.
- Carnets et fiches privées par personnage observateur ; stockage local uniquement, export/import JSON sans écrasement.
- Lieux et menus : création par la modération, modification par la modération ou les responsables désignés.
- Connexion de l’application avec un code Discord privé à usage unique (5 minutes) ; session de 24 heures.
- Réglage visuel de la zone OCR : cadre transparent, déplacement à la souris, huit poignées, validation/annulation et mémorisation locale.
- Sous Windows : raccourcis globaux, capture d’une petite zone configurée et OCR Windows natif, confirmation du nom avant recherche exacte.
- Interface compacte, fenêtre au-dessus du jeu et raccourci afficher/masquer. Pas d’injection dans le processus SWTOR.

## OCR et overlay Windows

Windows 10/11 avec une langue OCR installée est requis. Voir [le protocole OCR](docs/OCR.md).

1. Jouer en **fenêtré sans bordure**.
2. Cibler un personnage, puis ouvrir **Options → Paramètres… → Configurer la zone à la souris**.
3. Déplacer le cadre transparent sur le nom de la cible, ajuster ses bords ou ses coins, puis **Valider**. **Annuler** conserve le réglage précédent ; **Recentrer** permet de retrouver le cadre.
4. Utiliser **Ctrl+Alt+F**, confirmer/corriger le nom reconnu, puis consulter la fiche.
5. **Ctrl+Alt+O** ouvre l’interface principale depuis la mini-barre ou si Nexus est masqué. Appuie de nouveau pour masquer la fenêtre principale.

Pour définir le personnage que tu joues, ouvre **Mon personnage…** près du sélecteur **Je joue**. Saisis son nom et son serveur, ou clique sur **Lire mon nom en jeu** et règle le cadre sur ton propre nom. Vérifie le nom et le serveur, puis clique sur **Jouer ce personnage**. Une fiche communautaire qui t’appartient peut être sélectionnée ainsi. Un nouveau personnage reste sur ce PC et dispose de son propre carnet. Les présences en scène utilisent un personnage communautaire.

L’OCR reste local, sans image envoyée au serveur. Il utilise le moteur de Windows ; aucun modèle supplémentaire n’est téléchargé. La capture est ponctuelle et ne lit ni mémoire du jeu ni paquets réseau. Le nom doit correspondre exactement après normalisation Unicode et de casse, sur le serveur du personnage actif. Les accents ne sont pas supprimés.

**Limites :** les deux zones OCR, cible et personnage joué, sont lues à la demande. Pas de reconnaissance des noms flottants, pas de reconnaissance automatique des lieux, pas de garantie en plein écran exclusif. La fenêtre n’est pas transparente aux clics : utiliser le raccourci pour la masquer. Le cadre de réglage disparaît après validation/annulation. La capture/OCR, les raccourcis et le réglage sur écrans de DPI différents doivent encore être validés sous Windows avec SWTOR. Aucun chiffre d’impact FPS/RAM n’est promis.

## Service communautaire et Discord

```sh
cargo run --locked --no-default-features --features server --bin nexus-server
```

Par défaut : `127.0.0.1:8765`. Les données partagées sont dans `data/community.sqlite`. Une démo API locale est disponible avec `--demo` ; cette option ne peut pas écouter sur une adresse non locale.

Configurer une application Discord, un serveur de test et une URL HTTPS pour les interactions : [guide Discord](docs/DISCORD.md). Le bot n’a pas besoin de lire les messages. Les fiches existantes dans les salons sont à reprendre manuellement dans ce prototype.

Les membres sans overlay peuvent créer/modifier/consulter leurs fiches, créer/rejoindre les scènes et consulter les lieux directement dans Discord. Les carnets privés locaux restent réservés à l’application.

## Stockage et frontières

| Donnée | Emplacement |
|---|---|
| Fiches communautaires, lieux, scènes, permissions et présence | SQLite du service |
| Fiches personnelles et notes | `private.sqlite` sur le PC |
| Notes d’événement | `private.sqlite` sur le PC, dans l’onglet **Notes d’événement** |
| Identité active, cache des fiches publiques et session | `settings.json` sur le PC |
| Export du carnet actif | Fichier JSON choisi par l’utilisateur |

Sous Windows, les fichiers locaux sont sous `%LOCALAPPDATA%\NexusRP\NexusRP\data` ou le chemin indiqué dans Paramètres (le chemin dépend des conventions de la plateforme). Le mode démo utilise un sous-dossier distinct. Les données privées ne sont ni chiffrées ni synchronisées. Le jeton est stocké localement en clair pour ce prototype. Ne pas partager le dossier de données ni les exports.

L’identité en jeu est fixe après création : serveur + nom exact. Les renommages, transferts, arbitrages de propriété et migrations de carnets restent à concevoir. Le serveur ne vérifie pas encore la possession réelle d’un personnage SWTOR ; la modération gère les contestations.

## Vérification et compilation

```sh
cargo fmt --all -- --check
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked --release --bin nexus-desktop --no-default-features --features desktop
```

La compilation du service seul n’embarque pas l’interface graphique. Les tests couvrent notamment l’isolation des carnets, l’import atomique, les invitations, les droits de modification, la modération, les codes à usage unique et les signatures Discord.

Voir [l’architecture et les limites](docs/ARCHITECTURE.md) et [le protocole de validation](docs/VALIDATION.md).
