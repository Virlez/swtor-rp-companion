# Historique des vérifications

Les résultats ci-dessous décrivent les versions et environnements de leurs dates respectives. Ils ne constituent pas une validation en jeu de l’alpha Windows actuelle. Pour les essais à effectuer sur `0.1.0-alpha.2`, suivre le [protocole de validation](VALIDATION.md).

## Installateur et reprise du rendu — 1er décembre 2026

Version `0.1.0-alpha.2`, Windows x64 MSVC, Inno Setup 6.7.4.

- `cargo fmt --all -- --check` : réussi.
- `cargo test --offline --locked --all-targets` : **40 tests réussis**, dont sept tests de suivi des transitions Windows, un test du véritable rendu et sept tests de sélection des mises à jour et de gestion de leur état.
- `cargo clippy --offline --locked --all-targets -- -D warnings` : réussi.
- Test de rendu hors écran avec un profil temporaire : vraie réduction Windows, restauration, changements de dimensions, passage en mini-barre et retour, puis retour par un événement de raccourci injecté dans la file de test. Dimensions, pixels et remise à zéro de la transparence Windows contrôlés. Aucun raccourci global enregistré, aucun accès réseau ni carnet personnel utilisé.
- Contrôle de sensibilité du test : retrait temporaire de la récupération native, échec attendu à la première restauration, puis remise en place de la correction. Le code livré conserve la récupération.
- Comparaison SemVer des préversions, refus des brouillons et des paquets Windows incomplets, absence de rétrogradation, prise en compte des réglages et erreurs de vérification : couverts par les tests.

Le test OpenGL vérifie le rendu de l’application et la transition native de transparence ; il ne remplace pas l’essai du compositeur Windows sur chaque pilote, du multi-écran, des changements de DPI ni de l’OCR en jeu. La mise à jour ouvre la page GitHub puis laisse l’utilisateur lancer le nouvel installateur.

Le runner GitHub Windows ne fournit pas OpenGL 2.0 par défaut : le workflow configure Mesa pour exécuter le test graphique. Ce pilote de test n’est pas inclus dans les distributions de Nexus. Les événements de raccourci transportent l’état réduit observé avant le réveil natif, afin que le retour par raccourci ne masque pas immédiatement la fenêtre restaurée.

## Documentation et licence — 30 novembre 2026

Environnement Windows x64, Cargo et Rust 1.99.1, cible `x86_64-pc-windows-msvc`.

- Documentation alignée sur l’alpha locale, les profils séparés, les notes d’événement et les parcours de développement communautaires.
- Licence `GPL-3.0-only` déclarée dans Cargo ; texte officiel GNU GPLv3 ajouté dans `LICENSE`.
- `cargo fmt --all -- --check` : réussi.
- `cargo metadata --offline --locked --no-deps --format-version 1` : réussi ; version et licence vérifiées.
- Liens locaux des huit documents Markdown et syntaxe du script PowerShell : vérifiés.
- `scripts/build-alpha.ps1`, avec Cargo hors ligne : compilation release et création du ZIP réussies.
- ZIP alpha : présence de `Nexus.exe`, `DEMARRAGE.md`, `LICENSE` et `Nexus-RP-source.zip` vérifiée ; binaire et 32 fichiers de l’archive des sources comparés au dossier de travail par SHA-256. Somme du ZIP vérifiée.

La suite de tests métier/API et les essais manuels Windows/SWTOR n’ont pas été relancés pour cette mise à jour de documentation, métadonnées et packaging. Les sources des dépendances téléchargées par Cargo ne sont pas incluses dans l’archive des sources du projet ; leur préparation avant redistribution est décrite dans `CONTRIBUTING.md`.

## Vérifications du 16 novembre 2026

Environnement de développement Linux, Rust stable 1.100.0. Cible Windows `x86_64-pc-windows-gnu` ; compilation croisée avec MinGW.

Vérifications effectuées :

- `cargo fmt --all -- --check` : réussi.
- Tests métier et API, features `server` : **14 réussis** (11 métier, 3 API/Discord).
- Réglage visuel OCR : **6 tests supplémentaires réussis** (huit poignées, centre déplaçable, DPI, coordonnées négatives, limites et recentrage). Soit **20 tests** avec les features par défaut.
- Vérification Clippy de toutes les cibles Windows avec `-D warnings` : réussie.
- Application native lancée en démo sous Linux dans un affichage X11 virtuel : consultation d’une fiche, ouverture du carnet, écriture locale et consultation d’une scène avec menu observées.
- Essai HTTP du serveur démo : trois fiches et deux scènes retournées ; consultation de la scène privée par le compte non invité refusée avec HTTP 403.
- Réglage visuel lancé sous X11 avec gestionnaire de fenêtres : déplacement du cadre, redimensionnement par coin, enregistrement, restauration après relance et annulation sans modification du réglage précédent vérifiés. Ce contrôle hors jeu ne valide pas le comportement Windows/SWTOR.

L’aperçu `preview.png` est une capture réelle de l’application native. Le paquet Windows provient d’une compilation croisée ; son exécution sous Windows n’a pas été testée dans cet environnement.

Restent à valider : capture/OCR dans SWTOR, restauration de fenêtre par raccourci sous Windows, réglages DPI et multi-écrans, performances FPS/RAM, configuration réelle des interactions Discord et signature/installation des exécutables. Les tests de signatures utilisent des requêtes de test signées, pas un serveur Discord réel.

Le workflow GitHub de la version initiale (`07c743f`) a réussi, y compris tests, Clippy et compilation Windows native. Les modifications déclenchent à nouveau ce workflow. Aucun hébergement communautaire ou serveur Discord n’a été configuré automatiquement.

## Refonte de l’interface — 22 novembre 2026

- **22 tests réussis** avec les features par défaut : 20 tests existants, plus la compatibilité des anciens réglages et les limites d’opacité.
- Clippy de toutes les cibles Windows, avec `-D warnings` : réussi.
- Vérification visuelle native sous Linux/X11 sur un fond de test clair : transparence, sélection d’une fiche, carnet privé, petites dimensions et commandes de fenêtre.
- Un changement d’opacité par le curseur a été enregistré, et une note a été sauvegardée depuis la nouvelle interface.
- Les captures `preview.png` et `preview-compact.png` montrent l’application réelle, hors SWTOR.

Ces contrôles ne remplacent pas un essai Windows dans SWTOR. La lisibilité dépend du décor et du niveau d’opacité choisi ; aucun nouveau chiffre de consommation mémoire ou de FPS n’a été mesuré.
