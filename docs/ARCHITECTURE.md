# Architecture du prototype

## Modes et compilation

Le paquet Cargo `nexus-rp` est en version `0.1.0-alpha.2`. Les features par défaut activent `desktop` et `server`. La feature `desktop` seule suffit pour l’alpha et la démo ; `server` seule permet de compiler le service et l’outil d’enregistrement des commandes Discord sans interface graphique.

Le binaire `nexus-desktop` sélectionne son mode au lancement :

| Argument | Mode | Comportement |
|---|---|---|
| Aucun | `Alpha` | Profil local, aucun service, fonctions communautaires désactivées |
| `--demo` | `Demo` | Store SQLite local avec données fictives, sans serveur HTTP ni Discord |
| `--community` | `Community` | Appels HTTP au service, authentification par code Discord |

Les règles communautaires sont partagées entre le service et le Store utilisé par la démo. L’alpha utilise les carnets et identités locales ; elle ne charge pas les personnages communautaires et bloque les appels du client communautaire.

## Modules

- `model.rs` : contrats partagés, normalisation Unicode NFC et casse.
- `store.rs` : règles métier et SQLite communautaire. Contrôles de propriété, modération et accès aux scènes.
- `notebook.rs` : SQLite local et export/import validé, transactionnel et sans écrasement.
- `event_notes.rs` : interface des notes d’événement, liste, brouillon et sauvegarde locale via `Notebook`.
- `api.rs` : API HTTP `axum`, authentification Bearer et taille des requêtes limitée.
- `discord.rs` : vérification des signatures et commandes/formulaires Discord.
- `desktop.rs` : interface native `egui/eframe`, appels réseau hors thread graphique. Le mode démo utilise les mêmes règles métier directement sur une base locale.
- `window_state.rs` : suivi natif Windows des changements de taille, réduction, activation et DPI. Le rendu réconcilie les messages avec l’état réel de la fenêtre, suspend la transparence Windows pendant la reprise et recalcule le contour à la nouvelle taille. Les raccourcis et sauvegardes restent traités pendant la réduction.
- `updates.rs` : vérification des releases publiques GitHub sur un thread distinct, sans utiliser le jeton communautaire ni transmettre les données du profil. Comparaison SemVer et préférence locale de vérification au démarrage.
- `theme.rs` : palette, composants visuels et opacité des surfaces. Préférence locale compatible avec les anciens réglages. La transparence n’ajoute ni capture d’écran permanente, ni effet de flou, ni dépendance.
- `ocr.rs` : capture GDI en mémoire, OCR WinRT et raccourcis globaux Windows. Libération des handles par RAII. Pas de capture persistante.
- `calibration.rs` : cadre transparent de réglage, déplacement/redimensionnement natifs et conversion en pixels physiques. La saisie de coordonnées est un recours avancé. Le brouillon n’est enregistré qu’après validation.

## Profils et données privées

Les profils sont stockés sous la racine renvoyée par `directories::ProjectDirs` : `local` pour l’alpha, `demo` pour la démo et `community` pour le client communautaire. Sous Windows, cette racine est habituellement `%LOCALAPPDATA%\NexusRP\NexusRP\data`. Le chemin réel du profil est affiché dans les paramètres. Si `local` n’existe pas et qu’un ancien profil `demo` est marqué sans exemples, l’alpha reprend ce profil pour conserver ses carnets.

Chaque profil contient `private.sqlite` et `settings.json`. Le profil de démo possède aussi `demo.sqlite`. Le service ouvre une base indépendante par guilde configurée. Voir [le guide de reprise](HEBERGEMENT.md) pour les anciennes bases.

Pour un personnage local, l’observateur du carnet est son identifiant local. Pour un personnage communautaire, il est identifié par origine + guilde + compte Discord + identifiant de personnage actif ; en démo, le service est remplacé par le préfixe `demo`. La cible est identifiée par serveur + nom normalisés. Cela permet une fiche privée sans inscription de la cible et sa coexistence avec une fiche publique créée ultérieurement.

Les notes d’événement sont stockées dans une table distincte de `private.sqlite`. Elles sont communes au profil et ne sont pas filtrées par personnage. L’export JSON ne contient que les fiches du carnet actif ; il exclut les notes d’événement et les réglages. Une sauvegarde complète se fait application fermée en copiant le dossier du profil.

L’application effectue des rafraîchissements explicites ; aucune synchronisation permanente ou analyse d’écran en boucle. L’interface est redessinée à la demande, sauf pendant une interaction/animation. La reconnaissance OCR masque temporairement la fenêtre pour éviter de se capturer elle-même.

Les deux cadres OCR, cible et personnage joué, sont enregistrés séparément. L’alpha Windows propose un assistant au premier lancement si leur configuration est incomplète. Les positions de la fenêtre principale et de la mini-barre sont également conservées séparément dans `settings.json`.

## Périmètre volontairement limité

Pas de lecture de mémoire SWTOR, d’injection, d’automatisation de jeu ou d’accès aux messages privés Discord. La compatibilité avec les conditions applicables à SWTOR et les logiciels tiers doit être vérifiée avant distribution ; une architecture externe ne vaut pas autorisation de l’éditeur.

Pas de détection automatique de map, de PNJ, de proximité ou de participants non déclarés. Le lieu appartient à la scène et est sélectionné manuellement. Pas de synchronisation des données privées.

Le service utilise des opérations SQLite courtes directement dans les handlers ; cela convient à une expérimentation limitée, mais une montée en charge doit mesurer les contentions et déplacer le stockage vers une tâche dédiée si nécessaire. Les déploiements multi-instances et les migrations de schéma ne sont pas pris en charge.

## Avant une utilisation durable

- Vérifier les OCR, DPI, multi-écrans, raccourcis et modes d’affichage sur Windows/SWTOR.
- Mesurer les FPS, RSS, CPU au repos et latence de lecture ; comparer à SWTOR seul.
- Signer l’application et l’installateur, compléter l’installation manuelle des mises à jour, définir une stratégie de récupération des données.
- Ajouter révocation des invitations, rafraîchissement d’appartenance Discord et audit accessible à la modération.
- Prévoir fermeture/archivage des scènes, retrait de responsables, pagination Discord et traitement des changements d’identité en jeu.
- Sauvegarder les bases et tester leur restauration. Les exports JSON ne remplacent pas la sauvegarde des données communautaires.

## Frontières communautaires

Le registre chargé au démarrage associe chaque identifiant autorisé à un Store. Le préfixe du code ou du Bearer sélectionne une entrée en temps constant. Le hachage du secret complet doit ensuite correspondre dans cette base. Les rôles proviennent uniquement de l’interaction signée en cours. Les routes HTTP de modération, création de lieu et nomination de responsable sont désactivées.

Le rafraîchissement lit /me, /characters/mine, /scenes et /places. GET /characters?q=…&page=0 retourne au plus 25 résumés. GET /characters/{id} et /characters/exact?server=…&name=… vérifient la visibilité à chaque consultation. Les résultats restent en mémoire. Changer de session remplace le canal de réponses, invalide le contexte partagé et sauvegarde le carnet. L’OCR confirmé effectue un rapprochement local. Une recherche distante exige une action explicite.
