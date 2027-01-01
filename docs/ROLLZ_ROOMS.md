# Rollz dans Nexus : jets privés et rooms

## Pour les joueurs
- Dans la mini-barre, le bouton **Dés** ouvre le lanceur. Le constructeur propose des dés cliquables, quantité et modificateur, mode classique et expert, avantages, désavantages et **Pair/Impair**, ainsi qu'une formule directement éditable.
- **Favoris** : enregistrer la formule avec son mode, par personnage actif ; un clic charge le favori sans lancer automatiquement. **Historique** : consulter ou relire les 30 derniers jets.
- **Room** : choisir un nom de joueur (pseudo RP déclaratif, pas une identité Discord vérifiée). Créer une room ou coller le code d'invitation. Copier le code ou l'invitation complète (adresse du service + code). Aucun compte Discord ni fiche publique obligatoire. Des joueurs de Discord différents et des invités non liés peuvent jouer ensemble.
- Le bouton doré **Lancer en privé** n'envoie pas de jet au service communautaire ; le bouton turquoise **Lancer dans la room** fait calculer le jet par le serveur avec Rollz Core. Les participants consultent les derniers jets de leur room. Le générateur réellement utilisé est affiché (crypto système côté serveur dans ce MVP). En privé, le choix RANDOM.ORG strict ou avec secours crypto est disponible si un contact public approprié est configuré par l’opérateur.
- Réduire Nexus en mini-barre : les jets privés et les nouveaux jets de la room sont affichés pendant environ huit secondes. Polling toutes les quatre secondes environ tant que la room est active ; aucune fenêtre ne s'ouvre automatiquement. Le bouton **Dés** redonne accès au lanceur.

## Hébergement
Le serveur communautaire Nexus existant héberge aussi les rooms ; aucun état Discord n'est nécessaire aux invités des rooms. Le service reste à configurer comme indiqué dans le guide d'hébergement. La distribution peut définir `NEXUS_SHARED_URL` à la compilation ou `NEXUS_ROOM_URL` à l'exécution ; le joueur peut aussi saisir une origine HTTPS (HTTP réservé à localhost, pour les tests) ou coller une invitation complète. Deux serveurs Nexus distincts ne partagent pas leurs rooms.

- La base `dice-rooms.sqlite` est indépendante de toutes les guildes et de `private.sqlite`. Les invites sont générées aléatoirement (dix symboles), les codes et tokens stockés hachés ; chaque participant reçoit une session opaque propre à sa room. Elle n'ouvre aucun accès à la communauté Discord. Les noms sont déclaratifs, pas une preuve d'identité.
- Cap pilote : 50 rooms actives, 32 participants par room, 500 jets / 2 Mio d'historique serveur par room, 30 affichés sur le client ; cinq répétitions/cinq expressions/cent dés par formule. Les routes ont des limites globales et par session. Les rooms expirent après huit heures ; leurs références et résultats sont purgés au démarrage puis toutes les dix minutes, ainsi qu'aux créations/adhésions. Le créateur peut fermer la room après confirmation. Les membres peuvent quitter indépendamment.
- L'accès de l'invité ne dépend pas du Discord. **Ne partage le code qu'avec les personnes conviées** ; un détenteur du code peut rejoindre. Les sessions restent uniquement en mémoire côté client ; quitter l'application perd la session. Si le réseau est interrompu, n'applique pas automatiquement un nouveau jet : consulter l'historique avant de relancer. Identifiant de requête unique et déduplication serveur.
- Les limites globales et l'expiration réduisent les abus et la croissance du stockage. Avant d'ouvrir l'instance partagée à grande échelle, ajouter protection par IP fiable au frontal, mesures de charge et possibilité de verrouiller/renouveler les invitations. Les jets MJ secrets/aveugles, les rooms pérennes et la source RANDOM.ORG serveur restent hors MVP.

## Débit et reprise

Le service réserve le statut 401 aux sessions absentes, invalides ou expirées. Sur un quota dépassé, il répond 429 avec `Retry-After: 60`. En cas de panne temporaire du stockage, il répond 503 avec une référence d’incident. Le client conserve la session, attend respectivement 60 ou 15 secondes avant la prochaine lecture et ne relance aucun jet automatiquement.

Le plafond global de vérifications est calculé sur 40 opérations par minute et par place configurée (50 × 32 × 40). Les limites individuelles restent de 40 lectures et 20 jets par minute. Cette enveloppe tient compte des lectures périodiques et des jets. La capacité effective du volume doit être mesurée avant une ouverture à grande échelle.

## Protection des données
Les favoris, détails privés et historique privé restent sur la machine. Ils sont liés à l'observateur exact (profil Discord+origine+guilde+personnage ou personnage local). Aucun favori ni carnet privé n'est envoyé lors d'un jet partagé : seules la formule, le mode et un identifiant de requête sont transmis. Les noms déclarés et les jets partagés sont visibles des participants de la room, uniquement pendant sa durée de vie. Un utilisateur peut choisir la formule en privé ou dans la room ; aucun résultat privé n’est publié automatiquement. Les deux modes d'accès au serveur restent séparés.

## Rooms associées aux scènes et événements

Voir [Scènes RP, rooms et invités extérieurs](SCENES_ROOMS.md) pour les invitations de scène et le nouveau flux extensible d’événements.
