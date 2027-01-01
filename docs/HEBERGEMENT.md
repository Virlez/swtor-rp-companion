# Héberger Nexus RP

L’alpha sans argument et la démo desktop restent locales. La distribution communautaire utilise `--community`. Une seule instance, une seule application Discord et un volume SQLite suffisent pour le pilote mutualisé. Chaque Discord a son propre annuaire. Les instances ne communiquent pas entre elles.

## Rejoindre Nexus partagé

1. L’admin transmet à l’opérateur le nom du Discord, son identifiant et ceux des rôles autorisés à modérer. Activer le mode développeur de Discord pour copier les identifiants. Aucun compte Railway ni bot personnel à créer.
2. L’opérateur ajoute la guilde à `NEXUS_GUILDS`, conserve les entrées existantes et redémarre le service. Exemple fictif dans [le fichier de variables](../.env.example). Utiliser un tableau JSON, des identifiants décimaux positifs entre guillemets, des noms distincts et une liste de rôles par guilde. Une liste vide réserve la modération aux administrateurs Discord. Le rôle @everyone est interdit.
3. L’admin installe l’application de l’opérateur dans son serveur. L’opérateur [enregistre les commandes](DISCORD.md) séparément pour cet identifiant.
4. Le distributeur du client définit `NEXUS_SHARED_URL` à la compilation de `nexus-desktop` (variable du dépôt GitHub pour la CI Windows) avec l’origine HTTPS officielle, sans chemin. Pour une recette isolée, un lanceur peut définir `NEXUS_SHARED_URL` à l’exécution, prioritaire sur la compilation. Tant que cette adresse manque, le client sélectionne **Serveur personnalisé** et Nexus partagé est désactivé.
5. Le membre utilise **Se connecter avec Discord** ; `/lier` dans le bon Discord reste disponible en secours dans les paramètres. Vérifier l’hôte avant l’envoi et la communauté après connexion. Pour changer de Discord, refaire `/lier`. Un échec laisse le client déconnecté. Avec OAuth, la session se renouvelle automatiquement ; voir [Discord OAuth](DISCORD_OAUTH.md). Rechercher explicitement un nom ou laisser le champ vide pour feuilleter l’annuaire par pages de 25. Cliquer sur la ligne pour charger le texte actuel.

## Version des clients et des commandes

Mettre à jour ensemble le serveur et le client communautaire. Les listes `GET /scenes` et `GET /places` renvoient 25 résumés au maximum, avec le paramètre facultatif `page` à partir de zéro. Les détails et les droits d’édition sont chargés à l’ouverture via `GET /scenes/{id}` et `GET /places/{id}`. Les anciens clients ne peuvent pas afficher les menus complets depuis les résumés. Dans Discord, réenregistrer les commandes pour utiliser l’option `page` à partir de 1.

Par compte et par guilde, les lectures et écritures de l’API communautaire sont limitées séparément à 180 et 60 par minute. La déconnexion authentifiée reste disponible même quand ces quotas sont atteints. Si le client annonce une déconnexion locale sans confirmation serveur, demander une révocation à la modération.

## Instance autonome et modèle Railway

L’administrateur autonome devient l’opérateur de sa propre application Discord. Utiliser `DISCORD_GUILD_ID` et éventuellement `DISCORD_MOD_ROLE_IDS` (liste séparée par des virgules). Supprimer entièrement `NEXUS_GUILDS`. Les deux configurations sont exclusives. Les membres sélectionnent **Serveur personnalisé** et saisissent l’origine HTTPS de cette instance. Utiliser une application Discord distincte par hébergeur, car chaque application a une seule URL d’interactions.

Dans le tableau de bord Railway, après examen des coûts et des droits :

1. Créer un service depuis le dépôt et la révision validée. Utiliser le Dockerfile racine et `railway.toml`, une réplique, sans commande de démarrage personnalisée. Ne jamais activer la démo. L’image finale contient uniquement le binaire serveur et sa base Debian.
2. Monter un volume persistant à `/data` **avant le premier démarrage**. Le préparer pour l’UID/GID 10001 avec accès en écriture au répertoire et aux fichiers SQLite, WAL et SHM. Si le volume est créé par root, faire corriger le propriétaire hors ligne par l’administrateur du volume. Vérifier que le service démarre sans privilèges et que les données persistent après redéploiement. Un contrôle de santé seul ne détecte pas un montage oublié.
3. Saisir la clé publique hexadécimale `DISCORD_PUBLIC_KEY` et la configuration choisie. Aucun fichier .env chargé. Laisser Railway fournir `PORT`, sans `NEXUS_BIND`. Le serveur écoute sur toutes les interfaces quand PORT est fourni. Hors conteneur, le défaut est 127.0.0.1:8765 et `NEXUS_BIND` a priorité. `NEXUS_DATA` vaut data en développement et /data dans l’image.
4. Générer un domaine HTTPS dans les paramètres réseau et vérifier `GET /health` (statut 200, demo faux). Configurer ensuite Discord. Ne jamais servir le répertoire de données. Le jeton de bot reste sur le poste d’enregistrement des commandes.
5. Pour préparer un modèle réutilisable dans Railway, créer un modèle depuis le projet validé. Vérifier source, volume vide, port, healthcheck, réplique unique, variables à renseigner et domaine à générer par installation. Retirer les valeurs propres au pilote et toute donnée réelle avant partage. Tester dans un projet isolé. Aucun modèle public n’est fourni.

