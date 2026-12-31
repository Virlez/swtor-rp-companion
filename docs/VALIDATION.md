# Validation manuelle de Nexus RP

Noter la version, le mode de lancement, Windows, la résolution, l’échelle DPI et le nombre d’écrans pour chaque essai. Utiliser des profils et comptes de test. L’[historique des vérifications](BUILD-REPORT.md) distingue les contrôles déjà effectués des essais restant à faire.

## Alpha locale : parcours principal

- Lancer `Nexus.exe` ou `nexus-desktop` sans argument, sans service ni compte Discord. Vérifier que les commandes communautaires restent désactivées et marquées **Soon**.
- Sur un profil neuf Windows, suivre l’assistant OCR : personnage joué puis cible. Reporter une étape, reprendre via Options et vérifier la mémorisation après relance.
- Créer deux personnages locaux, choisir le personnage actif et créer des fiches privées sur un même serveur. Vérifier que les carnets sont distincts.
- Saisir une cible à la main puis la lire par OCR ; vérifier le nom et le serveur avant d’enregistrer sa fiche privée.
- Modifier une fiche, changer de cible puis de personnage, fermer et relancer : retrouver les données du bon carnet.
- Exporter/réimporter le carnet actif ; vérifier que les fiches existantes ne sont pas remplacées.
- Créer deux notes d’événement, enregistrer, changer de note puis de personnage. Vérifier que les notes sont communes au profil, conservées après relance et absentes de l’export JSON du carnet.
- Fermer par le bouton de titre, annuler puis confirmer. Vérifier que la fermeture confirmée conserve les modifications en cours des fiches et notes d’événement.
- Application fermée, sauvegarder le profil puis vérifier sa restauration dans un profil de test. Conserver une copie du profil d’origine.

## Overlay et fenêtre

- Régler l’opacité dans Options et retrouver le réglage après relance. Essayer un fond clair et sombre. Avec **Transparence Windows**, le texte et le fond s’estompent ensemble ; sans cette option, seul le fond doit changer si le pilote le permet.
- Déplacer la fenêtre par sa zone de titre, la réduire, la redimensionner et activer le format compact. Vérifier la présence des commandes et le défilement des cartes aux petites dimensions.
- Déplacer la mini-barre puis la fenêtre principale ; relancer et retrouver leurs positions distinctes.
- Vérifier **Ctrl+Alt+O** depuis la mini-barre et après masquage, puis **Ctrl+Alt+F** depuis le jeu et le retour à l’interface après capture.

## Installation et mise à jour

- Installer le paquet `…-setup.exe` sans élévation. Vérifier l’icône Nexus dans le menu Démarrer, sur le Bureau si la tâche est cochée, dans la barre des tâches et dans la liste des applications installées.
- Enregistrer des données de test, fermer Nexus puis installer une version suivante : vérifier la réutilisation du dossier, une seule entrée de désinstallation, les raccourcis et la conservation des carnets, notes, identités et réglages OCR.
- Désinstaller dans un profil de test et vérifier que les données personnelles restent présentes ; réinstaller et retrouver les données.
- Dans Options, lancer une vérification manuelle ; hors connexion, vérifier le message dans les paramètres et la disponibilité du carnet/OCR. Désactiver la recherche au démarrage, relancer et retrouver ce réglage.
- Avec une release publique plus récente munie du paquet Windows attendu, vérifier le bandeau, le lien vers la bonne release et **Plus tard**. Une nouvelle recherche doit pouvoir réafficher le bandeau. Aucun téléchargement ni lancement d’installateur ne doit se produire sans action de l’utilisateur.

## Régressions de rendu Windows

Les tests automatisés `window_state` couvrent réduction/restauration sans image intermédiaire, dimensions nulles, retour bureau/Alt+Tab, changements rapides de taille, DPI/écran et 100 cycles successifs. Un test Windows supplémentaire envoie de vrais messages natifs dans une fenêtre invisible et vérifie aussi la destruction du suivi.

Le test `real_overlay_pixels_survive_minimize_restore_resize_and_mini_bar` lance le véritable overlay hors écran avec un profil temporaire, sans réseau ni raccourcis globaux. Il contrôle les pixels OpenGL, les dimensions et la réinitialisation réelle de la transparence Windows après réduction/restauration, redimensionnement, mini-barre et retour par un événement de raccourci injecté. Il nécessite un bureau Windows avec OpenGL disponible ; la CI Windows utilise Mesa. Le test doit échouer à la restauration si la récupération native est retirée.

