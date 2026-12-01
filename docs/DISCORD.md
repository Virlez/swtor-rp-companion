# Connecter un serveur Discord de test

Ce guide concerne le prototype communautaire. Dans l’alpha locale `0.1.0-alpha.1`, Discord, les fiches publiques, les scènes et les lieux sont désactivés et marqués **Soon**. Lancer explicitement le client de développement avec :

```sh
cargo run --locked --bin nexus-desktop -- --community
```

Le service reçoit les interactions HTTP officielles de Discord. Il n’ouvre pas de connexion Gateway et ne lit pas les salons.

1. Créer une application dans le [Discord Developer Portal](https://discord.com/developers/applications).
2. Relever son **Application ID**, sa **Public Key**, son jeton de bot et l’identifiant du serveur communautaire.
3. Inviter l’application dans ce serveur avec les scopes `bot` et `applications.commands`. Aucune permission administrateur ni intention privilégiée n’est nécessaire.
4. Définir les variables ci-dessous dans l’environnement du terminal/service. Aucun fichier `.env` n’est chargé automatiquement.

```text
DISCORD_APPLICATION_ID=identifiant_application
DISCORD_PUBLIC_KEY=cle_publique_hexadecimale
DISCORD_GUILD_ID=identifiant_serveur
DISCORD_MOD_ROLE_IDS=identifiant_role_moderation,autre_role
DISCORD_BOT_TOKEN=jeton_secret_utilise_pour_enregistrer_les_commandes
NEXUS_BIND=127.0.0.1:8765
NEXUS_DB=data/community.sqlite
```

5. Lancer `nexus-server` derrière un reverse proxy HTTPS. N’exposer que le service communautaire, jamais les fichiers SQLite. Pour un essai local, un tunnel HTTPS vers `127.0.0.1:8765` convient. Depuis les sources, dans le terminal où les variables sont définies :

   ```sh
   cargo run --locked --no-default-features --features server --bin nexus-server
   ```

6. Définir **Interactions Endpoint URL** sur `https://votre-service/discord/interactions`. Le service répond au PING signé.
7. Enregistrer les commandes sur le serveur :

```sh
cargo run --locked --no-default-features --features server --bin nexus-register-discord
```

Cette opération remplace les commandes de **cette application** dans **ce serveur** ; utiliser une application dédiée au prototype. Le jeton de bot est nécessaire uniquement pour cet enregistrement, pas pour traiter les interactions signées.

Dans Discord, utiliser `/lier`, puis saisir le code privé et l’adresse du service dans **Options → Paramètres…** du client `--community`. Les profils de l’alpha, de la démo et du client communautaire sont distincts : les carnets locaux de l’alpha ne sont pas synchronisés avec ce service.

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
| `/moderer` | Masquer ou rétablir une fiche avec motif |

Les réponses sont privées à l’utilisateur (éphémères). « Publication » signifie présence dans l’annuaire communautaire consultable via `/fiche`, pas publication automatique dans un salon. Les identifiants des scènes/lieux sont fournis par les listes ; les personnages peuvent être recherchés par nom exact, serveur et identifiant. Le prototype n’offre pas encore d’autocomplétion. Les listes et textes longs peuvent être abrégés avec une indication explicite ; consulter l’application pour le contenu complet.

Le membre invité ou désigné responsable doit avoir déjà utilisé une commande du bot. Les administrateurs Discord et les rôles de `DISCORD_MOD_ROLE_IDS` sont reconnus comme modérateurs.

## Limites d’authentification du prototype

Les signatures Ed25519 et leur fraîcheur sont vérifiées avant le traitement. Un autre serveur Discord est refusé. Les codes sont aléatoires, stockés hachés, utilisables une seule fois et valables cinq minutes ; les sessions sont hachées côté serveur et expirent après 24 heures.

**Les changements de rôles et départs du serveur ne révoquent pas immédiatement une session desktop existante.** Les droits sont rafraîchis lors de la prochaine interaction Discord ; l’expiration borne la durée des sessions. Avant une ouverture communautaire, ajouter une vérification régulière de l’appartenance, une révocation administrateur, une limitation de débit, une gestion des invitations révoquées et une purge des sessions expirées. La modération ne donne pas accès au contenu des scènes privées sans invitation.

Ne pas utiliser le mode démo sur un service exposé. Ne pas mettre de jeton dans Git, une URL ou un message public.
