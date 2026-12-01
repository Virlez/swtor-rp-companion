# Nexus RP 0.1.0-alpha.2

Alpha Windows avec installateur, proposition de mise à jour et correction du rendu après réduction/restauration. La connexion Discord, les fiches publiques, les scènes et les lieux communautaires sont désactivés et marqués **Soon**.

## Démarrer

1. Lance l’installateur **Nexus-RP-…-windows-x64-setup.exe**, puis ouvre **Nexus RP** depuis le menu Démarrer ou le raccourci Bureau. L’installation concerne ton compte Windows et ne demande pas les droits administrateur. Avec le ZIP portable, extrais tous les fichiers dans un dossier puis lance **Nexus.exe**. L’alpha fonctionne sans serveur et sans compte Discord.
2. Mets SWTOR en **fenêtré sans bordure**. L’assistant OCR propose deux cadres. Place le premier autour de ton propre nom en jeu, puis le second autour du nom d’un personnage ciblé. Glisse le centre de chaque cadre pour le déplacer et tire un bord ou un coin pour le redimensionner. Clique sur **Valider** après chaque réglage.
3. Dans **Mon personnage…**, saisis ton nom et ton serveur, ou utilise **Lire mon nom en jeu** après avoir placé le premier cadre.
4. Utilise **Ctrl+Alt+F** pour lire le nom d’une cible et **Ctrl+Alt+O** pour afficher ou masquer l’overlay. Le bouton **—** réduit Nexus en mini-barre.

Tu peux passer une étape ou reporter le réglage. **Options → Assistant OCR…** permet de le reprendre. L’OCR utilise une langue de reconnaissance installée sous Windows 10 ou 11. Tu peux aussi saisir les noms à la main.

## Carnets et notes

- Sélectionne ton personnage dans **Je joue**. Chaque personnage a son carnet privé.
- Recherche une cible par son nom exact et son serveur, ou utilise **Lire la cible**. Une fiche privée peut être créée même sans fiche publique.
- Dans **Mon carnet privé**, enregistre la description et tes notes. **Carnet…** permet d’exporter les fiches du personnage actif et de les réimporter sans remplacer celles déjà présentes.
- L’onglet **Notes d’événement** contient des notes avec titre et texte. Elles sont communes au profil local : changer de personnage ne les change pas. Utilise **Enregistrer** après la saisie ; changer de note enregistre aussi le brouillon en cours.

Les modifications des fiches privées sont aussi enregistrées au changement de cible ou de personnage. La fermeture normale sauvegarde les fiches et les notes d’événement en cours. Une panne peut perdre le texte non enregistré.

## Fenêtre et raccourcis

Déplace la fenêtre ou la mini-barre par la zone du titre. Leurs positions sont mémorisées séparément. La poignée en bas à droite redimensionne la fenêtre ; **Options → Format compact** conserve l’interface complète dans un format plus petit.

**Ctrl+Alt+O** ouvre la fenêtre principale depuis la mini-barre ou si Nexus est masqué ; un nouvel appui la masque. **Lire la cible** rouvre la fenêtre après la capture. L’overlay intercepte les clics : masque-le pour cliquer dans le jeu à cet endroit.

Dans **Options**, l’opacité se règle de 45 à 100 % (78 % par défaut). **Transparence Windows**, activée par défaut, estompe toute la fenêtre, texte compris. Désactive-la pour régler uniquement le fond si ton pilote le permet. Le bouton de fermeture demande confirmation avant de quitter Nexus et ses raccourcis.

## Données locales

Les fiches privées et les notes d’événement restent sur ce PC, sans chiffrement ni synchronisation. **Options → Paramètres…** indique le dossier réellement utilisé. Il s’agit habituellement de `%LOCALAPPDATA%\NexusRP\NexusRP\data\local` sous Windows. Une ancienne démo sans exemples peut être reprise dans son dossier `demo` si aucun dossier `local` n’existe encore.

Mettre à jour Nexus avec le nouvel installateur, ou en remplaçant l’exécutable portable, conserve ce dossier. Désinstaller Nexus conserve aussi les données personnelles. Le mode `--demo` utilise des données fictives dans un profil distinct ; `--community` active le client communautaire de développement. L’alpha locale s’ouvre sans argument.

## Mises à jour depuis l’overlay

Nexus recherche une nouvelle version au démarrage, en arrière-plan. Un bandeau propose **Voir la mise à jour** ou **Plus tard**. Le lien ouvre la page de la release dans ton navigateur ; télécharge l’installateur, quitte Nexus et lance l’installation. Le dossier d’installation précédent est réutilisé. Avec une ancienne version portable, les données restent également disponibles après passage à l’installateur.

**Options → Vérifier les mises à jour…** lance une recherche manuelle. Dans les paramètres, **Vérifier au démarrage** active ou désactive la recherche automatique. **Plus tard** masque le bandeau jusqu’à la prochaine recherche ou au prochain lancement. Une absence de connexion n’empêche pas d’utiliser Nexus.

La vérification consulte seulement les releases publiques du projet sur GitHub, sans envoyer les carnets, les personnages, les réglages ni le jeton Discord. Les versions alpha suivent aussi les préversions ; les versions stables suivent uniquement les releases stables. Une release doit comporter un installateur ou un ZIP Windows pour être proposée. Aucun programme n’est téléchargé ou exécuté automatiquement.

### Sauvegarder et restaurer

1. Enregistre tes modifications puis quitte Nexus en confirmant la fermeture.
2. Copie le dossier de données indiqué dans les paramètres vers un emplacement de sauvegarde. `private.sqlite` contient les carnets et les notes d’événement ; `settings.json` contient notamment les identités locales et les réglages OCR.
3. Pour restaurer, ferme Nexus et conserve d’abord une copie du profil actuel. Remets le contenu sauvegardé dans le dossier du profil, puis relance Nexus et vérifie les personnages, carnets et notes.

L’export JSON d’un carnet ne comprend ni les autres carnets, ni les notes d’événement, ni les réglages. Conserve les sauvegardes et exports à titre privé.

## Si la lecture OCR ne fonctionne pas

Vérifie la présence d’une langue OCR dans Windows, utilise SWTOR en fenêtré sans bordure et reprends l’assistant. Encadre uniquement le nom, sans titre ni guilde. Après un changement de résolution ou d’échelle Windows, ajuste de nouveau les cadres. Vérifie toujours le nom reconnu ; la recherche conserve les accents. La saisie manuelle reste disponible.

L’OCR, les raccourcis, le multi-écran et les performances restent à valider dans SWTOR. Les captures sont ponctuelles, traitées localement et ne sont ni enregistrées ni envoyées à un service.

## Licence et sources

Nexus RP est distribué sous GNU GPL version 3 uniquement (`GPL-3.0-only`). Le ZIP contient le texte complet dans `LICENSE` et les sources du projet dans `Nexus-RP-source.zip`, avec les instructions de compilation dans `CONTRIBUTING.md`. Les dépendances gardent leurs propres licences. Le [dépôt du projet](https://github.com/Virlez/swtor-rp-companion) contient le développement courant.
