# Plan OAuth Discord

- [x] Tests de stockage pour session courte, reprise, rotation de session, expiration et révocation ; migration additive.
- [x] OAuth serveur : configuration, état et ticket distincts, callback, contrôle Discord et communautés, claim unique, renouvellement et logout ; faux fournisseur HTTP pour tests.
- [x] Client natif : navigateur système, polling en arrière-plan, choix communauté, reprise DPAPI et refresh ; secours `/lier` intact.
- [x] Contrôles de sécurité/recette exploratoire du callback web et du client avec faux fournisseur ; clippy, rustfmt, test serveur/desktop ; rapport des limites.
- [ ] Commits progressifs sur feat/communautes ; pas de merge ni configuration réelle sans validation.
