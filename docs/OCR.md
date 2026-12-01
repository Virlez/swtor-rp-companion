# Valider l’OCR sous Windows

Le prototype utilise l’OCR natif Windows via WinRT. Aucun appel PowerShell, aucun Python, aucun service OCR distant.

## Premier réglage dans l’alpha

Au premier lancement de l’alpha Windows, l’assistant propose le cadre du personnage joué, puis celui de la cible. Chaque étape peut être reportée. **Options → Assistant OCR…** permet de reprendre le parcours. La saisie manuelle des noms reste possible sans OCR.

## Ajuster et tester le cadre de cible

1. Vérifier qu’une langue avec reconnaissance optique est installée dans Windows (options de langue).
2. Lancer SWTOR en fenêtré sans bordure et sélectionner une cible avec un nom lisible dans son cadre.
3. Ouvrir **Options → Paramètres… → Configurer la zone à la souris**. L’application se réduit à un panneau de réglage et affiche un cadre transparent au-dessus du jeu.
4. Glisser le **centre du cadre** pour le déplacer. Tirer un des **quatre bords ou quatre coins** pour le redimensionner. Encadrer **seulement le nom**, sans titre ni nom de guilde.
5. Cliquer **Valider** ou appuyer sur **Entrée**. La zone est enregistrée sur ce PC et réutilisée au prochain lancement. **Annuler / Échap** conserve la zone précédente ; **Recentrer le cadre** permet de retrouver un cadre égaré. La fenêtre principale retrouve ensuite sa taille.
6. Utiliser **Déplacer / redimensionner la zone** pour adapter le réglage à une autre disposition de l’interface. La saisie de coordonnées reste accessible dans **Avancé**, mais n’est pas nécessaire pour le parcours normal.
7. Revenir au jeu, appuyer sur Ctrl+Alt+F et attendre la réapparition de l’interface.
8. Confirmer/corriger le nom. La recherche utilise une correspondance exacte sur le serveur du personnage actif. Dans l’alpha locale, elle ouvre le parcours de fiche privée ; les fiches publiques restent désactivées. En mode communautaire ou démo, le carnet privé reste disponible en l’absence de fiche publique.

Pendant le réglage, le cadre intercepte les clics pour être manipulé ; il disparaît après validation ou annulation. Le jeu reste visible à travers son centre. Le panneau de réglage peut être déplacé par son titre s’il gêne. Le raccourci de lecture OCR est suspendu pendant cette étape. Aucune capture continue n’est effectuée.

![Capture réelle du panneau et du cadre de réglage, hors jeu](ocr-setup.png)

## Cadre du personnage joué

Pour le personnage joué, ouvrir **Mon personnage… → Lire mon nom en jeu** et régler le cadre sur son propre nom dans SWTOR s’il ne l’est pas déjà. Après validation, relancer la lecture, vérifier le nom et le serveur et cliquer sur **Jouer ce personnage**. Le même formulaire accepte la saisie manuelle. Les deux zones sont mémorisées séparément et le raccourci **Ctrl+Alt+F** continue de lire la cible.

## Limites et mesures

Chaque zone peut mesurer jusqu’à 2000 × 600 pixels physiques. Sous Windows, les coordonnées sont lues directement sur la zone cliente de la fenêtre pour tenir compte du DPI et des écrans à coordonnées négatives. Réajuster les cadres après un changement de résolution, de mise à l’échelle ou de disposition de l’interface. Le comportement sur plusieurs écrans de DPI différents reste à confirmer avec SWTOR.

L’application ne connaît pas l’identité de la fenêtre au premier plan : le raccourci capture le rectangle configuré de l’écran courant, quel que soit son contenu. Déclencher la capture uniquement quand SWTOR est visible. Aucun pixel capturé n’est envoyé au service ou enregistré dans un fichier.

Tester accents, apostrophes, tirets, noms courts/longs, titres visibles, différentes tailles de texte, changement de cible, écran secondaire et changement de résolution. Le moteur n’a pas été entraîné sur la police SWTOR ; aucune fiabilité n’est garantie avant ces essais.

Le démarrage à froid de WinRT peut ajouter une latence. L’OCR ne tourne qu’à la demande et son moteur est libéré après l’appel. Une capture noire en plein écran exclusif doit conduire à utiliser le fenêtré sans bordure ou la recherche manuelle.
