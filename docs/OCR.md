# Valider l’OCR sous Windows

Le prototype utilise l’OCR natif Windows via WinRT. Aucun appel PowerShell, aucun Python, aucun service OCR distant.

1. Vérifier qu’une langue avec reconnaissance optique est installée dans Windows (options de langue).
2. Lancer SWTOR en fenêtré sans bordure et sélectionner une cible avec un nom lisible dans son cadre.
3. Faire une capture d’écran pour relever les coordonnées physiques du rectangle contenant **seulement le nom**. Sur un écran à 150 %, ne pas confondre pixels physiques et dimensions logiques.
4. Entrer les quatre coordonnées dans Paramètres. Une zone de 2000 × 600 pixels maximum est autorisée ; quelques centaines de pixels sur quelques dizaines de pixels suffisent normalement.
5. Revenir au jeu, appuyer sur Ctrl+Alt+F et attendre la réapparition de l’interface.
6. Confirmer/corriger le nom. Seule une correspondance exacte sur le serveur du personnage actif est ouverte. En l’absence de fiche publique, le carnet privé reste disponible.

L’application ne connaît pas l’identité de la fenêtre au premier plan : le raccourci capture le rectangle configuré de l’écran courant, quel que soit son contenu. Déclencher la capture uniquement quand SWTOR est visible. Aucun pixel capturé n’est envoyé au service ou enregistré dans un fichier.

Tester accents, apostrophes, tirets, noms courts/longs, titres visibles, différentes tailles de texte, changement de cible, écran secondaire et changement de résolution. Le moteur n’a pas été entraîné sur la police SWTOR ; aucune fiabilité n’est garantie avant ces essais.

Le démarrage à froid de WinRT peut ajouter une latence. L’OCR ne tourne qu’à la demande et son moteur est libéré après l’appel. Une capture noire en plein écran exclusif doit conduire à utiliser le fenêtré sans bordure ou la recherche manuelle.
