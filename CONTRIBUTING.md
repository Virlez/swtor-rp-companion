# Contribuer à Nexus RP

Nexus RP `0.1.0-alpha.2` propose une alpha locale Windows. Le service communautaire et Discord restent des parcours de développement. Voir le [README](README.md) pour choisir entre l’alpha, la démo et le client `--community`.

## Préparer l’environnement

Installer [Rust stable avec Cargo](https://rustup.rs/), Rustfmt et Clippy. Sous Windows x64, utiliser la cible `x86_64-pc-windows-msvc` avec les outils de compilation C++ de Visual Studio et le SDK Windows. SQLite est compilé avec le projet ; aucun service SQLite externe n’est nécessaire.

Conserver `Cargo.lock` et utiliser `--locked` pour reproduire les versions des dépendances. Aucun fichier `.env` n’est chargé automatiquement. Pour le serveur et Discord, suivre le [guide de configuration](docs/DISCORD.md).

## Vérifier une modification

Sur Windows, comme dans le workflow du dépôt :

```sh
cargo fmt --all -- --check
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
```

Pour vérifier uniquement le service, sans dépendances graphiques, notamment sous Linux :

```sh
cargo test --locked --no-default-features --features server --all-targets
cargo clippy --locked --no-default-features --features server --all-targets -- -D warnings
```

Les tests automatisés ne remplacent pas les [essais manuels](docs/VALIDATION.md) de l’overlay, de l’OCR et des interactions Discord. Pour un contrôle sans service ni compte Discord, lancer la démo :

```sh
cargo run --locked --bin nexus-desktop -- --demo
```

## Proposer une contribution

Décrire le problème, le comportement obtenu et les vérifications effectuées dans la pull request. Ajouter un test quand une règle métier ou une frontière de données change ; mettre à jour le guide concerné quand un parcours utilisateur change.

Pour un problème d’overlay ou d’OCR, préciser la version de Nexus, le mode de lancement, Windows, la résolution, l’échelle DPI, le nombre d’écrans et les étapes de reproduction. Pour un problème communautaire, préciser aussi la réponse du service. Masquer les noms privés et ne joindre ni jeton, ni base SQLite personnelle, ni export de carnet.

Les contributions intégrées au projet doivent pouvoir être distribuées sous la GPLv3 du dépôt. Conserver les attributions et les licences des éléments tiers ajoutés.

## Construire une distribution Windows

```powershell
./scripts/build-alpha.ps1
```

Le script compile le desktop en mode release pour Windows x64 MSVC, le renomme `Nexus.exe`, puis produit le ZIP de l’alpha et son SHA-256 sous `target/alpha-release`. L’archive inclut `DEMARRAGE.md`, `LICENSE` et `Nexus-RP-source.zip`. Cette dernière contient les sources du projet présentes dans le dossier de travail, `Cargo.toml`, `Cargo.lock`, les tests, les scripts et la documentation. Pour la reconstruire, extraire les sources puis exécuter la même commande depuis leur racine.

Le workflow GitHub construit séparément l’artefact `nexus-windows-prototype`, avec les trois exécutables, `demo.cmd`, la documentation, la licence et une archive des sources du projet.

### Installateur et futures mises à jour

Avec [Inno Setup 6](https://jrsoftware.org/isdl.php) installé, exécuter `./scripts/build-installer.ps1`. Si le compilateur n’est pas trouvé automatiquement, passer `-IsccPath 'C:\chemin\ISCC.exe'`. Le script construit le ZIP portable puis l’installateur `Nexus-RP-<version>-windows-x64-setup.exe` et leurs sommes SHA-256 dans `target/alpha-release`. `-SkipBuild` réutilise un exécutable déjà compilé pour la cible MSVC ; il doit correspondre aux sources du dossier de travail. L’icône Windows et celle de la barre des tâches sont intégrées au binaire ; leurs sources sont dans `assets`, avec un script de régénération optionnel utilisant Pillow.

Conserver l’`AppId`, le mode d’installation par utilisateur et l’architecture définis dans `packaging/nexus.iss` : les nouveaux installateurs doivent retrouver le dossier et l’entrée de désinstallation existants. Les profils utilisateurs restent hors du dossier d’installation et ne sont pas supprimés à la désinstallation.

Pour publier une version détectable par l’overlay, incrémenter la version dans `Cargo.toml`, actualiser `Cargo.lock` et le guide, puis construire et joindre le paquet à une release publique du dépôt. Le tag doit correspondre à la version Cargo, avec un préfixe `v` facultatif. Garder les noms `Nexus-RP-<version>-windows-x64-setup.exe` et/ou `Nexus-RP-<version>-windows-x64.zip`. Les brouillons, les tags non sémantiques et les releases sans paquet Windows prêt sont ignorés. La vérification compare les versions des 100 dernières releases listées, y compris les préversions pour une application alpha/bêta ; une application stable ignore les préversions. La page GitHub s’ouvre après action de l’utilisateur, puis l’installation reste manuelle.

Avant redistribution, fournir le code source correspondant à la version binaire, ses scripts de compilation et les sources et mentions des dépendances requises par leurs licences et la GPLv3. L’archive des sources du projet ne contient pas les sources téléchargées par Cargo ; `Cargo.lock` fixe leurs versions. Préparer également ces sources tierces pour une distribution conforme. Les sources ne doivent contenir ni secrets ni données personnelles. Le texte de référence est la [GPLv3](LICENSE), notamment ses articles 1 et 6 pour le code source correspondant et les binaires.
