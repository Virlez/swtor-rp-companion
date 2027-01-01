# Enregistrer les commandes Discord de recette via GitHub Actions

Le service Nexus n'a besoin que de la clé publique Discord pour valider les interactions HTTP. Ne pas mettre le token du bot dans Railway, dans le code ou dans une commande copiée dans un chat.

1. Installer l'application dédiée sur la guilde de test, avec `bot` et `applications.commands`, sans permission administrateur. Configurer l'URL HTTPS `/discord/interactions` du serveur de recette dans Discord Developer Portal.
2. Dans les paramètres GitHub du dépôt, **Environments**, créer `discord-recette`. Dans les règles de déploiement, autoriser uniquement la branche `main` (Selected branches and tags → branch `main`).
3. Ajouter trois **Environment secrets** dans cet environnement (pas dans les secrets du dépôt) : `DISCORD_APPLICATION_ID`, `DISCORD_GUILD_ID`, `DISCORD_BOT_TOKEN`. Les deux identifiants doivent être ceux de l'application et de la guilde de recette approuvées, et le token doit être celui de cette application. Ne jamais afficher le token dans les logs.
4. Depuis **Actions → Enregistrer les commandes Discord (recette) → Run workflow**, sélectionner `main`. Laisser `confirm_replace` décoché pour vérifier uniquement la compilation. Cocher ce champ pour effectuer le remplacement complet des commandes de cette application **dans la seule guilde de test**. Sans confirmation, aucun appel à Discord n'est effectué.
5. Vérifier la réussite de l'exécution, puis essayer `/lier` dans Discord. Le code privé émis est à saisir dans le client Nexus communautaire. Ne pas partager le code.

Le workflow compile l'exacte révision `7e3e8bdfce7618472d79c7b3d28815fbc44c5e8f` déployée en recette lors de sa création. Lors d'un changement des commandes sur le serveur, mettre à jour ce SHA dans une PR et vérifier le déploiement de la nouvelle révision avant de relancer. Le garde-fou SHA-256 de la paire `application/guilde` empêche toute substitution de la destination ; ne le modifier que pour un changement de recette explicitement validé. Aucun jeton ni identifiant privé n'est stocké dans le dépôt. Le token peut être supprimé de l'environnement GitHub une fois les commandes enregistrées.