## Contrôle local du conteneur

Utiliser un volume de test neuf et uniquement des données fictives. Docker initialise un volume nommé vide avec les permissions du répertoire de l’image.

```sh
docker build -t nexus-pilot .
docker volume create nexus-test
docker run -d --name nexus-test -v nexus-test:/data -p 127.0.0.1:9876:8765 \
  -e DISCORD_GUILD_ID=111 -e DISCORD_PUBLIC_KEY=$(printf '42%.0s' $(seq 1 32)) nexus-pilot
curl -f http://127.0.0.1:9876/health
docker exec nexus-test sh -c 'id && test -w /data && ls -l /data'
docker restart nexus-test
curl -f http://127.0.0.1:9876/health
```

Tester aussi la recréation du conteneur sur le même volume après arrêt. Comparer les fiches fictives et vérifier que le fichier guild-111.sqlite a été rouvert. Pour un second hébergeur, utiliser un autre volume, un autre nom et un autre port.

## Migration et sauvegardes

1. Arrêter les anciens processus. Inventorier les anciens chemins, notamment tout `NEXUS_DB` personnalisé. Conserver une copie hors volume de chaque base. Depuis une machine d’administration avec SQLite, utiliser `sqlite3 /data/community.sqlite ".backup '/sauvegardes/avant.sqlite'"` puis `sqlite3 /sauvegardes/avant.sqlite 'PRAGMA integrity_check;'` (attendu : ok). La sauvegarde en ligne SQLite inclut les écritures validées du WAL. Éviter la copie du fichier principal seul. Protéger les sauvegardes comme les données originales.
2. Si une ancienne base existe, indiquer son chemin par `NEXUS_DB` (défaut community.sqlite sous NEXUS_DATA) et définir `NEXUS_LEGACY_GUILD_ID` avec l’unique Discord d’origine autorisé. Conserver ces deux réglages aux redémarrages. Sans certitude sur le propriétaire, laisser le service arrêté. Les nouvelles guildes reçoivent chacune guild-ID.sqlite.
3. Au premier démarrage, Nexus réalise une sauvegarde cohérente par VACUUM INTO (extension .sqlite.before-nexus), puis marque la base sur place et invalide codes, sessions et anciens droits de modération. Les fiches, responsables, invitations et journaux restent dans cette base. Une seconde ouverture vérifie l’affectation sans répéter la migration. Deux bases concurrentes, une sauvegarde préexistante sans marqueur ou une affectation incompatible bloquent la reprise. En cas d’interruption, contrôler puis archiver la sauvegarde résiduelle hors volume avant de relancer.
4. Planifier dans le tableau de bord les sauvegardes du volume et conserver à part la correspondance des guildes. Tester une restauration dans un répertoire vide, service arrêté. Restaurer les fichiers sous les mêmes noms avec les mêmes droits, sans anciens fichiers -wal ou -shm. Vérifier integrity_check, le marqueur community, les comptes et les nombres de fiches par base. **Avant toute remise en ligne**, exécuter hors ligne la commande ci-dessous sur chaque base communautaire restaurée. Tester /health et les accès de deux comptes fictifs sur une instance isolée.
5. Pour revenir en arrière, arrêter le nouveau serveur, archiver l’état courant, restaurer la sauvegarde **avant** migration dans un répertoire vide, purger les secrets restaurés et relancer l’ancien binaire mono-guilde uniquement pour le Discord d’origine. Réconcilier manuellement les changements postérieurs à la sauvegarde avant remise en service.

### Invalidation après restauration

Service arrêté, conserver une sauvegarde intacte hors du volume. Pour chaque base Nexus déjà rattachée, adapter le chemin et l’identifiant de guilde. Exemple fictif pour la guilde 111.

```sh
nexus-server --invalidate-restored-auth /data/guild-111.sqlite 111
```

La commande vérifie l’affectation, vide dans une seule transaction les tables `codes`, `tokens` et `oauth_devices`, contrôle leur vacuité puis quitte sans écouter sur le réseau. Elle conserve les comptes et les données RP. En cas d’erreur, laisser le service arrêté et vérifier le fichier, le schéma et la guilde. Une ancienne base sans affectation suit la procédure de migration initiale. Un redémarrage ordinaire conserve les sessions valides.

La base des rooms est distincte. Pour éviter de rétablir des invitations ou sessions invitées révoquées, garder la sauvegarde de `dice-rooms.sqlite` hors du volume restauré et démarrer avec des rooms neuves. Prévenir les joueurs que les salons temporaires devront être recréés.

Sur PC, fermer Nexus et sauvegarder le profil complet. Le premier lancement conserve les anciens réglages sous settings.pre-communities.json si présents. Ce fichier peut contenir un ancien jeton. Garder private.sqlite, les identités locales et les exports à l’abri. Les anciens observateurs communautaires sans guilde restent intacts et sans rattachement automatique. Pour récupérer un carnet identifié avec certitude, exporter depuis l’ancien profil sauvegardé hors connexion puis importer explicitement sous le bon personnage. Les notes d’événement restent locales au profil.
