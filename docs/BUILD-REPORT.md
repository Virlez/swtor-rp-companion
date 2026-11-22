# Vérifications du 16 novembre 2026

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
