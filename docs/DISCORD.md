# Connecter un serveur Discord de test

Ce guide concerne le prototype communautaire. Dans l’alpha locale `0.1.0-alpha.1`, Discord, les fiches publiques, les scènes et les lieux sont désactivés et marqués **Soon**. Lancer explicitement le client de développement avec :

```sh
cargo run --locked --bin nexus-desktop -- --community
```

Le service reçoit les interactions HTTP officielles de Discord. Il n’ouvre pas de connexion Gateway et ne lit pas les salons.

Voir [Hébergement et reprise](HEBERGEMENT.md) pour le choix du service et les variables. Les étapes suivantes incombent à l’opérateur du service partagé ou à l’admin autonome.

1. Créer une application dédiée dans le [Discord Developer Portal](https://discord.com/developers/applications). Relever son Application ID et sa Public Key. Le serveur a besoin de la clé publique et de la configuration des guildes. Le jeton du bot est réservé au poste d’enregistrement.
2. Configurer l’installation sur serveur avec les scopes `bot` et `applications.commands`. Aucune permission administrateur ni intention privilégiée requise. L’admin de chaque guilde ouvre le lien d’installation de l’application et sélectionne son Discord.
3. Démarrer le service derrière HTTPS et renseigner dans le portail **Interactions Endpoint URL** avec l’origine suivie de `/discord/interactions`. Vérifier le PING signé. Une seule URL dessert toutes les guildes inscrites.
4. Sur le poste d’enregistrement, fournir `DISCORD_APPLICATION_ID` et `DISCORD_BOT_TOKEN` via un gestionnaire de secrets. Vérifier la guilde cible puis remplacer 111 ci-dessous par son identifiant. Cette commande **remplace toutes les commandes de cette application dans cette guilde**. La relancer pour chaque guilde après une modification des commandes. Rien n’est enregistré au démarrage.

```sh
cargo run --locked --no-default-features --features server --bin nexus-register-discord -- 111
```

Pour éviter la saisie quotidienne de `/lier`, le [guide OAuth2](DISCORD_OAUTH.md) décrit la connexion dans le navigateur et la reprise sur Windows. Le code reste un secours.

## Commandes

| Commande | Usage |
|---|---|
| `/lier` | Obtenir un code privé de connexion à l’application |
| `/fiche_creer`, `/fiche_modifier` | Formulaire de création/modification |
| `/fiche` | Consulter les sections RP et hors RP |
| `/scenes`, `/scene` | Lister les scènes et consulter une scène autorisée |
| `/scene_creer` | Créer une scène, choisir sa visibilité et éventuellement son lieu |
| `/scene_inviter` | Accorder l’accès à un membre déjà inscrit au bot |
| `/rp_rejoindre`, `/rp_quitter` | Déclarer/retirer la présence d’un de ses personnages |
| `/lieux`, `/lieu` | Consulter les lieux et menus |
| `/lieu_creer`, `/lieu_modifier` | Gérer les lieux selon ses droits |
| `/lieu_responsable` | Modération : ajouter un responsable à un lieu |
| `/revoquer` | Annuler les codes et sessions d’un membre dans ce Discord |
| `/moderer` | Masquer ou rétablir une fiche avec motif |

Les commandes `/scenes` et `/lieux` acceptent l’option numérique `page` à partir de 1, avec 25 résultats par page. Réenregistrer les commandes de chaque guilde pour afficher cette option. Les noms longs sont abrégés dans les listes. Utiliser l’identifiant pour ouvrir le détail.

Les réponses sont privées à l’utilisateur (éphémères). « Publication » signifie présence dans l’annuaire communautaire consultable via `/fiche`, pas publication automatique dans un salon. Les identifiants des scènes/lieux sont fournis par les listes ; les personnages peuvent être recherchés par nom exact, serveur et identifiant. Le prototype n’offre pas encore d’autocomplétion. Les listes et textes longs peuvent être abrégés avec une indication explicite ; consulter l’application pour le contenu complet.

Le membre invité ou désigné responsable doit avoir déjà utilisé une commande du bot. Les administrateurs Discord et les rôles de `DISCORD_MOD_ROLE_IDS` sont reconnus comme modérateurs.

## Limites d’authentification du prototype

Les signatures Ed25519 et leur fraîcheur (5 minutes) sont vérifiées avant traitement. Les messages privés et guildes non configurées sont refusés. Les secrets aléatoires sont hachés et liés à leur base. Un nouveau code remplace le précédent. Le code est utilisable une fois pendant 5 minutes, la session dure 24 heures. Les secrets expirés sont purgés au démarrage et à la création de codes.

Les actions de modération exigent une interaction signée avec les rôles actuels, y compris à la soumission d’une modale. Le client ne possède aucun privilège de modération. Les responsables explicitement nommés conservent le droit de modifier leur lieu. Les modérateurs ne peuvent pas lire les scènes privées sans invitation. Le titre reste public, éviter toute information confidentielle dans ce champ.

Sans Gateway, les départs ne sont pas détectés automatiquement. Utiliser `/revoquer` avant un départ prévu. Un membre parti peut conserver une session jusqu’à 24 h, plus au maximum 5 minutes si un code est encore échangeable. La révocation prend effet à la prochaine requête, elle ne bannit pas le membre et ne retire ni ses invitations ni ses responsabilités. Une fiche déjà affichée peut rester visible jusqu’à actualisation, fermeture ou expiration.

Le pilote limite par minute chaque guilde à 60 échanges de codes et chaque compte à 60 interactions et 60 écritures API. Compteurs en mémoire, remis à zéro au redémarrage. Limiter aussi les abus au niveau du frontal. Ne jamais journaliser corps, codes ou en-têtes d’autorisation.
