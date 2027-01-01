# Plan OAuth Discord

- [ ] Tests de stockage pour session courte, reprise, rotation de session, expiration et révocation ; migration additive.
- [ ] OAuth serveur : configuration, état et ticket distincts, callback, contrôle Discord et communautés, claim unique, renouvellement et logout ; faux fournisseur HTTP pour tests.
- [ ] Client natif : navigateur système, polling en arrière-plan, choix communauté, reprise DPAPI et refresh ; secours `/lier` intact.
- [ ] Contrôles de sécurité/recette exploratoire du callback web et du client avec faux fournisseur ; clippy, rustfmt, test serveur/desktop ; rapport des limites.
- [ ] Commits progressifs sur feat/communautes ; pas de merge ni configuration réelle sans validation.
