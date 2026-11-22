# Architecture du prototype

- `model.rs` : contrats partagés, normalisation Unicode NFC et casse.
- `store.rs` : règles métier et SQLite communautaire. Contrôles de propriété, modération et accès aux scènes.
- `notebook.rs` : SQLite local et export/import validé, transactionnel et sans écrasement.
- `api.rs` : API HTTP `axum`, authentification Bearer et taille des requêtes limitée.
- `discord.rs` : vérification des signatures et commandes/formulaires Discord.
- `desktop.rs` : interface native `egui/eframe`, appels réseau hors thread graphique. Le mode démo utilise les mêmes règles métier directement sur une base locale.
- `theme.rs` : palette, composants visuels et opacité des surfaces. Préférence locale compatible avec les anciens réglages. La transparence n’ajoute ni capture d’écran permanente, ni effet de flou, ni dépendance.
- `ocr.rs` : capture GDI en mémoire, OCR WinRT et raccourcis globaux Windows. Libération des handles par RAII. Pas de capture persistante.
- `calibration.rs` : cadre transparent de réglage, déplacement/redimensionnement natifs et conversion en pixels physiques. La saisie de coordonnées est un recours avancé. Le brouillon n’est enregistré qu’après validation.

L’observateur d’un carnet est identifié par service + compte Discord + identifiant de personnage actif. La cible est identifiée par serveur + nom normalisés. Cela permet une fiche privée sans inscription de la cible et sa coexistence avec une fiche publique créée ultérieurement.

L’application effectue des rafraîchissements explicites ; aucune synchronisation permanente ou analyse d’écran en boucle. L’interface est redessinée à la demande, sauf pendant une interaction/animation. La reconnaissance OCR masque temporairement la fenêtre pour éviter de se capturer elle-même.

## Périmètre volontairement limité

Pas de lecture de mémoire SWTOR, d’injection, d’automatisation de jeu ou d’accès aux messages privés Discord. La compatibilité avec les conditions applicables à SWTOR et les logiciels tiers doit être vérifiée avant distribution ; une architecture externe ne vaut pas autorisation de l’éditeur.

Pas de détection automatique de map, de PNJ, de proximité ou de participants non déclarés. Le lieu appartient à la scène et est sélectionné manuellement. Pas de synchronisation des données privées.

Le service utilise des opérations SQLite courtes directement dans les handlers ; cela convient à une expérimentation limitée, mais une montée en charge doit mesurer les contentions et déplacer le stockage vers une tâche dédiée si nécessaire. Les déploiements multi-instances et les migrations de schéma ne sont pas pris en charge.

## Avant une utilisation durable

- Vérifier les OCR, DPI, multi-écrans, raccourcis et modes d’affichage sur Windows/SWTOR.
- Mesurer les FPS, RSS, CPU au repos et latence de lecture ; comparer à SWTOR seul.
- Ajouter installation/désinstallation signées, mise à jour, stockage du jeton dans le coffre Windows et stratégie de récupération des données.
- Ajouter révocation des sessions/invitations, rafraîchissement d’appartenance Discord, limitation de débit et audit accessible à la modération.
- Prévoir fermeture/archivage des scènes, retrait de responsables, pagination Discord et traitement des changements d’identité en jeu.
- Sauvegarder les bases et tester leur restauration. Les exports JSON ne remplacent pas la sauvegarde des données communautaires.
