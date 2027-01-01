# Connexion Discord OAuth2

Nexus peut ouvrir Discord dans le navigateur système puis retrouver la connexion automatiquement sur le PC Windows. Le code `/lier` de 5 minutes reste utilisable comme secours (session de 24 h). Les rooms de dés n'exigent toujours aucun compte.

## Portail Discord (opérateur)

Dans l'application Discord qui reçoit déjà les interactions :

- **OAuth2 → Redirects** : ajouter exactement `https://<origine-du-service>/auth/oauth/callback` (en recette : `https://nexus-server-recette.up.railway.app/auth/oauth/callback`).
- Relever **Client ID** (Application ID) et **Client Secret** OAuth2 ; ce dernier n'est ni la clé publique ni le token du bot. Laisser **Public Client** désactivé. Ne jamais copier le secret dans le code ou les logs.
- Aucun nouvel intent Gateway, aucune permission administrateur. Les scopes utilisateur demandés sont `identify` et `guilds.members.read` (aucun e-mail, message, accès aux salons ou connexion Gateway).

## Variables côté service HTTPS

Ajouter les quatre variables dans l'environnement du service, au même niveau que la clé publique existante. Effectuer un déploiement unique une fois toutes configurées.

| Variable | Valeur |
|---|---|
| `DISCORD_OAUTH_CLIENT_ID` | Application ID de l'application Discord |
| `DISCORD_OAUTH_CLIENT_SECRET` | Client Secret OAuth2 (secret) |
| `NEXUS_OAUTH_REDIRECT_URI` | URL HTTPS exacte enregistrée dans Discord |
| `NEXUS_OAUTH_STORAGE_KEY` | 32 octets aléatoires encodés en 64 caractères hexadécimaux (secret distinct ; `openssl rand -hex 32` sur poste de confiance) |

Conserver la clé de stockage de façon stable et confidentielle, notamment lors des redéploiements. Sa rotation rend les anciennes reprises OAuth illisibles (nouvelle autorisation utilisateur requise). La configuration absente, incomplète ou invalide désactive OAuth ; elle ne bloque pas `/lier`. Ne pas configurer le token du bot sur Railway : il reste réservé à l'enregistrement des commandes slash.

## Parcours joueur

1. Ouvrir le client communautaire Nexus (`--community`) → **Paramètres** → Nexus partagé ou serveur personnalisé.
2. Cliquer **Se connecter avec Discord**. Autoriser dans le navigateur habituel ; revenir à Nexus. Si plusieurs communautés configurées sont accessibles, en sélectionner une. Aucun code à recopier.
3. La session Nexus de 15 minutes est renouvelée automatiquement avant expiration ; serveur Discord vérifie l'appartenance à chaque renouvellement. Sous Windows, la reprise est protégée par DPAPI utilisateur et conservée au redémarrage. Sous Linux, la reprise est en mémoire pendant le lancement, sans secret sur disque.
4. **Déconnexion** supprime la reprise locale et révoque l'appareil côté serveur si accessible. En l'absence de réseau, la reprise locale est supprimée ; une session déjà émise expire au plus tard dans 15 minutes. `/revoquer` supprime codes, sessions et reprises du membre dans cette communauté indépendamment du client. Ce n'est pas un bannissement.

Reprise : 30 jours d'inactivité, 90 jours maximum depuis le consentement, 20 appareils maximum par compte et guilde. Le départ d'une guilde ou retrait du consentement détecté au renouvellement invalide la reprise et la session précédente. Une panne Discord ne prolonge jamais un accès expiré ; le carnet local et les rooms restent utilisables. Le contrôle n'est pas instantané entre deux renouvellements. La connexion communautaire reste distincte des rooms invitées.

## Frontières techniques et recette

Le callback HTTPS échange le code avec PKCE S256, une valeur state aléatoire et le secret serveur. Le ticket de remise à l'overlay est distinct, à usage unique et valable 5 minutes ; les pages web ne contiennent aucun jeton ni donnée de compte. Les secrets fournisseur sont chiffrés AES-256-GCM sur le volume SQLite, liés à la communauté et à l'identité ; la reprise Nexus est opaque et hachée. Le client ne reçoit pas les jetons Discord. Une reprise ne permet pas de changer de communauté ou de compte. Les droits de modération restent vérifiés lors des interactions signées Discord. Ne jamais journaliser URLs de callback, corps, tickets ou en-têtes d'autorisation.

Vérifier en recette réelle : consentement, refus, choix de guilde (si plusieurs), réouverture Windows, révocation `/revoquer`, retrait du consentement, arrivée à échéance et fonctionnement de `/lier` en secours. Aucun test mock ne prouve l'enregistrement du redirect URI Discord réel.