- Avec **Transparence Windows**, réduire depuis la barre des tâches ou le menu système, puis restaurer. Répéter dix fois et vérifier l’absence de texture étirée, de fenêtre noire persistante ou de décalage des clics.
- Alterner entre Nexus et le bureau/autre application, puis revenir ; essayer aussi le raccourci de masquage Nexus. Vérifier le texte, l’opacité, le carnet et les boutons après chaque retour.
- Redimensionner plusieurs fois par la poignée, passer en format compact, réduire en mini-barre puis rouvrir. Refaire une réduction Windows depuis chaque format. Vérifier les proportions et les positions de fenêtre après relance.
- Refaire ces essais avec **Transparence Windows** désactivée, puis avec deux écrans et un changement d’échelle DPI.

## Démo sans service

Lancer `nexus-desktop --demo` ou `demo.cmd`. Les exemples et leur stockage sont distincts du profil alpha neuf.

- Suivre le parcours Asha Venn / Kael Ordo du README, puis sélectionner Darth Soryn et vérifier l’isolation des carnets.
- Ouvrir la scène publique et le menu du lieu ; refuser l’accès à la scène privée sans invitation.
- Vérifier que le mode fonctionne sans serveur HTTP ni connexion Discord.

## Prototype communautaire

Lancer le service et le client `nexus-desktop --community`, puis configurer une application Discord dédiée selon le [guide Discord](DISCORD.md).

- Créer une fiche depuis Discord, la modifier puis la retrouver dans l’application après Actualiser.
- Vérifier la séparation RP / hors RP.
- Créer une fiche privée pour une cible sans fiche puis pour une cible avec fiche ; vérifier qu’aucune donnée privée n’apparaît côté serveur.
- Écrire des notes différentes avec deux personnages actifs, fermer et relancer l’application.
- Exporter/réimporter un carnet ; vérifier que les fiches existantes ne sont pas remplacées.
- Créer une scène publique, une scène privée, inviter un second compte ; vérifier liste, consultation et inscription avec et sans invitation.
- Masquer une fiche, la modifier comme propriétaire ; vérifier qu’elle reste masquée.
- Modifier un lieu comme responsable et refuser la même action à un autre membre.
- Couper le service : consulter le cache et conserver les notes locales ; rétablir le service puis actualiser.
- Vérifier qu’aucun carnet ni aucune note d’événement de l’alpha n’apparaît automatiquement dans le profil communautaire.

## Mesures Windows / SWTOR

Avant les mesures, vérifier le réglage visuel : ouvrir le cadre, le déplacer par son centre, essayer les huit poignées, valider, relancer et retrouver le même rectangle. Déplacer à nouveau, annuler et vérifier que les coordonnées précédentes sont conservées. Tester Entrée, Échap, la fermeture du panneau, le recentrage et un ancien écran débranché. Répéter à 100 %, 125 %, 150 % et sur un écran secondaire, puis comparer la zone visible avec les pixels reconnus.

Utiliser une même scène et les mêmes réglages graphiques pour comparer : SWTOR seul, application au repos, fenêtre masquée, lecture OCR répétée. Relever FPS moyen et minima, RSS du processus, CPU au repos, délai OCR à froid puis à chaud. Faire plusieurs essais sur une configuration modeste et une configuration confortable.

Le but est de décider sur mesures si l’approche reste acceptable pour la communauté ; aucune limite de RAM ou de perte de FPS n’a encore été contractualisée. La compilation réussie et les tests métier ne valident pas le comportement du jeu ou de Windows.

## Pilote multicommunautaire

Utiliser des données fictives et des serveurs de test. Suivre [le guide opérateur](HEBERGEMENT.md). Tester l’alpha locale et la démo avant de passer à `--community`.

- Sous Windows, saisir un brouillon dans le carnet de A, changer pour B sur le même hôte, puis pour une instance personnalisée. Vérifier l’hôte et le nom affichés, le retour au bon carnet, la conservation des profils locaux et l’absence de fiche publique au redémarrage. Vérifier aussi les raccourcis, la confirmation OCR et la mini-barre pendant un rafraîchissement.
- Dans Discord, vérifier le PING, le refus des MP et d’une guilde inconnue, puis la création par formulaire et la recherche du même personnage dans A et B. Ouvrir un formulaire de lieu, retirer le rôle et vérifier le refus à la soumission. Masquer dans A, actualiser les deux clients et contrôler les présences. Rétablir avec l’identifiant. Révoquer dans A et vérifier que le code et la session de B restent valides.
- Sur Railway, inspecter le montage réellement utilisé, les droits du processus, le HTTPS et le contrôle de santé. Redéployer avec le même volume puis restaurer une sauvegarde dans une instance isolée. Vérifier les comptes et les données de chacune des guildes. Ne jamais copier le carnet local vers le volume.
