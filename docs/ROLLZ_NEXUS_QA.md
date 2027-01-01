# Nexus RP · recette des dés et des rooms (1 janvier 2027)

## Charte SBTM — utilisateur natif
Mission : vérifier que le chemin mini-barre / constructeur / favoris / moteur Rollz / invités de room ne mélange ni identités ni résultats privés et partagés. Timebox : 20 min ; exploration interactive effective sur Linux/Xvfb autour de 03:01–03:06 Paris, plus vérifications et retests automatisés. Profil local fictif Langer, trois favoris synthétiques, service HTTP loopback isolé, invité Écho indépendant de Discord. Rien exécuté sur une guilde réelle, pas de déploiement des rooms.

| Interruption / parcours | Observation et preuve |
|---|---|
| Ouvrir dés, cliquer Perception et lancer 4d6>=4 | Résultat calculé par Rollz Core, trois réussites sur les valeurs 4, 4, 5, 3. Capture réelle du lanceur. |
| Réduire l'overlay après un jet | Mini-barre montre trois réussites sans restauration automatique ; le bouton Dés rétablit le lanceur. |
| Créer une room via l'UI | Code et invitation copiables ; session réservée à cette room, sans connexion Discord. |
| Écho rejoint via HTTP avec uniquement le code et son pseudo | Deux participants, jet serveur 1d1+4 = 5. Polling de l'hôte, mini-barre réduite : « Jet : 5 · Écho ». Capture réelle. |
| Lancer le favori dans la room depuis l'UI | Le second événement apparaît dans l’historique vu par l’invité ; le jet privé précédent reste distinct. |
| Fermeture de room pendant le polling | Un clic peut coïncider avec la lecture et ne pas être pris en compte. Test natif/HTTP d'une action utilisateur pendant un poll rouge ; solution : une commande utilisateur mise en file, priorité après la lecture, aucun double lancement. Retest vert avec deux vrais clients loopback et fermeture révoquant les tokens. |
| Résultat affiché sous le constructeur initial | Détail initialement sous la ligne de flottaison. Mise en page compacte à deux colonnes, résultat et dés sur une carte lisible sans défilement pour un jet usuel. |
| Retour produit | Mode nommé « Pair/Impair » ; compteur réussi explicite (« 5 réussites »), y compris dans les raccourcis et pour un seuil inline. |

## Couverture et limites
Les captures sont des sorties réelles du binaire Linux dans un affichage virtuel, pas des maquettes. Les tests de parcours API utilisent la route HTTP et SQLite réelle, données fictives. Les opérations Discord réelles et Windows/SWTOR (focus, transparence, DPI, plusieurs moniteurs) restent à tester sur l'installateur de recette. Les rooms publiques ne sont pas déployées ; leur charge et le frontal de production restent à valider. Le serveur calcule actuellement ses jets de room via crypto système ; aucun service RANDOM.ORG réel n'a été sollicité par cette campagne.

## Vérification finale locale
- `cargo test --locked --all-targets` : 58 tests réussis sous Linux (10 de plus que la base locale), dont le client natif contre un serveur HTTP loopback réel.
- `cargo test --locked --no-default-features --features server --all-targets` : 29 tests réussis.
- Clippy avec `-D warnings` dans les deux configurations ; rustfmt ; compilation du binaire desktop.
- Contrôles de sécurité automatisés : codes indépendants de Discord, jeton de room refusé par l'API communautaire et inversement, jeton limité à la room, surnoms en double refusés, payload de résultat forgé refusé, déduplication d'identifiant de jet, invitations/accès expirés et suppression des données, fermeture réservée à l'hôte.
- Windows CI et installateur à vérifier séparément ; aucune fusion ni livraison publique.
